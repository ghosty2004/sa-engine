"""READ-1 (ADR-006): rewrite raw field accesses with literal offsets into the typed views' accessors.

    python3 -I tools/read1/convert.py [--dry] [--var NAME=View ...] CRATE-or-FILE...

A CRATE (`sa-veh`) means every port file of `crates/CRATE/src` (not the generated ones, views.rs, bindings.rs,
hooks.rs, lib.rs). What it rewrites, inside each `fn`:

- `rd::<T>(B, OFF)` / `wr::<T>(B, OFF, V)` (T a primitive or `GPtr<u8>`) where B's class is known and the views have a
  field of that type exactly at OFF (through bases, nested views and arrays): `view.field().read()` / `.write(v)`;
  signedness casts, flags words (`.bits()`, `from_bits_retain`), `bool` bytes (`read_raw`) and pointer fields
  (`GPtr::<u8>::from(f.read())`, `f.set_raw(p)`) included;
- byte tests and updates of a flags word (`rd::<u8>(B, OFF) & 0x20 != 0`, `wr::<u8>(B, OFF, rd(..) | 1)`) into
  `byte_intersects` / `byte_insert` / `byte_remove` with the named flags, bit-field tests (`>> 3`, `& 0xF8 == 0x28`)
  into the views' `Bits` accessors, whole-word flag tests into `contains` / `update`;
- a pointer field that is then dereferenced (`let h = rd::<GPtr<u8>>(this, 0x384)`) into a view local
  (`let h = automobile.handling_data().get()`), and its accesses with it.

Where B's class comes from, per function: `this` from the hook's `this = "CX"` / `name = "CX::..."` or, failing that,
from the file's one hooked class; `self.ptr()` / `self.into()` in an `impl View` block; the other `GPtr<u8>` parameters
and `let` locals from gta-reversed's signature of the hooked function / of the called function (`CPed* ped` -> Ped,
by position; the catalogue's catalog/functions.csv points at the source file); `--var NAME=View` for the rest. A
`let <name> = View::from(param);` goes at the top of a function that converted something. Accesses with no exact
field stay as they are, as do closures that rebind a base name and functions that reassign it.

The result is meant to compile to the same machine code: prove it with
`python3 -I tools/verify/codegen_same.py --base HEAD FILE...` over every rewritten file (differences must be register
allocation, block order, inlining or closure-capture layout with the same loads and stores), then the writer gate
and `tools/verify/rawoffsets.py --write-baseline`. Gta-reversed's sources are read from $SA_ROOT/re/gta-reversed.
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
    return None


def write_expr(acc, ft, want, val):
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
    return None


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
        if base not in bases or not re.fullmatch(r'0x[0-9A-Fa-f_]+|\d+', args[1]):
            continue
        view, name = bases[base]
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
            alt = alt_resolve(view, off, want)
            if alt and (kind == 'rd' or val is not None):
                orig = src[m.start():m.end()] + ', '.join(args[:2] + ([val] if val is not None else [])) + ')'
                TOK.append(dict(orig=orig, kind=kind, acc=name + alt[1], what=alt[0], info=alt[2], val=val, want=want))
                e = f'\u27ea{len(TOK) - 1}\u27eb'
                used.add(base)
            else:
                left += 1
                continue
        if ' as ' in e and not e.startswith('\u27ea') and src[end:end + 1] in '.' and src[end:end + 1]:
            e = f'({e})'
        if ' as ' in e and (src[end:end + 1] == '.' or re.match(r'\s*<', src[end:])):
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
        fspec = dict(spec)
        if hm and usable(hm.group(1)) and 'this' not in spec:
            fspec['this'] = hm.group(1)
        # gta-reversed's signature of the hooked function types the other pointer parameters
        am = re.search(r'\baddr = (0x[0-9A-Fa-f]+)', attr)
        sig = SIGS.get(int(am.group(1), 16)) if am else None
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
        # locals bound with `let` in the body: inline `View::from(var)`
        for var, view in fspec.items():
            if var not in bases and re.search(r'\blet (?:mut )?' + var + r'\b(?:: GPtr<u8>)? =', body):
                bases[var] = (view, f'{view}::from({var})')
        # self in impl blocks
        if params and params[0] in ('self', 'mut self'):
            impl = re.findall(r'\nimpl (\w+) \{', src[:m.start()])
            if impl and impl[-1] in V:
                for e in ('self.ptr()', 'self.into()'):
                    bases[e] = (impl[-1], 'self')
        if not bases:
            continue
        # closures that bind a base name as their own parameter keep their accesses
        masked = {}
        for cm in re.finditer(r'\|([^|]*)\|\s*(?:->\s*[\w<>]+\s*)?\{', body):
            if any(re.search(r'\b' + re.escape(b) + r'\s*:', cm.group(1)) for b in bases if re.fullmatch(r'\w+', b)):
                depth, k = 0, cm.end() - 1
                while k < len(body):
                    depth += {'{': 1, '}': -1}.get(body[k], 0)
                    if depth == 0:
                        break
                    k += 1
                masked[cm.start()] = k + 1
        if any(re.search(r'\|([^|]*)\b' + re.escape(b) + r'\s*:[^|]*\|\s*[^{\s]', body) for b in bases if re.fullmatch(r'\w+', b)):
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
    return res, total_left


LETP = re.compile(r'let (?:mut )?(\w+) = GPtr::<u8>::from\(((\w+)((?:\.\w+\(\d*\))+))\.read\(\)\);')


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


def root_view(src, at, root):
    if root == 'self':
        impl = re.findall(r'\nimpl (\w+) \{', src[:at])
        return impl[-1] if impl else None
    lets = re.findall(r'let ' + root + r' = (\w+)::from\(', src[:at])
    return lets[-1] if lets else None


def pointer_lets(res):
    rules = []
    for m in LETP.finditer(res):
        rv = root_view(res, m.start(), m.group(3))
        x = chain_type(rv, m.group(4)) if rv else None
        if x and usable(x):
            rules.append((x, '^' + re.escape(m.group(0)[m.group(0).index('= ') + 2:-1]) + '$'))
    return rules


def tidy_lets(res):
    """`let h = GPtr::<u8>::from(a.b().read());` whose every later use is `X::from(h)` -> `let h = a.b().get();`"""
    out = res
    for m in reversed(list(LETP.finditer(res))):
        var = m.group(1)
        rv = root_view(res, m.start(), m.group(3))
        x = chain_type(rv, m.group(4)) if rv else None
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
            tail = tail[:sh.start()]
        uses = len(re.findall(r'\b' + var + r'\b', tail))
        wrapped = len(re.findall(r'\b' + x + r'::from\(' + var + r'\)', tail))
        if uses == 0 or uses != wrapped:
            continue
        new_tail = re.sub(r'\b' + x + r'::from\(' + var + r'\)', var, tail)
        new_let = m.group(0).replace('GPtr::<u8>::from(' + m.group(2) + '.read())', m.group(2) + '.get()')
        out = out[:m.start()] + new_let + new_tail + out[m.end() + len(tail):]
    return out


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
        if j > 0 and match(i + 1) == j - 1 and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] in '_!>')):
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
    src = open(path).read()
    fspec = dict(spec)
    if 'this' not in fspec:
        c = file_class(src)
        if c:
            fspec['this'] = c
    del LET_RULES[1:]
    del TOK[:]
    res, left = convert_file(src, path, fspec)
    extra = pointer_lets(res)
    if extra:
        LET_RULES.extend(extra)
        res, left = convert_file(res, path, fspec)
        res = tidy_lets(res)
    res = drop_unused_lets(res)
    res = collapse_double_parens(res)
    res = add_imports(res, path, src)
    if res != src and not dry:
        open(path, 'w').write(res)
    return res != src, left


def main():
    args = sys.argv[1:]
    dry = '--dry' in args
    spec = {}
    targets = []
    i = 0
    while i < len(args):
        a = args[i]
        if a == '--var':
            k, v = args[i + 1].split('=')
            spec[k] = v
            i += 2
            continue
        if not a.startswith('--'):
            targets += crate_files(a) if os.path.isdir(f'{ROOT}/crates/{a}') else [a]
        i += 1
    os.chdir(ROOT)
    changed = 0
    for t in targets:
        ch, left = convert_path(t, spec, dry)
        changed += ch
        if ch:
            print(f'{t}: rewritten ({left} accesses on typed bases left without an exact field)')
    print(f'convert: {changed} of {len(targets)} files {"would change" if dry else "rewritten"}')


if __name__ == '__main__':
    main()
