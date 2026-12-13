#!/usr/bin/env python3
"""Single-player breadth check of the native build without gta_sa.exe: sa-game on the built-in image (ADR-005,
`--image builtin`) in a game folder that holds every file of the install but the exe, offscreen and deterministic
(`--fixed-step 40`), over scenarios of tools/e2e/scenarios/frontier.sh:

  newgame   New Game from the main menu, the intro (airport cutscene, police-car ride, drop-off) with no input
  cities    driving in Los Santos, the car teleported to San Fierro and Las Venturas and driven, on foot on the
            Strip, in Angel Pine and back at Grove Street
  enex      into the Binco in Ganton through its entrance marker, out again, in again
  saveload  a save to slot 1 through the save menu, then Load Game of that slot from the pause menu
  loadgame  the main menu's Load Game of a save the original wrote (the save-load corpus program's save)
  mission   that save loaded, CJ walked into the mission marker at his house: the mission and its cutscenes

Each scenario must end with rc 0, an empty blocker list and no crash, plus its own evidence, read from the
`SA_GAME_DUMP` lines (player position, current area, the script's on-a-mission flag, the cutscene manager's
running byte) and the user documents folder:

  newgame   a cutscene runs and the game reaches gGameState IDLE
  cities    the player is seen in each city and the countryside
  enex      the current area goes non-zero (inside) and back to 0 (outside)
  saveload  the save file is written and the player is recreated (the load)
  loadgame  the player is where the save was made (County General)
  mission   the on-a-mission flag goes to 1 and a cutscene runs

  .venv/bin/python -I tools/e2e/native_sp.py OUTDIR [SCENARIO ...] [--jobs N] [--every N] [--web webgpu|gl]

OUTDIR/NAME/ holds each run's report.md, stdout / stderr and every N-th presented frame (frames/); OUTDIR/summary.tsv
the verdicts. Env: SA_ROOT (checkout holding wine/gta-sa and target/l2cache; default the main checkout), SA_GAME (the
i686 binary; default this checkout's release build), SAVE (the save loadgame / mission load; default the newest
save-load save in SA_ROOT/target/l2cache, written by the original under Wine). At most --jobs (default 2) games run
at once. Frames and saves come from the user's game files: never commit them.

--web webgpu|gl: the same scenarios in the browser build (web/pkg from tools/web/build.sh) on WebGPU or WebGL2, one
headless Chromium at a time (tools/web/headless.mjs, --gpu native: offscreen on the machine's GPU) on the page that
tools/web/serve.py serves (the same game folder; loadgame / mission's save through --documents and ?documents=1).
The scenario's SA_GAME_* scripts come from frontier.sh (SCENARIO_ENV) and go into the page's URL; the browser runs
in real time (no --fixed-step): the scripts count the iterations that were not the frame limiter's waits
(Session::script_clock), frames of whatever length the browser reaches. The
checks are the native ones, from the dump lines in the page's console (game-log.txt) and its status (gGameState,
blocked iterations, panics, script opcodes skipped); saveload's file check is left out (the browser's documents folder is memory only).
--every N then means a screenshot every N seconds. Ports: 8650 + LANE (page), 9350 + LANE (Chromium; LANE
default 1).
"""
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import time
import urllib.parse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parents[2]
SCENARIO = HERE / 'tools/e2e/scenarios/frontier.sh'
ALL = ['newgame', 'cities', 'enex', 'saveload', 'loadgame', 'mission']
NEEDS_SAVE = {'loadgame', 'mission'}
USER_FILES = 'GTA San Andreas User Files'
# player position (FindPlayerPed()->m_matrix->pos), CGame::currArea, ScriptSpace[OnAMissionFlag],
# CCutsceneMgr::ms_running
DUMP = '0xB7CD98>14>30:12,0xB72914:4,0xA476AC>A49960:4,0xB5F851:1'
DUMP_LINE = re.compile(r'^sa-game: dump (\S+) = (0x[0-9a-f]+):((?: [0-9a-f]{8}\([^)]*\))+)')


def main_checkout():
    """The checkout that holds wine/ (this one, or the main one when this is a worktree)."""
    s = str(HERE)
    return Path(s.split('/.claude/worktrees/')[0])


def args():
    a = sys.argv[1:]
    opts = {'--jobs': 2, '--every': 50, '--web': None}
    rest = []
    i = 0
    while i < len(a):
        if a[i] in opts:
            opts[a[i]] = a[i + 1] if a[i] == '--web' else int(a[i + 1])
            i += 2
        else:
            rest.append(a[i])
            i += 1
    if not rest:
        sys.exit(__doc__)
    if opts['--web'] not in (None, 'webgpu', 'gl'):
        sys.exit('--web webgpu|gl')
    return Path(rest[0]).resolve(), rest[1:] or ALL, opts['--jobs'], opts['--every'], opts['--web']


def game_without_exe(src, dst):
    """A view of the install without gta_sa.exe: a symlink per entry."""
    if dst.exists():
        shutil.rmtree(dst)
    dst.mkdir(parents=True)
    for e in src.iterdir():
        if e.name.lower() != 'gta_sa.exe':
            (dst / e.name).symlink_to(e)


def newest_save(root):
    saves = sorted((root / 'target/l2cache').glob('plain-*-3900.GTASAsf1.b'), key=lambda p: p.stat().st_mtime)
    return saves[-1] if saves else None


def dumps(stderr):
    """{path: [(address, [dwords])]} of the run's dump lines, in order."""
    out = {}
    for line in stderr.read_text(errors='replace').splitlines():
        m = DUMP_LINE.match(line)
        if m:
            words = [int(w.split('(')[0], 16) for w in m.group(3).split()]
            out.setdefault(m.group(1), []).append((int(m.group(2), 16), words))
    return out


def f32(w):
    return struct.unpack('<f', struct.pack('<I', w))[0]


def positions(d):
    return [(f32(w[0]), f32(w[1])) for _, w in d.get('0xB7CD98>14>30', []) if len(w) >= 2]


def evidence(name, d, idle, docs):
    """The scenario's own checks: a list of failures. `idle`: gGameState reached IDLE; `docs`: the user documents
    folder (None: not on disk)."""
    pos = positions(d)
    cut = any(w[0] & 0xFF for _, w in d.get('0xB5F851', []))
    fail = []
    if name == 'newgame':
        if not cut:
            fail.append('no cutscene ran')
        if not idle:
            fail.append('gGameState never reached IDLE')
    elif name == 'cities':
        for city, test in [('Los Santos', lambda x, y: x > 1000 and y < -1000),
                           ('San Fierro', lambda x, y: x < -1300 and y > -1000),
                           ('Las Venturas', lambda x, y: x > 900 and y > 700),
                           ('Angel Pine', lambda x, y: x < -2000 and y < -2000)]:
            if not any(test(x, y) for x, y in pos):
                fail.append(f'never in {city}')
    elif name == 'enex':
        area = [w[0] for _, w in d.get('0xB72914', [])]
        inside = next((i for i, a in enumerate(area) if a), None)
        if inside is None:
            fail.append('never inside an interior')
        elif not any(a == 0 for a in area[inside:]):
            fail.append('never back outside')
    elif name == 'saveload':
        # the game resolves names case-insensitively and may create them in another case
        user = next((p for p in docs.iterdir() if p.name.lower() == USER_FILES.lower()), None) if docs else None
        files = [p.name.lower() for p in user.iterdir()] if user else []
        if docs and 'gtasasf1.b' not in files:
            fail.append('no slot 1 save written')
        mats = {a for a, _ in d.get('0xB7CD98>14>30', [])}
        if len(mats) < 2:
            fail.append('the player was not recreated (no load)')
    elif name == 'loadgame':
        if not any(abs(x - 2027.9) < 10 and abs(y + 1420.5) < 10 for x, y in pos):
            fail.append('never at County General')
    elif name == 'mission':
        if not any(w[0] == 1 for _, w in d.get('0xA476AC>A49960', [])):
            fail.append('the on-a-mission flag never went to 1')
        if not cut:
            fail.append('no cutscene ran')
    return fail


def run_one(name, out, game, save, every):
    run = out / name
    if run.exists():
        shutil.rmtree(run)
    run.mkdir(parents=True)
    env = dict(os.environ, GAME_DIR=str(game), SA_GAME_IMAGE='builtin', SA_GAME_DUMP=DUMP,
               SA_GAME_PRESENT_GAME='1', SA_GAME_PRESENT_EVERY=str(every), PRESENT_DIR=str(run / 'frames'))
    docs = run / 'docs'
    if name == 'saveload' or name in NEEDS_SAVE:
        (docs / USER_FILES).mkdir(parents=True)
        env['DOCS'] = str(docs)
        if name in NEEDS_SAVE:
            shutil.copyfile(save, docs / USER_FILES / 'GTASAsf1.b')
    start = time.time()
    rc = subprocess.run(['sh', str(SCENARIO), name, str(run)], env=env).returncode
    secs = time.time() - start
    fail = [] if rc == 0 else [f'rc {rc}']
    report = run / 'report.md'
    text = report.read_text(errors='replace') if report.exists() else ''
    m = re.search(r'Summary: (\d+) steps ran in Rust, (\d+) blocked on an unported callee, (\d+) original-only, '
                  r'(\d+) crashed', text)
    if not m:
        fail.append('no report summary')
    elif m.group(2) != '0' or m.group(4) != '0':
        fail.append(f'{m.group(2)} blocked, {m.group(4)} crashed')
    blockers = re.search(r'## Blocker list \((\d+) distinct\)', text)
    if blockers and blockers.group(1) != '0':
        fail.append(f'{blockers.group(1)} blockers')
    # a static initialiser that panicked is caught and the boot goes on (natively): it must not happen either
    crash = [ln for ln in (run / 'stderr.txt').read_text(errors='replace').splitlines() + text.splitlines()
             if 'SIGSEGV' in ln or 'panicked' in ln]
    if crash:
        fail.append(crash[0][:200])
    if not fail:
        idle = ' → IDLE' in (run / 'stdout.txt').read_text(errors='replace')
        fail = evidence(name, dumps(run / 'stderr.txt'), idle, docs)
    steps = m.group(1) if m else '-'
    return name, 'PASS' if not fail else 'FAIL', steps, f'{secs:.0f}', '; '.join(fail)


def scenario_env(name, game, out):
    """frontier.sh's script of scenario `name`: ({SA_GAME_* variable: value}, frames, arguments)."""
    file = out / f'{name}.env'
    env = {k: v for k, v in os.environ.items() if not k.startswith('SA_GAME_')}
    env.update(GAME_DIR=str(game), SCENARIO_ENV=str(file), DOCS=str(out / 'unused-docs'))
    subprocess.run(['sh', str(SCENARIO), name, str(out / 'unused-out')], env=env, check=True)
    kv = dict(line.split('=', 1) for line in file.read_text().splitlines() if '=' in line)
    frames, argv = int(kv.pop('FRAMES')), kv.pop('ARGS').split()
    return kv, frames, argv


def run_web(name, out, game, backend, every):
    """One scenario in the browser build: (name, verdict, iterations, seconds, detail)."""
    run = out / name
    if run.exists():
        shutil.rmtree(run)
    run.mkdir(parents=True)
    script, frames, argv = scenario_env(name, game, out)
    lane = int(os.environ.get('LANE', '1'))
    # stub=none: without the page's exploration stubs, as natively
    q = {'autostart': '1', 'auto': '1', 'stub': 'none', 'backend': backend, 'inworld': '1' if '--start-in-world' in argv else '0',
         'SA_GAME_DUMP': DUMP, **script}
    if name in NEEDS_SAVE:
        q['documents'] = '1'
    url = f'http://127.0.0.1:{8650 + lane}/?' + urllib.parse.urlencode(q)
    # a fresh browser profile per scenario: a page opened on the persistent block cache (OPFS) that the previous,
    # killed browser left stays in its start-up prefetch
    shutil.rmtree(HERE / f'target/web1-chrome-{9350 + lane}', ignore_errors=True)
    start = time.time()
    rc = subprocess.run(['node', str(HERE / 'tools/web/headless.mjs'), '--url', url, '--out', str(run),
                         '--gpu', 'native', '--port', str(9350 + lane), '--frames', str(frames),
                         '--seconds', os.environ.get('WEB_SECONDS', '1800'), '--every', str(every)],
                        cwd=HERE, stdout=subprocess.DEVNULL).returncode
    secs = time.time() - start
    log = (run / 'log.txt').read_text(errors='replace') if (run / 'log.txt').exists() else ''
    fail = [] if rc == 0 else [f'rc {rc}']
    final = re.search(r"^final status: (.*?) progress ", log, re.M)
    status = json.loads(final.group(1)) if final else {}
    iters = status.get('scriptClock', 0)
    if iters < frames:
        fail.append(f'{iters} of {frames} frames')
    if status.get('blocked'):
        fail.append(f"{status['blocked']} blocked (last: {status.get('lastBlocked')})")
    for bad in ('PANIC', 'page exception', 'chromium did not start'):
        hit = next((ln for ln in log.splitlines() if bad in ln), None)
        if hit:
            fail.append(hit[:200])
    if status.get('error'):
        fail.append(f"error: {status['error']}"[:200])
    game_log = run / 'game-log.txt'
    if not game_log.exists():
        game_log.write_text('')
    # the page always sets SA_GAME_SCRIPT_SKIP (an unported opcode is skipped, not run): none may be hit
    skipped = sorted({ln.split()[3] for ln in game_log.read_text(errors='replace').splitlines()
                      if ln.startswith('script: skipped opcode')})
    if skipped:
        fail.append(f"skipped script opcodes {', '.join(skipped)}")
    if not fail:
        fail = evidence(name, dumps(game_log), re.search(r'gGameState \S+ -> 9 ', log) is not None, None)
    return name, 'PASS' if not fail else 'FAIL', str(iters), f'{secs:.0f}', '; '.join(fail)


def web(out, names, game, save, backend, every):
    """The scenarios in the browser, one after another under one page server."""
    docs = out / 'web-docs'
    if docs.exists():
        shutil.rmtree(docs)
    (docs / USER_FILES).mkdir(parents=True)
    if save:
        shutil.copyfile(save, docs / USER_FILES / 'GTASAsf1.b')
    lane = int(os.environ.get('LANE', '1'))
    server = subprocess.Popen([sys.executable, '-I', str(HERE / 'tools/web/serve.py'), '--port', str(8650 + lane),
                               '--game', str(game), '--documents', str(docs)], stdout=subprocess.DEVNULL)
    try:
        time.sleep(2)
        return [run_web(n, out, game, backend, every) for n in names]
    finally:
        server.terminate()
        server.wait()


def main():
    out, names, jobs, every, web_backend = args()
    root = Path(os.environ.get('SA_ROOT') or main_checkout())
    out.mkdir(parents=True, exist_ok=True)
    game = out / 'game'
    game_without_exe(root / 'wine/gta-sa', game)
    save = Path(os.environ['SAVE']) if os.environ.get('SAVE') else newest_save(root)
    if save is None and NEEDS_SAVE & set(names):
        sys.exit('no save for loadgame / mission: set SAVE or record save-load (target/l2cache)')
    if web_backend:
        rows = web(out, names, game, save, web_backend, every)
    else:
        with ThreadPoolExecutor(max_workers=jobs) as pool:
            rows = list(pool.map(lambda n: run_one(n, out, game, save, every), names))
    lines = ['scenario\tverdict\tsteps\tseconds\tdetail'] + ['\t'.join(r) for r in rows]
    (out / 'summary.tsv').write_text('\n'.join(lines) + '\n')
    print('\n'.join(lines))
    sys.exit(0 if all(r[1] == 'PASS' for r in rows) else 1)


if __name__ == '__main__':
    main()
