#!/usr/bin/env python3
"""READ-1 (docs/arch/ADR-006-typed-game-structures.md §3.1): the field layouts of gta-reversed's classes, as the
original's compiler lays them out, in `catalog/fields.csv`.

Usage: fields.py <gta-reversed> <catalog-dir> [--check] [--crates DIR]

clang compiles gta-reversed's `StdInc.h` and every header under `source/game_sa` for the original's ABI
(`-target i686-pc-windows-msvc -fms-extensions`, `-Xclang -fdump-record-layouts-complete`), so offsets, padding,
bitfield packing and base classes are the compiler's. The C++ standard library is the host's libstdc++ (32-bit
multilib), the Windows SDK the mingw-w64 headers; third-party headers gta-reversed fetches at build time (imgui,
tracy, spdlog, ...) are stubbed: a missing header becomes an empty one (or a forward to the same name in another
letter case, as Windows' file system finds it), and `HAND_STUBS` gives the few that need content. Headers clang
rejects where MSVC accepts them get a minimal fix through a VFS overlay (`FIXES`, each with the reason); the source
tree is never changed. Headers that do not compile in this setting lose only the records that depend on them, and
the checks below say which.

Output: one row per field of every class that has a `VALIDATE_SIZE` in `catalog/layouts.csv` or is listed in
`catalog/fields-wanted.txt` (classes whose methods are ported, without a size check), and of every class those embed or
derive from (transitively; the classes the ports touch are among them): class, field (gta-reversed's
name), rust (the Rust name: no Hungarian prefix, snake case; bitfield flags in SCREAMING_SNAKE_CASE; overridden by
`catalog/field-names.csv`), offset, size, type, bits (`lo-hi` inside the byte at `offset`), array (element count),
base (the class's direct base), source (file:line). Rows of the members of an anonymous struct or union are the
class's own (C++ names them through the class). `vtable` rows mark a class's own vftable pointer.

Checks (exit 1 on any failure):
- every record size equals its `VALIDATE_SIZE` in `catalog/layouts.csv` and every `VALIDATE_OFFSET` names a field at
  that offset (records the TU does not define, such as structs local to a `.cpp`, are listed as not compiled);
- every literal offset a port reads or writes on `this` of a `#[hook(..., this = "Class")]` lands on the start of a
  field of that class (or of a nested struct / array element of it); the others are listed (not fatal: a port may
  read the middle of a field on purpose, e.g. one byte of a flag word, and the list is what the rewrite looks at).

`--check` regenerates in memory and fails when `catalog/fields.csv` differs. Work files: `target/fields/`.
"""
import csv
import io
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
WORK = ROOT / 'target' / 'fields'
CLANG = os.environ.get('SA_CLANG', 'clang++')
CXX_INC = '/usr/include/c++/16'
MINGW = Path('/usr/x86_64-w64-mingw32/include')
DEFINES = ['_CRT_SECURE_NO_WARNINGS', 'USE_GTASA_ALLOCATOR', 'FIX_BUGS', 'NOTSA_WINDOWED_MODE', 'SA_SKINNED_PEDS',
           'USE_D3D9', 'USE_DSOUND']
# source/CMakeLists.txt's include directories
INCLUDE_DIRS = """. toolsmenu game_sa game_sa/Debug game_sa/Animation game_sa/Attractors game_sa/Audio game_sa/Audio/Config
game_sa/Audio/Entities game_sa/Audio/Hardware game_sa/Audio/Loaders game_sa/Audio/Managers game_sa/Audio/Utility
game_sa/Collision game_sa/Conversations game_sa/Core game_sa/Entity game_sa/Entity/Dummy game_sa/Entity/Object
game_sa/Entity/Ped game_sa/Entity/Vehicle game_sa/Enums game_sa/Events game_sa/Frontend game_sa/Fx game_sa/Fx/Blueprints
game_sa/Fx/Blueprints/Interp game_sa/Interior game_sa/Memory game_sa/Models game_sa/Plant game_sa/Plugins
game_sa/Pipelines game_sa/Pipelines/CustomBuilding game_sa/Pipelines/CustomCarEnvMap game_sa/RenderWare
game_sa/RenderWare/rw game_sa/Scripts game_sa/Tasks game_sa/Tasks/TaskTypes game_sa/Tasks/TaskTypes/SeekEntity app
app/imgui app/platform app/platform/android app/platform/win app/platform/win/VideoPlayer app/platform/linux
app/securom oswrapper libs/imgui""".split()
HAND_STUBS = {
    'tracy/Tracy.hpp': '#pragma once\n#define ZoneScoped\n#define ZoneScopedN(...)\n#define FrameMark\n',
    'nlohmann/json.hpp': '#pragma once\nnamespace nlohmann { class json {}; }\n',
}
# (file, text, replacement, why): MSVC accepts these, clang does not; without the fix the records using them fail
FIXES = [
    ('game_sa/Core/PtrListDoubleLink.h', 'using Base::CPtrList;', 'using Base::Base;',
     "clang rejects the inheriting-constructor spelling through the injected class name of a dependent base"),
]
# headers the TU leaves out: (file, why)
SKIP_HEADERS = [
    ('game_sa/Tasks/Allocators/PedGroupDefaultTaskAllocators.h',
     'a stale fragment nothing includes (`namespace ... { Get() };` without a body): it leaves its namespace open'),
]
HUNGARIAN = re.compile(r'^(?:n|p|pp|f|b|a|ac|an|ap|af|ab|aw|sz|vec|uc|us|ul|ui|i|l|w|dw|by|s|h|e|u|c|o|psz|pfn|fn|'
                       r'st|v|rw|q|t|x|m|k|col|str|mat|fl|ar|anim|clr|ptr)(?=[A-Z])')
RUST_KEYWORDS = {'type', 'move', 'ref', 'match', 'static', 'struct', 'enum', 'fn', 'loop', 'use', 'mod', 'mut', 'self',
                 'super', 'crate', 'impl', 'trait', 'where', 'while', 'for', 'in', 'if', 'else', 'let', 'const',
                 'return', 'break', 'continue', 'as', 'box', 'dyn', 'extern', 'pub', 'unsafe', 'yield', 'async',
                 'await', 'abstract', 'final', 'override', 'virtual', 'do', 'macro', 'priv', 'typeof', 'unsized',
                 'become', 'try', 'gen'}
HEADER = ['class', 'field', 'rust', 'offset', 'size', 'type', 'bits', 'array', 'base', 'source']


# ---- compiling --------------------------------------------------------------------------------------------------
def tu_text(src):
    """`StdInc.h`, then every header under game_sa (each once, `#pragma once`), in a fixed order."""
    # dsound.h needs the multimedia types the lean Windows headers leave out (MSVC's SDK pulls them in)
    lines = ['#include "app/platform/win/winincl.h"', '#include <mmsystem.h>', '#include <mmreg.h>',
             '#include "StdInc.h"']
    for p in sorted((src / 'game_sa').rglob('*.h')):
        rel = p.relative_to(src).as_posix()
        if '/Debug' in rel or 'toolsmenu' in rel or rel in {f for f, _ in SKIP_HEADERS}:
            continue
        lines.append(f'#include "{rel}"')
    return '\n'.join(lines) + '\n'


def overlay(src):
    """A clang VFS overlay replacing the files of FIXES with fixed copies in WORK/overlay."""
    roots = []
    for rel, old, new, _why in FIXES:
        text = (src / rel).read_text(errors='replace')
        if old not in text:
            sys.exit(f'fields: fix for {rel} no longer applies (gta-reversed changed): {old!r}')
        out = WORK / 'overlay' / rel
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(text.replace(old, new))
        roots.append({'name': str(src / rel), 'external': str(out)})
    yaml = WORK / 'overlay.yaml'
    entries = ',\n'.join(f'    {{"type": "file", "name": "{r["name"]}", "external-contents": "{r["external"]}"}}'
                         for r in roots)
    yaml.write_text('{"version": 0, "case-sensitive": "true", "roots": [\n' + entries + '\n]}\n')
    return yaml


def clang_cmd(src, stubs, yaml, tu):
    cmd = [CLANG, '-target', 'i686-pc-windows-msvc', '-fms-extensions', '-fgnuc-version=16', '-std=c++23',
           '-fsyntax-only', '-ferror-limit=0', '-w', '-Xclang', '-fno-access-control', '-nostdinc', '-nostdinc++', '-ivfsoverlay', str(yaml),
           '-isystem', str(stubs), '-isystem', CXX_INC, '-isystem', f'{CXX_INC}/x86_64-pc-linux-gnu/32',
           '-isystem', f'{CXX_INC}/backward', '-isystem', clang_resource_include(), '-isystem', '/usr/include',
           '-idirafter', str(MINGW)]
    for d in INCLUDE_DIRS:
        cmd += ['-I', str(src / d)]
    cmd += [f'-D{d}' for d in DEFINES]
    cmd += ['-Xclang', '-fdump-record-layouts-complete', str(tu)]
    return cmd


def clang_resource_include():
    out = subprocess.run([CLANG, '-print-resource-dir'], capture_output=True, text=True, check=True).stdout.strip()
    return out + '/include'


def case_index(dirs):
    idx = {}
    for d in dirs:
        for root, _, files in os.walk(d):
            for f in files:
                rel = os.path.relpath(os.path.join(root, f), d)
                idx.setdefault(rel.lower(), (d, rel))
    return idx


def compile_layouts(src):
    """Runs clang until no header is missing (stubbing each); returns (dump text, diagnostics, stubbed headers)."""
    WORK.mkdir(parents=True, exist_ok=True)
    stubs = WORK / 'stubs'
    shutil.rmtree(stubs, ignore_errors=True)
    for name, text in HAND_STUBS.items():
        p = stubs / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    yaml = overlay(src)
    tu = WORK / 'tu.cpp'
    tu.write_text(tu_text(src))
    idx = case_index([src / 'game_sa', src, MINGW])
    stubbed = []
    for _ in range(400):
        r = subprocess.run(clang_cmd(src, stubs, yaml, tu), capture_output=True, text=True)
        m = re.search(r"fatal error: '([^']+)' file not found", r.stderr)
        if not m:
            (WORK / 'dump.txt').write_text(r.stdout)
            return r.stdout, r.stderr, stubbed
        name = m.group(1)
        p = stubs / name
        p.parent.mkdir(parents=True, exist_ok=True)
        hit = idx.get(name.lower())
        if hit and os.path.basename(hit[1]) != os.path.basename(name):
            p.write_text(f'#pragma once\n#include "{os.path.join(hit[0], hit[1])}"\n')
            stubbed.append(f'{name} -> {hit[1]}')
        else:
            p.write_text('#pragma once\n')
            stubbed.append(name)
    sys.exit('fields: too many missing headers')


# ---- the record dump --------------------------------------------------------------------------------------------
LINE = re.compile(r'^\s*(\d+)(?::(\d+)-(\d+))? \| (\s*)(.*?)\s*$')
SIZE = re.compile(r'\[sizeof=(\d+), (?:dsize=\d+, )?align=(\d+)')


def norm(name):
    """A record's name without `class` / `struct` keywords and spaces (template arguments included)."""
    name = re.sub(r'\b(?:class|struct|union|enum)\s+', '', name)
    return re.sub(r'\s+', '', name)


def parse_dump(text):
    """{name: {size, align, members: [(depth, off, bits, text)]}}, first definition of each name."""
    recs = {}
    for block in text.split('*** Dumping AST Record Layout')[1:]:
        lines = block.strip('\n').split('\n')
        head = LINE.match(lines[0])
        if not head:
            continue
        name = norm(head.group(5))
        size = align = None
        members = []
        for ln in lines[1:]:
            m = SIZE.search(ln)
            if m:
                size, align = int(m.group(1)), int(m.group(2))
                break
            m = LINE.match(ln)
            if not m:
                continue
            depth = len(m.group(4)) // 2
            bits = (int(m.group(2)), int(m.group(3))) if m.group(2) is not None else None
            members.append((depth, int(m.group(1)), bits, m.group(5)))
        if size is not None and name not in recs:
            recs[name] = {'size': size, 'align': align, 'members': members}
    return recs


ANON = re.compile(r'\(anonymous( union| struct)?( at [^)]*)?\)')


def split_member(t):
    """`type name` → (type, name); special lines → (kind, name)."""
    if t.endswith('(primary base)') or t.endswith('(base)') or t.endswith('(virtual base)'):
        return 'base', norm(t.rsplit(' (', 1)[0])
    m = re.match(r'^\((.*) (vftable|vbtable|vfptr|vbptr) pointer\)$', t)
    if m:
        return 'vtable', norm(m.group(1))
    if 'anonymous' in t and not re.search(r'\)\s*\w+$', t):
        return 'anon', t
    m = re.match(r'^(.*?)\s*(\w+)$', t)
    if not m or not m.group(1) or m.group(1).endswith('::'):
        return 'unnamed', t
    return m.group(1), m.group(2)


def own_fields(rec):
    """The record's own members: depth-1 lines and the members of anonymous structs / unions (flattened, as C++
    names them through the class). The members of a named field of an unnamed struct type (`struct { ... }
    vehicleFlags;`) follow that field as `vehicleFlags.member`.

    Returns (bases, fields) with fields = [(name, type, offset, bits)] and `vtable` for an own vftable pointer."""
    bases, out = [], []
    stack = []  # (depth, transparent, name prefix) of the enclosing members
    for depth, off, bits, text in rec['members']:
        while stack and stack[-1][0] >= depth:
            stack.pop()
        transparent = all(t for _, t, _ in stack)
        prefix = stack[-1][2] if stack else ''
        kind, name = split_member(text)
        if depth == 1 or (transparent and stack):
            if kind == 'base':
                if depth == 1:
                    bases.append(name)
                stack.append((depth, False, ''))
                continue
            if kind == 'vtable':
                if depth == 1:
                    out.append(('vtable', 'void *', off, None))
                stack.append((depth, False, ''))
                continue
            if kind == 'anon':
                stack.append((depth, True, prefix))
                continue
            if kind == 'unnamed':
                stack.append((depth, False, ''))
                continue
            if '(unnamed' in kind:
                out.append((prefix + name, 'struct (unnamed)', off, bits))
                stack.append((depth, True, prefix + name + '.'))
                continue
            out.append((prefix + name, kind, off, bits))
        stack.append((depth, False, ''))
    return bases, out


# ---- sizes of field types ---------------------------------------------------------------------------------------
PRIM = {'char': 1, 'signed char': 1, 'unsigned char': 1, '_Bool': 1, 'bool': 1, 'short': 2, 'unsigned short': 2,
        'int': 4, 'unsigned int': 4, 'long': 4, 'unsigned long': 4, 'float': 4, 'double': 8, 'long long': 8,
        'unsigned long long': 8, 'wchar_t': 2, 'int8': 1, 'uint8': 1, 'int16': 2, 'uint16': 2, 'int32': 4,
        'uint32': 4, 'int64': 8, 'uint64': 8, 'bool8': 1, 'bool16': 2, 'bool32': 4, 'RwReal': 4, 'RwInt32': 4,
        'RwUInt32': 4, 'RwInt16': 2, 'RwUInt16': 2, 'RwInt8': 1, 'RwUInt8': 1, 'RwBool': 4, 'RwChar': 1,
        'int8_t': 1, 'uint8_t': 1, 'int16_t': 2, 'uint16_t': 2, 'int32_t': 4, 'uint32_t': 4, 'int64_t': 8,
        'uint64_t': 8, 'size_t': 4, 'DWORD': 4, 'BYTE': 1, 'WORD': 2, 'BOOL': 4, 'HANDLE': 4, 'GxtChar': 1,
        'char16_t': 2, 'char8_t': 1}


def type_size(t, recs, probes):
    t = t.strip()
    m = re.match(r'^(.*)\[(\d+)\]$', t)
    if m:
        s = type_size(m.group(1), recs, probes)
        return None if s is None else s * int(m.group(2))
    if t.endswith('*') or t.endswith('&'):
        return 4
    base = re.sub(r'^(?:const|volatile)\s+', '', t)
    if base in PRIM:
        return PRIM[base]
    n = norm(base)
    if n in recs:
        return recs[n]['size']
    return probes.get(n)


def array_of(t):
    """(element type, count) of `T[N]` and of `std::array<T, N>`, else (None, None)."""
    m = re.match(r'^(.*)\[(\d+)\]$', t.strip()) or re.match(r'^(?:struct\s+)?std::array<(.*),\s*(\d+)>$', t.strip())
    return (m.group(1).strip(), int(m.group(2))) if m else (None, None)


def probe_sizes(src, stubs_ready, fields):
    """Sizes of the field types the dump does not lay out (enums, typedefs, nested and unnamed types): a wrapper
    struct around `decltype(Class::field)` per field, in a second TU."""
    if not fields:
        return {}
    tu = WORK / 'probe.cpp'
    body = [tu_text(src)]
    for i, (c, f) in enumerate(fields):
        body.append(f'using __fields_type_{i} = decltype({c}::{f}); struct __fields_probe_{i} {{ __fields_type_{i} v; }};'
                    f' static_assert(sizeof(__fields_probe_{i}) > 0);')
    tu.write_text('\n'.join(body) + '\n')
    yaml = WORK / 'overlay.yaml'
    r = subprocess.run(clang_cmd(src, stubs_ready, yaml, tu), capture_output=True, text=True)
    (WORK / 'probe.log').write_text(r.stderr)
    out = {}
    for name, rec in parse_dump(r.stdout).items():
        m = re.match(r'^__fields_probe_(\d+)$', name)
        if m:
            out[fields[int(m.group(1))]] = rec['size']
    return out


# ---- names ------------------------------------------------------------------------------------------------------
def snake(s):
    s = re.sub(r'([A-Z]+)([A-Z][a-z])', r'\1_\2', s)
    s = re.sub(r'([a-z0-9])([A-Z])', r'\1_\2', s)
    return re.sub(r'_+', '_', s).strip('_').lower()


def rust_field_name(name, flag=False):
    name = name.rsplit('.', 1)[-1]
    if name == 'vtable':
        return 'vtable'
    n = name[2:] if name.startswith('m_') else name
    n = HUNGARIAN.sub('', n)
    if flag and n[:1] == 'b' and n[1:2].isupper():
        n = n[1:]
    s = snake(n) or snake(name)
    if s[0].isdigit():
        s = 'f' + s
    if flag:
        return s.upper()
    return s + '_' if s in RUST_KEYWORDS else s


def rust_class_name(name):
    """`CPlayerInfo` → `PlayerInfo`, `CAEAudioEntity` → `AeAudioEntity`, `tPickupMessage` → `PickupMessage`."""
    if not re.fullmatch(r'\w+', name):
        return ''
    n = re.sub(r'^[Ct](?=[A-Z])', '', name)
    n = re.sub(r'([A-Z])([A-Z]+)(?=[A-Z][a-z]|\d|$)', lambda m: m.group(1) + m.group(2).lower(), n)
    return n[:1].upper() + n[1:]


def load_overrides(cat):
    p = cat / 'field-names.csv'
    out = {}
    if p.exists():
        with open(p, newline='') as f:
            for row in csv.DictReader(r for r in f if not r.startswith('#')):
                out[(row['class'], row['field'])] = row
    return out


# ---- source locations -------------------------------------------------------------------------------------------
CLASS_DEF = re.compile(r'^\s*(?:template\s*<[^>]*>\s*)?(?:class|struct|union)\s+(?:alignas\([^)]*\)\s+)?'
                       r'(?:__declspec\([^)]*\)\s+)?(?:PLUGIN_API\s+)?(\w+)\s*(?:final\s*)?(?::[^;{]*)?(\{.*)?$')


def source_index(src):
    """{class: (path, line, lines)} of the first definition of each class in gta-reversed's headers."""
    idx = {}
    for p in sorted(src.rglob('*')):
        if p.suffix not in ('.h', '.hpp'):
            continue
        lines = p.read_text(errors='replace').split('\n')
        rel = 'source/' + p.relative_to(src).as_posix()
        for i, ln in enumerate(lines):
            m = CLASS_DEF.match(ln)
            if m and not ln.rstrip().endswith(';'):
                idx.setdefault(m.group(1), (rel, i + 1, lines))
    return idx


def field_line(idx, cls, field):
    hit = idx.get(re.sub(r'<.*', '', cls))
    if not hit:
        return ''
    rel, start, lines = hit
    if field == 'vtable':
        return f'{rel}:{start}'
    pat = re.compile(r'\b' + re.escape(field) + r'\b\s*(?:\[|:|;|=|\{|,|\))')
    for i in range(start, min(len(lines), start + 1500)):
        if pat.search(lines[i]):
            return f'{rel}:{i + 1}'
    return f'{rel}:{start}'


# ---- the catalogue ----------------------------------------------------------------------------------------------
def selected(recs, layouts, wanted=()):
    """Classes with a VALIDATE_SIZE and the ports' classes of `catalog/fields-wanted.txt`, then what they embed or
    derive from (records only, transitively)."""
    want = [norm(r['type']) for r in layouts if r['kind'] == 'size' and norm(r['type']) in recs]
    want += [c for c in wanted if c in recs]
    seen, out = set(), []
    while want:
        n = want.pop()
        if n in seen or n not in recs or 'anonymous' in n or n.startswith('std::') or n.startswith('__'):
            continue
        seen.add(n)
        out.append(n)
        bases, fields = own_fields(recs[n])
        want += bases
        for _, t, _, _ in fields:
            el, _ = array_of(t)
            t = el or t
            if not t.endswith('*'):
                want.append(norm(t))
    return sorted(out)


def build(src, cat):
    text, diag, stubbed = compile_layouts(src)
    recs = parse_dump(text)
    layouts = list(csv.DictReader(open(cat / 'layouts.csv', newline='')))
    wanted = []
    if (cat / 'fields-wanted.txt').exists():
        wanted = [x.strip() for x in open(cat / 'fields-wanted.txt') if x.strip() and not x.startswith('#')]
    classes = selected(recs, layouts, wanted)
    unknown = []
    for c in classes:
        for name, t, _, bits in own_fields(recs[c])[1]:
            if type_size(t, recs, {}) is None and 'anonymous' not in c:
                unknown.append((c, name))
    probes = probe_sizes(src, WORK / 'stubs', unknown)
    over = load_overrides(cat)
    idx = source_index(src)
    rows = []
    for c in classes:
        bases, fields = own_fields(recs[c])
        base = bases[0] if bases else ''
        o = over.get((c, ''), {})
        rows.append({'class': c, 'field': '', 'rust': o.get('rust') or rust_class_name(c), 'offset': '0x0',
                     'size': recs[c]['size'], 'type': 'class', 'bits': '', 'array': '', 'base': base,
                     'source': field_line(idx, c, 'vtable')})
        for name, t, off, bits in fields:
            el, n = array_of(t)
            size = probes.get((c, name)) or type_size(t, recs, {})
            if size is None and bits is not None:
                size = type_size(t, recs, {}) or PRIM.get(t)
            o = over.get((c, name), {})
            rust = o.get('rust') or rust_field_name(name, flag=bits is not None and bits[0] == bits[1])
            rows.append({'class': c, 'field': name, 'rust': rust, 'offset': f'{off:#x}',
                         'size': '' if size is None else size, 'type': re.sub(r'\s+', ' ', t),
                         'bits': f'{bits[0]}-{bits[1]}' if bits else '', 'array': n or '', 'base': base,
                         'source': field_line(idx, c, name)})
    return recs, rows, layouts, diag, stubbed


def render(rows):
    buf = io.StringIO()
    w = csv.DictWriter(buf, HEADER, lineterminator='\n')
    w.writeheader()
    w.writerows(rows)
    return buf.getvalue()


# ---- checks -----------------------------------------------------------------------------------------------------
def flat_offsets(recs, cls, base_off=0, depth=0):
    """Every offset a field of `cls` starts at: own fields, bases, nested struct members, array elements."""
    out = set()
    rec = recs.get(cls)
    if rec is None or depth > 12:
        return out
    bases, fields = own_fields(rec)
    for line_depth, off, _bits, text in rec['members']:
        if line_depth == 1:
            kind, name = split_member(text)
            if kind == 'base':
                out |= flat_offsets(recs, name, base_off + off, depth + 1)
    for _name, t, off, _bits in fields:
        out.add(base_off + off)
        el, n = array_of(t)
        inner = norm(el or t)
        esz = type_size(el, recs, {}) if el else None
        reps = range(n) if (n and esz) else [0]
        for i in reps:
            o = base_off + off + i * (esz or 0)
            out.add(o)
            if not (el or t).strip().endswith('*') and inner in recs:
                out |= flat_offsets(recs, inner, o, depth + 1)
    return out


TYPEDEFS = {'int32': 'int', 'uint32': 'unsignedint', 'int16': 'short', 'uint16': 'unsignedshort', 'int8': 'signedchar',
            'uint8': 'unsignedchar'}


def record_name(recs, name):
    """The dump's name of a layouts.csv type: typedefs in template arguments resolved, default arguments added."""
    n = norm(name)
    if n in recs or '<' not in n:
        return n
    n = re.sub(r'\b(\w+)\b', lambda m: TYPEDEFS.get(m.group(1), m.group(1)), n)
    if n in recs:
        return n
    hits = sorted(k for k in recs if k.startswith(n[:-1] + ','))
    return hits[0] if hits else n


def check_layouts(recs, layouts):
    bad, compared, missing = [], 0, []
    for r in layouts:
        n = record_name(recs, r['type'])
        try:
            v = int(r['value'], 16)
        except ValueError:
            continue
        if n not in recs:
            missing.append(r['type'])
            continue
        if r['kind'] == 'size':
            compared += 1
            if recs[n]['size'] != v:
                bad.append(f"size {r['type']}: clang {recs[n]['size']:#x}, VALIDATE_SIZE {v:#x} ({r['file']}:{r['line']})")
        else:
            compared += 1
            fields = {name: off for name, _t, off, _b in own_fields(recs[n])[1]}
            member = r['member']
            if member in fields:
                if fields[member] != v:
                    bad.append(f"offset {r['type']}::{member}: clang {fields[member]:#x}, VALIDATE_OFFSET {v:#x}")
            elif v not in flat_offsets(recs, n):
                bad.append(f"offset {r['type']}::{member}: no field at {v:#x}")
    return compared, bad, sorted(set(missing))


HOOK_THIS = re.compile(r'#\[hook\((?:[^\]]|\][^\n])*?this\s*=\s*"([^"]+)"(?:[^\]]|\][^\n])*?\)\]\s*'
                       r'(?:#\[[^\]]*\]\s*)*pub\s+fn\s+(\w+)\s*\(\s*(\w+)\s*:', re.S)
RAW = re.compile(r'\b(?:rd|wr|at|rdp|rdf|rd32|wr32|ldx|rd8)\s*(?:::<[^>]*(?:<[^>]*>)?[^>]*>)?\s*\(\s*(\w+)\s*,\s*'
                 r'(0x[0-9A-Fa-f_]+|\d+)\s*[,)]')


def check_port_offsets(recs, crates):
    """(checked, [(file, fn, class, offset)] not on a field start)."""
    checked, off_field = 0, []
    cache = {}
    for p in sorted(Path(crates).rglob('*.rs')):
        text = p.read_text(errors='replace')
        for m in HOOK_THIS.finditer(text):
            cls, fname, this = m.group(1), m.group(2), m.group(3)
            n = norm(cls)
            if n not in recs:
                continue
            body_start = text.find('{', m.end())
            depth, i = 0, body_start
            while i < len(text):
                if text[i] == '{':
                    depth += 1
                elif text[i] == '}':
                    depth -= 1
                    if depth == 0:
                        break
                i += 1
            body = text[body_start:i]
            starts = cache.setdefault(n, flat_offsets(recs, n))
            for a in RAW.finditer(body):
                if a.group(1) != this:
                    continue
                off = int(a.group(2).replace('_', ''), 0)
                checked += 1
                if off not in starts:
                    off_field.append((p.relative_to(ROOT).as_posix(), fname, cls, off))
    return checked, off_field


def main():
    args = [a for a in sys.argv[1:] if not a.startswith('--')]
    check = '--check' in sys.argv
    crates = ROOT / 'crates'
    if '--crates' in sys.argv:
        crates = Path(sys.argv[sys.argv.index('--crates') + 1])
        args = [a for a in args if a != str(crates)]
    src, cat = Path(args[0]) / 'source', Path(args[1])
    recs, rows, layouts, diag, stubbed = build(src, cat)
    (WORK / 'clang.log').write_text(diag)
    out = render(rows)
    fails = 0
    compared, bad, missing = check_layouts(recs, layouts)
    for b in bad:
        print('FAIL', b)
    fails += len(bad)
    checked, off_field = check_port_offsets(recs, crates)
    with open(WORK / 'offsets-off-field.txt', 'w') as f:
        for path, fn, cls, off in off_field:
            f.write(f'{path} {fn} {cls} {off:#x}\n')
    classes = sum(1 for r in rows if not r['field'])
    print(f'fields: {len(recs)} records laid out, {classes} classes and {len(rows) - classes} fields in fields.csv; '
          f'{len(stubbed)} headers stubbed, {diag.count("error:")} clang errors (target/fields/clang.log)')
    print(f'fields: layouts.csv: {compared} sizes/offsets compared, {len(bad)} differ, {len(missing)} types not '
          f'compiled (local to a .cpp or a template spelling): {", ".join(missing[:12])}{" ..." if len(missing) > 12 else ""}')
    print(f'fields: ports: {checked} literal offsets on `this` of a typed hook, {len(off_field)} not on a field start '
          f'(target/fields/offsets-off-field.txt)')
    target = cat / 'fields.csv'
    if check:
        if not target.exists() or target.read_text() != out:
            print('FAIL fields.csv differs from what fields.py generates (run tools/catalog/fields.py)')
            fails += 1
    else:
        target.write_text(out)
    sys.exit(1 if fails else 0)


if __name__ == '__main__':
    main()
