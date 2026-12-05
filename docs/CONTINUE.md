# Where to continue (state at 2026-11-19, evening)

**master** (`git log -1`): the SA:MP mod (`mods/samp`, mod API 1.16) now has the server browser, world entities,
objects and SA:MP's own models (data mods), death / respawn, menus, trains, remote players' syncs and markers, keys in
sync, samp.dll's game patches as game options (docs/samp/patch-parity.md: all 384 rows classified), the server's
disable enter/exits, the object-floor speed clamp, samp's weapon skills, gun-move step and frame limit; sa-game maps
the original's whole image and writes crash reports (`crashes/`); the access layer refuses arguments the game's
handlers trust. `target/play` is built from master. No agents running.

Open (docs/ROADMAP.md, MOD-2 row and divergence ledger): remote peds' aim pose and in-car keys, RPC 118 interior
change, textdraw model previews, audio streams, material text and colour slots, object editor, respawn fade time,
the remaining C-bug pace gap, landing after SetPlayerPos, the 66 / 130 vehicles case, the 66 patches still to switch,
web build tests of the new features; engine: `_rxD3D9VertexShaderDefaultLightingCallBack` 0x761170
(reached only through a callback table; blocks SA_GAME_SHADERS=1), the User Track Player falling silent after a
sample-rate switch (PURE-1 ledger), the browser photo read-back, verification promotion, READ-1 + PURE-2.

---

Earlier state (2026-11-14):

**Newest tree = branch `worktree-agent-ab80f5d4fe8147e79` (INTRO-2, docs/verify/integration-intro2.md): master
`97e55daf` + AUDIO-STREAM + INTRO-1 + SCRIPT-5 + the intro ports up to the BMX ride; verify-all IDENTICAL 13/13;
master fast-forwards to it.**
New Game now runs the intro natively (no `--start-in-world`, no `SA_GAME_SCRIPT_SKIP`, no stubs) through the airport
cutscene, the police-car ride and the drop-off in Jefferson ("Get on the bike."), 0 blocked to frame 6000; with keys
CJ rides the BMX into East Los Santos until the bike hits a ped (`CPed::KillPedWithCar` 0x5F0360, next blocker).
`--fixed-step` runs are deterministic again (the audio threads run cooperatively natively). Queue: 2395 unverified
hooks in 376 batches.

Previous state (2026-11-12 ~15:00):

**Integrated tree = branch `worktree-agent-a623a7f9d5dd59528` (INTEGRATE-10, docs/verify/integration-10.md), verified
IDENTICAL on all 13 recordings; master fast-forwards to it.** It is master `b89db5ae` (INTEGRATE-9) plus SAMP-FX:
- everything master had (INTEGRATE-7: native Linux game, AI-7/8, VERIFIER-9, VEH-3/4, WORLD, WRITER-SAMP, SAMP-UI;
  INTEGRATE-6: PORT-AI-7, VERIFIER-10/11 with 393 promotions; README + GETTING-STARTED);
- INTEGRATE-8 (WEB-3's tree): web build (wasm32, WebGL2/WebGPU, input, full window, menu cursor), SA:MP natively and
  in the browser via sa-udp-proxy, SAMP-4 (sa-samp write side, API v3) + SAMP-START + SAMP-UI-2, STD-15 driving,
  WRITER-NATIVE / WRITER-CLIMB picks, world6-1/2/3, WEB-AUDIO;
- samp-rs in `samp-rs/` (own Cargo workspace; sa-game takes samp-client/samp-proto/samp-saa from it by path,
  samp-rs takes sa-samp-api/sa-net from `crates/` by path; no external ~/samp-rs reference left in code or
  scripts; third-party auth table at `re/samp/auth_table.txt`, SA:MP client files at `re/samp/client`);
- the generator fix: `ai_patterns.py` keeps `unverified` for listed hooks until L1/L2/L3 (catalogue state
  `implemented` = written, not verified);
- SAMP-FX (INTEGRATE-10): skin change / class skins, animations, frontend sounds, hands up / special actions,
  give-weapon + HUD icon, HUD clock toggle, samp's main.scm / script.img by default in samp mode (no "Fat +" box;
  `SA_SAMP_SCM=0` keeps GTA's), `serve.py --samp-dir` (samp-demo.sh defaults `SAMP_DIR` to `re/samp/client`),
  WEB-AUDIO latency, SAMP-SCM, HELI-CONE (CHeli::SearchLightCone 0x6C58E0). Queue: 2329 unverified hooks in 344
  batches.

Branches below marked "in INTEGRATE-9" are done; the rest are still to integrate (each = its own commits; integrate
with picks, regenerate generated files with `--check` clean, then verify-all).

Branches:

| branch (worktree-agent-…) | head | content |
|---|---|---|
| a51e2199757a44c0b (WEB-3) **in INTEGRATE-9** | be0762be | the most complete combined tree: web build (wasm32, WebGL2/WebGPU, input, full window, menu cursor), SA:MP in the browser via the proxy, SAMP-4 + SAMP-START + SAMP-UI-2, STD-15 driving, WRITER-NATIVE / CLIMB picks, WEB-AUDIO. |
| a2a63a1cdd7fd3b05 (STD-15) **in INTEGRATE-9** | 804331df | enter car / drive / exit natively; stream-thread lock release; 0x5F3730 family hand ports |
| a6131240cce7c696b (WRITER-CLIMB) | ce867d6e | climb chain, garage doors |
| a6d319b53fd3185ec (WRITER-NATIVE) | 6367086e | sprint, fists, jump, collision freezes, garages |
| a33f0e44a9994a468 (WRITER-WORLD-2) **in FRONTIER-1** | 0174d246 | 74 WORLD ports incl. TriggerExplosionSectorList, protection chunks, interiors (not in WEB-3 except world6-2) |
| aa6be1d1b3cc0f218 (WRITER-SAMP-2) **in FRONTIER-1** | 855a5ba0 | FireInstantHit (detwin scrub must skip it), projectiles, water, checkpoint render |
| af11bd66b65e2aabf (SAMP-4) **in INTEGRATE-9** | c400fb81 | sa-samp-api v2/v3, sa-samp write side, samp mode toggles, native client samp_net.rs; (its samp-rs dependency is now `samp-rs/` by path) |
| afb099518e063a1b1 (SAMP-START) **in INTEGRATE-9** | cdf5dc34 | SA:MP startup 1:1 via samp.dll patch points (docs/samp/startup.md) |
| a0fec7b0bdae3c86c (SAMP-UI-2) **in INTEGRATE-9** | 3b9ca163 | SA:MP UI compared with the original client |
| abbdcb1da87a27a3c (SAMP-SCM) **in INTEGRATE-10** | 646e0f7b | samp's main.scm behind SA_SAMP_SCM=1 (blockers listed in docs/samp/startup.md) |
| a2404a204209682e4 (WEB-AUDIO) **in INTEGRATE-9** | e477afe4+ | browser audio (AudioWorklet + SharedArrayBuffer ring); latency tuning in progress |
| ab013435f0f3841aa (SAMP-FX) **in INTEGRATE-10** | a9db201d+ | sa-samp: skin change, one-off sounds, animations (in progress at hand-off) |
| aa4c0e8384f020c37 (INTEGRATE-6) **in INTEGRATE-9** | b766ecc3 | PORT-AI-7 + VERIFIER-10 on master + SA:MP verification (did not finish) |

Added after 11:45:

| branch (worktree-agent-…) | head | content |
|---|---|---|
| ab013435f0f3841aa (SAMP-FX) **in INTEGRATE-10** | e6e0528e | on WEB-3 be0762be: SA:MP files served to the browser (serve.py --samp-dir), skin change / class skins, animations, 17 frontend sounds, hands up, give-weapon + HUD icon, HUD clock toggle, samp's main.scm default (no "Fat +" box; includes HELI-CONE c47670e6 and WRITER-SAMP's search lights). Serves 127.0.0.1:8644 with open.mp 7813 + proxy 7781. The newest SA:MP tree. |
| a6df07424cbb59315 (HELI-CONE) **in INTEGRATE-10** | c47670e6 | CHeli::SearchLightCone 0x6C58E0 (in SAMP-FX's tree) |
| acc62cadcdbd3be53 (AUDIO-STREAM) **in INTRO-2** | 22e226f8 | CAEDataStream + lewton vorbisfile replacement, GetStreamID, 16-tap sinc mixer, native WAV tap; streams decode but the game holds the stream buffer at -10000 (open); web streams off by default (hang) |
| a43f6b653f2e96d67 (SCRIPT-5) **in INTRO-2** | 17a4881f | 31 callees of the first missions' opcodes (LOCATE helpers, CleanUpThisPed, AddPassenger …); per-mission remaining list in its hand-back (05EB StartPlaybackRecordedCar, 070A, 0637, 0723, 07F5 …) |
| newgame-1 (NEWGAME) (not in INTRO-2) | 5752d60e | New Game from the pause menu (CMenuSystem::Initialise native, CTaskComplexWaitForPed); its CAEDataStream port duplicates AUDIO-STREAM's — keep AUDIO-STREAM's |
| a2c16c35b48eab431 (INTRO-1) **in INTRO-2** | a87cf585 | New Game runs the real intro cutscene natively (no --start-in-world, no SCRIPT_SKIP); stops at the police-car ride: StartPlaybackRecordedCar 0x45A980, CleanUpThisPed (SCRIPT-5 has it), CTaskComplexDriveToPoint::IsTargetBlocked 0x6452C0 |
| ac8a20a070c956b08 (INTEGRATE-8) **in INTEGRATE-9** | 7fc5980a | WEB-3's whole tree on 518819bb; combined with master in INTEGRATE-9 |
| a1c6b8a6b0d220dec (FRAMELIMIT) | see branch | on master 9a40b1e6: the Display Setup frame-limiter toggle works natively (ON/OFF/ON/OFF, then 2,600 iterations of the Grove Street walk with 0 blocked, offscreen and in a window; the setting is saved and changes the pacing from 25 fps to uncapped). Ports (unverified): CRealTimeShadowManager::ReInit 0x706870 (the toggle resets the D3D device through the vsync flag), then 0x4AF700, 0x649020, 0x664590, 0x6648C0, 0x4AC920. CEventVehicleCollision::AffectsPed 0x4B2EE0 is CARJACK's file taken unchanged; CARJACK also has 0x4AC920, so keep one of each. SA_GAME_KEYS accepts `esc`. GetBeatInfo/GetTrackInfo run each iteration with the limiter off (0 blocked). verify-all framelimit-final with SA_UNVERIFIED=framelimit-render,framelimit-ai,carjack-1,stream-1,batch (18 hooks): IDENTICAL 13/13 |
| a271da3abdc02b710 (CARJACK) | see hand-back | on master 03c9d93e (FRAMELIMIT): car-jacking natively (batch carjack-1, 32 hooks + 1 native; AffectsPed 0x4B2EE0 and the CEventVehicleCollision dtor 0x4AC920 are FRAMELIMIT's registrations): slow drag-out tasks, jack events, CEventVehicleCollision::AffectsPed, LeaveCarAndFlee, CTaskComplexKillPedOnFoot base, DestroyCar(Armed), DragPedFromCar::CreateFirstSubTask, ScreamInCarThenLeave, OpenDoorFromOutside::MakeAbortable, GetCurrentCJMood; `SA_GAME_JACK` harness; 3 jacks in 3600 iterations with 0 blocked on the rebased head (WORKLOG). Next on other routes: GunControl::ProcessPed 0x625270, ProstituteSolicit 0x661BB0, KillPedOnFootMelee 0x626AC0/0x626D90/0x62BC10, GoToPointFine::ProcessPed 0x663540, UpdateCarAI police path |
| a386e2d86a077ef0c (SAMP-CLASSPANEL) | aaa5c109+ | on master 55ba72d4: SA:MP class-selection panel (`<<` `>>` `Spawn`) drawn by sa-samp-ui natively and in the browser, clicks → Left/Right/Shift in samp_net, sa-samp-api v4, trilinear GUI skin; compared with the original (overlay.md §6.2); open: GUI font 0 labels ~12 % narrower |
| a8dce841187c8089c (PEDHIT) | see branch | on master 4d97535d (verify-all IDENTICAL 13/13 with pedhit-1 on): vehicles (car, BMX) and the player on foot hit peds natively (bump, fast hit, run over, bonnet throw, killed; blood pool, bloody tyres, dropped weapon / money, hydrant water) and play goes on: `CPed::KillPedWithCar` 0x5F0360 and 15 more (batch pedhit-1 + 3 natives; WORKLOG). Scenarios `tools/e2e/scenarios/pedhit.sh car|foot|intro` (2916 / 3516 / 7316 iterations, 0 blocked). Next: `CTaskComplexProstituteSolicit::ControlSubTask` 0x6669D0 (idling in a car next to a prostitute), `ProcessTrainCrossingBehaviour` 0x5A0B50; a motorbike run (needs a jacked bike) |
| ad98c9348a6e71dda (SAMP-UI-DEDUP) | see hand-back | on master: one SA:MP UI (samp-rs's) drawn through `sa_samp_api::ui::UiBackend` (API v5): samp-client `ui::render` / `ui::session` / `ui::host`, D3D9 backend `ui/d3d/renderer`, engine backend `sa-samp/src/overlay`; sa-samp-ui deleted (overlay.md §10). Open: browser run, D3D call-stream diff on the original exe, native F1/F5/F10, HUD flags, remote nametags |
| adab96e32a9742efe (FRONTIER-1) | see hand-back | on master fdd3277b: WRITER-WORLD-2 + WRITER-SAMP-2 integrated (their own commits; master's duplicates kept), `tools/verify/frontier.py` (723 unported targets reachable from ported code at hand-back), the pause-menu Stats SIGSEGV fixed at its root (phase B `reg(...)` orig! dispatch through a RegFrame, 16-byte aligned `call_regs`), batches frontier-1-1 (15: ProstituteSolicit::ControlSubTask, ProcessTrainCrossingBehaviour, IsEntityBlockingTarget, BikeJacked ctor/ProcessPed, GoToPointFine, KillPedOnFootMelee x3, FightingControl ctor, IsSphereTouchingVehicle, fire-event dtors, 0x5FEE80) and frontier-1-2 (5: FightHitPed, BeHitWhileBlocking, ComputePedShotSide, Fx_c::AddBlood, 0x6833D0). Scenarios `tools/e2e/scenarios/frontier.sh pausemenu|solicit|crossing|melee` (+ `frontier-counts.gdb` call counts). Next: HandlePedHit 0x4E1CC0, CEventDamage::ComputeDamageAnim 0x4B3FC0 (melee), UpdateMovingCollision 0x6A1460, CTrailer::SetupSuspensionLines 0x6CF1A0 (crossing run), GunControl::ProcessPed 0x625270, police path (0x68E950, 0x42B7D0, UpdateCarAI), burning car 0x4DCBE0 |
| a1a2b663eb9c1be36 (DEDUP-1 pass 2) | see hand-back | on master 3b114f6a: one binding signature per original address from the exe (tools/lib/abi.py; 49 call sites read results wider than the original returns, five static functions declared thiscall, Fx_c::Render stdcall, GetWeaponInfo skill a byte; all fixed at the call), every repeated address bound (2633 bindings, 297 ported twins; only C varargs declared per caller), phase B adapters replaced by the ports, shared build script + sa-testkit, helper copies 118 → 43 groups (dupes-allow.txt), sa-game platform/ backends, viewer stack retired (sa-viewer, sa-formats, sa-rw), generators on tools/lib/exe.py, writer-gate steps dupes / cfg / layers, PLAN F14. Left: generators' own orig! output, 9 pending copies, samp-rs copies, cfg baseline, typed views. verify-all IDENTICAL 13/13 (see WORKLOG). |
| af0f2f8c9349698a3 (DEDUP-1 pass 1) | see hand-back | on master 2767cc0c: ADR-003 steps 1-3. Shared helpers (sa_core::field, sa_math::fpu, sa_world entity helpers, crt::rand_at, hooks::{total,concat}; 790 copies → imports; tools/verify/dupes.py), one front end (sa-game frontend.rs with the native window and web worker as backends), one generated binding per original address for 1881 addresses (tools/gen/bindings.py + catalog/bindings.csv, `--check` in the writer gate), state_check.py (52 rows lowered). Left for pass 2: 3070 binding conflicts (type differences), relative `=>` paths, generators onto the bindings, remaining dupes (hooks.rs test helpers ×15, build.rs ×16, renamed per-crate helpers), steps 4-7. verify-all: see WORKLOG; SA_UNVERIFIED=all weapon-combat crash is pre-existing on master. |

Next steps, in order:
1. Fast-forward master to INTRO-2 (`worktree-agent-ab80f5d4fe8147e79`). Then integrate NEWGAME (without its
   CAEDataStream copy), WRITER-WORLD-2, WRITER-SAMP-2 (FireInstantHit needs detwin to skip its scrub; it also ports
   0x6E91D0, which INTRO-2 has: keep one); verify-all 13/13; record promotions.
1b. Intro: script the BMX ride east to Grove Street (follow the CJ icon; on master 9a40b1e6+ INTRO-2's keys end
   against a wall; KillPedWithCar and the ped-hit blockers are ported by PEDHIT), then the arrival cutscene and free
   roam with the Big Smoke marker (integration-intro2.md §2 / §4).
2. SA:MP: adapter steps 5b–12 in `samp-rs/`, sa-samp write side (non-frontend sounds through
   ProcessMissionAudioEvent, money, trains, proofs, bones for attached objects), unapplied RPCs (e.g. 60), audio streams (CAEDataStream 0x4DC620 +
   a Rust Vorbis decoder), the ~200 SA:MP-executed functions still unported (docs/samp/native-unported.csv),
   class-selection panel.
3. Native: burning/wrecked car path (0x4B1F10, 0x4DCBE0, 0x4B0DA0, 0x6375F0), remaining blockers from det runs.
4. Verification: the ~7,500 implemented-but-unverified hooks, SA:MP priority first; new recordings (driving,
   interiors, climbing, SA:MP sessions) so the gen2 hooks without callers get evidence.
5. Web: real viewport resolution, OPFS settings/saves, audio latency, streams.

Known issues: 5 doubled phase B registrations (0x5B0440, 0x618E70, 0x84A540, 0x84E300, 0x84F320); 0x60A820 needs a
preserve-edx spec; `docs/samp/samp_usage.py` outputs and `catalog/progress.md` are stale against the catalogue; `inflight.py` does not
see `#[sa_core::native(` registrations (0x4413C0 listed as an exclusion);
stream volume -10000; web stream hang; ProcessMissionAudioEvent 0x4ECCF0 (all non-frontend PlayerPlaySound), phone
task, class-selection << >> Spawn panel, CEventDamage::AffectsPedGroup 0x4B38D0, burning-car path. The wasm build
needs wasm-bindgen 0.2.130 (`cargo binstall --root target/tools wasm-bindgen-cli@0.2.130`).
