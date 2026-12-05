# Getting started with sa-engine

This guide is for a developer who has never seen the project. Read §1 to understand what you are looking
at, follow §2–§5 to get something running, then use §6–§10 as a reference while you work.

Contents:
1. [What this project is](#1-what-this-project-is)
2. [Machine setup](#2-machine-setup)
3. [Your game files](#3-your-game-files)
4. [Build](#4-build)
5. [Run it](#5-run-it)
6. [Repository map](#6-repository-map)
7. [How a function gets ported](#7-how-a-function-gets-ported)
8. [How ports are verified](#8-how-ports-are-verified)
9. [Where the work stands and what is next](#9-where-the-work-stands-and-what-is-next)
10. [Rules](#10-rules)
11. [Troubleshooting](#11-troubleshooting)
12. [Glossary](#12-glossary)

---

## 1. What this project is

sa-engine reimplements `gta_sa.exe` (GTA San Andreas PC **1.0 US**) in Rust, **one original function at a
time**, and proves each port behaves exactly like the original before it counts as done. "Exactly" means the
same results, the same memory writes and the same bugs: a port follows the original machine code, not a
cleaned-up idea of it. [gta-reversed](https://github.com/gta-reversed/gta-reversed) (pinned copy in
`re/gta-reversed`) is used as a reading aid; where it differs from the bytes, the bytes win
(`catalog/gr-deviations.csv`).

### The three phases

The same Rust code runs in three settings:

| phase | what runs | used for |
|---|---|---|
| **A: inside the original** | `gta_sa.exe` under Wine, with our DLL `sa-hook` injected by `sa-launcher`. Each ported function is installed as a hook over the original one; unported functions stay original. | Verification. Any port can be switched between Rust and the original at run time and compared. |
| **B: native** | `sa-game`, a 32-bit Linux executable with no Wine and no original code. It maps the exe's data sections at their original addresses (the "legacy arena", filled from the built-in image `crates/sa-image` or from your exe, ADR-005), and an address registry dispatches every call to the Rust port of that address. | The playable Linux game. |
| **C: other targets** | the same `sa-game` for `wasm32` (the browser). wasm32 pointers are 32-bit, so the arena keeps the original addresses there too. x86_64 needs native data layouts and is later work. | The browser build. |

In phase B/C an **unported** function cannot fall back to anything. Calling one "blocks" the current main-loop
iteration (native) or is caught and skipped (browser). Finding and porting those blockers is how the native
game was brought up.

### The verification levels

| level | meaning | tool |
|---|---|---|
| **L1** | a pure function gives the same result as the original on ~10^6 random inputs, run on the real CPU or Unicorn | `crates/sa-oracle` (`cargo test -p sa-oracle --test l1`, `sa-oracle l1`) |
| **L2** | inside real game runs, every call of the function gives the same outputs and memory writes as the original on the same inputs | `tools/e2e/port-l2.sh` (in-process double run, or "split" runs for functions with OS side effects) |
| **L3** | whole-game replays of recorded play sessions give identical per-frame state hashes (17 subsystems) with the ports on and off | `tools/e2e/l3.sh`, `tools/e2e/verify-all.sh` |

A port is **verified** at L2 or L3 (F1 progress in `catalog/progress.md`). Everything else is
**implemented** (written, compiled, not yet proven). See [PLAN.md](PLAN.md) §3/§5 for the full definitions.

### The pieces around the engine

- **The catalogue** (`catalog/`): every function of the exe (15,318 non-excluded), with name, subsystem,
  call graph and state (`catalog/state.csv`: unknown → specified → implemented → L1 → L2 → L3).
- **The oracle** (`crates/sa-oracle*`, `tools/e2e`): recordings, replays, state hashes, L1/L2/L3 runners.
- **Mods** ([arch/ADR-004-mods.md](arch/ADR-004-mods.md)): WebAssembly modules on a generic API. `crates/sa-mod-api`
  (the interface), `crates/sa-mod` (the Rust SDK), `crates/sa-mod-host` (loads and runs them; wasmtime natively, the
  browser's WebAssembly on the web), `crates/sa-access` (game state through handles). First-party mods are in `mods/`,
  examples in `examples/mods/` ([mods/getting-started.md](mods/getting-started.md)).
- **SA:MP** is one of those mods, `mods/samp` ([samp/README.md](samp/README.md)): the engine has no SA:MP code. The
  mod runs samp-rs's client (`samp-rs/`, its own Cargo workspace) against `sa-samp-api`
  (`samp-rs/crates/sa-samp-api`, the interface samp-rs uses to talk to "the game"); its sockets go through
  `crates/sa-net`, in the browser over WebSocket to `crates/sa-udp-proxy`.

---

## 2. Machine setup

Developed on Arch Linux x86_64. Anything with the same tools works.

**Required:**

| tool | why |
|---|---|
| Rust (stable, ≥ 1.90) via rustup, targets `i686-pc-windows-gnu`, `i686-unknown-linux-gnu`, `wasm32-unknown-unknown` | `rustup target add i686-pc-windows-gnu i686-unknown-linux-gnu wasm32-unknown-unknown` |
| MinGW-w64 (i686) | links the phase A DLL (`i686-w64-mingw32-gcc`) |
| 32-bit system libraries for the native build: `lib32-systemd` (udev), `lib32-alsa-lib`, and their pkg-config files in `/usr/lib32/pkgconfig` | `sa-game` is a 32-bit Linux process; `.cargo/config.toml` points pkg-config there |
| Wine (WoW64 build; 11.x is in use) + DXVK | runs the original `gta_sa.exe` for phase A and verification |
| gamescope, xdotool | headless, isolated displays for game runs (never your desktop) |
| Python 3 with a venv in `.venv` containing `capstone` and `pefile` | catalogue and verification tools (`.venv/bin/python -I …`) |
| ffmpeg | videos from captured frames |

**Optional:**

| tool | why |
|---|---|
| Node.js + Chromium | headless browser runs (`tools/web/headless.mjs`) |
| `wasm-bindgen-cli` **0.2.130** (must match the `wasm-bindgen` crate in `Cargo.lock`) | the browser build |
| 32-bit X11 client libraries (`lib32-libxcursor`, `lib32-libxrandr`, `lib32-libxi`, `lib32-libxinerama`, `lib32-libxrender`, `lib32-libxkbcommon`, `lib32-libxkbcommon-x11`) | `sa-game --window`. If you can't install them system-wide, extract them into a folder and put it on `LD_LIBRARY_PATH` (this is what the play package's `lib32/` is) |
| Ghidra 12.x, an analysed project in `target/ghidra` | regenerating the catalogue's call graph |
| ~60 GB free disk | each build tree is several GB; keep at least 20 GB free at all times (the e2e scripts refuse to run below that) |

```sh
python3 -m venv .venv && .venv/bin/pip install capstone pefile
```

---

## 3. Your game files

You need your own **GTA San Andreas PC 1.0 US** install. The native and browser builds need only its data files: the
exe's initial data is built in (`crates/sa-image`, ADR-005), so `gta_sa.exe` is optional there. Phase A, the
verification and the catalogue tools run or read the real exe, which must match SHA-256
`a559aa772fd136379155efa71f00c47aad34bbfeae6196b0fe1047d0645cbd26` (sa-game checks it too when one is present);
other versions are not supported.

Layout (all of `re/` and `wine/` is gitignored; nothing in them is ever committed):

```text
re/gta/1.0-US/gta_sa.exe         reference copy of the exe (catalogue, REA/Ghidra, L1)
re/snapshots/…                   Ghidra snapshot
re/gta-reversed/                 gta-reversed, pinned at 20d8d2a (reading aid)
re/samp/client/                  your SA:MP 0.3.7-R4 client files (samp.dll, samp.saa, sampgui.png, …)
re/samp/server/                  an open.mp 1.6.7 server copy for local tests
re/samp/auth_table.txt           optional: an auth-key table replacing the built-in one (AUTH_TABLE)
re/samp/gta-patches-r4-annotated.csv  samp.dll's patch list (docs/samp/samp_usage.py; also read from samp-rs/docs/re/data/)
wine/prefix/                     the Wine prefix (DXVK installed)
wine/gta-sa/                     the game copy: gta_sa.exe 1.0 US + data (incl. the install's vorbisFile.dll)
wine/lane-N/{prefix,gta-sa}      per-lane copies, created on demand by tools/e2e/lib.sh (prefix copy + symlinked data)
```

Set-up of the Wine side (INF-1, see ROADMAP): create `wine/prefix` (`WINEPREFIX=$PWD/wine/prefix wineboot`),
install DXVK into it, copy your game folder to `wine/gta-sa` with the 1.0 US exe. `source tools/wine-env.sh`
gives you the environment every script uses (prefix, game dir, DXVK without vsync, audio to a private null
sink).

The native and browser builds only need a game folder such as `wine/gta-sa` (they read the data files directly; no
Wine, and no exe needed).

---

## 4. Build

```sh
# host: unit tests, tools
cargo test -p sa-hook --lib                 # the registration checks (fast; run this a lot)
cargo test -p sa-core --lib
cargo test -p sa-script --lib

# phase A: the DLL and launcher injected into gta_sa.exe under Wine
cargo build --release --target i686-pc-windows-gnu -p sa-hook -p sa-launcher

# phase B: the native game
cargo build --release --target i686-unknown-linux-gnu -p sa-game
#   with WebAssembly mods (SA:MP is the samp mod, docs/samp/README.md):  … -p sa-game --features mods

# oracle tools (host)
cargo build --release -p sa-oracle-format -p sa-oracle    # satool, sa-oracle

# browser
tools/web/build.sh                          # FEATURES=mods tools/web/build.sh for mods (SA:MP: the samp mod)
```

Use `-j8` and, on a shared machine, a memory cap: `systemd-run --user --scope -p MemoryMax=8G cargo …`.
Delete `target/debug` when you're done with it; the trees are large.

---

## 5. Run it

### 5.1 In a window (easiest)

```sh
make run GAME=/path/to/gta-sa          # builds sa-game, runs it in a window with your keyboard and mouse
make run-world GAME=/path/to/gta-sa    # starts at Grove Street (skips the intro; exploration)
```

Enter through the menus; F enters/leaves cars. `make help` lists the other targets. A local play package
(`target/play/play.sh`, with `lib32/` for the 32-bit X11 libraries) is not built by any script in the repository;
the Makefile puts its `lib32/` on `LD_LIBRARY_PATH` when it exists.

### 5.1b One executable (sa-pack)

`make pack GAME=/path/to/gta-sa` writes `target/pack/sa-gta`: the engine with your game folder appended, which runs
without `--game` (`--window --persistent-documents` when started without arguments). It holds Rockstar's files: your
own use only, never share it. Details: [tools/sa-pack.md](tools/sa-pack.md).

### 5.2 Native, offscreen (development)

```sh
B=target/i686-unknown-linux-gnu/release/sa-game
SA_GAME_PRESENT_GAME=1 $B --game wine/gta-sa --start-in-world --fixed-step 40 --frames 800 \
    --present-dir /tmp/frames --report /tmp/run.md
```

Useful options (all documented in [arch/platform.md](arch/platform.md) §13–§22):

| option | meaning |
|---|---|
| `--window` | real window, real input (needs the 32-bit X11 libs) |
| `--fixed-step MS` | deterministic mode: virtual clock, synchronous streaming; two runs are identical (every run uses the fixed-address game heap; `--system-heap` opts out) |
| `--start-in-world` | skip `START_MISSION 2` (the intro) — not 1:1, a development shortcut |
| `--image exe\|builtin\|check` | where the arena's initial data comes from (default: `exe` when the game folder has `gta_sa.exe`, else `builtin`) |
| `--documents DIR` / `--persistent-documents` | the user documents folder (settings, saves); a fresh temporary one per run otherwise |
| `--present-dir DIR` + `SA_GAME_PRESENT_GAME=1` | save every in-game frame as PNG |
| `--report FILE` | step table + **blocker list** (unported functions the run hit) |
| `SA_GAME_KEYS=w:40:200,shift:300:304,…` | scripted keys `key:from:to` (iterations) |
| `SA_GAME_POINTER=X:Y:ITER[:click],…` | scripted pointer moves (and left clicks) for the SA:MP UI's cursor |
| `SA_GAME_STUB=ADDR=RET/N,…` | exploration only: make an unported function return a constant |
| `SA_GAME_SCRIPT_SKIP=1` | skip unported script opcodes — not 1:1 |
| `SA_GAME_AUDIO=cpal` | real audio output natively |
| `--mods DIR[,DIR...]` | WebAssembly mods, e.g. `target/mods/resolution,target/mods/samp` (built with `--features mods`; SA:MP: docs/samp/README.md) |

The **blocker list** in the report is the main development loop of phase B: run a scenario, port what it lists,
repeat.

### 5.3 The browser

See `web/README.md`. Short version:

```sh
tools/web/build.sh && tools/web/serve.sh --game wine/gta-sa      # localhost only
# open http://localhost:8642/?autostart=1   (&backend=gl forces WebGL2, &full=1 fills the window)
```

### 5.4 SA:MP in the browser

```sh
FEATURES=mods tools/web/build.sh && mods/build.sh
sa-udp-proxy HOST:PORT --bind 127.0.0.1:7781       # the relay for the mods' sockets (crates/sa-udp-proxy)
tools/web/serve.sh --game wine/gta-sa --mods target/mods
# then ?mods=resolution,samp&proxy=ws://127.0.0.1:7781 (SA:MP as a mod: docs/samp/README.md)
```

The proxy (`sa-udp-proxy`) relays WebSocket ↔ UDP; by default it only allows the one server it was started for.
See [samp/web-proxy.md](samp/web-proxy.md).

### 5.5 The original game under Wine (phase A)

Game runs always go through the e2e library (a locked lane, a headless gamescope display, teardown):
`tools/e2e/lib.sh`. Recordings: `tools/e2e/record-program.sh` with a program from `tools/e2e/programs/`
(format in `crates/sa-oracle-format/src/program.rs`); the corpus is in `target/e2e/corpus/*.sarec`
([e2e/corpus.md](e2e/corpus.md)).

---

## 6. Repository map

```text
crates/
  sa-core        globals!/GPtr (ADR-001), orig!, #[hook] runtime, address registry, timers, static initialisers
  sa-macros      #[hook] / #[native] / globals! proc macros
  sa-hook        phase A DLL: installer, hook table, determinism, the registration tests (run them!)
  sa-launcher    phase A launcher (starts gta_sa.exe suspended, injects sa-hook)
  sa-game        phase B/C executable: boot (WinMain), legacy arena, platform shims (CRT, Win32, DirectInput,
                 DirectSound, D3D9 device), deterministic mode, the mod host (feature mods), and the front end (frontend.rs: one
                 input pipeline and main-loop driver, pointer rule) with its platform backends in platform/: the
                 native executable (native_main.rs, game_window.rs, screen.rs) and the browser worker (web.rs)
  sa-image       the arena's built-in initial data, import and call-site tables (generated by tools/gen/image_rs.py)
  sa-pack        packs sa-game and a game folder into one executable (make pack)
  sa-platform    files, time, input, threads for phase B/C
  sa-rw-wgpu     the D3D9 → wgpu seam (WebGPU / Vulkan / WebGL2), shader-model translation, DXT decoding
  sa-rwcore      RenderWare (ported)
  sa-math        vectors, matrices, x87 models (bit-exact FSIN/FCOS/FPATAN…)
  sa-stream, sa-world, sa-ped, sa-veh, sa-ai, sa-anim, sa-cam, sa-hud, sa-audio, sa-render, sa-pop,
  sa-script, sa-weapon, sa-input   the game subsystems (one crate each)
  sa-ports       links every port crate into one registry
  sa-types       plain value types of the game's state (vectors, handles, records), no dependencies
  sa-access      the running game's state through handles (used by the mod host)
  sa-mod-api, sa-mod, sa-mod-host   the mod API, its Rust SDK, the host (§1)
  sa-net, sa-udp-proxy   datagram transports, the browser's WebSocket ↔ UDP relay
  sa-oracle, sa-oracle-format   the oracle (L1 specs, recordings, satool)
  sa-testkit     shared test support of the port crates' registration tests
mods/            first-party mods (resolution, samp) and mods/build.sh
examples/mods/   SDK example mods (hello, trainer-hud, courier, net-ping, broken)
samp-rs/         the SA:MP client (own Cargo workspace: samp-proto, samp-client, sa-samp-api, the samp.dll replacement, …)
catalog/         the function catalogue (generated + state.csv, verify-queue.csv)
docs/            PLAN, ROADMAP, WORKLOG, CONTINUE, arch/ (design + per-lane notes), verify/, mods/, samp/, tools/, re/, e2e/
tools/
  catalog/       catalogue builders (run_all.sh)
  e2e/           game runs: lib.sh, record/replay, port-l2.sh, l3.sh, verify-all.sh, l2-extras.txt, programs/
  verify/        writer-gate.sh, queue.py, bisect-batch.sh, static checks (dupes.py: copies across crates,
                 with dupes-allow.txt; state_check.py: state.csv claims vs registered ports; cfg_check.py:
                 platform cfgs outside backends, with cfg-baseline.txt; crate_layers.py: crate dependency order)
  gen/           code generators (patterns.py, ai_patterns.py, bindings.py: the orig! bindings, …) — their
                 output is never edited by hand
  lib/           what the generators and checks share: exe.py (the exe and the catalogue, callee facts), abi.py
                 (a function's signature as the original shows it), layers.py (the crate layers)
  native/        phase B gap lists (mvp_gaps.py, samp_unported.py, static_inits.py, std*_ports.py)
  pure/          the census behind the build without gta_sa.exe (ADR-005)
  web/           browser build, dev server, headless driver
  wine-env.sh    the Wine environment
web/             the browser front end (page, worker, audio worklet, loader, mod glue)
re/, wine/, target/   local, gitignored (your game, prefixes, builds, recordings)
```

Key documents:

| doc | what's in it |
|---|---|
| [PLAN.md](PLAN.md) | method, oracle levels, definition of done (F1…F13), writer/verifier split |
| [ROADMAP.md](ROADMAP.md) | task board, user decisions, divergence ledger |
| [WORKLOG.md](WORKLOG.md) | one entry per integration step |
| [CONTINUE.md](CONTINUE.md) | **the current hand-off: unmerged branches and next steps** |
| [verify/HOWTO.md](verify/HOWTO.md) | the #[hook] attributes, writer gate, verifier procedure, hazards |
| [arch/ADR-001-globals-and-layouts.md](arch/ADR-001-globals-and-layouts.md) | how ports access game memory and call other functions |
| [arch/ADR-002-partial-ports.md](arch/ADR-002-partial-ports.md) | partially ported script switches |
| [arch/ADR-003-code-architecture.md](arch/ADR-003-code-architecture.md) | code architecture: no duplicates, one definition per function, crate layers |
| [arch/ADR-004-mods.md](arch/ADR-004-mods.md), [mods/api.md](mods/api.md) | the WebAssembly mod API; SA:MP as a mod |
| [arch/ADR-005-pure-build.md](arch/ADR-005-pure-build.md) | the build without gta_sa.exe (built-in image) |
| [arch/ADR-006-typed-game-structures.md](arch/ADR-006-typed-game-structures.md) | typed game structures instead of raw offsets (accepted, in progress) |
| [arch/platform.md](arch/platform.md) | phase B: sa-game, the arena, the D3D9 seam, every native milestone (§13–§22) |
| [samp/README.md](samp/README.md), [samp/patch-parity.md](samp/patch-parity.md) | running the samp mod; what it changes in the game, patch by patch |
| `docs/arch/*-port.md` | per-subsystem port notes and verdicts |

---

## 7. How a function gets ported

1. **Pick it.** `catalog/procedures.csv` + `catalog/state.csv` (state `specified`/`unknown`), or a blocker
   from a native run's report, or `docs/samp/native-unported.csv` for SA:MP. Check nobody else has it: grep
   `crates/` for the address, and look at open branches ([CONTINUE.md](CONTINUE.md)).
2. **Read it.** The bytes are the truth: disassemble from `re/gta/1.0-US/gta_sa.exe` (objdump, Ghidra or REA,
   read-only). gta-reversed helps to read; check `catalog/gr-deviations.csv`.
3. **Write it** in the subsystem crate, in a file named after its content (never after a task or agent):

   ```rust
   #[hook(addr = 0x6D1A40, conv = thiscall, name = "CVehicle::Foo", this = "CVehicle",
          expect = "83 EC 10 56 8B F1",
          unverified = "veh5-a", route = "L2", hazards = "heap-writes", recs = "driving")]
   pub fn vehicle_foo(this: GPtr<CVehicle>) -> u32 { … }
   ```

   - game memory through `globals!`/`GPtr` and `catalog/layouts.csv` (ADR-001);
   - calls to other original functions through `orig!` (ADR-001), never raw addresses. A function that more than
     one module calls has one generated binding (`crates/<owner>/src/bindings.rs`, from `catalog/bindings.csv`,
     `tools/gen/bindings.py`): import it (`use sa_world::bindings::find_player_ped;`) instead of declaring it
     again; a new shared binding is a CSV row plus `python3 -I tools/gen/bindings.py` (the writer gate runs
     `--check`);
   - shared helpers, never local copies (ADR-003 §3.2): raw field / global access in `sa_core::field` (`rd`, `wr`,
     `at`, `g`, `gf`, `rd3f`, `ptr_of`, ...), x87 shorthands in `sa_math::fpu` (`x`, `xi`, `xc`, `st0`, `f32_of`,
     `ftol32`, the `fcom` tests `lt` / `gt` / `le_or_nan` / `ge_or_nan`), entity position / type in
     `sa_world::world::common` (`entity_pos`, `entity_type`), `rand()` with caller attribution in
     `sa_core::crt::rand_at`; import them (`use sa_core::field::gf as k;` keeps a local name).
     `make dupes` (`tools/verify/dupes.py`) lists functions defined in more than one crate;
   - **keep the original's bugs**; byte-faithful x87 order (`X87`/`sa_math::x87` for full-width values;
     `orig!` ST0 results are read as `f64`);
   - direct `rand()`/`srand()` calls go through `sa_core::orig::at_site(<return address>, …)` so determinism
     replays stay identical;
   - functions taking arguments in odd registers: `conv = reg("args = …; ret = …; keep = …")`;
   - entries the no-CD protection reads as data, or bodies too short to patch: `#[native(...)]` (phase B/C
     only) or a `keycells` reader — see [verify/HOWTO.md](verify/HOWTO.md).
   - Register it in the crate's `hooks.rs` list. New hooks are always `unverified = "<batch>"` with `route`
     and `hazards`; the macro refuses them otherwise.
4. **Gate it:** `tools/verify/writer-gate.sh` (clippy for host/i686/wasm32, builds, hook tests, L1, the bindings
   and state.csv checks), then
   `python3 -I tools/verify/queue.py`. `cargo test -p sa-hook --lib` must pass: it checks every registration
   against the exe (entry bytes, one registration per address, callers that read registers, protection reads).
5. **Commit** (plain English message, no attribution lines). A verifier later promotes it (§8).

Regular, mechanical functions (getters, destructors, thunks, small AI task methods) come from the generators
`tools/gen/patterns.py` and `tools/gen/ai_patterns.py`. Never edit their output; change the generator or its
exclude list (`ai_patterns_exclude.txt`, `exclude_inflight.txt`) and regenerate with `--check` clean.

---

## 8. How ports are verified

The full procedure is [verify/HOWTO.md](verify/HOWTO.md). In short, for a batch of unverified hooks:

```sh
SA_ROOT=$PWD tools/e2e/verify-all.sh TAG 4,5             # all verified ports + the batch on all 13 recordings
SA_UNVERIFIED=<batch> tools/e2e/l3.sh --rust unverified --fixed verified …   # L3 of one batch
tools/e2e/port-l2.sh --runs "plain l2 rust" …            # L2 per hook (split route: "plain split rust")
tools/verify/bisect-batch.sh …                           # narrow a divergence to one hook
python3 -I tools/verify/queue.py set …                   # record verdicts
```

A hook is promoted (its `unverified` attribute removed, its state raised in `catalog/state.csv`) when it has
L2/split evidence with 0 mismatches and 0 undeclared writes **and** an all-ports `verify-all` with it in the
default set is IDENTICAL on all 13 recordings. Known differences that cannot be removed (e.g. uninitialised
stack bytes the original copies into save files) go into the ROADMAP's divergence ledger, never silently.

Practical rules learned the hard way:
- L2 double runs are invalid for functions that mutate the heap or the OS; use the split route.
- `sa-oracle` embeds the hook table: rebuild it after promotions.
- Game lanes are `flock`ed (`target/locks/lane-N.lock`); the e2e scripts refuse to run with < 20 GB free.
- Integrations: bring each branch's **own** commits (cherry-pick or diff), union the lists (hooks, modules,
  `l2-extras.txt`, keycells READERS by address), keep one registration per address (verified beats
  unverified, hand port beats generated), regenerate generated files, then verify-all.

---

## 9. Where the work stands and what is next

**Read [CONTINUE.md](CONTINUE.md) first** — it is kept current at every hand-off. As of 2026-12-05:

- The frontier is nearly empty: `python3 -I tools/verify/frontier.py --no-branches` lists 2 functions that ported
  code calls and that are not ported yet; 40 more stay original by design (`catalog/stays-original.csv`).
  Verification promotion (L2/L3 per function) is the long tail (`catalog/verify-queue.csv`): 6,496 of the 15,318
  non-excluded functions are at L2/L3 in `catalog/state.csv`.
- The game runs without gta_sa.exe (`--image builtin`, the default when the exe is absent; ADR-005), including the
  gallery photo and user tracks natively.
- Mods (ADR-004, `docs/mods/api.md`, API 1.16): overlays and display, state and events, entities and script
  commands, sockets and storage, HTTP GET, markers and radar areas, objects and models, the game's limits, vehicles.
- SA:MP is the `mods/samp` mod (docs/samp/README.md): server browser, join, sync, world entities, objects,
  restart / reconnect; open gaps are in docs/ROADMAP.md (MOD-2 and the divergence ledger).

Live numbers: `catalog/progress.md` (`python3 tools/catalog/progress.py`), `catalog/verify-queue.csv`.

---

## 10. Rules

These are binding (from the project owner, see [CLAUDE.md](../CLAUDE.md) and ROADMAP decisions):

- **Never commit Rockstar or SA:MP files** (exe, data, textures, audio, `main.scm`, `samp.saa`, screenshots or
  recordings derived from them). They are read at run time from the user's install. Microsoft fonts too.
- **Byte-faithful 1:1.** Follow the original machine code, including its bugs. Any remaining difference goes into
  the divergence ledger.
- **The engine stays GTA SA only**: SA:MP and other extras are mods on the generic mod API (ADR-004). What SA:MP
  changes goes through game options, limits and mod API hooks that stay as the original unless a mod asks
  (`docs/samp/patch-parity.md`); with no mod loaded every port runs as the original.
- **samp-rs** (`samp-rs/`): its original-exe backend must keep working with the original `gta_sa.exe`; every
  adapter step is a pure refactor checked by its tests (`cd samp-rs && cargo test --workspace`) and an A/B join.
- **Commits**: plain English, no attribution trailers. Pushing is done by the owner.
- **Code, comments and docs in English.**
- Visual checks only on isolated headless displays (gamescope lanes, offscreen), never on someone's desktop.
- Keep ≥ 20 GB free on the disk.
- New files are named after their content.

---

## 11. Troubleshooting

| symptom | cause / fix |
|---|---|
| sa-game exits with `SIGSEGV ... phase B does not provide` | read the report it wrote (`crashes/crash-SECS.txt` next to the executable, or `SA_GAME_CRASH_DIR`): the fault, the Rust call chain and the mods' last log lines |
| `cargo test -p sa-hook --lib` fails "X overlaps X" / "unverified_selection" | an address is registered twice (two branches ported the same function). Keep one. |
| native run stops: "calls unported NAME (0xADDR)" / "the same failure three times in a row" | a phase B blocker: port that function (or stub it for exploration with `SA_GAME_STUB`) |
| `sa-game --window` fails to open | 32-bit X11 libraries missing (§2); use `LD_LIBRARY_PATH` to a folder with them |
| verify-all: every recording "no comparison line" | stale host `sa-oracle`/`satool`: rebuild them (`cargo build --release -p sa-oracle-format -p sa-oracle`) |
| verify-all skips recordings | the disk guard (< 20 GB free) or a held lane lock; free space and rerun |
| L1 test hangs in Wine at 0 % CPU | a stuck `ref.exe`; stop and rerun |
| an i686 build error about X87 returns in `orig!` | `orig!` ST0 results must be declared `f64` (register-convention `orig!` may return `X87`) |
| browser page stuck on black / "create_surface failed" | no WebGPU/WebGL2 in that browser profile; try `&backend=gl`, or enable WebGPU (Chromium: `--enable-unsafe-webgpu --enable-features=Vulkan`) |
| browser / native: SA:MP UI with flat controls | the samp mod finds no `sampgui.png` / `mouse.png`: copy SA:MP's UI files into its folder (`target/mods/samp/`, docs/samp/README.md) |
| replays diverge only sometimes | a `rand()` call without `at_site`, or an uninitialised read; see `docs/re/determinism.md` |

---

## 12. Glossary

| term | meaning |
|---|---|
| port | a Rust function replacing one original function (`#[hook]` or `#[native]`) |
| hook | the phase A installation of a port over the original's entry bytes |
| `#[native]` | a port used only in phase B/C (not hookable in the exe) |
| `orig!` | a typed call to another original function's address; dispatches to its port if one exists |
| arena | the exe's `.data`/`.rdata`/`.bss` mapped at their original addresses in phase B/C |
| batch | a group of unverified hooks one writer committed together; the verifier's unit |
| writer / verifier | writers port without running the game; verifiers prove batches on game lanes |
| lane | one isolated Wine prefix + headless display for game runs (`wine/lane-N`) |
| recording / corpus | a recorded input session replayed deterministically (`target/e2e/corpus/*.sarec`) |
| blocker | an unported function a native run reached |
| keycells | entries the no-CD protection reads as data; sa-hook keeps a copy so a hook doesn't break the protection |
| `.HOODLUM` | the no-CD build's code section; 501 functions start with a 5-byte jump into it |
| ledger | the list of differences from the original that are known, explained and accepted |
| mod | a WebAssembly module on the mod API (ADR-004), loaded with `--mods` (natively) or `?mods=` (browser) |
| game option | a switch of one original behaviour (`sa_core::options`), on by default; a mod such as samp turns some off |
