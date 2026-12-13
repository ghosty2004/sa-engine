#!/usr/bin/env python3
"""READ-1 (docs/arch/ADR-006-typed-game-structures.md §6): the same machine code before and after a move to typed views.

Usage: python3 -I tools/verify/codegen_same.py [--base REV] [--keep] [--map FILE] FILE...

FILE: the moved source files (`crates/sa-ped/src/wanted.rs`, ...). For the base revision (default: `git merge-base
HEAD master`, unpacked with `git archive` into `target/codegen/base`) and for the working tree, every crate that
holds one of the files is built as phase A runs it (release, `i686-pc-windows-gnu`, feature `in-process`, one codegen
unit) with `--emit asm`; then every function of each file's module (ports, helpers, closures, the `#[hook]` shims)
is compared instruction by instruction (a method of a view, `Wanted::x_port`, against the free function `x` it
was or the method it already was, `--map` lines `NEW OLD` for other renames), after renaming local labels and
dropping symbol hashes. A function that only exists on one side is listed, as is every function whose instructions
differ (with a short diff).

Output: one line per file and a summary; `target/codegen/report.txt` has the diffs. Exit 1 when a function differs
or disappeared (a difference the rewrite meant must be explained in the hand-back). Builds use CARGO_BUILD_JOBS
(default 2) and their own target directories under `target/codegen` (`--keep` keeps them; they are large).
"""
import difflib
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'target' / 'codegen'
TARGET = 'i686-pc-windows-gnu'


def run(cmd, **kw):
    r = subprocess.run(cmd, capture_output=True, text=True, **kw)
    if r.returncode != 0:
        sys.exit(f'codegen_same: {" ".join(map(str, cmd))} failed:\n{r.stderr[-3000:]}')
    return r.stdout


def unpack_base(rev):
    dst = OUT / 'base'
    if (dst / '.codegen-rev').exists() and (dst / '.codegen-rev').read_text() == rev:
        return dst
    shutil.rmtree(dst, ignore_errors=True)
    dst.mkdir(parents=True)
    archive = subprocess.Popen(['git', '-C', str(ROOT), 'archive', '--format=tar', rev], stdout=subprocess.PIPE)
    subprocess.run(['tar', '-x', '-C', str(dst)], stdin=archive.stdout, check=True)
    archive.wait()
    (dst / '.codegen-rev').write_text(rev)
    return dst


def crate_of(path):
    parts = Path(path).parts
    return parts[parts.index('crates') + 1]


def module_path(path):
    """`crates/sa-world/src/world/cworld.rs` → ['sa_world', 'world', 'cworld']."""
    parts = Path(path).parts
    crate = parts[parts.index('crates') + 1].replace('-', '_')
    rel = list(parts[parts.index('src') + 1:])
    rel[-1] = rel[-1][:-3]
    if rel[-1] in ('lib', 'mod'):
        rel = rel[:-1]
    return [crate] + rel


def emit_asm(tree, crate, target_dir):
    env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir), CARGO_BUILD_JOBS=os.environ.get('CARGO_BUILD_JOBS', '2'))
    run(['cargo', 'rustc', '--offline', '--release', '--target', TARGET, '-p', crate, '--features', 'in-process', '--',
         '--emit', 'asm', '-C', 'codegen-units=1', '-C', 'llvm-args=-x86-asm-syntax=intel'], cwd=tree, env=env)
    deps = Path(target_dir) / TARGET / 'release' / 'deps'
    files = sorted(deps.glob(crate.replace('-', '_') + '-*.s'), key=lambda p: p.stat().st_mtime)
    if not files:
        sys.exit(f'codegen_same: no assembly for {crate} in {deps}')
    return files[-1].read_text()


SYM = re.compile(r'^(_*(?:ZN[\w$.]+E|R[\w$.]+)):\s*$')
HASH = re.compile(r'17h[0-9a-f]{16}E')
# v0 mangling: the crate disambiguator differs between two builds of different sources
DISAMBIGUATOR = re.compile(r'Cs[0-9A-Za-z]+_')


def norm_sym(s):
    return DISAMBIGUATOR.sub('C', HASH.sub('E', s))


def segments(sym):
    """The identifiers of a mangled Rust symbol, in order (legacy `_ZN6sa_ped6wanted5reset17h...E` or v0
    `_RNvNtC6sa_ped6wanted5reset`): every length-prefixed identifier."""
    s = DISAMBIGUATOR.sub('C', sym)
    # an inherent impl's disambiguator (`Ms7_N...`, the module's eighth impl block) is no identifier
    s = re.sub(r'(?<=M)s[0-9A-Za-z]*_(?=N)', '', s)
    out, i, end = [], 0, 0
    while i < len(s):
        # a length prefix starts after a non-digit or right after an identifier (`6image212convert_rows`)
        if s[i].isdigit() and (i == 0 or i == end or not s[i - 1].isdigit()):
            j = i
            while j < len(s) and s[j].isdigit():
                j += 1
            n = int(s[i:j])
            if j < len(s) and s[j] == '_' and j + 1 < len(s) and (s[j + 1].isdigit() or s[j + 1] == '_'):
                j += 1
            if n and j + n <= len(s) and (s[j].isalpha() or s[j] == '_'):
                out.append(s[j:j + n])
                i = end = j + n
                continue
        i += 1
    return [x for x in out if not re.fullmatch(r'h[0-9a-f]{16}', x)]


def functions(asm):
    """{normalised symbol: [instructions]} of every Rust function in an assembly listing."""
    out, cur, body = {}, None, []
    for line in asm.split('\n'):
        m = SYM.match(line)
        if m:
            if cur:
                out[cur] = body
            cur, body = norm_sym(m.group(1)), []
            continue
        if cur is None:
            continue
        s = line.strip()
        if s.startswith('.Lfunc_end') or s.startswith('.seh_endproc'):
            out[cur] = body
            cur, body = None, []
            continue
        if not s or s.startswith('#') or (s.startswith('.') and not s.endswith(':')):
            continue
        body.append(s.split('#')[0].rstrip())
    if cur:
        out[cur] = body
    return out


MANGLED = re.compile(r'_*(?:ZN[\w$.]+?17h[0-9a-f]{16}E|ZN[\w$.]+E)|_+R[A-Za-z][0-9A-Za-z_]*')


def rename_calls(body, rename):
    """`body` with every Rust symbol it names written as `rename(display path)`."""
    return [MANGLED.sub(lambda m: rename(display(m.group(0))), i) for i in body]


def normalise(body):
    labels = {}

    def lab(m):
        return labels.setdefault(m.group(0), f'.L{len(labels)}')
    return [norm_sym(re.sub(r'\.?L(?:BB|tmp|CPI|JTI|func|_anon|exception)[\w.]*|\.L\w+|L__unnamed_\d+|GCC_except_table\d+', lab, i)) for i in body]


MEM = re.compile(r'(byte|word|dword|qword|xmmword|tbyte) ptr (?:\w+:)?\[([^\]]*)\]')
CALL = re.compile(r'^call\s+(.*)$')


def accesses(body):
    """The function's game-memory accesses and calls, register allocation and stack slots aside: a sorted list of
    (width, displacement) of every memory operand not based on ESP/EBP, and the call targets."""
    out = []
    for ins in body:
        for width, addr in MEM.findall(ins):
            if re.search(r'\b(esp|ebp)\b', addr):
                continue
            disp = re.findall(r'(?<![\w.])[-+]?\s*\d+(?![\w.])', addr)
            out.append(f'{width}:{"".join(disp).replace(" ", "") or "0"}')
        m = CALL.match(ins)
        if m:
            target = m.group(1)
            out.append('call:' + ('indirect' if re.match(r'^(e[a-z]x|e[sd]i|dword)', target) else target))
    return sorted(out)


IMPL = re.compile(r'^_\$LT\$impl\$u20\$(?:[\w$]*\.\.)*(\w+?)\$GT\$$')


def snake(name):
    return re.sub(r'(?<!^)(?=[A-Z])', '_', name).lower()


def display(sym):
    """A symbol's path, an inherent impl's segment (`<impl sa_ped::views::Wanted>`) shown as the view's name."""
    return '::'.join(IMPL.sub(r'\1', s) for s in segments(sym))


def as_before(name, views):
    """A method's names as the free function it was before the move to methods (ADR-006 §3.2): `Wanted::x_port`
    is `x`, the hook's generated items `__sa_hook_shim_wanted_x` / `HOOK_WANTED_X` lose the view's name."""
    parts = name.split('::')
    out = []
    for i, p in enumerate(parts):
        if p in views and i + 1 < len(parts) and parts[i + 1].endswith('_port'):
            continue
        if i and parts[i - 1] in views and p.endswith('_port'):
            p = p[:-len('_port')]
        p = strip_view(p, views)
        out.append(p)
    return '::'.join(out)


def strip_view(p, views):
    for v in sorted(views, key=len, reverse=True):
        for pre in ('__sa_hook_', '__SA_HOOK_', 'HOOK_'):
            k = snake(v) if pre.islower() else snake(v).upper()
            if p.startswith(pre) and f'_{k}_' in p[len(pre) - 1:]:
                j = p.index(f'_{k}_', len(pre) - 1)
                return p[:j] + p[j + len(k) + 1:]
    return p


def in_module(sym, mod):
    seg = segments(sym)
    # trait impls (`<T as Trait>::f`) appear as `_$LT$...`; keep plain paths and the closures under them
    return seg[:len(mod)] == mod


def main():
    args = sys.argv[1:]
    base = None
    if '--base' in args:
        base = args[args.index('--base') + 1]
        del args[args.index('--base'):args.index('--base') + 2]
    keep = '--keep' in args
    renames = {}
    if '--map' in args:
        # lines `NEW OLD`: a function's path after (view impls shown as the view) and the path it had before
        for line in Path(args[args.index('--map') + 1]).read_text().splitlines():
            if line.strip() and not line.startswith('#'):
                n, o = line.split()
                renames[n] = o
        del args[args.index('--map'):args.index('--map') + 2]
    files = [a for a in args if not a.startswith('--')]
    if not files:
        sys.exit(__doc__)
    if base is None:
        base = run(['git', '-C', str(ROOT), 'merge-base', 'HEAD', 'master']).strip()
    OUT.mkdir(parents=True, exist_ok=True)
    base_tree = unpack_base(base)
    crates = sorted({crate_of(f) for f in files})
    before, after = {}, {}
    for c in crates:
        print(f'codegen_same: building {c} at {base[:8]} and in the working tree ...', flush=True)
        before.update(functions(emit_asm(base_tree, c, OUT / 'base-target')))
        after.update(functions(emit_asm(ROOT, c, OUT / 'head-target')))
    report, bad, total = [], 0, 0
    for f in files:
        mod = module_path(f)
        b = {display(s): v for s, v in before.items() if in_module(s, mod)}
        a = {display(s): v for s, v in after.items() if in_module(s, mod)}
        # a v0 symbol of an inherent impl names the view's path (`...::views::Wanted::x`), a legacy one `<impl ...>`
        views = {x for s in a for x in s.split('::') if x[:1].isupper() and not x.isupper()}
        # methods that were already on views at the base get the same names on both sides
        base_views = {x for s in b for x in s.split('::') if x[:1].isupper() and not x.isupper()}

        def rename(s):
            s = re.sub(r'::views::(?=[A-Z])', '::', s)
            return renames[s] if s in renames else as_before(s, views)

        def rename_base(s):
            return as_before(re.sub(r'::views::(?=[A-Z])', '::', s), base_views)
        a = {rename(s): rename_calls(v, rename) for s, v in a.items()}
        b = {rename_base(s): rename_calls(v, rename_base) for s, v in b.items()}
        same = diff = regs = 0
        for s in sorted(set(b) | set(a)):
            name = s
            if s not in a:
                report.append(f'{f}: {name} only before (inlined or removed)')
                bad += 1
                continue
            if s not in b:
                report.append(f'{f}: {name} only after')
                continue
            nb, na = normalise(b[s]), normalise(a[s])
            if nb == na:
                same += 1
                continue
            d = list(difflib.unified_diff(nb, na, 'before', 'after', lineterm='', n=1))
            if accesses(nb) == accesses(na):
                regs += 1
                report.append(f'{f}: {name}: same memory accesses and calls, register allocation or scheduling '
                              f'differs ({len(nb)} → {len(na)} instructions)\n  ' + '\n  '.join(d[:40]))
            else:
                diff += 1
                bad += 1
                ab, aa = accesses(nb), accesses(na)
                gone = sorted(set(ab) - set(aa))
                new = sorted(set(aa) - set(ab))
                report.append(f'{f}: {name} differs ({len(nb)} → {len(na)} instructions; accesses only before: '
                              f'{gone[:12]}, only after: {new[:12]})\n  ' + '\n  '.join(d[:60]))
        total += same + diff + regs
        print(f'codegen_same: {f}: {same} functions identical, {regs} with the same accesses and calls but other '
              f'registers or order, {diff} differ, '
              f'{len(set(b) - set(a))} only before, {len(set(a) - set(b))} only after')
    (OUT / 'report.txt').write_text('\n'.join(report) + '\n')
    print(f'codegen_same: {total} functions compared against {base[:8]}, {bad} differences (target/codegen/report.txt)')
    if not keep:
        for d in ('base', 'base-target', 'head-target'):
            shutil.rmtree(OUT / d, ignore_errors=True)
    sys.exit(1 if bad else 0)


if __name__ == '__main__':
    main()
