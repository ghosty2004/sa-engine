<p align="center"><img src="docs/img/logo.svg" alt="sa-engine: San Andreas, rebuilt in Rust" width="560"></p>

<p align="center">
  <a href="docs/GETTING-STARTED.md"><b>Getting started</b></a> ·
  <a href="docs/arch/ADR-003-code-architecture.md">Architecture</a> ·
  <a href="docs/verify/HOWTO.md">Verification</a> ·
  <a href="catalog/progress.md">Progress</a> ·
  <a href="docs/ROADMAP.md">Roadmap</a>
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-stable-B7410E?logo=rust&logoColor=white">
  <img alt="Targets" src="https://img.shields.io/badge/targets-linux%20i686%20%7C%20wasm32%20%7C%20win32%20(phase%20A)-1B1F24">
  <img alt="Renderer" src="https://img.shields.io/badge/renderer-wgpu%20(Vulkan%20%7C%20WebGPU%20%7C%20WebGL2)-1B1F24">
  <img alt="Method" src="https://img.shields.io/badge/method-function%20by%20function%2C%20oracle--verified-E8743B">
</p>

---

**sa-engine** is a function-by-function Rust reimplementation of **GTA San Andreas PC 1.0 US** (`gta_sa.exe`),
verified against the original binary as it goes. Each ported function is compared with the original — on random
inputs, on every call during real play, and over whole recorded sessions frame by frame — before it counts as done.

The same engine runs:

- **natively on Linux**, without Wine and without executing any original code;
- **in the browser** (WebAssembly, WebGPU or WebGL2, Web Audio);
- **with WebAssembly mods** on a generic mod API ([ADR-004](docs/arch/ADR-004-mods.md)), natively and in the browser;
- **online on SA:MP 0.3.7-R4 / open.mp servers** as one of those mods ([`mods/samp`](mods/samp/)), which runs the Rust
  SA:MP client in [`samp-rs/`](samp-rs/) (the browser connects through a small WebSocket ↔ UDP relay, `sa-udp-proxy`).

> [!IMPORTANT]
> **A research project on AI agents.** Everything in this repository (the code, the tools, the catalogue and the
> documentation) is written by AI agents, Anthropic's Claude working through Claude Code, coordinated by the project's
> author. The author sets the goals, makes the decisions (scope, architecture, code style, what counts as done) and
> reviews the results; the agents reverse-engineer, port, test and verify. The project exists to see how far today's
> AI agents can take a large, exacting engineering effort: a 1:1 port of a whole game, checked function by function
> against the original binary.

> [!NOTE]
> No game assets are included. sa-engine reads **your own** GTA San Andreas installation (`models/`, `data/`,
> `audio/`, ...); the initial data of `gta_sa.exe` 1.0 US is built in (`crates/sa-image`), so the exe itself is
> optional (given, it is checked by SHA-256). This project is not affiliated with or endorsed by Rockstar Games or Take-Two Interactive.

## Contents

- [Status](#status)
- [Quick start](#quick-start)
- [How it works](#how-it-works)
- [Repository layout](#repository-layout)
- [Development](#development)
- [Documentation](#documentation)
- [Acknowledgements](#acknowledgements)

## Status

| Area | State |
|---|---|
| Native Linux build | Boots to the main menu, New Game, free roam at Grove Street: walking, sprinting, jumping, fighting, vehicles (enter, drive, exit, jacking), traffic and pedestrians, audio |
| Story | The opening mission runs natively through the airport cutscene, the police-car ride and the drop-off; missions are being brought up one by one |
| Browser build | Same engine in a web worker (OffscreenCanvas, WebGPU / WebGL2, AudioWorklet), full-window and fullscreen; the native window and the page are two backends of one front end (`sa-game` `frontend.rs`: one input pipeline) |
| Without `gta_sa.exe` | The exe's initial data is built in (`sa-image`, [ADR-005](docs/arch/ADR-005-pure-build.md)): natively the exe is optional (`--image exe\|builtin\|check`), the browser never reads it. The third-party paths are native too: gallery photos (JPEG), PNG, user tracks (OGG / MP3 / WAV). Not available: WMA user tracks (no pure-Rust decoder) and, in the browser, the gallery photo (black: wasm32 cannot read the frame back within the call); both are in the ROADMAP's divergence ledger |
| One executable | `sa-pack` appends a game folder to the engine: one ELF with the engine and the game, mods beside it ([`docs/tools/sa-pack.md`](docs/tools/sa-pack.md); private use only) |
| Mods | WebAssembly mods on a generic API (API 1.16, [`docs/mods/`](docs/mods/getting-started.md)): Rust SDK `sa-mod`, wasmtime natively, the browser's WebAssembly on the web; first-party mods in [`mods/`](mods/) (`resolution`, `samp`), examples in [`examples/mods/`](examples/mods/) |
| SA:MP | The samp mod ([`docs/samp/README.md`](docs/samp/README.md)) joins 0.3.7-R4 / open.mp servers natively and in the browser: server browser, class selection (`<<` `>>` `Spawn`), chat, dialogs, scoreboard, textdraws, nametags, objects. The engine itself has no SA:MP code |
| Verification | 6,496 of the 15,318 non-excluded functions (42.4 %) are verified at L2 or L3 against the original; 13,166 (86 %) are ported in all (`catalog/state.csv`). Every recording of the corpus (13) replays bit-identical (17 subsystem hashes per frame) with the verified ports on. Frontier: 2 functions that ported code calls are still unported (`tools/verify/frontier.py --no-branches`), 40 stay original by design (`catalog/stays-original.csv`) |

Function coverage is tracked per subsystem in [`catalog/progress.md`](catalog/progress.md) (generated from
[`catalog/state.csv`](catalog/state.csv)); the work queue and decisions are in [`docs/ROADMAP.md`](docs/ROADMAP.md),
the step-by-step history in [`docs/WORKLOG.md`](docs/WORKLOG.md), and the current hand-off in
[`docs/CONTINUE.md`](docs/CONTINUE.md).

## Quick start

Full instructions: [machine setup](docs/GETTING-STARTED.md#2-machine-setup), [game files](docs/GETTING-STARTED.md#3-your-game-files), [build](docs/GETTING-STARTED.md#4-build) and [run](docs/GETTING-STARTED.md#5-run-it) in the getting-started guide.

```sh
# native (32-bit Linux)
make build                        # cargo build --release --target i686-unknown-linux-gnu -p sa-game
make run GAME=/path/to/gta-sa     # windowed, real keyboard and mouse

# browser
make web                          # wasm32 build into web/pkg
tools/web/serve.sh --game /path/to/gta-sa        # then open http://localhost:8642/?autostart=1

# SA:MP is a mod (docs/samp/README.md): natively `make run-samp`; in the browser
make web-mods && mods/build.sh
sa-udp-proxy HOST:PORT --bind 127.0.0.1:7781 &   # the server to relay to (cargo run --release -p sa-udp-proxy -- ...)
tools/web/serve.sh --game /path/to/gta-sa --mods target/mods   # ?mods=resolution,samp&proxy=ws://127.0.0.1:7781

# one executable with the engine and your game folder (private use only)
make pack GAME=/path/to/gta-sa    # target/pack/sa-gta
```

The game folder needs no `gta_sa.exe`; when it holds one, it must be 1.0 US (checked by SHA-256).

`make help` lists every target.

## How it works

The original game is replaced from the inside out, one function at a time, and every step is checked against it.

```mermaid
flowchart LR
    subgraph A["Phase A — inside the original (verification)"]
        exe["gta_sa.exe under Wine"] --> hook["sa-hook.dll<br/>Rust ports as hooks,<br/>switchable per function"]
        hook --> oracle["oracle: L1 random inputs<br/>L2 every real call<br/>L3 whole replays"]
    end
    subgraph B["Phase B — native"]
        game["sa-game (i686 Linux)<br/>legacy address arena<br/>address registry"] --> plat["sa-platform<br/>window · input · audio · fs"]
        game --> gpu["sa-rw-wgpu<br/>D3D9 seam on wgpu"]
    end
    subgraph C["Phase C — browser"]
        wasm["sa-game (wasm32)<br/>web worker"] --> web["WebGPU / WebGL2<br/>AudioWorklet · OPFS"]
    end
    ports["ported subsystems<br/>sa-core · sa-world · sa-ped · sa-veh · sa-ai · sa-pop<br/>sa-script · sa-render · sa-rwcore · sa-audio · …"] --> hook
    ports --> game
    ports --> wasm
    image["sa-image<br/>built-in initial data"] --> game
    image --> wasm
    mods["WebAssembly mods<br/>mods/samp (samp-rs) · mods/resolution"] --> host["sa-mod-host<br/>mod API (sa-mod-api)"]
    host --> game
    host --> wasm
```

- **Phase A** runs the original executable with our DLL injected. Every ported function is a hook that can be
  switched between Rust and the original at run time, which is what makes exact comparison possible
  ([`docs/PLAN.md`](docs/PLAN.md), [`docs/verify/HOWTO.md`](docs/verify/HOWTO.md)).
- **Phase B** runs the same ports as a native 32-bit Linux program: the original data sections are mapped at their
  original addresses (filled from the built-in image `sa-image`, or from the user's exe) and an address registry
  dispatches every call to its port
  ([`docs/arch/platform.md`](docs/arch/platform.md)).
- **Phase C** is the same program built for `wasm32`, where pointers are 32-bit too, so the same layout holds.
- Code structure follows [ADR-001](docs/arch/ADR-001-globals-and-layouts.md) (globals, layouts, calls into the
  original, hook registration), [ADR-002](docs/arch/ADR-002-partial-ports.md) (partial ports) and
  [ADR-003](docs/arch/ADR-003-code-architecture.md) (architecture and patterns: ports and adapters, one source of
  truth, typed views, layering), [ADR-004](docs/arch/ADR-004-mods.md) (the WebAssembly mod API, SA:MP as a mod) and
  [ADR-005](docs/arch/ADR-005-pure-build.md) (the build without `gta_sa.exe`).
  [ADR-006](docs/arch/ADR-006-typed-game-structures.md) (typed game structures instead of raw offsets) is accepted
  and in progress.

## Repository layout

| Path | Contents |
|---|---|
| [`crates/`](crates/) | The Rust workspace: one crate per original subsystem (`sa-ai`, `sa-anim`, `sa-audio`, `sa-cam`, `sa-hud`, `sa-input`, `sa-ped`, `sa-pop`, `sa-render`, `sa-rwcore`, `sa-script`, `sa-stream`, `sa-veh`, `sa-weapon`, `sa-world`), the core (`sa-core`, `sa-math`, `sa-macros`, `sa-ports`, `sa-types`), the built-in image (`sa-image`), the platform and front ends (`sa-platform`, `sa-rw-wgpu`, `sa-game`, `sa-pack`), the mod API (`sa-mod-api`, `sa-mod` SDK, `sa-mod-host`, `sa-access`: game state through handles), networking (`sa-net`, `sa-udp-proxy`), the verification harness (`sa-hook`, `sa-launcher`, `sa-oracle`, `sa-oracle-format`, `sa-testkit`) |
| [`mods/`](mods/) | First-party WebAssembly mods: `resolution` and `samp` (SA:MP); `mods/build.sh` builds them into `target/mods` |
| [`examples/mods/`](examples/mods/) | Example mods for the SDK (`hello`, `trainer-hud`, `courier`, `net-ping`, `broken`) |
| [`samp-rs/`](samp-rs/) | The Rust SA:MP 0.3.7-R4 client (its own Cargo workspace, with the adapter traits `sa-samp-api` the samp mod implements) |
| [`catalog/`](catalog/) | The function catalogue of `gta_sa.exe` 1.0 US: every function, its subsystem, call graph, layouts and port state (addresses and names only) |
| [`docs/`](docs/) | Plan, roadmap, architecture decisions, per-subsystem specifications, verification reports |
| [`tools/`](tools/) | Catalogue builders, code generators, the end-to-end and verification harness, web tooling |
| [`web/`](web/) | The browser front end (page, worker, audio worklet) |

## Development

```sh
make check        # the writer gate (17 steps): clippy (host, i686, wasm32), builds, hook registration tests, L1, queue, bindings, state.csv, structure, commit messages
make test         # fast tests: hook registration checks and core crates
make verify TAG=mytag LANES=1,2,3   # verify-all: every recording replayed with the ports on (Wine lanes)
make frontier     # functions that ported code calls but that are not ported yet
make structure    # ADR-003 checks: one binding per original address, no new copies across crates, platform cfgs only in backends, crate layers
make dupes        # functions defined in more than one crate (ADR-003: one definition, in its owning crate)
make bindings     # regenerate the one-per-address orig! bindings (crates/*/src/bindings.rs) from catalog/bindings.csv
```

How a function is ported, verified and promoted: the getting-started guide, [how a function gets ported](docs/GETTING-STARTED.md#7-how-a-function-gets-ported) and [how ports are verified](docs/GETTING-STARTED.md#8-how-ports-are-verified).

## Documentation

| I want to… | Read |
|---|---|
| set up the machine and run something | [Getting started: setup, build, run](docs/GETTING-STARTED.md#2-machine-setup) |
| understand the method (phases, oracle levels, definition of done) | [`docs/PLAN.md`](docs/PLAN.md), [Getting started: what this project is](docs/GETTING-STARTED.md#1-what-this-project-is) |
| know the code rules and patterns | [`docs/arch/ADR-003-code-architecture.md`](docs/arch/ADR-003-code-architecture.md) |
| port a function | [Getting started: porting](docs/GETTING-STARTED.md#7-how-a-function-gets-ported) |
| verify ports against the original | [`docs/verify/HOWTO.md`](docs/verify/HOWTO.md), [Getting started: verification](docs/GETTING-STARTED.md#8-how-ports-are-verified) |
| see what is done and what is next | [`catalog/progress.md`](catalog/progress.md), [`docs/ROADMAP.md`](docs/ROADMAP.md), [`docs/CONTINUE.md`](docs/CONTINUE.md) |
| write a mod | [`docs/mods/getting-started.md`](docs/mods/getting-started.md), [`docs/mods/api.md`](docs/mods/api.md), [ADR-004](docs/arch/ADR-004-mods.md) |
| run without `gta_sa.exe`, or as one executable | [ADR-005](docs/arch/ADR-005-pure-build.md), [`docs/tools/sa-pack.md`](docs/tools/sa-pack.md) |
| run SA:MP natively or in the browser | [`docs/samp/README.md`](docs/samp/README.md), [`docs/samp/web-proxy.md`](docs/samp/web-proxy.md) |

## Acknowledgements

- [gta-reversed](https://github.com/gta-reversed/gta-reversed) — its reversed C++ is a reading aid for many ports;
  where it differs from the 1.0 US bytes, the bytes win ([`catalog/gr-deviations.csv`](catalog/gr-deviations.csv)).
- [open.mp](https://www.open.mp/) — the server used for local SA:MP testing.
- [wgpu](https://wgpu.rs/), [winit](https://github.com/rust-windowing/winit), [cpal](https://github.com/RustAudio/cpal),
  [unicorn](https://www.unicorn-engine.org/) and the rest of the Rust ecosystem this builds on.
