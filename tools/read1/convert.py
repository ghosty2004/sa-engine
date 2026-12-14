"""READ-1 (ADR-006): rewrite raw field accesses with literal offsets into the typed views' accessors.

    python3 -I tools/read1/convert.py [--dry] [--out DIR] [--report] [--no-propagate] [--var NAME=View ...] CRATE-or-FILE...

A CRATE (`sa-veh`) means every port file of `crates/CRATE/src` (not the generated ones, views.rs, bindings.rs,
hooks.rs, lib.rs). What it rewrites, inside each `fn`:

- `rd::<T>(B, OFF)` / `wr::<T>(B, OFF, V)` (T a primitive or `GPtr<u8>`) where B's class is known and the views have a
  field of that type exactly at OFF (through bases, nested views and arrays): `view.field().read()` / `.write(v)`;
  signedness casts, flags words (`.bits()`, `from_bits_retain`), `bool` bytes (`read_raw`), pointer fields
  (`GPtr::<u8>::from(f.read())`, `f.set_raw(p)`) and dword moves of floats (`f.bits().read()`, a stored float
  constant as its literal: `wr::<u32>(this, 0xC4, 0x447A_0000)` -> `cam.distance().write(1000.0)`) included;
- byte tests and updates of a flags word (`rd::<u8>(B, OFF) & 0x20 != 0`, `wr::<u8>(B, OFF, rd(..) | 1)`) into
  `byte_intersects` / `byte_insert` / `byte_remove` with the named flags, bit-field tests (`>> 3`, `& 0xF8 == 0x28`)
  into the views' `Bits` accessors, whole-word flag tests into `contains` / `update`;
- a pointer field that is then dereferenced (`let h = rd::<GPtr<u8>>(this, 0x384)`) into a view local
  (`let h = automobile.handling_data().get()`), and its accesses with it.

Where B's class comes from, per function: `this` from the hook's `this = "CX"` / `name = "CX::..."` or, failing that,
from the file's one hooked class; `self.ptr()` / `self.into()` in an `impl View` block; the other `GPtr<u8>` parameters
and `let` locals from gta-reversed's signature of the hooked function / of the called function (`CPed* ped` -> Ped,
by position; the catalogue's catalog/functions.csv points at the source file); parameters and locals that already
are views (`ped: Ped`, `let m = ped.matrix().get().ptr()`); the pointer parameters of an unhooked helper from what
its call sites in the crate pass (one definition of that name in the crate, every call site typed and agreeing; two
rounds, `--no-propagate` turns it off); a helper that only returns a typed pointer field types its callers' lets;
`type Ptr = GPtr<u8>;` aliases count as plain pointers; `--var NAME=View` for the rest. A
`let <name> = View::from(param);` goes at the top of a function that converted something. Accesses with no exact
field stay as they are, as do closures that rebind a base name and functions that reassign it.

The result is meant to compile to the same machine code: prove it with
`python3 -I tools/verify/codegen_same.py --base HEAD FILE...` over every rewritten file (differences must be register
allocation, block order, inlining or closure-capture layout with the same loads and stores), then the writer gate
and `tools/verify/rawoffsets.py --write-baseline`. Gta-reversed's sources are read from $SA_ROOT/re/gta-reversed.

`--out DIR` writes the rewritten files under DIR (same relative paths) instead of in place, for a review or a diff.
`--report` lists what is left, largest first: `untyped CLASS` = accesses on bases with no known class inside a hook
of CLASS (`-` = no hook), `field VIEW` = accesses on a typed base where VIEW has no field of that type there.
"""
import glob
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def sa_root():
    """$SA_ROOT, else the main checkout (a worktree has no `re/`)"""
    if os.environ.get('SA_ROOT'):
        return os.environ['SA_ROOT']
    if os.path.isdir(f'{ROOT}/re'):
        return ROOT
    import subprocess
    common = subprocess.run(['git', '-C', ROOT, 'rev-parse', '--git-common-dir'], capture_output=True, text=True).stdout
    return os.path.dirname(os.path.abspath(os.path.join(ROOT, common.strip()))) if common.strip() else ROOT


SA_ROOT = sa_root()


def crate_deps(crate):
    toml = f'{ROOT}/crates/{crate}/Cargo.toml'
    if not os.path.exists(toml):
        return set()
    text = open(toml).read()
    deps = re.search(r'^\[dependencies\]\n(.*?)(?=^\[|\Z)', text, re.M | re.S)
    return set(re.findall(r'^(sa-[\w-]+)\s*=', deps.group(1) if deps else '', re.M)) | {crate}


DEPS = set()


def flags_usable(ft):
    if not DEPS:
        return True
    return any(ft in fl and c in DEPS for c, fl in FLAGCRATE.items())


def usable(view):
    """Whether the file being rewritten can name a view (its crate is a dependency)"""
    return view in V and (not DEPS or V[view]['crate'] in DEPS)
VIEW_RE = re.compile(r'view!\(pub struct (\w+)(?:: (\w+))?, size (0x[0-9a-fA-F]+)\)')
FIELD_RE = re.compile(r'pub fn (\w+)\(self\) -> (.+?) \{\s*\n\s*self\.field\((0x[0-9a-fA-F]+|\d+)\)', re.S)


def index_views():
    """{view: {parent, size, crate, fields: [(offset, accessor, type)]}} from every crate's generated views.rs"""
    views = {}
    for f in sorted(glob.glob(f'{ROOT}/crates/*/src/views.rs')):
        crate = f.split('/crates/')[1].split('/')[0]
        src = open(f).read()
        for m in VIEW_RE.finditer(src):
            views[m.group(1)] = {'parent': m.group(2), 'size': int(m.group(3), 16), 'crate': crate, 'fields': []}
        for blk in re.split(r'\n(?=impl \w+ \{)', src):
            m = re.match(r'impl (\w+) \{', blk.strip('\n'))
            if not m or m.group(1) not in views:
                continue
            body = blk[:blk.find('\n}\n') + 3] if '\n}\n' in blk else blk
            for fm in FIELD_RE.finditer(body):
                views[m.group(1)]['fields'].append((int(fm.group(3), 0), fm.group(1), fm.group(2).strip()))
    return views


V = index_views()
FLAGS = {}
TOK = []
CALLEES = {}
# locals whose initialiser names their class
LET_RULES = [('Matrix', r'^mat\((this|self)(\.into\(\))?\)$')]
FLAGC = {}
FLAGCRATE = {}
for f in glob.glob(f'{ROOT}/crates/*/src/views.rs'):
    for m in re.finditer(r'pub struct (\w+): (u8|u16|u32|i32) \{', open(f).read()):
        FLAGS[m.group(1)] = m.group(2)
    for m in re.finditer(r'pub struct (\w+): (?:u8|u16|u32|i32) \{(.*?)\n    \}', open(f).read(), re.S):
        FLAGCRATE.setdefault(f.split('crates/')[1].split('/')[0], set()).add(m.group(1))
        FLAGC[m.group(1)] = {int(c.group(2)): c.group(1) for c in re.finditer(r'const (\w+) = 1 << (\d+);', m.group(2))}
# enums of the views: their raw type (the original compares and copies them as plain numbers)
ENUMS = {}
for f in glob.glob(f'{ROOT}/crates/*/src/views.rs'):
    for m in re.finditer(r'impl Value for (\w+) \{\s*type Raw = (u8|i8|u16|i16|u32|i32);', open(f).read()):
        ENUMS[m.group(1)] = m.group(2)


def cpp_view(t):
    """The view of a gta-reversed pointer / reference parameter type (`CPed*`, `const CVector&`), or None"""
    m = re.fullmatch(r'(?:const\s+)?(\w+)\s*[*&]', t.strip())
    if not m:
        return None
    n = m.group(1)
    for cand in (n[1:] if n[:1] == 'C' and n[1:2].isupper() else None, n):
        if cand and cand in V:
            return cand
    return None


def load_sigs():
    """{address: (class view, [parameter views], return view)} of the hooked functions gta-reversed defines in a .cpp"""
    import csv
    sigs, cache = {}, {}
    path = f'{ROOT}/catalog/functions.csv'
    if not os.path.exists(path):
        return sigs
    for r in csv.DictReader(open(path)):
        src_path = f'{SA_ROOT}/re/gta-reversed/{r["file"]}'
        if not r['file'] or not os.path.exists(src_path):
            continue
        if src_path not in cache:
            cache[src_path] = re.sub(r'//[^\n]*', '', open(src_path, errors='replace').read())
        text = cache[src_path]
        pat = re.compile(r'\n([\w:<>*& ]+?)\s*\b' + re.escape(r['owner']) + '::' + re.escape(r['name']) + r'\s*\(([^)]*)\)\s*(?:const\s*)?\{')
        defs = pat.findall(text)
        if len(defs) != 1:
            continue
        ret, params = defs[0]
        ps = [p.strip() for p in params.split(',') if p.strip() and p.strip() != 'void']
        types = []
        for p in ps:
            p = re.sub(r'\s*=.*$', '', p)
            pm = re.fullmatch(r'(.*?[\s*&])(\w+)', p)
            types.append(cpp_view(pm.group(1)) if pm else None)
        cls = r['owner'][1:] if r['owner'][:1] == 'C' and r['owner'][1:] in V else None
        sigs[int(r['address'], 16)] = (cls, types, cpp_view(ret.split()[-1] if ret.split() else ''), 'static' in ret)
    return sigs


SIGS = load_sigs()


def callee_addresses(path):
    """{rust name: address} of the functions a file can call: its crate's bindings (aliases included) and its own
    `orig!` declarations"""
    import csv
    crate = path.split('crates/')[1].split('/')[0]
    by_name = {}
    bpath = f'{ROOT}/catalog/bindings.csv'
    if os.path.exists(bpath):
        for r in csv.DictReader(open(bpath)):
            by_name.setdefault((r['crate'], r['name']), int(r['address'], 16))
    src = open(path).read()
    out = {}
    for m in re.finditer(r'use (?:crate|(\w+))::bindings::(?:\{([^}]*)\}|(\w+)(?: as (\w+))?);', src):
        c = (m.group(1) or crate.replace('-', '_')).replace('_', '-')
        items = [m.group(3) + (' as ' + m.group(4) if m.group(4) else '')] if m.group(3) else m.group(2).split(',')
        for it in items:
            it = it.strip()
            if not it:
                continue
            name, _, alias = it.partition(' as ')
            a = by_name.get((c, name.strip()))
            if a:
                out[(alias or name).strip()] = a
    for m in re.finditer(r'fn (\w+)\([^)]*\)[^=;{]*= \w+ (0x[0-9A-Fa-f]+)', src):
        out[m.group(1)] = int(m.group(2), 16)
    return out


PRIM = {'f32': 4, 'u32': 4, 'i32': 4, 'u16': 2, 'i16': 2, 'u8': 1, 'i8': 1, 'bool': 1}
SIGN = [{'u32', 'i32'}, {'u16', 'i16'}, {'u8', 'i8'}]


def split_generic(t):
    """`Array<Field<f32>, 4>` -> ('Array', ['Field<f32>', '4'])"""
    m = re.match(r'(\w+)<(.*)>$', t)
    if not m:
        return t, []
    depth, cur, out = 0, '', []
    for ch in m.group(2):
        if ch == '<':
            depth += 1
        elif ch == '>':
            depth -= 1
        if ch == ',' and depth == 0:
            out.append(cur.strip())
            cur = ''
        else:
            cur += ch
    out.append(cur.strip())
    return m.group(1), out


def size_of(t):
    head, args = split_generic(t)
    if head == 'Field':
        inner = args[0]
        if inner in PRIM:
            return PRIM[inner]
        if inner in FLAGS:
            return PRIM[FLAGS[inner]]
        if inner in ENUMS:
            return PRIM[ENUMS[inner]]
        if inner.startswith('Option<') or inner.startswith('GPtr<'):
            return 4
        return None
    if head == 'Array':
        es = size_of(args[0])
        return es * int(args[1], 0) if es else None
    if t in V:
        return V[t]['size']
    return None


def chain_fields(view):
    out = []
    while view:
        out += V[view]['fields']
        view = V[view]['parent']
        if view and view not in V:
            break
    return out


def resolve(t, off, want):
    """Accessor suffix for a `want` access at `off` inside a value of type `t`; (suffix, field type) or None."""
    head, args = split_generic(t)
    if head == 'Field':
        return ('', args[0]) if off == 0 else None
    if head == 'Array':
        es = size_of(args[0])
        if not es:
            return None
        i, r = divmod(off, es)
        if i >= int(args[1], 0):
            return None
        sub = resolve(args[0], r, want)
        return (f'.at({i})' + sub[0], sub[1]) if sub else None
    if t in V:
        best = None
        for (o, name, ft) in chain_fields(t):
            s = size_of(ft)
            if s and o <= off < o + s:
                sub = resolve(ft, off - o, want)
                if sub and (best is None):
                    best = (f'.{name}()' + sub[0], sub[1])
        return best
    return None


def resolve_start(t, off, n):
    """(accessor, is_view) for an access of `n` bytes at `off` that no field matches exactly, as
    `acc.ptr().cast::<T>()`: the low part of a wider integer field, or a whole nested view or array of `n` bytes;
    None"""
    head, args = split_generic(t)
    if head == 'Field':
        # the low part of an integer, flags or enum field; never a pointer or a float
        inner = args[0]
        if inner.startswith(('Option<', 'GPtr<')) or inner in ('f32', 'f64'):
            return None
        s = size_of(t)
        return ('', False) if off == 0 and s and s > n else None
    if head == 'Array':
        es = size_of(args[0])
        if not es:
            return None
        i, r = divmod(off, es)
        if i >= int(args[1], 0):
            return None
        sub = resolve_start(args[0], r, n)
        if sub:
            return (f'.at({i})' + sub[0], sub[1])
        return (f'.at({i})', True) if r == 0 and es == n and args[0] in V else None
    if t in V:
        for (o, name, ft) in chain_fields(t):
            s = size_of(ft)
            if s and o <= off < o + s:
                sub = resolve_start(ft, off - o, n)
                if sub:
                    return (f'.{name}()' + sub[0], sub[1])
                # a whole nested view or array of exactly the access's width
                if o == off and s == n and (ft in V or ft.startswith('Array<')):
                    return (f'.{name}()', ft in V)
    return None


def resolve_indexed(t, off, k, idx, want):
    """`resolve` for an access at `off + k * idx`: the array of `k`-byte elements whose element 0 holds `off`"""
    head, args = split_generic(t)
    if head == 'Array':
        if size_of(args[0]) != k or off >= k:
            return None
        sub = resolve(args[0], off, want)
        return (f'.at({idx})' + sub[0], sub[1]) if sub else None
    if t in V:
        for (o, name, ft) in chain_fields(t):
            s = size_of(ft)
            if s and o <= off < o + s:
                sub = resolve_indexed(ft, off - o, k, idx, want)
                if sub:
                    return (f'.{name}()' + sub[0], sub[1])
    return None


def alt_resolve(t, off, want):
    """('flagbyte', accessor, (flags type, byte)) or ('bits', accessor, [(name, lo, width)]) for a byte / bit access"""
    head, args = split_generic(t)
    if head == 'Field':
        if args[0] in FLAGS and want == 'u8':
            return ('flagbyte', '', (args[0], off))
        return None
    if head == 'Array':
        es = size_of(args[0])
        if not es:
            return None
        i, r = divmod(off, es)
        if i >= int(args[1], 0):
            return None
        sub = alt_resolve(args[0], r, want)
        return (sub[0], f'.at({i})' + sub[1], sub[2]) if sub else None
    if t in V:
        bits = []
        for (o, name, ft) in chain_fields(t):
            bm = re.fullmatch(r'Bits<(\w+), (\d+), (\d+)>', ft)
            if bm and o == off and bm.group(1) == want:
                bits.append((name, int(bm.group(2)), int(bm.group(3))))
        if bits:
            return ('bits', '', bits)
        for (o, name, ft) in chain_fields(t):
            sz = size_of(ft)
            if sz and o <= off < o + sz:
                sub = alt_resolve(ft, off - o, want)
                if sub:
                    return (sub[0], f'.{name}()' + sub[1], sub[2])
    return None


def read_expr(acc, ft, want):
    if ft in ENUMS:
        return read_expr(acc + '.raw()', ENUMS[ft], want)
    if want == 'GPtr<u8>' and ft.startswith('Option<'):
        return f'GPtr::<u8>::from({acc}.read())'
    if ft == want:
        return acc + '.read()'
    if any({ft, want} == s for s in SIGN):
        return acc + f'.read() as {want}'
    if ft in FLAGS and FLAGS[ft] == want:
        return acc + f'.read().bits()\u27e6{ft}\u27e7'
    if ft == 'bool' and want == 'u8':
        return acc + '.read_raw()'
    if ft == 'f32' and want in ('u32', 'i32'):
        return acc + '.bits().read()' + (' as i32' if want == 'i32' else '')
    if (ft.startswith('Option<') or ft.startswith('GPtr<')) and want == 'u32':
        OPT_ACC[acc] = OPT_ACC.get(acc, True) and ft.startswith('Option<')
        return acc + '.bits().read()'
    return None


def write_expr(acc, ft, want, val):
    if ft in ENUMS:
        return write_expr(acc + '.raw()', ENUMS[ft], want, val)
    if want == 'GPtr<u8>' and ft.startswith('Option<'):
        return acc + f'.set_raw({val})'
    if ft == want:
        return acc + f'.write({val})'
    if any({ft, want} == s for s in SIGN):
        lit = literal_as(val, ft)
        return acc + (f'.write({lit})' if lit is not None else f'.write({paren(val)} as {ft})')
    if ft in FLAGS and FLAGS[ft] == want:
        return acc + f'.write({ft}::from_bits_retain({val}))' if flags_usable(ft) else None
    if ft == 'bool' and want == 'u8':
        return acc + f'.write_raw({val})'
    if (ft.startswith('Option<') or ft.startswith('GPtr<')) and want == 'u32':
        return acc + (f'.clear()' if re.fullmatch(r'0(u32)?', val.strip()) else f'.bits().write({val})')
    if ft == 'f32' and want in ('u32', 'i32'):
        fl = float_literal(val)
        if fl:
            return acc + f'.write({fl})'
        lit = literal_as(val, 'u32') if want == 'i32' else val
        return acc + (f'.bits().write({lit})' if lit is not None else f'.bits().write({paren(val)} as u32)')
    return None


def float_literal(v):
    """A u32 literal holding a float's bits, as the shortest float literal with the same bits, or None"""
    import struct
    m = re.fullmatch(r'\(?(0x[0-9A-Fa-f_]+|\d+)(?:u32|i32)?\)?', v.strip())
    if not m:
        return None
    n = int(m.group(1).replace('_', ''), 0)
    if n >> 32:
        return None
    x = struct.unpack('<f', struct.pack('<I', n))[0]
    if x != x or x in (float('inf'), float('-inf')):
        return None
    for d in range(1, 10):
        t = f'{x:.{d}g}'
        if struct.pack('<f', float(t)) == struct.pack('<I', n):
            break
    from decimal import Decimal
    t = format(Decimal(t), 'f')
    if len(t) > 12:
        return None
    return t if '.' in t else t + '.0'


def wrapped(v):
    """Whether v is one parenthesised expression"""
    if not (v.startswith('(') and v.endswith(')')):
        return False
    depth = 0
    for i, ch in enumerate(v):
        depth += {'(': 1, ')': -1}.get(ch, 0)
        if depth == 0 and i < len(v) - 1:
            return False
    return True


def paren(v):
    return v if re.fullmatch(r'[\w.]+(\(\))?', v) or wrapped(v) else f'({v})'


def literal_as(v, ft):
    """An integer literal cast to ft, written as ft's value, or None"""
    m = re.fullmatch(r'\(?(-?)(0x[0-9A-Fa-f_]+|\d+)(?:u8|u16|u32|i8|i16|i32)?\)?', v.strip())
    if not m:
        return None
    bits = {'u8': 8, 'i8': 8, 'u16': 16, 'i16': 16, 'u32': 32, 'i32': 32}[ft]
    n = (-1 if m.group(1) else 1) * int(m.group(2).replace('_', ''), 0) & ((1 << bits) - 1)
    if ft[0] == 'i' and n >= 1 << (bits - 1):
        n -= 1 << bits
    return str(n) if n < 0 or n < 10 else hex(n)


def args_of(s, i):
    """s[i] == '(' -> (list of top-level args, index after ')')"""
    depth, cur, out, j = 0, '', [], i + 1
    while j < len(s):
        ch = s[j]
        if ch in '([{':
            depth += 1
        elif ch in ')]}':
            if depth == 0:
                out.append(cur.strip())
                return out, j + 1
            depth -= 1
        if ch == ',' and depth == 0:
            out.append(cur.strip())
            cur = ''
        else:
            cur += ch
        j += 1
    return None, None


def snake(n):
    return re.sub(r'(?<!^)(?=[A-Z])', '_', n).lower()


ACCESS = re.compile(r'(?<!::)\b(rd|wr)::<(f32|u32|i32|u16|i16|u8|i8|GPtr<u8>)>\(')


MISSES = {}
HINT = ['']


WHERE, EXAMPLES = [''], {}


NAME_VIEWS = {n: v for v, ns in {
    'Ped': ['ped', 'ped2', 'other_ped', 'target_ped', 'driver', 'passenger', 'victim', 'attacker', 'player', 'src_ped',
            'leader', 'member', 'partner'],
    'Vehicle': ['veh', 'vehicle', 'car', 'target_veh', 'other_veh', 'target_vehicle'],
    'Entity': ['ent', 'entity', 'target_entity', 'other_entity'],
    'Object': ['obj', 'object'],
    'Event': ['ev', 'event'],
    'Task': ['task', 'sub_task', 'subtask'],
    'PedIntelligence': ['intel', 'intelligence'],
    'PedGroup': ['group'],
    'Matrix': ['matrix', 'mat'],
    'Automobile': ['automobile'],
    'Bike': ['bike'],
}.items() for n in ns}


SNAKE_VIEWS = {}


def class_prefixes(fname):
    """The views whose name (whole, without its TaskComplex / TaskSimple / Task / Event prefix or without `Task`), in
    snake case, is the longest leading part of `fname` that names one."""
    if not SNAKE_VIEWS:
        for v in V:
            bare = re.sub(r'^(?:TaskComplex|TaskSimple|Task|Event)(?=[A-Z])', '', v)
            for short in {v, bare, re.sub(r'^Task(?=[A-Z])', '', v)}:
                SNAKE_VIEWS.setdefault(re.sub(r'(?<!^)(?=[A-Z])', '_', short).lower(), set()).add(v)
    parts = fname.split('_')
    for k in range(len(parts), 0, -1):
        got = SNAKE_VIEWS.get('_'.join(parts[:k]))
        if got:
            return sorted(got)
    return []


def by_name_ok(body, var, view):
    """How many literal-offset accesses on `var` the view has an exact field for; -1 when one has none."""
    n = 0
    for am in ACCESS.finditer(body):
        a2, _ = args_of(body, am.end() - 1)
        if not a2 or len(a2) < 2 or a2[0] != var:
            continue
        if not re.fullmatch(r'0x[0-9A-Fa-f_]+|\d+', a2[1]):
            continue
        r = resolve(view, int(a2[1].replace('_', ''), 0), am.group(2))
        if r is None or size_of(f'Field<{r[1]}>') != {'u8': 1, 'i8': 1, 'u16': 2, 'i16': 2}.get(am.group(2), 4):
            return -1
        n += 1
    return n


PRIM_SIZE = {'u8': 1, 'i8': 1, 'u16': 2, 'i16': 2, 'u32': 4, 'i32': 4, 'f32': 4, 'GPtr<u8>': 4}
NEED_VIEW = [False]


def miss(key):
    MISSES[key] = MISSES.get(key, 0) + 1
    w = EXAMPLES.setdefault(key, {})
    w[WHERE[0]] = w.get(WHERE[0], 0) + 1


def convert_span(src, bases, used_names):
    """Rewrite the accesses in src whose base is in bases ({expr: (view, name)}); returns (src, used views)."""
    out, pos, used, left = '', 0, set(), 0
    for m in ACCESS.finditer(src):
        if m.start() < pos:
            continue
        args, end = args_of(src, m.end() - 1)
        if not args:
            continue
        kind, want = m.group(1), m.group(2)
        base = args[0]
        if base not in bases:
            pm = re.fullmatch(r'GPtr::<u8>::from\(((\w+)((?:\.\w+\(\d*\))+))\.read\(\)\)', base)
            roots = {nm: vw for vw, nm in bases.values()}
            if pm and pm.group(2) in roots:
                x = chain_type(roots[pm.group(2)], pm.group(3))
                if x:
                    bases[base] = (x, pm.group(1) + '.get()')
            gm = re.fullmatch(r'((\w+)((?:\.\w+\(\d*\))+))\.get\(\)\.(?:ptr|into)\(\)', base)
            if gm and gm.group(2) in roots:
                x = chain_type(roots[gm.group(2)], gm.group(3))
                if x and usable(x):
                    bases[base] = (x, gm.group(1) + '.get()')
            # a helper known to return a typed pointer field
            hm2 = re.match(r'(\w+)\(', base)
            if hm2 and args_of(base, hm2.end() - 1)[1] != len(base):
                hm2 = None
            if hm2 and DEFS.get((CRATE[0], hm2.group(1))) == 1 and RETS.get((CRATE[0], hm2.group(1))):
                x = RETS[(CRATE[0], hm2.group(1))]
                if usable(x):
                    bases[base] = (x, f'{x}::from({base})')
        im = re.fullmatch(r'(0x[0-9A-Fa-f_]+|\d+) \+ (?:(0x[0-9A-Fa-f_]+|\d+) \* (\w+)|(\w+) \* (0x[0-9A-Fa-f_]+|\d+))', args[1])
        if not im and not re.fullmatch(r'0x[0-9A-Fa-f_]+|\d+', args[1]):
            continue
        if base not in bases:
            miss(('untyped', base if re.fullmatch(r'\w+', base) else '<expr>' + base, HINT[0]))
            continue
        view, name = bases[base]
        if im:
            off = int(im.group(1).replace('_', ''), 0)
            k = int((im.group(2) or im.group(5)).replace('_', ''), 0)
            r = resolve_indexed(view, off, k, f'{im.group(3) or im.group(4)} as usize', want)
            if r is None:
                miss(('field', view, f'{args[1]} {want}'))
                left += 1
                continue
        else:
            off = int(args[1].replace('_', ''), 0)
            r = resolve(view, off, want)
        val = None
        if kind == 'wr' and len(args) == 3:
            val, u2, l2 = convert_span(args[2], bases, used_names)
            used |= u2
            left += l2
        e = None
        if r:
            acc, ft = name + r[0], r[1]
            e = read_expr(acc, ft, want) if kind == 'rd' else (write_expr(acc, ft, want, val) if val is not None else None)
        if e is None:
            alt = None if im else alt_resolve(view, off, want)
            if alt and (kind == 'rd' or val is not None):
                orig = src[m.start():m.end()] + ', '.join(args[:2] + ([val] if val is not None else [])) + ')'
                TOK.append(dict(orig=orig, kind=kind, acc=name + alt[1], what=alt[0], info=alt[2], val=val, want=want))
                e = f'\u27ea{len(TOK) - 1}\u27eb'
                used.add(base)
            else:
                rs = None if im or want == 'f32' else resolve_start(view, off, PRIM_SIZE[want])
                if rs and (kind == 'rd' or val is not None):
                    cast = f'{name}{rs[0]}.ptr().cast::<{want}>()'
                    e = f'{cast}.read()' if kind == 'rd' else f'{cast}.write({val})'
                    if rs[1]:
                        NEED_VIEW[0] = True
                else:
                    left += 1
                    miss(('field', view, f'{args[1]} {want}'))
                    continue
        top = e
        while re.search(r'\([^()]*\)', top):
            top = re.sub(r'\([^()]*\)', '', top)
        if ' as ' in top and not e.startswith('\u27ea') and src[end:end + 1] in '.' and src[end:end + 1]:
            e = f'({e})'
        if ' as ' in top and re.match(r'\s*[.<]', src[end:]):
            e = f'({e})'
        out += src[pos:m.start()] + e
        pos = end
        used.add(base)
    return out + src[pos:], used, left


def flag_name(ft, mask):
    if mask & (mask - 1) or mask == 0 or not flags_usable(ft):
        return None
    k = mask.bit_length() - 1
    n = FLAGC.get(ft, {}).get(k)
    return f'{ft}::{n}' if n else None


def pointer_tests(src):
    """`opt.bits().read() != 0` -> `opt.is_some()` for Option fields (the same 32-bit test)"""
    def r(m):
        acc = m.group(1)
        before = src[:m.start()].rstrip()
        if not OPT_ACC.get(acc) or not re.search(r'(^|[({,;]|&&|\|\||\bif|\breturn|=>|[^=!<>]=)$', before):
            return m.group(0)
        return ('' if m.group(2) == '!=' else '!') + acc + '.is_some()'
    src = re.sub(r'(?<=[(\s!{,])([\w.()]+?)\.bits\(\)\.read\(\) ([!=]=) 0(?![\w.])(?!\s*(?:as|[-+*/%<>&|^]))', r, src)

    # `GPtr::from_addr(f.bits().read() as usize)` is the pointer itself
    def p(m):
        acc = m.group(1)
        am = re.fullmatch(r'(\w+)((?:\.\w+\(\d*\))+)', acc)
        rv = root_view(src, m.start(), am.group(1)) if am else None
        ft = field_type(rv, am.group(2)) if rv else None
        if ft and ft.startswith('Option<'):
            return f'GPtr::<u8>::from({acc}.read())'
        return f'{acc}.read()' if ft == 'GPtr<u8>' else m.group(0)
    return re.sub(r'GPtr::(?:<u8>::)?from_addr\(([\w.()]+?)\.bits\(\)\.read\(\) as usize\)', p, src)


OPT_ACC = {}


def flags_post(src):
    """flag tests and updates on a flags field through its named constants; the tags come from read_expr"""
    ACC = r'([a-z_]\w*(?:\.\w+\((?:\d+)?\))+)'
    NUM = r'(0x[0-9A-Fa-f_]+|\d+)'
    T = '⟦(\\w+)⟧'

    def width(ft):
        return {'u8': 8, 'u16': 16, 'u32': 32, 'i32': 32}[FLAGS[ft]]

    def r_shift(m):
        n = flag_name(m.group(2), 1 << int(m.group(3), 0))
        if not n:
            return m.group(0)
        neg = m.group(4) == '=='
        return ('!' if neg else '') + f'{m.group(1)}.read().contains({n})'
    src = re.sub(r'\(' + ACC + r'\.read\(\)\.bits\(\)' + T + r' >> (\d+)\) & 1 ([!=]=) 0', r_shift, src)

    def r_and(m):
        n = flag_name(m.group(2), int(m.group(3).replace('_', ''), 0))
        if not n:
            return m.group(0)
        neg = m.group(4) == '=='
        return ('!' if neg else '') + f'{m.group(1)}.read().contains({n})'
    src = re.sub(r'\(' + ACC + r'\.read\(\)\.bits\(\)' + T + r' & ' + NUM + r'\) ([!=]=) 0(?!\w)', r_and, src)
    src = re.sub(ACC + r'\.read\(\)\.bits\(\)' + T + r' & ' + NUM + r' ([!=]=) 0(?!\w)', r_and, src)

    def w_or(m):
        if m.group(1) != m.group(3) or m.group(2) != m.group(4):
            return m.group(0)
        c = int(m.group(6).replace('_', ''), 0)
        if m.group(5) == '&':
            c = ~c & ((1 << width(m.group(2))) - 1)
        n = flag_name(m.group(2), c)
        if not n:
            return m.group(0)
        op = '|' if m.group(5) == '|' else '-'
        return f'{m.group(1)}.update(|f| f {op} {n})'
    src = re.sub(ACC + r'\.write\((\w+)::from_bits_retain\(' + ACC + r'\.read\(\)\.bits\(\)' + T + r' ([|&]) !?' + NUM + r'\)\)',
                 w_or, src)
    return re.sub(T, '', src)


def flag_union(ft, mask):
    if not flags_usable(ft):
        return None
    names = []
    for k in range(32):
        if mask >> k & 1:
            n = FLAGC.get(ft, {}).get(k)
            if not n:
                return None
            names.append(f'{ft}::{n}')
    return ' | '.join(names) if names else None


def tokens_post(src):
    NUM = r'(0x[0-9A-Fa-f_]+|\d+)'
    TK = '\u27ea(\\d+)\u27eb'

    def num(x):
        return int(x.replace('_', ''), 0)

    def flag_test(i, mask, neg):
        t = TOK[int(i)]
        if t['what'] != 'flagbyte' or t['kind'] != 'rd':
            return None
        ft, b = t['info']
        u = flag_union(ft, mask << (8 * b))
        return ('!' if neg else '') + f"{t['acc']}.byte_intersects({u})" if u else None

    def bits_test(i, mask, neg, rhs):
        t = TOK[int(i)]
        if t['what'] != 'bits' or t['kind'] != 'rd':
            return None
        for name, lo, w in t['info']:
            if mask == ((1 << w) - 1) << lo and rhs & ~mask == 0:
                return f"{t['acc']}.{name}().get() {'==' if neg else '!='} {hex(rhs >> lo) if rhs >> lo > 9 else rhs >> lo}"
        return None

    def test(m):
        i, mask, neg = m.group('i'), (1 << int(m.group('k'))) if m.group('k') else num(m.group('c')), m.group('op') == '=='
        rhs = num(m.group('rhs'))
        if rhs == 0:
            r = flag_test(i, mask, neg)
            if r:
                return r
        return bits_test(i, mask, neg, rhs) or m.group(0)
    src = re.sub(r'\(' + TK.replace('(\\d+)', '(?P<i>\\d+)') + r' >> (?P<k>\d+)\) & 1 (?P<op>[!=]=) (?P<rhs>0)(?!\w)(?P<c>)', test, src)
    src = re.sub(r'\(' + TK.replace('(\\d+)', '(?P<i>\\d+)') + r' & (?P<c>' + NUM[1:-1] + r')\) (?P<op>[!=]=) (?P<rhs>' + NUM[1:-1] + r')(?!\w)(?P<k>)', test, src)
    src = re.sub(r'(?<![(&|^])' + TK.replace('(\\d+)', '(?P<i>\\d+)') + r' & (?P<c>' + NUM[1:-1] + r') (?P<op>[!=]=) (?P<rhs>' + NUM[1:-1] + r')(?!\w)(?P<k>)', test, src)

    def bits_get(m):
        t = TOK[int(m.group(1))]
        if t['what'] != 'bits' or t['kind'] != 'rd':
            return m.group(0)
        sz = {'u8': 8, 'u16': 16, 'u32': 32}.get(t['want'])
        for name, lo, w in t['info']:
            if m.group(2) == '>>' and num(m.group(3)) == lo and lo + w == sz:
                return f"{t['acc']}.{name}().get()"
            if m.group(2) == '&' and lo == 0 and num(m.group(3)) == (1 << w) - 1:
                return f"{t['acc']}.{name}().get()"
        return m.group(0)
    src = re.sub(TK + r' (>>|&) ' + NUM + r'(?![\w.])', bits_get, src)

    def wr_tok(m):
        t = TOK[int(m.group(1))]
        if t['kind'] != 'wr' or t['what'] != 'flagbyte':
            return m.group(0)
        vm = re.fullmatch(TK + r' (\||&) (!?)' + NUM, t['val'].strip())
        if not vm:
            return m.group(0)
        r = TOK[int(vm.group(1))]
        if r['kind'] != 'rd' or r['acc'] != t['acc'] or r['info'] != t['info']:
            return m.group(0)
        ft, b = t['info']
        c = num(vm.group(4))
        if vm.group(2) == '&':
            c = c if vm.group(3) else ~c & 0xFF
        u = flag_union(ft, c << (8 * b))
        if not u:
            return m.group(0)
        return f"{t['acc']}.{'byte_insert' if vm.group(2) == '|' else 'byte_remove'}({u})"
    src = re.sub(TK, wr_tok, src)
    # whatever is left goes back to the raw access
    for _ in range(4):
        src = re.sub(TK, lambda m: TOK[int(m.group(1))]['orig'], src)
    return src


def add_imports(src, path, orig=''):
    """`use` lines for the views and flags the rewrite started to name (counted against the original text)"""
    own = path.split('crates/')[1].split('/')[0]
    pat = r'\b([A-Z]\w+)::(?:from\(|from_bits_retain\b|[A-Z][A-Z0-9_]+\b)'
    before = {}
    for n in re.findall(pat, orig):
        before[n] = before.get(n, 0) + 1
    after = {}
    for n in re.findall(pat, src):
        after[n] = after.get(n, 0) + 1
    names = {n for n, k in after.items() if k > before.get(n, 0)}
    need = []
    uses = '\n'.join(l for l in src.splitlines() if l.startswith('use ') or l.startswith('pub use ') or l.startswith('    '))
    for n in sorted(names):
        crate = V[n]['crate'] if n in V else next((c for c, fl in FLAGCRATE.items() if n in fl), None)
        if crate is None:
            continue
        if not (usable(n) or flags_usable(n)):
            continue
        if re.search(r'(^|\n)(pub )?use [^;{]*(\{[^}]*)?\b' + n + r'\b[^;]*;', src) or re.search(r'\b(struct|enum|type) ' + n + r'\b', src):
            continue
        need.append(('crate' if crate == own else crate.replace('-', '_')) + '::views::' + n)
    if not need:
        return src
    lines = src.split('\n')
    first_item = next((i for i, l in enumerate(lines) if re.match(r'(pub(\(crate\))? )?(fn|impl|mod|struct|enum|const|static) |#\[cfg\(test\)\]|#\[(hook|crate::native)', l)), len(lines))
    last = max((i for i, l in enumerate(lines[:first_item]) if re.match(r'(pub )?use ', l) and l.rstrip().endswith(';')), default=None)
    if last is None:
        last = max(i for i, l in enumerate(lines) if re.match(r'(pub )?use ', l) and l.rstrip().endswith(';'))
    for n in need:
        lines.insert(last + 1, f'use {n};')
    return '\n'.join(lines)


def use_view_trait(src, crate):
    """`use sa_core::view::View;` for `view.ptr()` on a nested view, unless the file has it"""
    path = 'crate::view::View' if crate == 'sa-core' else 'sa_core::view::View'
    if re.search(r'(?m)^(?:pub )?use (?:sa_core|crate)::view::(?:View;|\{[^}]*\bView\b)', src):
        return src
    lines = src.split('\n')
    last = max((i for i, l in enumerate(lines) if re.match(r'(pub )?use ', l) and l.rstrip().endswith(';')), default=None)
    if last is None:
        return src
    lines.insert(last + 1, f'use {path};')
    return '\n'.join(lines)


CALLS, DEFS, CRATE, COLLECT, RETS = {}, {}, [''], [False], {}


def embedded_at(view, off):
    """The view embedded in `view` that starts at off (the outermost one), or None"""
    if view not in V or off <= 0:
        return None
    for o, n, ft in chain_fields(view):
        sz = size_of(ft) if ft in V else None
        if sz and o <= off < o + sz:
            return ft if o == off else embedded_at(ft, off - o)
    return None


def narrow(view, var, body):
    """The innermost view at offset 0 of `view` that holds every access on var: a helper the callers hand an object
    whose first member is the vector it reads (`mag(p)` on a ColModel's bounding box) takes that vector"""
    ends = []
    for am in ACCESS.finditer(body):
        a = args_of(body, am.end() - 1)[0]
        if a and len(a) > 1 and a[0] == var and re.fullmatch(r'0x[0-9A-Fa-f_]+|\d+', a[1]):
            ends.append(int(a[1].replace('_', ''), 0) + PRIM.get(am.group(2), 4))
    if not ends:
        return view
    while True:
        first = next(((n, ft) for o, n, ft in chain_fields(view) if o == 0 and ft in V), None) if view in V else None
        if not first or not size_of(first[1]) or max(ends) > size_of(first[1]) or not usable(first[1]):
            return view
        view = first[1]


def record_return(fname, ret, body, bases):
    """A helper that only returns a typed pointer field (`fn ped(t) -> GPtr<u8> { rd(t, 0x10) }`) returns that view"""
    if not re.fullmatch(r'\s*->\s*(GPtr<u8>|' + '|'.join(ALIASES or ['GPtr<u8>']) + r')\s*', ret):
        return
    e = body.strip()
    x = None
    rm = re.fullmatch(r'rd::<GPtr<u8>>\((\w+), (0x[0-9A-Fa-f_]+|\d+)\)', e)
    if rm and rm.group(1) in bases:
        r = resolve(bases[rm.group(1)][0], int(rm.group(2).replace('_', ''), 0), 'GPtr<u8>')
        if r and r[1].startswith('Option<'):
            x = r[1][len('Option<'):-1]
    cm = re.fullmatch(r'GPtr::<u8>::from\((\w+)((?:\.\w+\(\d*\))+)\.read\(\)\)', e)
    if cm:
        roots = {nm: vw for vw, nm in bases.values()}
        if cm.group(1) in roots:
            x = chain_type(roots[cm.group(1)], cm.group(2))
    if x and x in V:
        RETS[(CRATE[0], fname)] = x


def record_calls(body, bases, fspec):
    """Note which view each argument of a plain call `f(a, b)` is, by position, for propagate()"""
    for cm in re.finditer(r'(?<![.\w:])(\w+)\(', body):
        if cm.group(1) in ('if', 'while', 'match', 'return', 'Some', 'GPtr') or cm.group(1)[0].isupper():
            continue
        args, _ = args_of(body, cm.end() - 1)
        for i, a in enumerate(args or ()):
            a = a.strip()
            v = bases[a][0] if a in bases else fspec.get(a)
            CALLS.setdefault((CRATE[0], cm.group(1), i), set()).add(v)


CRATE_ALIASES = {}


def propagate(paths, spec):
    """Type the pointer parameters of unhooked helpers from their call sites (two rounds, for helpers of helpers)"""
    DEFS.clear()
    for path in paths:
        crate = path.split('crates/')[1].split('/')[0]
        text = open(path).read()
        for n in re.findall(r'\bfn (\w+)', text):
            DEFS[(crate, n)] = DEFS.get((crate, n), 0) + 1
        CRATE_ALIASES.setdefault(crate, set()).update(
            re.findall(r'^pub(?:\([\w:]+\))? type (\w+) = (?:sa_core::)?GPtr<u8>;', text, re.M))
    COLLECT[0] = True
    CALLS.clear()
    RETS.clear()
    for _ in range(2):
        for path in paths:
            convert_path(path, spec, True)
    COLLECT[0] = False
    MISSES.clear()
    EXAMPLES.clear()


ALIASES = set()
OUT = ['']


def convert_file(src, path, spec):
    total_left = 0
    # functions: header `fn name(...) ... {` at any indentation; body until the matching brace
    res, pos = '', 0
    for m in re.finditer(r'\bfn \w+(?:<[^>]*>)?\(', src):
        if m.start() < pos:
            continue
        params, after = args_of(src, m.end() - 1)
        if params is None:
            continue
        # `type Ptr = GPtr<u8>;` aliases are plain pointers
        params = [re.sub(r':\s*(\w+)$', lambda q: ': GPtr<u8>' if q.group(1) in ALIASES else q.group(0), x) for x in params]
        brace = src.find('{', after)
        semi = src.find(';', after)
        if brace < 0 or (0 <= semi < brace):
            continue
        # body
        depth, j = 0, brace
        while j < len(src):
            if src[j] == '{':
                depth += 1
            elif src[j] == '}':
                depth -= 1
                if depth == 0:
                    break
            j += 1
        body = src[brace + 1:j]
        bases = {}
        lets = []
        # the hook's class names `this` (`name = "CBike::X"` / `this = "CBike"`) when the file gives no view for it
        attr = src[max(0, src.rfind('\n\n', 0, m.start())):m.start()]
        hm = re.search(r'this = "C(\w+)"', attr) or re.search(r'name = "C(\w+)::', attr)
        am = re.search(r'\baddr = (0x[0-9A-Fa-f]+)', attr)
        # an unregistered port documented as the function itself: "/// `CTaskSimpleInAir::ProcessPed(CPed*)` (0x680600"
        dm = None if hm or am else re.match(r'\s*///\s*`C(\w+)::~?\w+(?:\([^`]*\))?`\s*\((0x[0-9A-Fa-f]+)\b', attr)
        if dm and params and re.fullmatch(r'(?:mut )?this: GPtr<u8>', params[0]):
            hm = dm
        fspec = dict(spec)
        if hm and usable(hm.group(1)) and 'this' not in spec:
            fspec['this'] = hm.group(1)
        # gta-reversed's signature of the hooked function types the other pointer parameters
        sig = SIGS.get(int(am.group(1), 16)) if am else (SIGS.get(int(dm.group(2), 16)) if dm else None)
        if sig:
            rust = [re.fullmatch(r'(?:mut )?(\w+): (.+)', q) for q in params if q not in ('self', 'mut self')]
            rust = [r for r in rust if r]
            cls, types, _, static = sig
            if cls and not static and len(rust) == len(types) + 1:
                if rust[0].group(2) == 'GPtr<u8>' and rust[0].group(1) not in fspec and usable(cls):
                    fspec[rust[0].group(1)] = cls
                rust = rust[1:]
            if len(rust) == len(types):
                for r, t in zip(rust, types):
                    if t and usable(t) and r.group(2) == 'GPtr<u8>' and r.group(1) not in fspec:
                        fspec[r.group(1)] = t
        # a helper with no signature of its own: what every typed call site in the crate passes
        fname = re.match(r'fn (\w+)', src[m.start():]).group(1)
        if not am and DEFS.get((CRATE[0], fname)) == 1:
            for i, q in enumerate(params):
                pm = re.fullmatch(r'(?:mut )?(\w+): GPtr<u8>', q)
                got = CALLS.get((CRATE[0], fname, i), set())
                if pm and pm.group(1) not in fspec and len(got) == 1 and None not in got:
                    fspec[pm.group(1)] = narrow(got.pop(), pm.group(1), body)
        # `this` of a hook with no class name: the class its doc comment names first, else the class the function's
        # name starts with (`go_pick_up_entity_...` -> TaskComplexGoPickUpEntity), when every literal access on `this`
        # is a field of it
        if 'this' not in fspec and params and re.fullmatch(r'(?:mut )?this: GPtr<u8>', params[0]):
            docm = re.search(r'`C(\w+)(?:::|`)', ''.join(re.findall(r'(?m)^[ \t]*///([^\n]*)', attr)))
            for cand in ([docm.group(1)] if docm else []) + [class_prefixes(fname)]:
                cand = cand if isinstance(cand, list) else [cand]
                ok = [v for v in cand if v in V and usable(v) and by_name_ok(body, 'this', v) >= 1]
                if len(ok) == 1:
                    fspec['this'] = ok[0]
                    break
        # what the name says, when every literal access on it is a field of that view: `ped: GPtr<u8>` -> Ped
        cands = [pm.group(1) for pm in (re.fullmatch(r'(?:mut )?(\w+): GPtr<u8>', p) for p in params) if pm]
        cands += [lm.group(1) for lm in re.finditer(r'\blet (?:mut )?(\w+)(?:: GPtr<u8>)? = ', body)
                  if len(re.findall(r'\blet (?:mut )?' + lm.group(1) + r'\b', body)) == 1]
        for var in cands:
            view = NAME_VIEWS.get(var)
            if var in fspec or not view or view not in V or not usable(view) or by_name_ok(body, var, view) < 2:
                continue
            fspec[var] = view
        for p in params:
            pm = re.fullmatch(r'(?:mut )?(\w+): GPtr<u8>', p)
            if pm and pm.group(1) in fspec:
                var, view = pm.group(1), fspec[pm.group(1)]
                ex = re.search(r'\blet (\w+) = ' + view + r'::from\(' + var + r'\);', body)
                if ex:
                    bases[var] = (view, ex.group(1))
                    continue
                name = snake(view)
                if sum(1 for q in params if re.fullmatch(r'(?:mut )?\w+: GPtr<u8>', q) and fspec.get(q.split(':')[0].replace('mut ', '').strip()) == view) > 1:
                    name = f'{var}_{name}'
                if re.search(r'\b' + name + r'\b', body) or name == var:
                    name = name + '_view'
                bases[var] = (view, name)
                lets.append((var, view, name))
        # locals whose binding says what they are: a known initialiser, or a call whose gta-reversed return type
        # is a class pointer
        for lm in re.finditer(r'\blet (?:mut )?(\w+)(?:: GPtr<u8>)? = ([^;]*);', body):
            if lm.group(1) in fspec:
                continue
            for view, pat in LET_RULES:
                if re.search(pat, lm.group(2)):
                    fspec[lm.group(1)] = view
            cm = re.fullmatch(r'(\w+)\(.*\)', lm.group(2).strip(), re.S)
            if cm and cm.group(1) in CALLEES and lm.group(1) not in fspec:
                rv = SIGS.get(CALLEES[cm.group(1)], (None, None, None, None))[2]
                if rv and usable(rv):
                    fspec[lm.group(1)] = rv
            once = len(re.findall(r'\blet (?:mut )?' + lm.group(1) + r'\b', body)) == 1 and not re.search(
                r'(?<![\w.])' + lm.group(1) + r'\s*=[^=]', body[lm.end():])
            rhs = lm.group(2).strip()
            # `let p = this;` and `let a = p.byte_add(0x138);` on an embedded view
            if once and lm.group(1) not in fspec and rhs in fspec:
                fspec[lm.group(1)] = fspec[rhs]
            bm = re.fullmatch(r'(\w+)\.byte_add\((0x[0-9A-Fa-f_]+|\d+)\)', rhs)
            if once and bm and lm.group(1) not in fspec and bm.group(1) in fspec:
                ev = embedded_at(fspec[bm.group(1)], int(bm.group(2).replace('_', ''), 0))
                if ev and usable(ev):
                    fspec[lm.group(1)] = ev
            if cm and lm.group(1) not in fspec and DEFS.get((CRATE[0], cm.group(1))) == 1:
                rv = RETS.get((CRATE[0], cm.group(1)))
                if rv and usable(rv):
                    fspec[lm.group(1)] = rv
        # locals bound with `let` in the body: inline `View::from(var)`
        for var, view in fspec.items():
            if var not in bases and re.search(r'\blet (?:mut )?' + var + r'\b(?:: GPtr<u8>)? =', body):
                bases[var] = (view, f'{view}::from({var})')
        # parameters and locals that already are views: `ped: Ped`, `let veh = Vehicle::from(..)`
        typed = [(q.group(1), q.group(2)) for q in (re.fullmatch(r'(?:mut )?(\w+): (\w+)', p) for p in params) if q]
        typed += re.findall(r'\blet (\w+) = ([A-Z]\w+)::from\(', body)
        typed += re.findall(r'\blet (\w+): ([A-Z]\w+) =', body)
        seen = {}
        for var, view in typed:
            seen.setdefault(var, set()).add(view)
        for var, views in seen.items():
            view = views.pop()
            if views or view not in V or not usable(view) or len(re.findall(r'\blet (?:mut )?' + var + r'\b', body)) > 1:
                continue
            for e in (f'{var}.ptr()', f'{var}.into()'):
                bases.setdefault(e, (view, var))
        # self in impl blocks
        if params and params[0] in ('self', 'mut self'):
            impl = re.findall(r'\nimpl (\w+) \{', src[:m.start()])
            if impl and impl[-1] in V:
                for e in ('self.ptr()', 'self.into()'):
                    bases[e] = (impl[-1], 'self')
        if COLLECT[0]:
            record_calls(body, bases, fspec)
            record_return(fname, src[after:brace], body, bases)
        HINT[0] = hm.group(1) if hm else ''
        WHERE[0] = f'{path}:{src.count(chr(10), 0, m.start()) + 1}'
        if not bases:
            for am2 in ACCESS.finditer(body):
                a2, _ = args_of(body, am2.end() - 1)
                if a2 and len(a2) > 1 and re.fullmatch(r'0x[0-9A-Fa-f_]+|\d+', a2[1]):
                    miss(('untyped', a2[0] if re.fullmatch(r'\w+', a2[0]) else '<expr>', HINT[0]))
            continue
        # closures that bind a base name as their own parameter keep their accesses
        roots = {re.match(r'\w+', b).group(0) for b in bases if re.match(r'\w+', b)} - {'GPtr'}
        masked = {}
        for cm in re.finditer(r'\|([^|]*)\|\s*(?:->\s*[\w<>]+\s*)?\{', body):
            if any(re.search(r'\b' + re.escape(b) + r'\s*:', cm.group(1)) for b in roots):
                depth, k = 0, cm.end() - 1
                while k < len(body):
                    depth += {'{': 1, '}': -1}.get(body[k], 0)
                    if depth == 0:
                        break
                    k += 1
                masked[cm.start()] = k + 1
        if any(re.search(r'\|([^|]*)\b' + re.escape(b) + r'\s*:[^|]*\|\s*[^{\s]', body) for b in roots):
            print(f'{path}: skip fn at {src.count(chr(10), 0, m.start()) + 1} (closure rebinding a base without braces)')
            continue
        keep = {}
        if masked:
            parts, last = [], 0
            for a0, b0 in sorted(masked.items()):
                if a0 < last:
                    continue
                key = f'\u27ecM{len(keep)}\u27ed'
                keep[key] = body[a0:b0]
                parts.append(body[last:a0] + key)
                last = b0
            body_m = ''.join(parts) + body[last:]
        else:
            body_m = body
        nb, used, left = convert_span(body_m, bases, set())
        for key, txt in keep.items():
            nb = nb.replace(key, txt)
        total_left += left
        if nb == body:
            continue
        ind = re.match(r'\s*', src[src.rfind('\n', 0, m.start()) + 1:]).group(0) + '    '
        pre = ''.join(f'\n{ind}let {name} = {view}::from({var});' for var, view, name in lets if var in used)
        # `this` re-bound or mutated afterwards: keep it simple, do not convert
        if any(re.search(r'\b' + var + r'\s*=[^=]', nb) for var, _, _ in lets if var in used):
            print(f'{path}: skip fn at {src.count(chr(10), 0, m.start()) + 1} (param reassigned)')
            continue
        res += src[pos:brace + 1] + pre + nb
        pos = j
    res += src[pos:]
    res = flags_post(res)
    res = tokens_post(res)
    res = pointer_tests(res)
    return res, total_left


LETP = re.compile(r'let (?:mut )?(\w+) = (?:GPtr::<u8>::from\(((\w+)((?:\.\w+\(\d*\))+))\.read\(\)\)'
                  r'|((\w+)((?:\.\w+\(\d*\))+))\.get\(\)\.(?:ptr|into)\(\));')


def letp(m):
    """(var, accessor chain, root, chain suffix) of a LETP match, whichever form it is"""
    if m.group(2):
        return m.group(1), m.group(2), m.group(3), m.group(4)
    return m.group(1), m.group(5), m.group(6), m.group(7)


def chain_type(view, chain):
    t = view
    for name, idx in re.findall(r'\.(\w+)\((\d*)\)', chain):
        if name == 'at':
            head, args = split_generic(t)
            t = args[0]
            continue
        head, args = split_generic(t)
        if head == 'Field':
            return None
        f = next((ft for o, n, ft in chain_fields(t) if n == name), None) if t in V else None
        if f is None:
            return None
        t = f
    head, args = split_generic(t)
    if head == 'Field' and args[0].startswith('Option<'):
        x = args[0][len('Option<'):-1]
        return x if x in V else None
    return None


def field_type(view, chain):
    """The value type of the Field a chain of accessors ends on (`.matrix().get()` steps through a pointer)"""
    t = view
    for name, idx in re.findall(r'\.(\w+)\((\d*)\)', chain):
        head, args = split_generic(t)
        if name == 'at' and head == 'Array':
            t = args[0]
            continue
        if name == 'get' and head == 'Field' and args[0].startswith('Option<'):
            t = args[0][len('Option<'):-1]
            continue
        if t not in V:
            return None
        t = next((ft for o, n, ft in chain_fields(t) if n == name), None)
        if t is None:
            return None
    head, args = split_generic(t)
    return args[0] if head == 'Field' else None


def root_view(src, at, root):
    if root == 'self':
        impl = re.findall(r'\nimpl (\w+) \{', src[:at])
        return impl[-1] if impl else None
    fn = src[max(0, src.rfind('fn ', 0, at)):at]
    lets = re.findall(r'let ' + root + r' = (\w+)::from\(', fn)
    if lets:
        return lets[-1]
    # a parameter that is a view: the nearest `root: View` before the use
    ps = re.findall(r'[(,]\s*' + root + r': ([A-Z]\w+)\s*[,)]', fn)
    return ps[-1] if ps and ps[-1] in V else None


def pointer_lets(res):
    rules = []
    for m in LETP.finditer(res):
        _, _, root, chain = letp(m)
        rv = root_view(res, m.start(), root)
        x = chain_type(rv, chain) if rv else None
        if x and usable(x):
            rules.append((x, '^' + re.escape(m.group(0)[m.group(0).index('= ') + 2:-1]) + '$'))
    return rules


def tidy_lets(res):
    """`let h = GPtr::<u8>::from(a.b().read());` whose every later use is `X::from(h)` -> `let h = a.b().get();`"""
    out = res
    for m in reversed(list(LETP.finditer(res))):
        var, acc, root, chain = letp(m)
        rv = root_view(res, m.start(), root)
        x = chain_type(rv, chain) if rv else None
        if not x:
            continue
        # the rest of the enclosing block (in `out`: edits so far all lie after this let)
        depth, k = 0, m.end()
        while k < len(out):
            c = out[k]
            if c == '{':
                depth += 1
            elif c == '}':
                if depth == 0:
                    break
                depth -= 1
            k += 1
        tail = out[m.end():k]
        # a later `let var` shadows: stop there
        sh = re.search(r'\blet (?:mut )?' + var + r'\b', tail)
        if sh:
            # in a nested block the outer binding is still used after it: leave such lets alone
            if tail[:sh.start()].count('{') != tail[:sh.start()].count('}'):
                continue
            tail = tail[:sh.start()]
        uses = len(re.findall(r'\b' + var + r'\b', tail))
        wrapped = len(re.findall(r'\b' + x + r'::from\(' + var + r'\)', tail))
        if uses == 0 or uses != wrapped:
            continue
        new_tail = re.sub(r'\b' + x + r'::from\(' + var + r'\)', var, tail)
        new_let = m.group(0)[:m.group(0).index(' = ')] + f' = {acc}.get();'
        out = out[:m.start()] + new_let + new_tail + out[m.end() + len(tail):]
    return out


def top_level_comma(s):
    depth = 0
    for ch in s:
        depth += {'(': 1, '[': 1, '{': 1, '<': 1, ')': -1, ']': -1, '}': -1, '>': -1}.get(ch, 0)
        if ch == ',' and depth == 0:
            return True
    return False


def collapse_double_parens(src):
    """`((a))` -> `(a)`, which the rewrites can leave behind"""
    def match(i):
        depth = 0
        for k in range(i, len(src)):
            depth += {'(': 1, ')': -1}.get(src[k], 0)
            if depth == 0:
                return k
        return -1
    i = 0
    while True:
        i = src.find('((', i)
        if i < 0:
            return src
        j = match(i)
        if j > 0 and match(i + 1) == j - 1 and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] in '_!>$')) \
                and not top_level_comma(src[i + 2:j - 1]):
            src = src[:j - 1] + src[j:]
            src = src[:i] + src[i + 1:]
            continue
        i += 1


def drop_unused_lets(res):
    """`let x = View::from(p);` lines whose name the rest of the function never uses (every access reverted)"""
    out = res
    for m in reversed(list(re.finditer(r'\n[ \t]*let (\w+) = (\w+)::from\((\w+)\);(?=\n)', res))):
        depth, k = 0, m.end()
        while k < len(out):
            c = out[k]
            if c == '{':
                depth += 1
            elif c == '}':
                if depth == 0:
                    break
                depth -= 1
            k += 1
        if not re.search(r'\b' + m.group(1) + r'\b', out[m.end():k]):
            out = out[:m.start()] + out[m.end():]
    return out


SKIP_FILES = ('views.rs', 'bindings.rs', 'hooks.rs', 'lib.rs')


def crate_files(crate):
    out = []
    for f in sorted(glob.glob(f'{ROOT}/crates/{crate}/src/**/*.rs', recursive=True)):
        n = os.path.basename(f)
        if n in SKIP_FILES or n.startswith('generated') or open(f).read().startswith('//! Generated by'):
            continue
        out.append(os.path.relpath(f, ROOT))
    return out


def file_class(src):
    """The one view class the file's hooks name, if there is exactly one (besides its bases)"""
    cls = {c for c in re.findall(r'name = "C(\w+)::', src) if usable(c)}
    if len(cls) == 1:
        return cls.pop()
    # a class and its bases only: the most derived one
    for c in cls:
        bases, p = set(), c
        while p in V:
            bases.add(p)
            p = V[p]['parent']
        if cls <= bases:
            return c
    return None


def convert_path(path, spec, dry):
    global CALLEES
    CALLEES = callee_addresses(path)
    DEPS.clear()
    DEPS.update(crate_deps(path.split('crates/')[1].split('/')[0]))
    CRATE[0] = path.split('crates/')[1].split('/')[0]
    src = open(path).read()
    ALIASES.clear()
    ALIASES.update(re.findall(r'^(?:pub(?:\([\w:]+\))? )?type (\w+) = (?:sa_core::)?GPtr<u8>;', src, re.M))
    ALIASES.update(CRATE_ALIASES.get(CRATE[0], ()))
    fspec = dict(spec)
    if 'this' not in fspec:
        c = file_class(src)
        if c:
            fspec['this'] = c
    del LET_RULES[1:]
    del TOK[:]
    NEED_VIEW[0] = False
    res, left = convert_file(src, path, fspec)
    extra = pointer_lets(res)
    if extra:
        LET_RULES.extend(extra)
        res, left = convert_file(res, path, fspec)
        res = tidy_lets(res)
    res = drop_unused_lets(res)
    res = collapse_double_parens(res)
    res = add_imports(res, path, src)
    if NEED_VIEW[0] and '.ptr().cast::<' in res:
        res = use_view_trait(res, CRATE[0])
    if res != src and not dry:
        out = os.path.join(OUT[0], os.path.relpath(os.path.abspath(path), ROOT)) if OUT[0] else path
        os.makedirs(os.path.dirname(out) or '.', exist_ok=True)
        open(out, 'w').write(res)
    return res != src, left


def main():
    args = sys.argv[1:]
    dry = '--dry' in args
    spec = {}
    targets = []
    i = 0
    while i < len(args):
        a = args[i]
        if a == '--out':
            OUT[0] = os.path.abspath(args[i + 1])
            i += 2
            continue
        if a == '--var':
            k, v = args[i + 1].split('=')
            spec[k] = v
            i += 2
            continue
        if not a.startswith('--'):
            targets += crate_files(a) if os.path.isdir(f'{ROOT}/crates/{a}') else [a]
        i += 1
    os.chdir(ROOT)
    if '--no-propagate' not in args:
        propagate(targets, spec)
    changed = 0
    for t in targets:
        ch, left = convert_path(t, spec, dry)
        changed += ch
        if ch:
            print(f'{t}: rewritten ({left} accesses on typed bases left without an exact field)')
    print(f'convert: {changed} of {len(targets)} files {"would change" if dry else "rewritten"}')
    if '--report' in args:
        # what is left: accesses on bases with no class, and typed accesses whose view has no field there
        groups = {}
        for (k, a, b), n in MISSES.items():
            g = (k, a if k == 'field' else (b or '-'))
            groups[g] = groups.get(g, 0) + n
        for (k, a), n in sorted(groups.items(), key=lambda x: -x[1])[:60]:
            print(f'{n:6} {k:8} {a}')


if __name__ == '__main__':
    main()
