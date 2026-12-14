#!/usr/bin/env python3
"""Turns fixed-address accesses (`g::<T>(ADDR)`, `gf(ADDR)`, `pa(ADDR)`, `const X: usize = ADDR` ...) into
named `sa_core::globals!` entries (ADR-001, ADR-006).

For every data address (0x858000..0xCB1000) a crate reaches through an address helper, the tool

- reuses the `globals!` declaration of that address when one exists in the crate or in a crate it depends on;
- else declares one: in the crate itself when no other crate reaches the address, else in the lowest crate
  that reaches it and that every other one depends on. The name is the crate's address constant, the type the
  one its typed accesses use, the initial value the exe image's bytes (0 in `.bss`), the doc comment
  gta-reversed's name of the variable where it has one. The declaration goes into the `globals!` block of
  the module that uses it (one module) or of the crate's `globals` module (several), created and listed in
  `hooks::GLOBALS` on demand;
- rewrites the accesses: `g::<T>(X)` -> `NAME.ptr()` (`.get()` / `.set(v)` for a read / write; another
  type through `.cast()`), `gf(X)` -> `NAME.get()`, `pa(X)` -> `NAME.ptr().cast()`, a bare `X` -> the
  address the global has in this build, and removes the constant.

An address stays raw (and `--report` says why) when its type is unknown (only untyped pointer uses), when
the code indexes from it (`X + i`: an array the tool does not size), when its image value has no literal
form, or when no crate can own it.

    python3 -I tools/read1/globals.py [--dry] [--report] CRATE...
"""
import argparse
import os
import re
import struct
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, 'tools', 'lib'))

DATA = (0x858000, 0xCB1000)
BSS = (0x8E4000, 0xC9E000)
NUM = r'0x[0-9A-Fa-f_]+'
PRIM = {'u8': ('B', 1), 'i8': ('b', 1), 'u16': ('H', 2), 'i16': ('h', 2), 'u32': ('I', 4), 'i32': ('i', 4),
        'f32': ('f', 4), 'u64': ('Q', 8), 'i64': ('q', 8), 'f64': ('d', 8)}
# helper -> (type it reads, rewrite of `helper(X)` for a global NAME of that type)
READERS = {'gf': 'f32', 'gfu': 'f32', 'gr32': 'u32', 'gr32u': 'u32', 'gr8': 'u8', 'gr8u': 'u8', 'grp': 'GPtr<u8>'}
WRITERS = {'gw32': 'u32', 'gw32u': 'u32'}
PTRS = {'pa', 'p8'}
TYPED = {'g', 'gu'}
REPORT = {}


def note(why, addr, where):
    REPORT.setdefault(why, []).append(f'{addr:#x} {where}')


def crates_dir():
    return os.path.join(ROOT, 'crates')


def crate_deps(crate):
    toml = os.path.join(crates_dir(), crate, 'Cargo.toml')
    if not os.path.exists(toml):
        return set()
    text = open(toml).read()
    deps = re.search(r'^\[dependencies\]\n(.*?)(?=^\[|\Z)', text, re.M | re.S)
    return set(re.findall(r'^(sa-[\w-]+)\s*=', deps.group(1) if deps else '', re.M))


def ensure_dep(crate, dep):
    """`crate` names `dep` directly: adds the path dependency when it only had it through another crate."""
    if crate == dep or dep in crate_deps(crate):
        return
    toml = os.path.join(crates_dir(), crate, 'Cargo.toml')
    text = open(toml).read()
    m = re.search(r'^\[dependencies\]\n', text, re.M)
    open(toml, 'w').write(text[:m.end()] + f'{dep} = {{ path = "../{dep}" }}\n' + text[m.end():])


def all_deps(crate, memo={}):
    if crate not in memo:
        memo[crate] = set()
        out = set()
        for d in crate_deps(crate):
            out |= {d} | all_deps(d)
        memo[crate] = out
    return memo[crate]


def rs_files(crate):
    out = []
    for d, _, files in os.walk(os.path.join(crates_dir(), crate, 'src')):
        out += [os.path.join(d, f) for f in files if f.endswith('.rs')]
    return sorted(out)


ALL_RS = []


def all_rs():
    if not ALL_RS:
        for c in sorted(os.listdir(crates_dir())):
            ALL_RS.extend(rs_files(c))
    return ALL_RS


def module_of(path):
    """`crate::a::b` path of a source file, relative to its crate (`` for lib.rs)."""
    rel = path.split('/src/', 1)[1][:-3]
    parts = rel.split('/')
    if parts[-1] in ('lib', 'mod', 'main'):
        parts = parts[:-1]
    return '::'.join(parts)


def mod_public(crate, mod):
    """Whether every module of `mod` is `pub` (so other crates can name items in it)."""
    cur = os.path.join(crates_dir(), crate, 'src')
    parent = os.path.join(cur, 'lib.rs')
    for part in mod.split('::') if mod else []:
        if not os.path.exists(parent) or not re.search(r'^\s*pub mod ' + part + r'\s*;', open(parent).read(), re.M):
            return False
        cur = os.path.join(cur, part)
        parent = cur + '.rs' if os.path.exists(cur + '.rs') else os.path.join(cur, 'mod.rs')
    return True


def strip_comments(src):
    return re.sub(r'//[^\n]*', lambda m: ' ' * len(m.group(0)), src)


# ---- existing declarations -----------------------------------------------------------------------------------
DECL = re.compile(r'^(\s*)((?:pub(?:\([^)]*\))? )?)static (\w+) @ (' + NUM + r') *: *(.+?) = ', re.M)


ALL_DECLS = []
DECL_FILE = {}


def declared():
    """{addr: (crate, module, name, type, vis)} of every `globals!` line in the workspace."""
    out = {}
    for crate in sorted(os.listdir(crates_dir())):
        for f in rs_files(crate):
            src = open(f).read()
            if 'globals!' not in src:
                continue
            for m in DECL.finditer(src):
                a = int(m.group(4).replace('_', ''), 16)
                if a not in out:
                    out[a] = (crate, module_of(f), m.group(3), m.group(5).strip(), m.group(2).strip())
                    DECL_FILE[a] = f
                ALL_DECLS.append((a, m.group(5).strip(), m.group(3)))
    return out


def type_size(t):
    t = t.strip()
    m = re.fullmatch(r'\[(.+); *([^;\]]+)\]', t)
    if m:
        n = const_value(m.group(2))
        es = type_size(m.group(1))
        return es * n if n and es else None
    if t in PRIM:
        return PRIM[t][1]
    if t.startswith('GPtr') or t.startswith('Option<') or t in ('GBool',):
        return 4 if t != 'GBool' else 1
    return view_size(t) or layout_size(t)


LAYOUT_SIZES = {}


def layout_size(t):
    """A gta-reversed class's size from catalog/layouts.csv (`CStreamingInfo` -> 0x14)."""
    if not LAYOUT_SIZES:
        for line in open(os.path.join(ROOT, 'catalog', 'layouts.csv')):
            p = line.split(',')
            if p[0] == 'size' and len(p) > 3 and re.fullmatch(r'0x[0-9A-Fa-f]+', p[3]):
                LAYOUT_SIZES.setdefault(p[1], int(p[3], 16))
        LAYOUT_SIZES['-'] = 0
    return LAYOUT_SIZES.get(t)


CONSTS = {}


def const_value(expr):
    """The value of an array length: a literal, a product, or a `const` of the workspace."""
    if not CONSTS:
        for f in all_rs():
            for m in re.finditer(r'\bconst ([A-Z][A-Z0-9_]*): usize = ([^;]+);', open(f).read()):
                CONSTS.setdefault(m.group(1), m.group(2))
    e = expr.replace('_', '') if re.fullmatch(r'[0-9a-fA-Fx_ *+]+', expr) else expr
    for _ in range(4):
        e = re.sub(r'\b([A-Z][A-Z0-9_]*)\b', lambda m: '(' + CONSTS.get(m.group(1), 'None') + ')', e)
    try:
        v = eval(e.replace('_', '') if 'None' not in e else 'None', {})
        return v if isinstance(v, int) else None
    except Exception:
        return None


VIEW_SIZES = {}


def view_size(t):
    if not VIEW_SIZES:
        for f in glob_views():
            for m in re.finditer(r'view!\(pub struct (\w+)(?:: \w+)?, size (0x[0-9a-fA-F]+)\)', open(f).read()):
                VIEW_SIZES[m.group(1)] = int(m.group(2), 16)
        for f in all_rs():
            for m in re.finditer(r'\btype (\w+) = (\[[^\n=]+\]);', open(f).read()):
                VIEW_SIZES.setdefault(m.group(1), m.group(2))
    v = VIEW_SIZES.get(t)
    return type_size(v) if isinstance(v, str) else v


def glob_views():
    import glob
    return glob.glob(os.path.join(crates_dir(), '*', 'src', 'views.rs'))


def container(decl, addr, size):
    """The declared global whose bytes `[addr, addr + size)` overlap, if any (other than one at `addr` itself)."""
    for a0, t, name in ALL_DECLS:
        if a0 == addr:
            continue
        n = type_size(t) or 4
        if a0 < addr + size and addr < a0 + n:
            return name
    return None


def reexports():
    """{(crate, name): module} for `pub use other::path::NAME;` lines (sa-core's shared globals re-exported)."""
    return {}


# ---- the exe image --------------------------------------------------------------------------------------------
IMAGE = [None]


def image(addr, n):
    if BSS[0] <= addr and addr + n <= BSS[1]:
        return bytes(n)
    if IMAGE[0] is None:
        import exe
        IMAGE[0] = exe
    return bytes(IMAGE[0].rd(addr, n))


def float_lit(bits):
    f = struct.unpack('<f', struct.pack('<I', bits))[0]
    if f != f or f in (float('inf'), float('-inf')):
        return None
    for d in range(1, 10):
        s = f'{f:.{d}g}'
        try:
            if struct.pack('<f', float(s)) == struct.pack('<I', bits):
                break
        except OverflowError:
            continue
    else:
        return None
    if f == int(f) and abs(f) < 1e9:
        return f'{int(f)}.0'
    if 'e' in s:
        mant, exp = s.split('e')
        s = (mant if '.' in mant else mant + '.0') + 'e' + str(int(exp))
    elif '.' not in s:
        s += '.0'
    return s


def int_lit(v, t):
    if t.startswith('i') and v < 0:
        return str(v)
    return str(v) if v < 0x100 else f'0x{v:X}'


def init_of(t, addr):
    """The Rust initialiser of a global of type `t` at `addr` from the image, or None."""
    m = re.fullmatch(r'\[(.+); *(\d+)\]', t)
    if m:
        et, n = m.group(1).strip(), int(m.group(2))
        if et not in PRIM:
            return None
        size = PRIM[et][1]
        raw = image(addr, size * n)
        if not any(raw):
            return f'[{"0.0" if et.startswith("f") else "0"}; {n}]'
        items = [init_of(et, addr + i * size) for i in range(n)]
        return None if None in items else '[' + ', '.join(items) + ']'
    if t.startswith('GPtr<'):
        return 'GPtr::NULL' if not any(image(addr, 4)) else None
    if t not in PRIM:
        return None
    fmt, size = PRIM[t]
    raw = image(addr, size)
    if t == 'f32':
        return float_lit(struct.unpack('<I', raw)[0])
    if t == 'f64':
        return None if any(raw) else '0.0'
    return int_lit(struct.unpack('<' + fmt, raw)[0], t)


# ---- gta-reversed names ---------------------------------------------------------------------------------------
GR_NAMES = {}


def gr_names():
    if GR_NAMES:
        return GR_NAMES
    root = os.environ.get('SA_ROOT') or ROOT.split('/.claude/worktrees/')[0]
    src = os.path.join(root, 're', 'gta-reversed', 'source')
    cpat = re.compile(r'^[ \t]*(?:static[ \t]+)?(?:inline[ \t]+)?constexpr[ \t]+(?:static[ \t]+)?(?:inline[ \t]+)?[\w:]+[ \t]+'
                      r'([A-Za-z_]\w*)[ \t]*=[^;\n]*;[ \t]*//[ \t]*(0x[0-9A-Fa-f]{6})\b', re.M)
    pat = re.compile(r'([A-Za-z_][\w:]*)(?:\[[^\]]*\])*\s*=\s*(?:StaticRef<[^;]*?|\*\s*\([^;]*?\)\s*|\([^;]*?\)\s*)\(?(0x[0-9A-Fa-f]{6})\b')
    for d, _, files in os.walk(src):
        for f in files:
            if f.endswith(('.h', '.cpp', '.hpp')):
                text = open(os.path.join(d, f), errors='replace').read()
                for m in pat.finditer(text):
                    a = int(m.group(2), 16)
                    if DATA[0] <= a < DATA[1]:
                        GR_NAMES.setdefault(a, m.group(1))
                # `constexpr float NAME = 1.5f; // 0x8D3464`: a constant gta-reversed names, with its address
                for m in cpat.finditer(text):
                    a = int(m.group(2), 16)
                    if DATA[0] <= a < DATA[1]:
                        GR_NAMES.setdefault(a, m.group(1))
    GR_NAMES.setdefault(0, '')
    return GR_NAMES


GR_TYPES = {}
GR_SCALARS = {'float': 'f32', 'double': 'f64', 'int32': 'i32', 'int32_t': 'i32', 'int': 'i32', 'uint32': 'u32',
              'uint32_t': 'u32', 'unsigned int': 'u32', 'DWORD': 'u32', 'int16': 'i16', 'int16_t': 'i16',
              'short': 'i16', 'uint16': 'u16', 'uint16_t': 'u16', 'int8': 'i8', 'int8_t': 'i8', 'char': 'i8',
              'uint8': 'u8', 'uint8_t': 'u8', 'bool': 'u8', 'unsigned char': 'u8', 'ModelIndex': 'i32'}


def gr_rust_type(t):
    """The Rust type of a gta-reversed `StaticRef<T>` type: scalars, pointers, classes of catalog/layouts.csv (as
    bytes) and arrays of them with literal lengths; None for the rest."""
    t = t.strip()
    m = re.fullmatch(r'(.+?)((?:\[\s*(?:0x[0-9A-Fa-f]+|\d+)\s*\])+)', t)
    if m:
        dims = [int(d, 0) for d in re.findall(r'\[\s*(0x[0-9A-Fa-f]+|\d+)\s*\]', m.group(2))]
        n = 1
        for d in dims:
            n *= d
        et = gr_rust_type(m.group(1))
        if et is None:
            return None
        if et.startswith('[u8; '):
            return f'[u8; {int(et[5:-1], 0) * n:#x}]'
        return f'[{et}; {n}]'
    m = re.fullmatch(r'std::array<(.+),\s*(0x[0-9A-Fa-f]+|\d+)\s*>', t)
    if m:
        return gr_rust_type(f'{m.group(1)}[{m.group(2)}]')
    if t.endswith('*'):
        return 'GPtr<u8>'
    if t in GR_SCALARS:
        return GR_SCALARS[t]
    size = layout_size(t)
    return f'[u8; {size:#x}]' if size else None


def gr_types():
    """addr -> gta-reversed's type of the variable there (`StaticRef<T>(addr)`)."""
    if GR_TYPES:
        return GR_TYPES
    root = os.environ.get('SA_ROOT') or ROOT.split('/.claude/worktrees/')[0]
    src = os.path.join(root, 're', 'gta-reversed', 'source')
    pat = re.compile(r'StaticRef<((?:[^<>;]|<[^<>;]*>)+)>\(\s*(0x[0-9A-Fa-f]{6})\s*\)')
    for d, _, files in os.walk(src):
        for f in files:
            if f.endswith(('.h', '.cpp', '.hpp')):
                for m in pat.finditer(open(os.path.join(d, f), errors='replace').read()):
                    GR_TYPES.setdefault(int(m.group(2), 16), m.group(1))
    GR_TYPES.setdefault(0, '')
    return GR_TYPES


# ---- uses ----------------------------------------------------------------------------------------------------
CONST = re.compile(r'^((?:[ \t]*///[^\n]*\n)*)(pub(?:\([^)]*\))? )?const ([A-Z][A-Z0-9_]*): (usize|u32) = (' + NUM + r');[^\n]*\n', re.M)
TY = r'((?:[^<>()]|<(?:[^<>()]|<[^<>()]*>)*>)+?)'


WRAPPER = re.compile(
    r'\bfn (\w+)\(\s*(\w+): (?:usize|u32)\s*(?:,\s*(\w+): (\w+)\s*)?\)\s*(?:->\s*(\w+)\s*)?\{\s*'
    r'(?:GPtr::<(\w+)>::from_addr|g::<(\w+)>)\(\s*\2(?: as usize)?\s*\)\.(read\(\)|write\(\s*\3\s*\))\s*;?\s*\}')
WRAPPERS = {}
PTR_WRAPPER = re.compile(
    r'\bfn (\w+)\(\s*(\w+): (?:usize|u32)\s*\)\s*->\s*GPtr<(\w+)>\s*\{\s*'
    r'(?:GPtr(?:::<\w+>)?::from_addr\(\s*\2(?: as usize)?\s*\)|g(?:::<\w+>)?\(\s*\2(?: as usize)?\s*\))\s*\}')


def wrappers():
    """{fn name: ('read'|'write', type)} of the one-line address readers / writers defined anywhere in the workspace
    (`fn r32(a: usize) -> u32 { GPtr::<u32>::from_addr(a).read() }`); names defined differently are left out."""
    if not WRAPPERS:
        seen = {}
        for f in all_rs():
            for m in re.finditer(r'\bfn (\w+)\s*[<(]', open(f).read()):
                seen.setdefault(m.group(1), set())
            for m in WRAPPER.finditer(open(f).read()):
                t = m.group(6) or m.group(7)
                kind = 'read' if m.group(8).startswith('read') else 'write'
                if kind == 'read' and m.group(5) != t or kind == 'write' and m.group(4) != t:
                    continue
                seen[m.group(1)].add((kind, t))
        for f in all_rs():
            for m in PTR_WRAPPER.finditer(open(f).read()):
                seen.setdefault(m.group(1), set()).add(('ptr', m.group(3)))
        # re-exported aliases of the shared readers / writers (`pub(crate) use sa_core::field::gr32u as r32;`)
        base = {**{h: ('read', t) for h, t in READERS.items()}, **{h: ('write', t) for h, t in WRITERS.items()}}
        for f in all_rs():
            for m in re.finditer(r'\buse [\w:]*?\b(\w+) as (\w+)\s*;', open(f).read()):
                if m.group(1) in base:
                    seen.setdefault(m.group(2), set()).add(base[m.group(1)])
        for n, ks in seen.items():
            if len(ks) == 1 and next(iter(ks))[0] != 'other':
                WRAPPERS[n] = next(iter(ks))
        WRAPPERS['-'] = None
    return WRAPPERS


def helper_aliases(src):
    """{local name: helper} for `use ...::{p8 as p}` style imports of the address helpers."""
    out = {h: h for h in TYPED | PTRS | set(READERS) | set(WRITERS) | {'gx'}}
    local = {}
    for m in WRAPPER.finditer(src):
        t = m.group(6) or m.group(7)
        kind = 'read' if m.group(8).startswith('read') else 'write'
        local[m.group(1)] = (kind, t) if (m.group(5) if kind == 'read' else m.group(4)) == t else None
    for m in PTR_WRAPPER.finditer(src):
        local[m.group(1)] = ('ptr', m.group(3))
    for n, w in list(wrappers().items()) + list(local.items()):
        # a reader / writer defined in this file or imported by name
        if n in local:
            w = local[n]
            out.pop(n, None)
        if w and (n in local or n not in out and re.search(r'^\s*(?:pub(?:\([^)]*\))? )?use [^;]*\b' + n + r'\b[^;]*;', src, re.M)):
            out[n] = f'@{w[0]}:{w[1]}'
            if w[0] != 'ptr':
                (READERS if w[0] == 'read' else WRITERS)[out[n]] = w[1]
    for m in re.finditer(r'\b(\w+) as (\w+)\b', src):
        if m.group(1) in out:
            out[m.group(2)] = out[m.group(1)]
    for n in re.findall(r'\bfn (\w+)\s*[<(]', src) + re.findall(r'\blet (?:mut )?(\w+)\s*(?::[^=]*)?=\s*(?:move\s*)?\|', src):
        if n not in local:
            out.pop(n, None)
    return out


def arg_re(names):
    alt = '|'.join(re.escape(n) for n in names)
    return r'(?:' + alt + r')(?:\s+as\s+(?:usize|u32))?'


def scan(path, addrs_of_consts=None):
    """Raw uses of data addresses in one file: {addr: {'consts': {name: (start, end, vis)}, 'uses': [(kind, type)]}}"""
    src = strip_comments(open(path).read())
    out = {}
    for m in CONST.finditer(src):
        a = int(m.group(5).replace('_', ''), 16)
        if DATA[0] <= a < DATA[1]:
            out.setdefault(a, {'consts': {}, 'uses': []})['consts'][m.group(3)] = (m.group(4), m.end(), (m.group(2) or '').strip())
    al = helper_aliases(src)
    for m in re.finditer(r'(?<![\w:.])(\w+)(?:::<' + TY + r'>)?\(\s*(' + NUM + r'|[A-Z][A-Z0-9_]*)(?:\s+as\s+(?:usize|u32))?\s*\)', src):
        h = al.get(m.group(1))
        if h is None:
            continue
        arg = m.group(3)
        if arg.startswith('0x'):
            a = int(arg.replace('_', ''), 16)
        else:
            a = next((x for x, v in out.items() if arg in v['consts']), None)
        if a is None or not DATA[0] <= a < DATA[1]:
            continue
        t = m.group(2).strip() if m.group(2) else None
        if h.startswith('@ptr:'):
            h, t = 'g', h[5:]
        kind = 'typed' if h in TYPED else 'ptr' if h in PTRS else 'read' if h in READERS else 'write' if h in WRITERS else 'gx'
        t = t or READERS.get(h) or WRITERS.get(h) or ('f32' if h == 'gx' else None)
        out.setdefault(a, {'consts': {}, 'uses': []})['uses'].append((kind, t))
    return out



RDATA = (0x858000, 0x8A4000)
MOVED = ['sa-ped', 'sa-world', 'sa-hud', 'sa-ai', 'sa-veh', 'sa-audio', 'sa-cam', 'sa-pop', 'sa-anim', 'sa-weapon',
         'sa-script', 'sa-render', 'sa-stream', 'sa-core']
ONES = ['ZERO', 'ONE', 'TWO', 'THREE', 'FOUR', 'FIVE', 'SIX', 'SEVEN', 'EIGHT', 'NINE', 'TEN', 'ELEVEN', 'TWELVE',
        'THIRTEEN', 'FOURTEEN', 'FIFTEEN', 'SIXTEEN', 'SEVENTEEN', 'EIGHTEEN', 'NINETEEN']
TENS = ['', '', 'TWENTY', 'THIRTY', 'FORTY', 'FIFTY', 'SIXTY', 'SEVENTY', 'EIGHTY', 'NINETY']
ORD = {2: 'HALF', 3: 'THIRD', 4: 'QUARTER', 5: 'FIFTH', 6: 'SIXTH', 8: 'EIGHTH', 10: 'TENTH', 16: 'SIXTEENTH',
       20: 'TWENTIETH', 50: 'FIFTIETH', 100: 'HUNDREDTH', 1000: 'THOUSANDTH'}


def words(n):
    if n < 20:
        return ONES[n]
    if n < 100:
        return TENS[n // 10] + ('_' + ONES[n % 10] if n % 10 else '')
    if n < 1000:
        return (ONES[n // 100] + '_HUNDRED' if n // 100 > 1 else 'ONE_HUNDRED' if n % 100 else 'HUNDRED') + \
            ('_' + words(n % 100) if n % 100 else '')
    if n < 1000000:
        return (words(n // 1000) + '_THOUSAND' if n // 1000 > 1 or n % 1000 else 'THOUSAND') + \
            ('_' + words(n % 1000) if n % 1000 else '')
    return None


def value_name(addr, t, taken):
    """The rdata module's name of a float literal: its value in words."""
    raw = image(addr, 8 if t == 'f64' else 4)
    v = struct.unpack('<d' if t == 'f64' else '<f', raw)[0]
    if v != v or abs(v) == float('inf'):
        return None
    neg, v = v < 0, abs(v)
    name = None
    if v == int(v) and v < 1000000:
        name = words(int(v))
    else:
        for k in (2, 3, 4, 5, 6, 8, 10, 16, 20, 50, 100, 1000):
            for num in range(1, 10):
                if struct.unpack('<f', struct.pack('<f', num / k))[0] == struct.unpack('<f', struct.pack('<f', v))[0] \
                        and (t == 'f32' or num / k == v):
                    if k in ORD and (num == 1 or k >= 5):
                        name = (ONES[num] + '_' + ORD[k] + ('S' if num > 1 and not ORD[k].endswith('S') else '')) \
                            if num > 1 else ('HALF' if k == 2 else 'QUARTER' if k == 4 else 'ONE_' + ORD[k])
                    break
            if name:
                break
        if name is None:
            s = float_lit(struct.unpack('<I', struct.pack('<f', v))[0]) if t == 'f32' else repr(v)
            if s is None or 'e' in s:
                return None
            i, _, d = s.partition('.')
            iw = words(int(i))
            name = f'{iw}_POINT_{d}' if iw else None
    if not name:
        return None
    name = ('MINUS_' if neg else '') + name + ('_DOUBLE' if t == 'f64' else '')
    if name in taken:
        name = f'{name}_AT_{addr:X}'
    return name


def gr_rust_name(n):
    """An upper-case Rust name from gta-reversed's name of a variable (`ms_bDrawHud` -> `DRAW_HUD`)."""
    if not n:
        return None
    n = n.split('::')[-1]
    n = re.sub(r'^(?:ms_|m_|s_|g_|gs_)', '', n)
    n = re.sub(r'^(?:a|b|n|f|p|sz|ucb|uc|us|ui|n|pf|ap)(?=[A-Z])', '', n)
    out = re.sub(r'(?<=[a-z0-9])(?=[A-Z])|(?<=[A-Z])(?=[A-Z][a-z])', '_', n).upper().strip('_')
    return out if re.fullmatch(r'[A-Z][A-Z0-9_]*', out) else None


def common_owner(users):
    """The crate a global several crates reach lives in: the lowest user every other one depends on, else the
    highest crate every user depends on."""
    from layers import rank
    for c in sorted(users, key=lambda c: (rank(c) or 0, c)):
        if all(c == o or c in all_deps(o) for o in users):
            return c
    common = None
    for u in users:
        d = all_deps(u) | {u}
        common = d if common is None else common & d
    common = [c for c in (common or ()) if c.startswith('sa-') and c not in ('sa-rwcore', 'sa-math', 'sa-image',
                                                                           'sa-macros', 'sa-types', 'sa-platform')]
    return max(sorted(common), key=lambda c: rank(c) or 0) if common else None

# ---- rewriting -----------------------------------------------------------------------------------------------
def rewrite(src, addr, consts, name, gtype):
    ctype = {c: t for c, (t, _, _) in consts.items()}
    body = strip_comments(src)
    for c in consts:
        for m in re.finditer(r'\b' + re.escape(c) + r'\b', body):
            before, after = body[max(0, m.start() - 3):m.start()], body[m.end():m.end() + 3]
            if re.match(r'\s*[-+*.]', after) or re.search(r'[-+*]\s*$', before):
                return None
    """`src` with the raw uses of `addr` (literal or one of `consts`) going through the global `name`; None when
    a use cannot be rewritten (arithmetic on the address)."""
    al = helper_aliases(src)
    lit = r'0x0*' + '_?'.join(f'{addr:X}') + r'\b'
    args = [lit] + [r'\b' + re.escape(c) + r'\b' for c in consts]
    arg = r'(?:' + '|'.join(args) + r')(?:\s+as\s+(?:usize|u32))?'

    def call(m):
        h = al.get(m.group(1))
        if h is None:
            return m.group(0)
        t = m.group(2).strip() if m.group(2) else None
        if h.startswith('@ptr:'):
            h, t = 'g', h[5:]
        if h in TYPED:
            if t is None:
                return f'{name}.ptr().cast()' if gtype != 'u8' else f'{name}.ptr().cast()'
            return f'{name}.ptr()' if t == gtype else f'{name}.ptr().cast::<{t}>()'
        if h in PTRS:
            return f'{name}.ptr().cast()' if gtype != 'u8' else f'{name}.ptr()'
        if h in READERS:
            rt = READERS[h]
            return f'{name}.get()' if rt == gtype else f'{name}.ptr().cast::<{rt}>().read()'
        if h == 'gx':
            return f'X87::from_f32({name}.get())' if gtype == 'f32' else f'X87::from_f32({name}.ptr().cast::<f32>().read())'
        return m.group(0)
    src = re.sub(r'(?<![\w:.])(\w+)(?:::<' + TY + r'>)?\(\s*' + arg + r'\s*\)', call, src)

    def wcall(m):
        h = al.get(m.group(1))
        if h not in WRITERS:
            return m.group(0)
        return f'{name}.set(' if WRITERS[h] == gtype else f'{name}.ptr().cast::<{WRITERS[h]}>().write('
    src = re.sub(r'(?<![\w:.])(\w+)\(\s*' + arg + r'\s*,\s*', wcall, src)
    src = re.sub(r'GPtr(?:::<' + TY + r'>)?::from_addr\(\s*' + arg + r'\s*\)',
                 lambda m: f'{name}.ptr()' if (m.group(1) or '').strip() == gtype else
                 f'{name}.ptr().cast::<{m.group(1).strip()}>()' if m.group(1) else f'{name}.ptr().cast()', src)
    src = src.replace(f'{name}.ptr().cast().cast::<', f'{name}.ptr().cast::<')
    src = re.sub(re.escape(name) + r'\.ptr\(\)\.read\(\)', f'{name}.get()', src)
    src = re.sub(re.escape(name) + r'\.ptr\(\)\.write\(', f'{name}.set(', src)
    # the remaining uses of the constants: its value as an address
    for c in consts:
        src = re.sub(r'\b' + re.escape(c) + r' as u32\b', f'({name}.ptr().addr() as u32)', src)
        bare = f'{name}.ptr().addr()' if ctype[c] == 'usize' else f'({name}.ptr().addr() as u32)'
        src = re.sub(r'(?<![\w.:])' + re.escape(c) + r'\b(?!\s*[:@.])', bare, src)
    return src


def remove_consts(src, consts):
    for c in consts:
        src = re.sub(r'(?:^[ \t]*///[^\n]*\n)*^[ \t]*(?:pub(?:\([^)]*\))? )?const ' + re.escape(c) + r': (?:usize|u32) = ' + NUM + r';[^\n]*\n',
                     '', src, count=1, flags=re.M)
    return src


def add_use(src, path_, vis=''):
    if re.search(r'^\s*(pub )?use ' + re.escape(path_) + r';', src, re.M):
        return src
    lines = src.split('\n')
    first_item = next((i for i, l in enumerate(lines) if re.match(r'(pub(\([^)]*\))? )?(fn|impl|mod|struct|enum|const|static|type) |sa_core::globals!|#\[cfg\(test\)\]|#\[(hook|crate::native)', l)), len(lines))
    last = max((i for i, l in enumerate(lines[:first_item]) if re.match(r'(pub )?use ', l) and l.rstrip().endswith(';')), default=None)
    if last is None:
        last = max((i for i, l in enumerate(lines[:first_item]) if l.startswith('//!') or l.startswith('#![')), default=-1)
    lines.insert(last + 1, f'{vis + " " if vis else ""}use {path_};')
    return '\n'.join(lines)


def add_decl(path, name, addr, gtype, init, vis, doc):
    """Adds `vis static NAME @ ADDR: T = INIT;` to the file's `globals!` block (creating one with `list GLOBALS;`).
    Returns True when the block is new (the crate's `hooks::GLOBALS` must list it)."""
    src = open(path).read()
    line = (f'    /// `{doc}`\n' if doc else '') + f'    {vis + " " if vis else ""}static {name} @ 0x{addr:X}: {gtype} = {init};\n'
    m = re.search(r'(?:sa_core|crate)::globals! \{\n\s*list (\w+);\n', src)
    new = m is None
    empty = re.search(r'(?:^///[^\n]*\n)*^pub const GLOBALS: &\[(?:sa_core::mem::)?GlobalDesc\] = &\[\];\n', src, re.M)
    if new and empty:
        mac = 'crate::globals!' if path.split('crates/')[1].startswith('sa-core/') else 'sa_core::globals!'
        src = src[:empty.start()] + f'{mac} {{\n    list GLOBALS;\n{line}}}\n' + src[empty.end():]
        open(path, 'w').write(src)
        return False
    if m:
        # the end of that block
        depth, i = 0, src.index('{', m.start())
        for k in range(i, len(src)):
            depth += {'{': 1, '}': -1}.get(src[k], 0)
            if depth == 0:
                break
        src = src[:k] + line + src[k:]
    else:
        mac = 'crate::globals!' if path.split('crates/')[1].startswith('sa-core/') else 'sa_core::globals!'
        block = f'{mac} {{\n    list GLOBALS;\n{line}}}\n'
        lines = src.split('\n')
        first_item = next((i for i, l in enumerate(lines) if re.match(r'(pub(\([^)]*\))? )?(fn|impl|mod|struct|enum|const|static|type) |#\[|///', l)
                           and i > 0), len(lines))
        lines.insert(first_item, block)
        src = '\n'.join(lines)
    if gtype.startswith('GPtr') or 'GPtr' in init:
        src = add_use(src, 'sa_core::mem::GPtr') if 'use sa_core::mem::GPtr' not in src and 'GPtr' not in re.sub(r'static[^\n]*', '', src) else src
    open(path, 'w').write(src)
    return new


def register_list(crate, mod):
    hooks = os.path.join(crates_dir(), crate, 'src', 'hooks.rs')
    src = open(hooks).read()
    entry = f'crate::{mod}::GLOBALS'
    if entry in src:
        return
    m = re.search(r'pub const GLOBALS: &\[&\[GlobalDesc\]\] = &\[(\n?)', src)
    k = src.index('];', m.end())
    src = src[:k] + (f'    {entry},\n' if m.group(1) else f', {entry}') + src[k:]
    open(hooks, 'w').write(src)


def ensure_globals_module(crate):
    """The crate's `globals` module for globals several of its modules use."""
    p = os.path.join(crates_dir(), crate, 'src', 'globals.rs')
    if not os.path.exists(p):
        open(p, 'w').write('//! Globals several modules of the crate use: one definition each (ADR-001).\n')
        lib = os.path.join(crates_dir(), crate, 'src', 'lib.rs')
        src = open(lib).read()
        m = list(re.finditer(r'^pub mod \w+;\n', src, re.M))
        k = m[0].start() if m else len(src)
        open(lib, 'w').write(src[:k] + 'pub mod globals;\n' + src[k:])
    return p


def decl_span(src, name, addr):
    """(start, end) of the `globals!` line declaring `name` at `addr`, its doc comments included; None for a
    `global_parts!` line (a field of an object, it stays next to it)."""
    m = re.search(r'(?:^[ \t]*///[^\n]*\n)*^[ \t]*(?:pub(?:\([^)]*\))? )?static ' + name + r' @ ' + NUM + r' *:', src, re.M)
    if not m:
        return None
    depth, k = 0, m.end()
    while k < len(src):
        ch = src[k]
        depth += {'[': 1, '(': 1, '{': 1, ']': -1, ')': -1, '}': -1}.get(ch, 0)
        if ch == ';' and depth == 0:
            break
        k += 1
    return m.start(), k + 2


def move_down(decl, addr, owner, dry):
    """Moves the declaration of `addr` from its crate to `owner` (a crate below it every user depends on); the old
    path re-exports it. Returns the new (crate, module) or None."""
    crate0, mod0, name, gtype, vis0 = decl[addr]
    f = DECL_FILE[addr]
    src = open(f).read()
    span = decl_span(src, name, addr)
    if span is None:
        return None
    text = src[span[0]:span[1]]
    plain = re.sub(r'b?"(?:[^"\\]|\\.)*"', '', re.sub(r'(?m)^[ \t]*///[^\n]*\n', '', text))
    words = set(re.findall(r'(?<![\w])[A-Za-z_]\w*', plain.split(':', 1)[1])) - {'in'}
    if not words <= {'u8', 'u16', 'u32', 'u64', 'i8', 'i16', 'i32', 'i64', 'f32', 'f64', 'usize', 'isize', 'GPtr',
                     'NULL', 'pub', 'static', 'crate'} and not re.search(r'=\s*in\s', plain):
        note('its type or initial value is named in its crate', addr, f'{name} ({crate0} -> {owner})')
        return None
    part = re.search(r'=\s*in\s+([\w:]+);', text)
    if part:
        # the object's path as the new home names it
        p = part.group(1).split('::')
        if len(p) == 1:
            p = [crate0.replace('-', '_')] + (mod0.split('::') if mod0 else []) + p
        elif p[0] == 'crate':
            p[0] = crate0.replace('-', '_')
        if p[0] == owner.replace('-', '_'):
            p[0] = 'crate'
        elif p[0].replace('_', '-') not in all_deps(owner):
            note('its object is not visible in the common owner', addr, f'{name} ({crate0} -> {owner})')
            return None
        text = text[:part.start(1)] + '::'.join(p) + text[part.end(1):]
    text = re.sub(r'^([ \t]*)(?:pub(?:\([^)]*\))? )?static ', r'\1pub static ', text, flags=re.M)
    home = os.path.join(crates_dir(), 'sa-core', 'src', 'rdata.rs' if RDATA[0] <= addr < RDATA[1] and not part
                        else 'shared_globals.rs') if owner == 'sa-core' else \
        (ensure_globals_module(owner) if not dry else os.path.join(crates_dir(), owner, 'src', 'globals.rs'))
    mod = module_of(home)
    if dry:
        return owner, mod
    rest = src[:span[0]] + src[span[1]:]
    rest = add_use(rest, f'{owner.replace("-", "_")}::{mod}::{name}', vis0)
    ensure_dep(crate0, owner)
    open(f, 'w').write(rest)
    hsrc = open(home).read()
    m = re.search(r'(?:sa_core|crate)::global_parts! \{\n', hsrc) if part else \
        re.search(r'(?:sa_core|crate)::globals! \{\n\s*list (\w+);\n', hsrc)
    if m:
        depth, i = 0, hsrc.index('{', m.start())
        for k in range(i, len(hsrc)):
            depth += {'{': 1, '}': -1}.get(hsrc[k], 0)
            if depth == 0:
                break
        hsrc = hsrc[:k] + text + hsrc[k:]
    elif part:
        mac = 'crate::global_parts!' if owner == 'sa-core' else 'sa_core::global_parts!'
        hsrc = hsrc.rstrip('\n') + f'\n\n{mac} {{\n{text}}}\n'
    else:
        mac = 'crate::globals!' if owner == 'sa-core' else 'sa_core::globals!'
        hsrc = hsrc.rstrip('\n') + f'\n\n{mac} {{\n    list GLOBALS;\n{text}}}\n'
        register_list(owner, mod)
    if 'GPtr' in text and 'use sa_core::mem::GPtr' not in hsrc and 'use crate::mem::GPtr' not in hsrc:
        hsrc = add_use(hsrc, 'crate::mem::GPtr' if owner == 'sa-core' else 'sa_core::mem::GPtr')
    open(home, 'w').write(hsrc)
    return owner, mod


# ---- driver --------------------------------------------------------------------------------------------------
def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--dry', action='store_true')
    ap.add_argument('--report', action='store_true')
    ap.add_argument('crates', nargs='+')
    a = ap.parse_args()
    decl = declared()
    names = gr_names()
    taken = {d[2] for d in decl.values()}
    # every crate's raw uses (ownership looks at all of them)
    uses = {}
    for crate in sorted(os.listdir(crates_dir())):
        if crate in ('sa-image', 'sa-hook', 'sa-oracle', 'sa-oracle-format', 'sa-testkit', 'sa-game'):
            continue
        for f in rs_files(crate):
            if re.match(r'//! Generated by|// Generated by', open(f).read()):
                continue
            for addr, u in scan(f).items():
                uses.setdefault(addr, {}).setdefault(crate, {})[f] = u
    changed = set()
    for addr in sorted(uses):
        per_crate = uses[addr]
        if not any(c in a.crates for c in per_crate):
            continue
        if 'sa-rwcore' in per_crate and addr not in decl:
            note('sa-rwcore reaches it (its own agent)', addr, ', '.join(sorted(per_crate)))
            continue
        mine = {c: {f: u for f, u in fs.items() if not re.search(r'/rw_object', f)} for c, fs in per_crate.items()
                if c in MOVED}
        where = ', '.join(sorted(mine))
        types = {}
        for c, fs in per_crate.items():
            for f, u in fs.items():
                for kind, t in u['uses']:
                    if t:
                        types[t] = types.get(t, 0) + 1
        rdata = False
        if addr in decl:
            crate0, mod0, name, gtype, vis0 = decl[addr]
            new = False
        else:
            if types:
                gtype = max(sorted(types), key=lambda t: types[t])
            else:
                gtype = gr_rust_type(gr_types().get(addr, ''))
                init0 = init_of(gtype, addr) if gtype else None
                if not init0 or len(init0) > 600:
                    note('type unknown (only untyped pointer uses)' if not gtype else
                         'no short literal for the image value (gta-reversed type)', addr, where)
                    continue
            rdata = RDATA[0] <= addr < RDATA[1] and ('f32' in types or 'f64' in types)
            if rdata:
                gtype = 'f64' if 'f64' in types else 'f32'
            cnames = {}
            for c, fs in per_crate.items():
                for f, u in fs.items():
                    for n in u['consts']:
                        cnames[n] = cnames.get(n, 0) + 1
            users = set(per_crate)
            if rdata:
                # the shared pool of float literals: sa-core's rdata module names each by its value
                name, owner = value_name(addr, gtype, taken), 'sa-core'
            else:
                name = max(sorted(cnames), key=lambda n: cnames[n]) if cnames else gr_rust_name(names.get(addr))
                owner = common_owner(users)
            if not name or name in taken:
                note('no name (literal uses only, no gta-reversed name)' if not name else f'name {name} taken', addr, where)
                continue
            if owner is None:
                note('no crate every user depends on', addr, f'{where} (users {", ".join(sorted(users))})')
                continue
            inside = container(decl, addr, type_size(gtype) or 4)
            if inside:
                note('inside a declared aggregate', addr, f'{where} ({inside})')
                continue
            hooks = os.path.join(crates_dir(), owner, 'src', 'hooks.rs')
            if owner != 'sa-core' and (not os.path.exists(hooks) or 'pub const GLOBALS: &[&[GlobalDesc]]' not in open(hooks).read()):
                note('owner has no hooks::GLOBALS', addr, f'{where} (owner {owner})')
                continue
            init = init_of(gtype, addr)
            if init is None:
                note(f'no literal for the image value ({gtype})', addr, where)
                continue
            crate0, new = owner, True
        # a declaration above some of its users moves down to a crate every user depends on
        if new is False and any(c != crate0 and crate0 not in all_deps(c) for c in mine):
            owner = 'sa-core' if RDATA[0] <= addr < RDATA[1] else common_owner(set(per_crate) | {crate0})
            if owner and owner != crate0 and 'sa-rwcore' not in (owner, crate0):
                moved = move_down(decl, addr, owner, a.dry)
                if moved:
                    note('moved down', addr, f'{name}: {crate0} -> {owner}')
                    crate0, mod0 = moved
                    vis0 = 'pub'
                    decl[addr] = (crate0, mod0, name, gtype, vis0)
                    changed.add(DECL_FILE[addr])
        # rewrite the files of the converted crates
        pending = {}
        ok = True
        for c, fs in mine.items():
            if new is False and c != crate0 and crate0 not in all_deps(c):
                note('declared in a crate this one does not depend on', addr, f'{c} ({name} in {crate0})')
                ok = False
                break
            if new is False and c != crate0 and (vis0 != 'pub' or not mod_public(crate0, mod0)):
                note('declared but not visible here', addr, f'{c} ({name} in {crate0}::{mod0})')
                ok = False
                break
            for f, u in fs.items():
                if new is False and c == crate0 and module_of(f) != mod0 and not vis0:
                    note('declared private in another module', addr, f'{os.path.relpath(f, ROOT)} ({name} in {mod0})')
                    ok = False
                    break
                shared = [n for n, (_, _, v) in u['consts'].items() if v and any(
                    re.search(r'\b' + n + r'\b', open(g).read()) for g in all_rs() if g != f)]
                if shared:
                    note('constant named in other files', addr, f'{os.path.relpath(f, ROOT)} ({", ".join(shared)})')
                    ok = False
                    break
                src = open(f).read()
                local, use_ = name, None
                root_ = 'crate' if c == crate0 else crate0.replace('-', '_')
                modpath = f'{root_}::{mod0}' if mod0 else root_
                imported = re.search(r'^use ' + re.escape(modpath) + r'::(?:' + name + r'|\{[^;]*\b' + name + r'\b[^;]*\});', src, re.M)
                if not imported and (re.search(r'\b(?:const|static|fn|let|let mut|mod|struct|enum|type) ' + name + r'\b', src)
                                     and name not in u['consts'] or re.search(r'^\s*use [^;]*\b' + name + r'\b[^;]*;', src, re.M)):
                    # the file has its own `name`: the global goes through its module (`rdata::ONE`)
                    q = mod0.split('::')[-1] if mod0 and not new else None
                    if q and not re.search(r'\b' + q + r'\b', re.sub(r'^\s*(?:pub(?:\([^)]*\))? )?use (?:' + re.escape(modpath) + r'|[^;]*::' + q
                                                               + r'::[^;]*);', '', strip_comments(src), flags=re.M)) \
                            and not (module_of(f) == mod0 and c == crate0):
                        local, use_ = f'{q}::{name}', modpath
                    else:
                        note('name already used in the file', addr, f'{os.path.relpath(f, ROOT)} ({name})')
                        ok = False
                        break
                elif imported:
                    use_ = ''
                out = rewrite(src, addr, u['consts'], local, gtype)
                if out is None:
                    note('indexed from (an array)', addr, os.path.relpath(f, ROOT))
                    ok = False
                    break
                pending[f] = (out, list(u['consts']), c, use_)
            if not ok:
                break
        if not ok:
            continue
        if new:
            files_of_owner = [f for f, (_, _, c, _) in pending.items() if c == crate0]
            others = [c for c in per_crate if c != crate0]
            if crate0 == 'sa-core':
                home = os.path.join(crates_dir(), 'sa-core', 'src', 'rdata.rs' if rdata else 'shared_globals.rs')
                vis = 'pub'
            elif len(files_of_owner) == 1 and not others:
                home = files_of_owner[0]
                vis = 'pub(crate)'
            else:
                home = ensure_globals_module(crate0) if not a.dry else os.path.join(crates_dir(), crate0, 'src', 'globals.rs')
                vis = 'pub'
            mod0 = module_of(home)
        if a.dry:
            changed |= set(pending)
            continue
        for f, (out, consts, c, use_) in pending.items():
            out = remove_consts(out, consts)
            out = re.sub(r'(?<![\w>!?])\(([A-Z][A-Z0-9_]*\.ptr\(\)\.addr\(\) as u32)\)(?![\s]*[.\w(\[])', r'\1', out)
            here = module_of(f) == mod0 and c == crate0
            if c != crate0 and (use_ or use_ is None):
                ensure_dep(c, crate0)
            if use_:
                out = add_use(out, use_)
            elif use_ is None and not here:
                root_ = 'crate' if c == crate0 else crate0.replace('-', '_')
                out = add_use(out, f'{root_}::{mod0 + "::" if mod0 else ""}{name}')
            if 'X87::from_f32' in out and not re.search(r'\bX87\b[^\n]*;', re.sub(r'X87::from_f32', '', out)):
                out = add_use(out, 'sa_math::x87::X87')
            open(f, 'w').write(out)
            changed.add(f)
        if new:
            decl[addr] = (crate0, mod0, name, gtype, vis)
            ALL_DECLS.append((addr, gtype, name))
            taken.add(name)
            doc = names.get(addr, '') if not rdata else ''
            if add_decl(home, name, addr, gtype, init, vis, doc):
                register_list(crate0, mod0)
    print(f'globals: {len(changed)} files {"would change" if a.dry else "changed"}')
    if a.report:
        for why, items in sorted(REPORT.items(), key=lambda x: -len(x[1])):
            print(f'{len(items):6} {why}')
            for it in (items if os.environ.get('GLOBALS_REPORT_ALL') else items[:8]):
                print('         ', it)


if __name__ == '__main__':
    main()
