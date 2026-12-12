#!/usr/bin/env python3
"""Reachability of the unported catalogue rows: which `specified` / `unknown` functions the game can reach at all.

Usage: python3 -I tools/catalog/reachability.py [--apply | --undo | --check]

  (default)  compute, write catalog/reachability.csv (one row per `specified` / `unknown` function, and per row
             already excluded as dead code) and docs/verify/frontier-rest.md (the reachable rows, by crate and
             subsystem, in port order);
  --apply    also move every row proven dead to `excluded` with evidence `dead-code: ...` (progress.py keeps it on
             merge); the row's previous state, source and evidence stay in reachability.csv;
  --undo     restore every `dead-code:` row of catalog/state.csv from reachability.csv's prev_* columns;
             A row whose function already has a registered port (a `#[hook]` / `#[native]` or a documented Rust port, tools/verify/state_check.py, that the state
             does not record yet) gets the verdict `reachable-ported` / `dead-ported`: it is neither queued nor
             excluded (the generators own those rows);
  --check    exit 1 when a `dead-code:` row of state.csv is reachable under the current catalogue, or a row
             proven dead is still `specified` / `unknown`.

Graph. Nodes are the catalogue functions (catalog/state.csv) and the catalogued vtables (catalog/data-tables.csv
kinds `vtable*`). A reference is any of:
  - a catalog/callgraph.csv edge with a function callee (call, tailcall, fnref, virtual*, indirect-ghidra,
    eh-unwind);
  - a byte-level match anywhere in the image: a little-endian dword at ANY offset (aligned or not) equal to a
    function entry or a vtable start, and a `call` / `jmp` rel32 (E8 / E9 / 0F 8x) whose target is a function
    entry. The match is attributed to the catalogued body that contains it (catalog/extents.csv ranges, the
    `.HOODLUM` bodies included); a match outside every body (data sections, the no-CD `.text`, uncatalogued
    code) is a root, except an aligned slot inside a vtable, which belongs to the vtable node;
  - a fall-through: an entry not preceded by padding, `ret` or `jmp` is reached from the body that contains the
    byte before it.
Roots: the PE entry point, every match outside a catalogued body (see above), every function the INF-10 coverage
runs executed (catalog/raw/coverage-all.csv of the main checkout: hits or blocks hit) and every `excluded` CAT-5
row (runtime, library and protection code is taken as running). A function is reachable when a root reaches it;
otherwise no call, jump, pointer or fall-through from reachable code names it, which is the dead-code proof the
CSV records (its references and why each one is dead). Dword matches over-approximate (random bytes count), so
the proof errs towards `reachable`. Not covered: an address computed at run time from another one (base +
offset); none is known in the game code.
"""
import collections
import csv
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, '..', 'verify'))
sys.path.insert(0, HERE)
import frontier as F  # noqa: E402
import state_check  # noqa: E402
import progress  # noqa: E402

ROOT = F.ROOT
CAT = progress.ROOT / 'catalog'
OUT_CSV = CAT / 'reachability.csv'
OUT_MD = os.path.join(ROOT, 'docs', 'verify', 'frontier-rest.md')
DEAD = 'dead-code:'
TRIAGE = ('specified', 'unknown')
COLS = ['address', 'name', 'subsystem', 'crate', 'verdict', 'evidence', 'prev_state', 'prev_source',
        'prev_evidence']
# Subsystems without an owning crate (unclassified code).
UNASSIGNED = ('UNK-', 'CALLED-ONLY')
TERMINAL_TAILS = (b'\xc3', b'\x90', b'\xcc')


def hx(v):
    return '%#08x' % v


class Bodies:
    """Containing catalogued body of an address (catalog/extents.csv ranges)."""

    def __init__(self):
        iv = []
        for r in csv.DictReader(open(CAT / 'extents.csv')):
            a = int(r['address'], 16)
            for rg in r['ranges'].split(';'):
                if rg:
                    s, e = rg.split('-')
                    iv.append((int(s, 16), int(e, 16), a))
        iv.sort()
        self.iv = iv
        self.starts = [s for s, _, _ in iv]

    def owner(self, va):
        import bisect
        i = bisect.bisect_right(self.starts, va) - 1
        while i >= 0 and va - self.iv[i][0] < 0x10000:
            s, e, a = self.iv[i]
            if s <= va < e:
                return a
            i -= 1
        return None


def scan_image(img, funcs, vtables):
    """[(site, target, kind)] of every dword / rel32 match in the image."""
    targets = funcs | set(vtables)
    out = []
    for start, size, raw, rsize in img.secs:
        buf = img.data[raw:raw + rsize]
        for k in range(4):
            n = (len(buf) - k) // 4
            for i, (v,) in enumerate(struct.iter_unpack('<I', buf[k:k + 4 * n])):
                if v in targets:
                    out.append((start + k + 4 * i, v, 'dword'))
        for m in re.finditer(rb'[\xe8\xe9]|\x0f[\x80-\x8f]', buf, re.S):
            o = m.start()
            ln = len(m.group())
            if o + ln + 4 > len(buf):
                continue
            t = (start + o + ln + 4 + struct.unpack_from('<i', buf, o + ln)[0]) & 0xFFFFFFFF
            if t in funcs:
                out.append((start + o, t, 'rel32'))
    return out


def falls_into(img, a):
    """True when the bytes before entry `a` do not end in padding, `ret`, `ret N` or `jmp`."""
    b1 = img.u32(a - 4)
    if b1 is None:
        return False
    tail = struct.pack('<I', b1)
    b5 = img.u32(a - 5)
    if tail[3:] in TERMINAL_TAILS or tail[1:2] == b'\xc2' or tail[2:3] == b'\xeb':
        return False
    if b5 is not None and (b5 & 0xFF) == 0xE9:
        return False
    if img.u32(a - 6) is not None and img.u32(a - 6) & 0xFFFF == 0x25FF:
        return False
    return True


def coverage():
    p = os.path.join(F.MAIN, 'catalog', 'raw', 'coverage-all.csv')
    if not os.path.exists(p):
        p = os.path.join(ROOT, 'catalog', 'raw', 'coverage-all.csv')
    hit = set()
    for r in csv.DictReader(open(p)):
        if int(r['hits'] or 0) > 0 or int(r['blocks_hit'] or 0) > 0:
            hit.add(int(r['address'], 16))
    return hit


def crate_of():
    """{subsystem: crate} from the crates' ported rows (the most common crate per subsystem)."""
    reg = collections.defaultdict(collections.Counter)
    sub = {int(r['address'], 16): r['subsystem'] for r in csv.DictReader(open(CAT / 'state.csv'))}
    for rel, text in F.rust_files():
        crate = rel.split(os.sep)[1]
        for a in F.ATTR.findall(text):
            s = sub.get(F.h(a))
            if s:
                reg[s][crate] += 1
    return {s: c.most_common(1)[0][0] for s, c in reg.items() if not s.startswith(UNASSIGNED)}


def compute():
    img = F.Image(F.find_input('re/gta/1.0-US/gta_sa.exe'))
    state = progress.read_state(CAT)
    funcs = set(state)
    vt = {}
    for r in csv.DictReader(open(CAT / 'data-tables.csv')):
        if r['kind'].startswith('vtable'):
            vt[int(r['start'], 16)] = (int(r['end'], 16), r['kind'])
    bodies = Bodies()

    refs = collections.defaultdict(set)  # target -> {(source or None, how)}
    for r in csv.DictReader(open(CAT / 'callgraph.csv')):
        if r['callee'].startswith('0x'):
            refs[int(r['callee'], 16)].add((int(r['caller'], 16), r['kind']))
    vt_starts = sorted(vt)
    import bisect
    for site, t, kind in scan_image(img, funcs, vt):
        o = bodies.owner(site)
        if o is not None:
            if o != t:
                refs[t].add((o, '%s@%s' % (kind, hx(site))))
            continue
        i = bisect.bisect_right(vt_starts, site) - 1
        if kind == 'dword' and i >= 0 and vt_starts[i] <= site < vt[vt_starts[i]][0] + 4 and \
                (site - vt_starts[i]) % 4 == 0 and t in funcs:
            refs[t].add((('vtable', vt_starts[i]), 'slot@%s' % hx(site)))
        else:
            refs[t].add((None, '%s@%s' % (kind, hx(site))))
    for a in funcs:
        if falls_into(img, a):
            o = bodies.owner(a - 1)
            if o is not None and o != a:
                refs[a].add((o, 'fall-through'))

    entry = img.base + struct.unpack_from('<I', img.data, struct.unpack_from('<I', img.data, 0x3C)[0] + 40)[0]
    hit = coverage()
    why = {}
    todo = collections.deque()

    def mark(n, reason):
        if n not in why:
            why[n] = reason
            todo.append(n)

    for a in funcs:
        if a == entry:
            mark(a, 'root: PE entry point')
        elif a in hit:
            mark(a, 'root: INF-10 coverage hit')
        elif state[a]['state'] == 'excluded' and not state[a]['evidence'].startswith(DEAD):
            mark(a, 'root: excluded runtime/library/protection code (%s)' % state[a]['evidence'][:40])
    for t, srcs in refs.items():
        for s, how in srcs:
            if s is None:
                mark(t if t in funcs else ('vtable', t), 'root: %s outside every catalogued body' % how)
    succ = collections.defaultdict(list)
    for t, srcs in refs.items():
        node = t if t in funcs else ('vtable', t)
        for s, how in srcs:
            if s is not None:
                succ[s].append((node, how))
    for v in vt:
        if v in refs:
            node = ('vtable', v)
            for s, how in refs[v]:
                if s is not None:
                    succ[s].append((node, 'vtable %s %s' % (hx(v), how)))
    while todo:
        n = todo.popleft()
        for m, how in succ.get(n, ()):
            src = hx(n) if isinstance(n, int) else 'vtable ' + hx(n[1])
            mark(m, '%s from %s' % (how, src))

    def dead_evidence(a):
        rs = sorted(refs.get(a, ()), key=lambda x: str(x))
        if not rs:
            return 'no reference (callgraph, image dwords, rel32, fall-through); coverage 0 hits'
        parts = []
        for s, how in rs[:6]:
            parts.append('%s from %s (dead)' % (how, hx(s) if isinstance(s, int) else
                                                'vtable %s, no reachable referrer' % hx(s[1])))
        more = ' +%d more' % (len(rs) - 6) if len(rs) > 6 else ''
        return 'only dead referrers: ' + '; '.join(parts) + more + '; coverage 0 hits'

    crates = crate_of()
    registered = state_check.registered() | state_check.documented_ports()
    old = {}
    if OUT_CSV.exists():
        old = {int(r['address'], 16): r for r in csv.DictReader(open(OUT_CSV))}
    rows = []
    for a in sorted(funcs):
        r = state[a]
        is_dead_row = r['state'] == 'excluded' and r['evidence'].startswith(DEAD)
        if r['state'] not in TRIAGE and not is_dead_row:
            continue
        prev = old.get(a) if is_dead_row else None
        rows.append({'address': hx(a), 'name': r['name'], 'subsystem': r['subsystem'],
                     'crate': crates.get(r['subsystem'], ''),
                     'verdict': ('reachable' if a in why else 'dead') + ('-ported' if a in registered else ''),
                     'evidence': why[a] if a in why else dead_evidence(a),
                     'prev_state': prev['prev_state'] if prev else r['state'],
                     'prev_source': prev['prev_source'] if prev else r['source'],
                     'prev_evidence': prev['prev_evidence'] if prev else r['evidence']})
    return rows


def write_csv(rows):
    with open(OUT_CSV, 'w', newline='') as f:
        w = csv.DictWriter(f, COLS, lineterminator='\n')
        w.writeheader()
        w.writerows(rows)


def write_md(rows):
    order = {}
    po = CAT / 'port-order.csv'
    if po.exists():
        for i, r in enumerate(csv.DictReader(open(po))):
            order.setdefault(int(r[next(iter(r))], 16), i)
    live = [r for r in rows if r['verdict'] == 'reachable']
    dead = [r for r in rows if r['verdict'] == 'dead']
    by = collections.defaultdict(list)
    for r in live:
        by[(r['crate'] or '(no crate yet)', r['subsystem'])].append(r)
    with open(OUT_MD, 'w') as f:
        f.write('# The rest of the frontier: reachable unported functions\n\n'
                'Generated by `tools/catalog/reachability.py` from `catalog/reachability.csv`; do not edit.\n'
                'Every `specified` / `unknown` row the game can reach (a root reaches it through calls, jumps,\n'
                'pointers or fall-through); the rows proven dead are `excluded` with reason `dead-code` (%d).\n'
                'Grouped by the crate that owns the subsystem, largest group first; inside a group in\n'
                '`catalog/port-order.csv` order (callees before callers). Evidence: the CSV.\n\n'
                '| crate | subsystem | functions |\n|---|---|---|\n' % len(dead))
        groups = sorted(by.items(), key=lambda kv: (-len(kv[1]), kv[0]))
        for (crate, sub), rs in groups:
            f.write('| %s | %s | %d |\n' % (crate, sub, len(rs)))
        f.write('| **total** | | %d |\n' % len(live))
        for (crate, sub), rs in groups:
            f.write('\n## %s / %s (%d)\n\n' % (crate, sub, len(rs)))
            for r in sorted(rs, key=lambda r: (order.get(int(r['address'], 16), 1 << 30), r['address'])):
                f.write('- %s %s (%s)\n' % (r['address'], r['name'] or '(unnamed)', r['prev_state']))


def apply(rows, undo=False):
    state = progress.read_state(CAT)
    d = progress.today()
    n = 0
    for r in rows:
        a = int(r['address'], 16)
        s = state[a]
        if undo:
            if s['state'] == 'excluded' and s['evidence'].startswith(DEAD):
                state[a] = {**s, 'state': r['prev_state'], 'source': r['prev_source'],
                            'evidence': r['prev_evidence'], 'updated': d}
                n += 1
        elif r['verdict'] == 'dead' and s['state'] in TRIAGE:
            state[a] = {**s, 'state': 'excluded', 'updated': d,
                        'evidence': '%s no reference from reachable code (tools/catalog/reachability.py, '
                                    'catalog/reachability.csv)' % DEAD}
            n += 1
    progress.write_state(CAT, state)
    return n


def main():
    args = sys.argv[1:]
    if '--undo' in args:
        rows = list(csv.DictReader(open(OUT_CSV)))
        print('reachability: %d dead-code rows restored' % apply(rows, undo=True))
        return 0
    rows = compute()
    if '--check' in args:
        state = progress.read_state(CAT)
        bad = [r for r in rows if (r['verdict'] == 'reachable' and state[int(r['address'], 16)]['state'] == 'excluded')
               or (r['verdict'] == 'dead' and state[int(r['address'], 16)]['state'] in TRIAGE)]
        for r in bad:
            print('FAIL %s %s: %s, state %s' % (r['address'], r['name'], r['verdict'],
                                                state[int(r['address'], 16)]['state']))
        print('reachability: %d rows out of date' % len(bad))
        return 1 if bad else 0
    if '--apply' in args:
        print('reachability: %d rows moved to excluded (dead-code)' % apply(rows))
    write_csv(rows)
    write_md(rows)
    c = collections.Counter(r['verdict'] for r in rows)
    print('reachability: %d rows, reachable %d, dead %d -> %s, %s' % (
        len(rows), c['reachable'], c['dead'], os.path.relpath(OUT_CSV, ROOT), os.path.relpath(OUT_MD, ROOT)))
    return 0


if __name__ == '__main__':
    sys.exit(main())
