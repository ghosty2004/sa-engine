# SA:MP in sa-engine

## Running SA:MP (the samp mod)

The engine is a GTA SA rewrite only; SA:MP runs as a mod (`mods/samp`, docs/arch/ADR-004-mods.md §4.1d): samp-rs's
client (`samp_client::hosted`) on the generic mod API, its UI samp-rs's own (`samp-rs/crates/samp-overlay`: the glyph
atlas, `DrawText` layout and skin drawn as overlay images and quads, textdraws in the game's font and textures).
Build the game with mods and the first-party mods:

    cargo build --release -p sa-game --features mods --target i686-unknown-linux-gnu
    mods/build.sh                       # target/mods/{resolution,samp}

Natively (multiplayer; single player is the same game without the samp mod, `make run`; `make run-samp` builds and
runs the line below):

    sa-game --game GAME_DIR --start-in-world --mods target/mods/resolution,target/mods/samp

`--mods` takes one or more folders, comma-separated, in load order (a folder holding `mod.toml` is one mod, any other
folder loads each mod folder in it). The mod turns the game's start screens off and gives the game its own main
script (as samp.dll does), so the game goes straight into that script's world; `--start-in-world` is not needed and
changes nothing then. What the mod changes in the game, patch by patch: `docs/samp/patch-parity.md`. In the browser (`FEATURES=mods tools/web/build.sh`, `tools/web/serve.sh --game GAME_DIR --mods target/mods`,
`sa-udp-proxy HOST:PORT --bind 127.0.0.1:7781` running): `?mods=resolution,samp&proxy=ws://127.0.0.1:7781`.

SA:MP's own UI files are the user's (never shipped): copy `sampgui.png`, `mouse.png` and `sampaux3.ttf` from the SA:MP
install and `gtaweap3.ttf` from the GTA folder into the mod's folder (`target/mods/samp/`; `arialbd.ttf` too for the
original UI font, else Liberation Sans Bold). Without them the controls are flat and the cursor the platform's.
`samp.saa` from the SA:MP install in the same folder gives the game samp's own `main.scm` and `script.img` (its stunt
bonus, garages, ...); without it the mod runs samp-rs's minimal main script.

SA:MP's own game data is the user's too: copy the files of the SA:MP install's `SAMP` folder (`SAMP.img`,
`custom.img`, `SAMPCOL.img`, `SAMP.ide`, `CUSTOM.ide`, `SAMP.ipl`, `samaps.txd`, `blanktex.txd`) into the mod's folder.
The manifest's `[data]` (docs/mods/api.md, "Game data") has the game load them with its own data at start-up: SA:MP's
object models 18631..19999, their collision, its cull zones, its "SAMP" animation library (`SAMP.ifp` inside
`SAMP.img`) and the `samaps` / `blanktex` texture dictionaries. Without them the mod runs and the server's objects,
pickups and attachments with those models are refused (the log names the missing files).

Joining: once the world runs the mod covers it with its connect screen, a server browser, until the server accepted
the join (backdrop: the game's own loading screens). Tabs: Internet (the open.mp list, `https://api.open.mp/servers/`,
fetched through the mod API's HTTP requests; search, hide full / empty / locked, order by players / ping / name),
Favourites, Recent (servers joined, newest first) and Direct connect (`HOST:PORT`); the selected server's ping, rules
and players come from SA:MP's UDP query. Keys: Left / Right tabs, Up / Down / Page Up / Page Down select, Tab the next
field, Enter connect, Insert / Delete add / remove a favourite, Space query the selected server, F2-F4 filters, F5
refresh, F6 order, Esc cancels a join; the mouse clicks tabs, rows (double click: connect), fields and buttons, the
wheel scrolls. The manifest asks for `net = ["udp:user-approved"]`: the first time the mod connects to a server the game
(the mod host, not the mod) asks "SA:MP wants to connect to HOST:PORT. Allow it?" (Y / Enter, N / Esc) and remembers
the answer per mod (queries go only to servers the user allowed before or asks for; natively `$SA_MOD_DATA` or `~/.local/share/sa-engine/mods/sa-engine-host/net.samp`, in the browser
the page's IndexedDB). The mod's settings are keys of its storage (natively `.../sa-engine/mods/samp/`, in the browser
IndexedDB), each also read from a file of the same name in the mod's folder when the storage lacks it (how a page,
whose storage starts empty, gets them): `server`, `name`, `favourites`, `recent`, `server_list_url` (another list in
the open.mp format), `query_allowed` (servers the screen may query), an `auth_table.txt` replacing the built-in auth
table, and for headless runs `auto_connect` /
`auto_spawn` (`1`). `ui_scene` = `ref` shows samp-rs's reference UI scene without a server
(`samp_client::ui::scene`, for comparisons with screenshots).

Tests with our own open.mp server copy: `tools/e2e/samp/mod-join.sh` (native; `UX=1`: through the connect screen and
the approval prompt with scripted keys, `UX_APPROVED=1` without the prompt, `RESOLUTION=WxH` with the resolution mod;
the Internet tab reads a local fixture list, never the public one; `BOT=1`: samp-bot joins as a second player; `EXTRA_CMDS`: textdraws, dialogs)
and `WEB=1 tools/e2e/samp/mod-join.sh` (headless Chromium through sa-udp-proxy). The objects scenario
(`tools/e2e/samp/objects.cmds`: a mapping with materials, moving and turning objects, an object on the player and one
on a bone, a removed house, a far teleport and back) runs on both hosts: `CMDS=tools/e2e/samp/objects.cmds
tools/e2e/samp/mod-join.sh` and `LANE=2 CMDS=... tools/e2e/samp/samp-rs-ab.sh DLL_DIR NAME` (the DLL under Wine,
screenshots and the client's object table at each `shot|`). The floor scenario (`tools/e2e/samp/floor.cmds`: the
player stands, walks and sprints on floors of SA:MP's and stock models high above the street) runs the same way;
`tools/e2e/samp/floor-drift.py SERVER_LOG...` tabulates from the server's logs how far the player drifts standing,
moves, and slides after stopping on each floor, and `--frames` checks from the mod's own per-frame dump that the
player picks up and loses speed on the objects as on the street (the game option `StandingSpeedClamp` off).

The crash hunt is defined as one soak.sh run with its defaults (four gamemodes, 15 minutes each, `SEED=1`) in
which every run ends CLEAN. Run on 2026-12-13 (sa-game with the API 1.21 samp mod): sampcov, gungame, derby and
simpletdm CLEAN, 0 crash reports, 0 panics, 1327-1497 commands each (the first sampcov run was cut by the script
being edited while it ran and was run again alone). RPCs the hosted client logged as not applied: 17, 35, 55, 133.

Soak and crash hunt: `tools/e2e/samp/soak.sh [OUT]` (default `target/samp-soak`) runs the samp mod headless against
the same private server copy for `MINUTES` (default 15) per run, one run per gamemode in `RUNS` (default `sampcov
gungame derby simpletdm`: our coverage gamemode, then the server's own with `sampcov.pwn` as a filterscript beside
them, plus the `npc_trains` filterscript). Beside each gamemode `tools/e2e/samp/chaos.py SEED` drives a random
command list (`SEED`, default 1, run k uses SEED + k): teleports over the whole map (Los Santos, San Fierro, Las
Venturas, countryside, sea, sky, interiors and other virtual worlds, far outside the map), bursts of vehicles, objects
(also SA:MP's own and invalid ids), pickups, checkpoints, map icons (also past the 64 radar sprites), actors and
animations (also unknown libraries and names), weapons, skins, weather and time (also out of range), text draws,
dialogs, menus, NPCs (open.mp's NPC component), `gmx` and server kills and restarts. sa-game writes its crash
reports (fault, Rust call chain, the last mod log lines) to `OUT/RUN/crashes/`; `OUT/summary.txt` has one line per
run (CLEAN, or CRASH with the reports' first lines). Ports: `SAMP_PORT` (default 7923), `LIST_PORT` (7924), the lock
`SAMP_LOCK` (`crashhunt.lock`); in a worktree set `SA_ROOT` to the checkout with `re/` and `wine/`. The pieces are
mod-join.sh options and work alone too: `GAMEMODE=NAME`, `FILTERSCRIPTS=a,b`, the commands `restart|S` (server
SIGKILL, S seconds, start), `SOAK_SECONDS` and `KILL_AFTER=1`; crash reports go to `OUT/crashes` in every mod-join run.

The mod's objects (`samp_client::hostedobjects`, API 1.9): RPC 44 / 45 / 46 / 47 / 99 / 122 / 75 / 84 / 169 / 113 and
RemoveBuildingForPlayer (43) run the DLL client's rules (`worldents`: create order, MoveObject motion, the bone
placement of attached objects) on the mod API's objects. Not on the mod: material text, the blank material texture
(SA:MP's `blanktex.txd`, which the mod's data loads into its slot, is not used by it yet), samp's own far-object
pass (draw distance above 300), the object editor and selection (RPC 27 / 28 / 116 / 117). SA:MP's own object models (18631..19999) come from the mod's `[data]` (above); 0.3.DL's custom models
(RPC 179 / 183 / 184) are dormant in 0.3.7 R4 and ignored by both clients (docs/ROADMAP.md, divergence ledger).

On the original `gta_sa.exe` samp-rs stays a DLL (`samp_client.dll`, samp-rs's own build and tests).

## e2e results on the mod host (2026-12-12)

The samp-rs e2e scenarios on both hosts against our open.mp 1.6.7 copy (`re/samp/server`, loopback only). The
DLL client's scenarios (`samp-rs/tools/e2e/*.sh`) drive samp.dll's control channel; on the mod host the same
scenarios run through `tools/e2e/samp/mod-join.sh` (goal.txt: connected, spawned, the server's commands acknowledged,
the walk seen by the server, with `BOT=1` samp-bot streamed in and removed) and on the DLL host through
`tools/e2e/samp/samp-rs-ab.sh` (the original gta_sa.exe 1.0 US under Wine, lane 6).

| scenario | mod host, native (i686, `--features mods`) | mod host, browser (`WEB=1`, headless Chromium, sa-udp-proxy) | DLL host (Wine) |
|---|---|---|---|
| join / goal (`BOT=1`) | PASS 6/6 | PASS 6/6 | PASS |
| connect screen + approval prompt (`UX=1`) | PASS 4/4 | not scripted (the page gets no Enter) | - |
| world (`SCENARIO=world`, `FRAMES=7000`) | PASS | - | PASS (also 2026-12-13) |
| parity (`SCENARIO=parity`, `FRAMES=7000`) | PASS | - | PASS |
| keys (`SCENARIO=keys`) | PASS | - | PASS |
| objects, remote-sync, adapter, deathmenu, trains (`npc_trains`), enex, floor, samp-models (`CMDS=`, `FRAMES=7000`) | PASS 4/4 each | - | PASS each (2026-12-13) |
| samp-rs's feature scenarios as command lists with `expect|` checks (`CMDS=tools/e2e/samp/feat.cmds`: FEAT-A's F4 and the scoreboard's double click, 2026-12-14) | PASS 9/9 | - | PASS 3/3 (server checks, 2026-12-14) |
| the local player's behaviour RPCs (`CMDS=tools/e2e/samp/behaviour.cmds`: wanted stars, ammo, drunk level, world bounds, spectating, camera on an object, death message, ClientCheck's clock, 2026-12-14) | PASS 17/17 | - | (samp-rs `m8b.sh`) |
| 3D text labels and the camera target (`SA_GAME_WALK=0:0 CMDS=tools/e2e/samp/targets.cmds`: labels at a point, with the line-of-sight test, on a vehicle and on a player; RPC 168 for a vehicle, an NPC, an actor and an object, 2026-12-14) | PASS 12/12 | - | PASS 4/4 (server checks; the same RPC 168 sequence) |
| ClientCheck type 2, Car Jacked, the pause map's click (`SA_GAME_WALK=0:0 CMDS=tools/e2e/samp/session.cmds`: type 2 on foot and driving, an NPC put in the driver's seat, Esc / Down Down / Enter then a right click on the map, 2026-12-14) | PASS 6/6 | - | PASS 4/4 (server checks; the same physical-flag words) |
| Server vehicles beyond the original pool (`SA_GAME_WALK=0:0 CMDS=tools/e2e/samp/vehicles.cmds`: 130 cars in a grid by Grove Street, 2026-12-14) | PASS 2/2 (130 streamed in; the cars inside the houses burn: ledger) | - | PASS 1/1 (130 streamed in, none burning) |
| The local player's aim sync, 203 (`SA_GAME_WALK=0:0 CMDS=tools/e2e/samp/aim.cmds`: the server's GetPlayerCamera* on foot, under a fixed camera, driving, 2026-12-14) | PASS 3/3 (modes 4 / 15 / 18, the same front, position, zoom and aspect as the DLL client) | - | PASS 3/3 |

Fixed on the way: the browser's fuel meter charged every loop iteration for all operators up to the next loop
header, so the samp mod's `sa_init` (the UI font atlas) ran out of fuel in the browser only; it now charges each
straight-line run as it executes (as wasmtime counts natively). `UX=1` starts the scripted walk later (the join
through the screen lands after iteration 1000). The 1800-frame default is too short for the world and parity
scenarios (the game exits mid-scenario and the server drops it); they need `FRAMES=7000`.

Not run: a SA:MP 0.3.7-R4 server (`samp03svr`) is not in `re/samp/` (only open.mp 1.6.7, which speaks the 0.3.7
protocol), so the 0.3.7-R4 column is still open.

## What the SA:MP client needs from gta_sa.exe (static inventory)

Goal: find out which gta_sa.exe 1.0 US functionality the SA:MP client depends on, so that an
"SA:MP-playable standalone" milestone can be scoped. The client in question is samp-rs, which reproduces
samp.dll 0.3.7-R4. The inventory is static only. Section 6 lists what the dynamic measurement still has to confirm.

Files (all generated by `docs/samp/samp_usage.py`, deterministic: two runs give byte-identical output):

| File | Content |
|---|---|
| `catalog/samp-usage.csv` | 1,199 rows, one per address/patch/field/opcode with its source `file:line` |
| `docs/samp/required-functions.csv` | one row per live catalogue function (15,486): direct?, which closure variants contain it, cut by samp? |
| `docs/samp/aggregates.json` | every number quoted below, plus the full lists (cuts, removed edges, features, opcodes, unresolved) |
| `docs/samp/samp_usage.py` | the generator: `.venv/bin/python -I docs/samp/samp_usage.py` (about 10 s, reads `samp-rs/`, never writes there) |

## 1. Inputs

* **samp-rs** `crates/samp-client/src/**/*.rs` (60 files): every hex literal and every `const` expression
  (`BASE + 0xC` is evaluated) whose value falls inside a gta_sa.exe section.
* **samp.dll patches** `samp-rs/docs/re/data/gta-patches-r4-annotated.csv` (third-party data, gitignored; the
  generator falls back to `re/samp/gta-patches-r4-annotated.csv`): 384 rows, which expand to 402
  address entries (rows that list several addresses are split).
* **Our catalogue**: `procedures.csv` (names, subsystem, state), `extents.csv` (body ranges, used to map an
  address inside a body to its function), `data-tables.csv` (vtables / function tables), global names
  (`tools/catalog/callgraph.py global_names`: gta-reversed + plugin-sdk), `callgraph.csv`, `rwsets.csv`,
  `script-commands.csv`, and plugin-sdk `VALIDATE_OFFSET` (4,142 field offsets) for struct fields. Vtable slot
  targets and the bytes at fall-through ends are read from `re/gta/1.0-US/gta_sa.exe`.

## 2. Method

### 2.1 samp-rs occurrences
* Comments are stripped. String literals are blanked, except those holding an x86 instruction (`naked_asm!`
  operands such as `"cmp dword ptr [esp], 0x59E8F9"`). `#[cfg(test)]` items are tracked: 18 addresses occur
  only in tests and get no row (they are counted in `aggregates.json`).
* Values dropped as not being addresses: 15 outside every game section (colours), 5 range bounds of
  plausibility checks (`(0x80_0000..=0x90_0000).contains(&vt)`), 1 BASS flag word, 1 constant that only
  serves as the base of derived constants (the derived addresses are listed). 622 distinct addresses remain.
* Location (`loc`): `fn-entry` (a catalogue entry), `fn-body` (inside a body, mapped through `extents.csv`),
  `code-unmapped` (code bytes outside every body; these are the indirect-jmp slots samp writes into padding),
  `vtable` / `vtable-slot` (inside a `data-tables.csv` vtable, slot target read from the exe), and
  `data:<section>` (global name taken from gta-reversed / plugin-sdk, `X+0xNN` for fields of a named global).
* Kind is decided from the statement that holds the address, plus every non-test use of the constant's name:
  * `call`: `transmute` to an `extern` fn type, the `call*/thiscall*/cdecl*` helpers, `Op::Call`, or `orig = const`.
  * `hook`: `hook_call`, `hook_jmp`, `retarget_branch`, `swap_pointer`, indirect-jmp installers, or a write
    through the patcher onto a vtable slot. Hook continuation/resume addresses (`*_RESUME`, `*_CONTINUE`,
    `resume = const`) and return-address tests in hook stubs also count as `hook`, because they pin the
    original code layout.
  * `patch-disable`: a NOP or RET write. `patch-modify`: other byte writes into code.
  * `global-read` / `global-write` (both access types land in `also`). `global-access` means an operand of a
    hook stub where reads and writes are not separated.
  * `code-compare`: the code address is compared against a value. Examples: a caller list, or the original
    vtable target used to pick a handler.
  * `patch-operand`: a value that sits in the same statement as a samp patch site, i.e. the expected original
    target or the global being relocated.
* An address that equals a samp.dll patch site takes that row's kind. Its `patch_rows` column links back to
  the CSV line. Nine addresses that the rules could not classify were decided by hand (`SRC_MANUAL` in the
  script, one reason each, e.g. `AudioEngine` is passed as `this`).

### 2.2 samp.dll patch rows
* Hook kinds (`hook-call`, `hook-jmp`, `hook-jmp-indirect`, `call-retarget`, and `pointer-redirect` into
  samp code) count as `hook`. `pointer-redirect` into samp data counts as `patch-modify` (relocated tables:
  sector grid, model stores, colour table, float operands).
* Each of the 156 NOP / byte / data rows was read against its `effect` text and classified by hand
  (`PATCH_MANUAL` in the script). `patch-disable` means a game feature is switched off; it carries a `feature`
  label. `patch-modify` means behaviour or a limit changed. `global-write` means a game variable is set.
  `dead` marks samp.dll dead code (never applied). `code-read` is the auth check that reads code bytes.
* For every row the replaced instruction's call target (`orig: call 0x…`) is recorded. For vtable slots, the
  function the slot held is recorded.

### 2.3 needs
`implement-1:1`: call, hook, patch-modify, global, code-compare, patch-operand, struct-field, scm-opcode.
`option-off`: patch-disable. `n/a`: dead patches, the auth code read, and one opcode declared but unused.
Result: 1,068 rows `implement-1:1`, 115 `option-off`, 16 `n/a`.

### 2.4 Struct fields and opcodes
* Struct fields come from two sources. (a) Offset constants documented with a `` `Class::member` `` and used
  in an addition. (b) Inline `var + 0xNN` in a read/write, with the class guessed from the variable name
  (`ped` → CPed and so on). The result is checked against plugin-sdk `VALIDATE_OFFSET` along the
  plugin-sdk base-class chain.
* SCM opcodes are the `pub mod op` constants in `script.rs` and `worldents.rs`. An opcode counts only if it
  is used outside tests. Each one is executed through `CRunningScript::ProcessOneCommand` (0x469EB0).

## 3. Closure rule

Direct set (A): every live catalogue function that one of the following points at:
* a `call`, `hook`, `patch-modify`, `patch-disable` (body site), `code-compare` or `patch-operand` row;
* the original callee of a hooked call site (`hooked-callee`);
* the function a hooked vtable slot held;
* the `ProcessCommands…` range function of every opcode used.

Transitive closure: depth-first over `callgraph.csv` edges of kind `call`, `tailcall`, `virtual`,
`virtual-override`, `indirect-ghidra`, `eh-unwind` and `fnref` (callbacks), restricted to live catalogue
functions (no `excluded`, no `X-*`). Added on top:
* **Fall-through edges** (8). A body range that ends exactly at another entry, without ret/jmp/int3, falls
  into it. Notable case: `Win::NOTSA_WinMain` falls into 0x7487cf, which gta-reversed names
  `Input::Initialise`. That address holds the rest of WinMain in 1.0 US. Without this edge, `CGame::Initialise`
  is unreachable.
* **Instantiated tables** (variants C/E/F/G). When a reached function references a `data-tables.csv` table
  (any access in `rwsets.csv`: constructors store the vptr, code loads a callback table), every function in
  that table becomes reachable. This stands in for the 2,791 unresolved virtual-call sites.

samp's disables shape the closure. 3.1 lists the cuts; 3.2 lists what was deliberately left out.

### 3.1 Cuts applied
* **Cut functions** (8): init-time entry patches (`ret` / `xor eax,eax; ret`). Their bodies never run, so
  they are neither roots nor traversed: `CStreaming::InitImageList`, `CStreaming::DeleteAllRwObjects`,
  `CHud::SetHelpMessage`, `CFileLoader::LoadPickup`, `CPlayerPed::FindWeaponLockOnTarget`,
  `FindNextWeaponLockOnTarget`, `CPopulation::AddPed`, `CAutomobile::ProcessFlyingCarStuff`.
* **Removed edges** (23): a NOPed call (init time, not a runtime toggle) removes the edge caller → callee,
  but only when that caller has exactly one call site of that callee. Examples: `CGame::Process` → `CReplay::Update`,
  `CTheCarGenerators::Process`, `CCutsceneMgr::Update`, `CPlantMgr::Update`, `CCarCtrl::GenerateRandomCars`,
  `CCoronas::DoSunAndMoon`; `Idle` → `CRealTimeShadowManager::Update`. The full list is in
  `aggregates.json/removed_call_edges`.
* **Moot containers**: a function that is direct only because it contains a disable site, and that nothing
  else reaches, is not a root. The only case is `CCarCtrl::GenerateRandomCars`: its plane NOP is moot,
  because the function itself is NOPed out of `CGame::Process`.

### 3.2 Not cut
* Runtime and temporary RET patches stay in the closure: input lock, `CClock::Update`, `SetStatValue`,
  `CCamera::Fade`, `RebuildPlayer`, `ClumpCollisionStreamRead` and `CVehicle::SetupRender`. The game still
  runs these functions in some states, or before the patch is applied.
* NOPed blocks that contain calls are not cut (rows 167, 188, 215/217, 205, 361): only single-call NOPs are
  modelled.

## 4. Results

### 4.1 Rows
* samp-rs: 622 distinct game addresses. Rows by kind: hook 157, patch-modify 194, call 96, patch-disable 55,
  global-read 56, global-write 38, code-compare 17, patch-operand 13, global-access 5. On top of that come 62
  struct fields and 104 opcodes (103 used).
* samp.dll: 384 rows, 402 entries. By kind: patch-modify 220, hook 103, patch-disable 60, global-write 14,
  dead 4, code-read 1. The addresses of 362 rows also appear in samp-rs.
* Struct fields: 140 occurrences, 62 distinct. plugin-sdk check: member+offset match 29, offset match 55,
  offset not in plugin-sdk 34, class unknown 22 (inline offsets). No offset contradicts plugin-sdk.

### 4.2 Functions (live catalogue = 15,486; excluded/X-* not counted)

| Variant | Functions | Meaning |
|---|---:|---|
| A direct | **317** | named by a samp row (gr-reversed 237, unknown 45, gr-unreversed 27, called-only 8) |
| B samp roots, resolved edges | 6,037 | lower bound of what samp's entry points reach |
| C samp roots + instantiated tables | 9,559 | |
| D game + samp roots, resolved edges | 6,615 | roots add WinMain and `__MainWndProc` |
| **E game + samp roots + instantiated tables** | **10,425** | **proposed milestone scope** (67 % of live) |
| F = E without samp's cuts | 10,607 | 182 functions are unreachable only because of samp's cuts |
| G game roots only (no samp roots) | 9,226 | samp's roots add 1,199 over a plain static boot closure |

| Subsystem | direct | B | **E** | live total | not in E | unreachable only through samp cuts |
|---|---:|---:|---:|---:|---:|---:|
| AI | 21 | 797 | 3602 | 4112 | 510 | 3 |
| ANIM | 5 | 132 | 176 | 278 | 102 | 13 |
| AUDIO | 12 | 483 | 700 | 889 | 189 | 3 |
| CALLED-ONLY | 0 | 20 | 27 | 37 | 10 | 0 |
| CAM | 4 | 162 | 167 | 217 | 50 | 11 |
| COLL | 7 | 101 | 127 | 145 | 18 | 1 |
| CORE | 15 | 172 | 221 | 333 | 112 | 1 |
| HUD | 32 | 270 | 284 | 373 | 89 | 3 |
| INPUT | 4 | 116 | 125 | 161 | 36 | 1 |
| MATH | 1 | 65 | 76 | 112 | 36 | 4 |
| PED | 20 | 228 | 312 | 389 | 77 | 6 |
| PHYS | 6 | 63 | 68 | 79 | 11 | 0 |
| POP | 2 | 296 | 337 | 518 | 181 | 23 |
| RENDER | 19 | 477 | 651 | 907 | 256 | 24 |
| RW | 9 | 603 | 666 | 1815 | 1149 | 7 |
| SAVE | 0 | 23 | 34 | 48 | 14 | 0 |
| SCRIPT | 29 | 182 | 198 | 260 | 62 | 0 |
| STREAM | 26 | 272 | 353 | 593 | 240 | 7 |
| UNK-game | 9 | 507 | 836 | 2242 | 1406 | 18 |
| VEH | 31 | 407 | 612 | 808 | 196 | 12 |
| WEAPON | 12 | 103 | 119 | 190 | 71 | 2 |
| WORLD | 53 | 558 | 734 | 980 | 246 | 43 |
| **total** | **317** | **6037** | **10425** | **15486** | **5061** | **182** |

State of the E set: gr-reversed 6,507, unknown 2,879, gr-unreversed 659, called-only 380. Outside E:
unknown 3,033, gr-reversed 1,393, called-only 564, gr-unreversed 71.

**Reading:** samp does not shrink the engine much. Static reachability keeps two thirds of the catalogue,
because samp keeps the full frame loop (`Idle` → `CGame::Process`, rendering, streaming, script engine, AI
tasks via instantiated vtables). samp's own disables make only 182 functions unreachable. The 5,061
functions outside E are skip *candidates*, not proven skips. Unresolved indirect calls (function-pointer
variables, `call reg`) can reach them, so the dynamic measurement (§6) decides.

### 4.3 Features samp switches off (55 labels, 60 patch entries) — what the milestone may skip
Ambient population (`CPopulation::AddPed`, seating peds in cars), random traffic, car generators, ambient planes,
interior ambient peds, IPL pickups, interior pickups, cutscenes (`CCutsceneMgr::Update`), replay, plant manager,
sun/moon coronas, real-time shadows (update and return), speed blur, idle camera, single-player help boxes,
HUD vehicle name, HUD vital stats, zone-name display, "Wasted" message, menu map rectangle, loading-screen
splash rectangle, startup logos/intro (+ `gGameState` 5/8 writes and the menu flags: **main menu skipped**),
video-mode aspect filter, re-init on focus regain, weapon lock-on, event facial expressions, peds reacting to aimed
guns, Pay'n'Spray check, `CVehicle::SetDriver` freebies, flying-car physics, BMX fire ignition, sniper/rocket
"fire failed" sounds, ambient gunfire audio, cell-phone model, player idle animations, player anim-block release,
train passenger block, `Interior_c::Exit` in group exit, one unidentified `CPlayerInfo::Process` task block,
`ClearPlayerWeaponMode` in `ClearWeaponTarget`, streaming mass RW deletion and deletion after death,
game image-list registration. Runtime toggles: keyboard/mouse input and `RsMouseSetPos` while samp's UI owns
input, the game clock while the HUD clock is off, stat changes, the camera fade at spawn, CJ clothes rebuild,
`ClumpCollisionStreamRead` during samp model loads, and `CVehicle::SetupRender` (made RET by a hook body).
Per-row list: `aggregates.json/disabled_features`.

**Not a memory patch, but also off in SA:MP:** the single-player story. samp serves its own `main.scm` /
`script.img` from samp.saa (samp-rs `docs/phase3/saa2-notes.md`), so missions never load. Saving and loading
are never offered, because the menu is skipped. Static reachability cannot show either of these: the script
engine and `CGenericGameStorage` stay in E.

### 4.4 SCM opcodes (103 executed by samp-rs + 2 custom)
0053 009A 00A5 00A6 00BE 00C0 00FE 0107 0108 0109 0158 0159 015F 0160 0161 0164 0165 0168 016C 0173 0175 0187
018B 01B4 01B9 01E8 01EB 01F0 01F5 0213 0214 0215 0247 0248 0249 02A3 02A7 02A8 02AB 02AC 02BF 02CE 02EB 0321 0362
036A 0373 038B 03DE 03FE 0430 0446 0453 0470 04BB 04CE 04D7 04E4 04ED 04EE 052C 053F 0570 05C4 05CA 05CB 05CD 060B
0681 0685 069A 069B 06D5 06D6 06D7 06D8 06E7 06E8 06E9 06EA 06ED 070D 0713 0729 077E 07AC 07BD 07C7 07FE 07FF 0812
0840 0860 087E 0893 0920 0925 092F 0930 0936 0948 09BA 09C4. Declared but unused: 01B2. The custom opcodes
09C6 and 09D3 (patch rows 2/3) are installed in the `ProcessCommands2500To2599` jump table. Their handlers
live in samp, and the engine needs an extension point for them. The handler address and the
`ProcessCommandsXToY` range function of each opcode are in the CSV (`function`, `note`).
**Unknown:** the opcodes run by samp's own `main.scm`, `script.img` (18 streamed scripts) and helper threads.
These come from the user's samp.saa and are not listed here.

### 4.5 Unresolved (`aggregates.json/unresolved`, 22 distinct addresses)
* Unnamed catalogue functions: 0x4048e0 (samp-rs `POOL_GET_AT`), the stub 0x404cdc (target of the original
  `jmp` at 0x6D7C92), 0x6060a0, 0x621960 and 0x6348f0.
* Code outside every catalogue body:
  * 0x5647a0 (a sector reference, row 321);
  * 0x6d1874 (the `CVehicle::SetDriver` jump table, data inside `.text`);
  * the 21 `code-unmapped` indirect-jmp slots in padding. These are expected; samp writes them.
* Unnamed data: `.rdata` float constants 0x858ba4, 0x858ef0, 0x858f84, 0x859520/24, 0x859a90/94, 0x866b74/78
  and the string 0x859a6c (clock format). Also 0x86d1ec ("playidles"), 0xa4a474 (`ScriptSpace+0xB14`, SCM global
  709), 0xb5fcc8 (radio volume), 0xb6f858 (player weapon mode) and 0xb6f9cc (`TheCamera.m_mCameraMatrix` pos).
  These have names in samp-rs docs but no gta-reversed/plugin-sdk global name.
* Inline struct offsets whose class could not be guessed: 22 occurrences.
* Catalogue finding to pass on: in 1.0 US, 0x7487cf (gta-reversed `Input::Initialise`) is the tail of WinMain
  (fall-through, §3).

## 5. Proposed "SA:MP-playable standalone" milestone scope
1. **Implement 1:1:** the E set, 10,425 functions. Order: the 317 direct functions first (all hook targets,
   call targets and patch containers), then the B set (6,037), which is what samp's entry points reach over
   resolved edges.
2. **samp mode options (F13):** one option per samp patch entry. That is 60 `option-off` entries
   (55 feature labels) plus 220 `patch-modify` entries. Pool/limit sizes (15), sector/store/colour/model-pointer
   relocations (the 707-site model-pointer move is one row), the CFont stack frame (15) and the aspect constants
   become engine limits/options, not byte patches.
3. **Engine API (SAMP-API):**
   * 103 hook points: 41 call-site hooks, 4 jmp hooks, 18 indirect jmps, 1 call retarget, 39 slot/pointer
     redirects;
   * the 157 hook rows in samp-rs, including continuation addresses and return-address tests that assume the
     original code layout. In a Rust engine these must become explicit callbacks with caller identity;
   * 96 called functions, 99 globals and 62 struct fields that must keep their meaning;
   * the opcode runner for 103 opcodes plus two custom-opcode slots.
4. **May skip (pending §6):** the 5,061 functions outside E, plus the 182 that only samp's cuts make
   unreachable. By subsystem (live total, then not in E): RW 1,149 of 1,815, UNK-game 1,406 of 2,242, AI 510,
   RENDER 256, WORLD 246, STREAM 240, VEH 196, AUDIO 189, POP 181, CORE 112, ANIM 102. The story content
   (missions, saves, menus) is a further candidate. It stays in E statically but is never entered under samp
   (§4.3).

## 6. Dynamic measurement still needed (the confirmation step)

**Done (SAMP-1D): `docs/samp/dynamic.md`.** Executed set, closure misses, porting priority list
(`catalog/samp-priority.csv`), zero-hit check of the disables and executed SCM opcodes.

Run the original 1.0 US with samp.dll 0.3.7-R4 on an open.mp server, using our own Wine prefix and headless
display. Record executed game functions: INF-10 coverage, i.e. drcov, or entry breakpoints on all 15,486
catalogue functions. Scenarios: boot → connect → class selection → spawn → on foot → vehicles (car, bike,
boat, plane, heli, train) → weapons and damage → death/respawn → interiors → objects/pickups/textdraws/
dialogs/3D labels → disconnect. Then:
* intersect the result with E. Executed ∖ E reveals closure misses (unresolved indirect calls), and
  E ∖ executed gives the real skip list. Both are needed per subsystem;
* confirm each `patch-disable` feature never runs (e.g. `CReplay::Update` and the car generators have zero hits),
  and that the runtime toggles behave as described;
* log the SCM commands executed by samp's own scripts (samp-rs's tracer already has `SAMP_TRACER_SCRIPTS`) to
  close the opcode list of §4.4;
* run the samp handlers: for each hook, check whether it calls the original function. This decides whether
  the 29 `hooked-callee` functions and the vtable slot originals need 1:1 behaviour or only an interface.
