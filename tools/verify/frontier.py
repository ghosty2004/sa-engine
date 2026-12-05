#!/usr/bin/env python3
"""The phase B porting frontier: unported functions that already-ported code can reach.

Usage: python3 -I tools/verify/frontier.py [--all] [--csv FILE] [--limit N]
                                           [--direct|--virtual|--data|--imports|--partial]
                                           [--no-branches] [--stays-original] [--check [ALLOW]] [--write-allow ALLOW]

Five lists (a native run "blocks" on any of them when it reaches it):

  direct   every address an `orig!` declaration in crates/ calls with `=> unported` in a literal address
           form (`= CONV 0xADDR`, `= reg("...") 0xADDR`, and `= CONV table CELL OFF`, whose slot is read
           from the exe) that nothing registers.
  virtual  every slot target of a catalogued vtable (catalog/data-tables.csv rows whose kind starts with
           `vtable`; slots read from re/gta/1.0-US/gta_sa.exe) whose catalogue state (catalog/state.csv)
           is unknown/specified and that nothing registers.
  data     every catalogued function whose address the game keeps as data and that nothing registers, whatever
           its catalogue state: an aligned dword of .rdata / .data / _TEXT_HA / _rwdseg (vtables the virtual list
           does not cover, function-pointer tables, RenderWare plugin / pipeline / node structs, CRT initialiser
           lists, the script command ranges, the cheat table) or the operand of a catalogued body (CAT-7's `fnref`
           edges: `push offset fn` for RW plugin, stream, anim-callback and atexit registrations, `mov [mem],
           offset fn` for callback structs and pipeline nodes). Native code calls such a pointer through the
           registry (`dyn`, `vslot`, `table`, the CRT's iterators), so an unregistered one blocks there.
           Address = the function; uses = the references; via = where they are (table kind or `code`, and the
           slot or referencing function). Unwind funclets (CAT-7 `eh-unwind`) are not listed: phase B raises
           no C++ exceptions.
  import   (FRONTIER-2 (a)) every Win32 import an `orig!` declaration calls `=> unported` through its IAT
           cell (`= CONV cell CELL`, or `= CONV site SITE` naming a `call dword ptr [CELL]`), named
           `DLL!function` from the exe's import directory, that the phase B platform layer does not implement
           (no `"DLL!function" =>` entry in crates/sa-game/src/imports.rs's `natives!` table, the table sa-game
           registers at the import's trap). Address = the IAT cell; uses = the declarations naming it.
  partial  (FRONTIER-2 (d)) the ADR-002 partial ports (`#[hook(..., fallback)]`): each one's unported cases run
           `<fn>_original`, which has no target natively (a native run reports it as `<fn>_original (0x0)`).
           Address = the hook; uses = the `<fn>_original` call sites; name = the catalogue name plus, for a
           script switch, how many of its 100 opcodes are not in its `PORTED` list.

"Registered" = a `#[hook(addr = ...)]` / `#[native(addr = ...)]` attribute (any path prefix, e.g.
`#[sa_core::native(`) anywhere under crates/, a row of the table-driven natives (`lone_rets!` in
sa-core std7_natives.rs, `static_inits!` in sa-core static_inits.rs) or one of sa-game's address
entries (crt.rs, rw_standin.rs, d3d9_shader.rs, com.rs, vorbisfile.rs). Excluded: `site` / `callsite` /
`cell` / `dyn` / `vslot` forms (imports, runtime pointers), excluded catalogue rows (subsystem X-*)
and targets outside game `.text` 0x401000-0x857000 (the no-CD protection's code).

Functions that stay original by design (`catalog/stays-original.csv`, read through tools/lib/stays_original.py:
the audio decoders, data streams, channels and threads, ...) are not work: they are left out of the lists and
counted in the summary line (`stays original N`); `--stays-original` lists them instead, with their reason.

Addresses that another branch or agent worktree already registers (tools/gen/inflight.py: master,
every worktree-agent-* branch, uncommitted agent worktrees) are marked with that branch and left out
of the to-port list; `--all` lists them too. Never hand-port those: integrate the branch's port.

Columns: kind (direct/virtual/table/data/import/partial), address, name, subsystem, state, callers (distinct callers in
catalog/callgraph.csv), uses (orig! declarations naming it, direct only), via (data only), elsewhere. Sorted by
callers, then uses, then address.

`--check [ALLOW]` exits 1 when the to-port list (of the selected kind) is not empty, or with ALLOW (one address per
line, `#` comments; tools/verify/frontier-data-allow.txt for the data list) when it differs from the file: a row
missing from the file is a new gap, a line no longer listed is a port the file must drop, so the file only shrinks.
`--write-allow ALLOW` rewrites the file from the current list.
"""
import bisect
import csv
import os
import re
import struct
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
MAIN = ROOT.split('/.claude/worktrees/')[0]
sys.path.insert(0, os.path.join(ROOT, 'tools', 'gen'))
sys.path.insert(0, os.path.join(ROOT, 'tools', 'lib'))
import stays_original  # noqa: E402

HEX = r'0x[0-9A-Fa-f_]+'
CONV = r'(?:cdecl|thiscall|stdcall|fastcall|reg\(\s*"[^"]*"\s*\))'
# one orig! declaration: `fn name(...) -> R = CONV ADDR => unported;` (may span lines)
DECL = re.compile(r'\bfn\s+\w+\s*\([^;{}]*?\)\s*(?:->[^=;{}]*?)?=\s*(' + CONV + r')\s+(' + HEX +
                  r'|table\s+' + HEX + r'\s+' + HEX + r')\s*=>\s*unported\s*;', re.S)
ATTR = re.compile(r'#\[(?:[A-Za-z_]\w*::)*(?:hook|native)\(\s*addr\s*=\s*(' + HEX + r')')
ROW = re.compile(r'^\s*\(\s*(' + HEX + r')\s*,\s*"', re.M)
GAME_TEXT = (0x401000, 0x857000)
TABLE_FILES = ['crates/sa-core/src/std7_natives.rs', 'crates/sa-core/src/static_inits.rs']
GAME_FILES = ['crates/sa-game/src/' + f for f in
              ('crt.rs', 'rw_standin.rs', 'd3d9_shader.rs', 'com.rs', 'vorbisfile.rs')]


def h(s):
    return int(s.replace('_', ''), 16)


def find_input(rel):
    p = os.path.join(ROOT, rel)
    return p if os.path.exists(p) else os.path.join(MAIN, rel)


class Image:
    def __init__(self, path):
        self.data = open(path, 'rb').read()
        pe = struct.unpack_from('<I', self.data, 0x3C)[0]
        nsec = struct.unpack_from('<H', self.data, pe + 6)[0]
        opt = struct.unpack_from('<H', self.data, pe + 20)[0]
        self.base = struct.unpack_from('<I', self.data, pe + 24 + 28)[0]
        self.secs = []
        off = pe + 24 + opt
        for i in range(nsec):
            vsize, va, rsize, raw = struct.unpack_from('<IIII', self.data, off + 40 * i + 8)
            self.secs.append((self.base + va, max(vsize, rsize), raw, rsize))

    def u32(self, va):
        for start, size, raw, rsize in self.secs:
            if start <= va < start + size:
                o = va - start
                if o + 4 > rsize:
                    return 0
                return struct.unpack_from('<I', self.data, raw + o)[0]
        return None


def rust_files():
    for dirpath, dirs, files in os.walk(os.path.join(ROOT, 'crates')):
        dirs[:] = sorted(d for d in dirs if d != 'target')
        for f in sorted(files):
            if f.endswith('.rs'):
                p = os.path.join(dirpath, f)
                yield os.path.relpath(p, ROOT), open(p, encoding='utf-8', errors='replace').read()


def scan(img):
    registered, uses, kinds = set(), {}, {}
    for rel, text in rust_files():
        registered |= {h(a) for a in ATTR.findall(text)}
        if rel in TABLE_FILES or rel in GAME_FILES:
            registered |= {h(a) for a in ROW.findall(text)}
        for conv, tgt in DECL.findall(text):
            if tgt.startswith('table'):
                _, cell, off = tgt.split()
                a = img.u32(h(cell) + h(off))
                if not a:
                    continue
                kind = 'table'
            else:
                a, kind = h(tgt), 'direct'
            uses[a] = uses.get(a, 0) + 1
            kinds.setdefault(a, kind)
    return registered, uses, kinds


def import_cells(img):
    """IAT cell -> `DLL!function` (`#N` for an ordinal), from the exe's import directory (as sa-game's arena)."""
    d = img.data
    pe = struct.unpack_from('<I', d, 0x3C)[0]
    rva = struct.unpack_from('<I', d, pe + 24 + 104)[0]

    def off(r):
        va = img.base + r
        for start, size, raw, rsize in img.secs:
            if start <= va < start + size:
                return raw + va - start
        return None

    def cstr(o):
        return d[o:d.index(b'\0', o)].decode('latin-1')

    cells = {}
    o = off(rva)
    while o is not None:
        oft, _, _, name, ft = struct.unpack_from('<IIIII', d, o)
        if name == 0:
            break
        dll = cstr(off(name))
        names = off(oft if oft else ft)
        i = 0
        while True:
            t = struct.unpack_from('<I', d, names + 4 * i)[0]
            if t == 0:
                break
            f = '#%d' % (t & 0xFFFF) if t & 0x8000_0000 else cstr(off(t) + 2)
            cells[img.base + ft + 4 * i] = '%s!%s' % (dll, f)
            i += 1
        o += 20
    return cells


IMPORT_DECL = re.compile(r'\bfn\s+(\w+)\s*\([^;{}]*?\)\s*(?:->[^=;{}]*?)?=\s*' + CONV + r'\s+(cell|site)\s+(' + HEX +
                         r')\s*=>\s*unported\s*;', re.S)
NATIVE_IMPORT = re.compile(r'^\s*"([^"!]+![^"]+)"\s*=>', re.M)
HOST_KEY = re.compile(r'"((?:sa_\w+)(?:::\w+)+)"')


def import_rows(img):
    """(cell, name, uses) of every unported import declaration the platform layer does not implement."""
    cells = import_cells(img)
    impl = set(NATIVE_IMPORT.findall(open(os.path.join(ROOT, 'crates/sa-game/src/imports.rs')).read()))
    # declarations sa-game binds by path (`host::set("crate::module::fn", ...)` in bind.rs and friends)
    host = set()
    gdir = os.path.join(ROOT, 'crates', 'sa-game', 'src')
    for f in os.listdir(gdir):
        if f.endswith('.rs'):
            host |= set(HOST_KEY.findall(open(os.path.join(gdir, f)).read()))
    uses = {}
    for rel, text in rust_files():
        crate = rel.split(os.sep)[1].replace('-', '_')
        for fn, form, a in IMPORT_DECL.findall(text):
            if any(k.startswith(crate + '::') and k.endswith('::' + fn) for k in host):
                continue
            a = h(a)
            if form == 'site':
                if img.u32(a) is None:
                    continue
                cell = img.u32(a + 2)
                first = img.u32(a) & 0xFFFF
                if first != 0x15FF:
                    continue
            else:
                cell = a
            uses[cell] = uses.get(cell, 0) + 1
    out = []
    for cell, n in sorted(uses.items()):
        name = cells.get(cell)
        if name is not None and name not in impl:  # other `cell`s are runtime function pointers
            out.append((cell, name, n))
    return out


DATA_SECTIONS = (0x858000, 0xCB0000)  # .rdata, .data, _TEXT_HA, _rwdseg


def data_refs(img):
    """{function: {(kind, where)}} for every catalogued function whose address the game keeps as data.

    `kind` is the catalog/data-tables.csv kind of the table holding the slot (`vtable`, `fnptr-table`,
    `rw-node-def`, `struct-array`, `crt-init`, `script-range-fns`, `rw-device`, ...; `slot` for a dword
    outside every table) and `where` its address, or `code` and the catalogued function whose body takes the
    address as an operand (catalog/callgraph.csv `fnref` edges, decoded by CAT-7: `push offset fn` for RW
    plugin / stream / atexit callbacks, `mov [mem], offset fn` for callback structs and pipeline nodes)."""
    tables = sorted((h(r['start']), h(r['end']), r['kind'].split(':')[0])
                    for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/data-tables.csv'))))
    starts = [t[0] for t in tables]
    out = {}
    for start, size, raw, rsize in img.secs:
        if not DATA_SECTIONS[0] <= start < DATA_SECTIONS[1]:
            continue
        for o in range(0, rsize - 3, 4):
            v = struct.unpack_from('<I', img.data, raw + o)[0]
            if GAME_TEXT[0] <= v < GAME_TEXT[1]:
                va = start + o
                i = bisect.bisect_right(starts, va) - 1
                kind = tables[i][2] if i >= 0 and tables[i][0] <= va < tables[i][1] + 4 else 'slot'
                out.setdefault(v, set()).add((kind, va))
    for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/callgraph.csv'))):
        if r['kind'] == 'fnref' and r['callee'].startswith('0x'):
            out.setdefault(h(r['callee']), set()).add(('code', h(r['caller'])))
    return out


HOOK_FALLBACK = re.compile(r'#\[(?:\w+::)*hook\(((?:[^()"]|"[^"]*"|\([^()]*\))*)\)\]\s*(?:#\[[^\]]*\]\s*)*pub\s+fn\s+(\w+)',
                           re.S)


def partial_rows():
    """(address, name, original-call sites, note) of every `#[hook(..., fallback)]` port."""
    out = []
    for rel, text in rust_files():
        for m in HOOK_FALLBACK.finditer(text):
            attr, fn = m.group(1), m.group(2)
            if not re.search(r'(^|,)\s*fallback\s*(,|$)', attr):
                continue
            a = re.search(r'addr\s*=\s*(' + HEX + ')', attr)
            nm = re.search(r'name\s*=\s*"([^"]*)"', attr)
            if not a:
                continue
            calls = len(re.findall(r'\b' + fn + r'_original\s*[,()]', text)) - (1 if 'fn ' + fn + '_original' in text else 0)
            note = ''
            pm = re.search(r'pub const PORTED: &\[u16\] = &\[(.*?)\];', text, re.S)
            if pm and 'ProcessCommands' in (nm.group(1) if nm else ''):
                ported = {h(x) for x in re.findall(HEX, pm.group(1))}
                note = ' (%d of 100 opcodes unported)' % (100 - len(ported))
            out.append((h(a.group(1)), (nm.group(1) if nm else fn) + note, max(calls, 1), rel))
    return sorted(out)


ALLOW_HEADER = """# Functions the game reaches only through data that are not ported yet (tools/verify/frontier.py --data
# --check). The list only shrinks: port a function or record it in catalog/stays-original.csv, then drop its line.
"""


def main():
    args = sys.argv[1:]
    show_all = '--all' in args
    only = ('direct' if '--direct' in args else 'virtual' if '--virtual' in args else 'import' if '--imports' in args
            else 'partial' if '--partial' in args else 'data' if '--data' in args else None)
    limit = int(args[args.index('--limit') + 1]) if '--limit' in args else None
    out_csv = args[args.index('--csv') + 1] if '--csv' in args else None

    img = Image(find_input('re/gta/1.0-US/gta_sa.exe'))
    proc = {h(r['address']): r for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/procedures.csv')))}
    state = {h(r['address']): r for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/state.csv')))}
    callers = {}
    for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/callgraph.csv'))):
        if r['callee'].startswith('0x'):
            callers.setdefault(h(r['callee']), set()).add(r['caller'])

    registered, uses, kinds = scan(img)

    rows = {}

    def add(a, kind):
        if a in registered or a in rows:
            return
        st = state.get(a)
        if (st and st['subsystem'].startswith('X-')) or not GAME_TEXT[0] <= a < GAME_TEXT[1]:
            return  # excluded rows; the no-CD `.text` / `.HOODLUM` (protection code, not ports)
        rows[a] = kind

    for a, kind in kinds.items():
        if only in (None, 'direct'):
            add(a, kind)
    if only in (None, 'virtual'):
        for r in csv.DictReader(open(os.path.join(ROOT, 'catalog/data-tables.csv'))):
            if not r['kind'].startswith('vtable'):
                continue
            start, n = h(r['start']), int(r['slots'])
            for i in range(n):
                a = img.u32(start + 4 * i)
                st = state.get(a)
                if not a or not st or st['state'] not in ('unknown', 'specified'):
                    continue
                add(a, 'virtual')
    via = {}
    if only in (None, 'data'):
        for a, refs in sorted(data_refs(img).items()):
            if a in proc and a not in rows:
                add(a, 'data')
                if rows.get(a) == 'data':
                    via[a] = sorted(refs)

    if '--no-branches' in args:
        where = {}
    else:
        import inflight
        where = inflight.elsewhere()

    keep = stays_original.load()
    table, original = [], []
    for a, kind in rows.items():
        st, pr = state.get(a, {}), proc.get(a, {})
        name = (st.get('name') or pr.get('name') or pr.get('gr_name') or pr.get('ghidra_name')
                or ('?not-in-catalogue' if a not in proc else ''))
        why = stays_original.reason(a, name, keep)
        refs = via.get(a, ())
        row = dict(kind=kind, address='0x%X' % a, name=name, subsystem=st.get('subsystem', ''),
                   state=st.get('state', ''), callers=len(callers.get(a, ())), uses=uses.get(a, len(refs)),
                   via=' '.join('%s@0x%X' % r for r in refs[:4]) + (' +%d' % (len(refs) - 4) if len(refs) > 4 else ''))
        if why:
            original.append(dict(row, elsewhere=why))
            continue
        table.append(dict(row, elsewhere=where.get(a, '')))
    table.sort(key=lambda r: (-r['callers'], -r['uses'], h(r['address'])))

    if only in (None, 'import'):
        for cell, name, n in import_rows(img):
            table.append(dict(kind='import', address='0x%X' % cell, name=name, subsystem='PLATFORM', state='',
                              callers=0, uses=n, via='', elsewhere=''))
    if only in (None, 'partial'):
        for a, name, n, rel in partial_rows():
            st = state.get(a, {})
            table.append(dict(kind='partial', address='0x%X' % a, name=name, subsystem=st.get('subsystem', ''),
                              state=st.get('state', ''), callers=len(callers.get(a, ())), uses=n, via='',
                              elsewhere=''))
    todo = [r for r in table if not r['elsewhere']]
    shown = table if show_all else todo
    if '--stays-original' in args:
        shown = sorted(original, key=lambda r: h(r['address']))
    counts = {}
    for r in table:
        k = (r['kind'] if r['kind'] in ('virtual', 'import', 'partial', 'data') else 'direct') + (
            '-elsewhere' if r['elsewhere'] else '')
        counts[k] = counts.get(k, 0) + 1
    by_table = {}
    for r in todo:
        for k in {v.split('@')[0] for v in r['via'].split() if '@' in v}:
            by_table[k] = by_table.get(k, 0) + 1
    print('# frontier: direct %d (+%d registered on other branches), virtual %d (+%d), data %d (+%d), imports %d, '
          'partial %d; to port %d; stays original %d (catalog/stays-original.csv, not listed)' % (
              counts.get('direct', 0), counts.get('direct-elsewhere', 0), counts.get('virtual', 0),
              counts.get('virtual-elsewhere', 0), counts.get('data', 0), counts.get('data-elsewhere', 0),
              counts.get('import', 0), counts.get('partial', 0), len(todo), len(original)))
    if by_table:
        print('# data references of the to-port rows: ' + ', '.join('%s %d' % kv for kv in sorted(by_table.items())))
    cols = ['kind', 'address', 'name', 'subsystem', 'state', 'callers', 'uses', 'via', 'elsewhere']
    if out_csv:
        with open(out_csv, 'w', newline='') as f:
            w = csv.DictWriter(f, fieldnames=cols)
            w.writeheader()
            w.writerows(shown)
    for r in shown[:limit]:
        print('%-7s %-9s %4d %3d  %-12s %-10s %s%s%s' % (
            r['kind'], r['address'], r['callers'], r['uses'], r['subsystem'], r['state'], r['name'],
            '  (' + r['via'] + ')' if r['via'] else '',
            ('  [' + ('stays original: ' if '--stays-original' in args else 'on ') + r['elsewhere'] + ']')
            if r['elsewhere'] else ''))
    if '--write-allow' in args:
        path = args[args.index('--write-allow') + 1]
        with open(path, 'w') as f:
            f.write(ALLOW_HEADER)
            for r in sorted(todo, key=lambda r: h(r['address'])):
                f.write('%s  # %s\n' % (r['address'], r['name']))
    if '--check' in args:
        i = args.index('--check')
        allow_path = args[i + 1] if i + 1 < len(args) and not args[i + 1].startswith('--') else None
        if allow_path is None:
            sys.exit(1 if todo else 0)
        allowed = set()
        for line in open(allow_path):
            line = line.split('#')[0].strip()
            if line:
                allowed.add(h(line))
        listed = {h(r['address']) for r in todo}
        new = sorted(listed - allowed)
        gone = sorted(allowed - listed)
        for a in new:
            print('FAIL 0x%X is reached only through data and is not ported (port it, or list it in '
                  'catalog/stays-original.csv with its reason)' % a)
        for a in gone:
            print('FAIL 0x%X is no longer on the list: drop it from %s' % (a, os.path.relpath(allow_path, ROOT)))
        print('frontier check: %d listed, %d allowed, %d new, %d to drop' % (len(listed), len(allowed), len(new),
                                                                              len(gone)))
        sys.exit(1 if new or gone else 0)


if __name__ == '__main__':
    main()
