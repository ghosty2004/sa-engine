#!/bin/sh
# FRONTIER-1 scenarios: native sa-game runs (deterministic, --fixed-step 40, offscreen) that reach the blockers the
# user hit. Each must end with an empty blocker list in OUT/report.md and no crash.
#
#   tools/e2e/scenarios/frontier.sh newgame|cities|enex|saveload|loadgame|mission|pausemenu|solicit|crossing|crossing-long|roadblocks|melee|sniper|shootcar|shootdriver|quad|heli|plane|roadblock-script|roadblock-wanted|gangwar|boat|jetpack|copsf|coplv|samsite|cinema|monster|tanker|tank|hunter|nitro|postfx|shotgun|flamer|driveby|escalator|replay|interior|bump|streammem|photo|usertracks OUTDIR [FRAMES]
#
# pausemenu (400)  Esc, down x3, Enter (pause-menu item 4: Stats), down, Enter, Enter: the Stats pages draw
#                  (was a SIGSEGV at iteration ~171: CStats::GetStatValue's X87 result dispatched as cdecl)
# solicit  (4000)  PEDHIT's car run without leaving the car: the prostitutes' CTaskComplexProstituteSolicit
#                  (ControlSubTask 0x6669D0) and IsEntityBlockingTarget 0x5F3970 run
# crossing (1200)  the Greenwood taken to the level crossing south of Grove Street (2200, -1895; traincross1/2) and
#                  driven over the tracks: CObject::ProcessTrainCrossingBehaviour 0x5A0B50 for the barriers; the
#                  trailers there (CTrailer 0x6CF1A0 / 0x6CF590 / 0x6CF6A0 / 0x6CFAC0, UpdateMovingCollision 0x6A1460)
#                  and the damage the car does (CVehicle::InflictDamage 0x6D7C90) bring the police: CCarAI::UpdateCarAI's
#                  law-enforcer path and CCarCtrl::SteerAICarWithPhysics_OnlyMission's chase missions (whole ports since
#                  FRONTIER-2 part 2): 0 blocked
# melee    (2600)  on foot at Grove Street, CJ sprints into the peds and punches (LMB): CTaskSimpleFight::FightHitPed,
#                  the damage anim / hit sounds (0x4B3FC0, 0x4E1CC0) and the victims' fight back (0x62A0A0, 0x69D170):
#                  0 blocked since FRONTIER-2
# sniper   (1200)  on foot at Grove Street: the weapon cheat KJKSZPJ, six `e` presses (next weapon) to the sniper rifle, then
#                  the right mouse button held with mouse motion: CCam::Process_M16_1stPerson 0x5105C0 (mode 7, the zoom, the
#                  look input, the line-of-sight near clip)
# shootcar (1200) the Greenwood left on the road at the level crossing, CJ 7 m south of it facing it, the weapon cheat
#                  KJKSZPJ, two `e` presses (the pistol slot), aiming (right button: camera mode 0x35, the shot line includes
#                  car tyres) and firing (left button) at it: the line of sight takes the car's tyres (CAutomobile::SetUpWheelColModel 0x6A3060, FRONTIER-2 part 3)
# shootdriver (1200) on foot at Grove Street, the weapon cheat and the pistol, CJ put 7 m in front of the nearest car
#                  with a driver (SA_GAME_JACK), aiming and firing at it (the user's free-roam case, FRONTIER-2 part 4): the
#                  shots damage the car, CVehicle::InflictDamage gives its occupants a CEventVehicleDamageWeapon, and the
#                  event group's clone is deleted later (0x61C390 -> 0x61C310 -> CEventVehicleDamage's destructor)
# crossing-long (4000) the crossing run continued to 4000 iterations: the police chase reaches
#                  CTaskComplexKillCriminal::CreateNextSubTask 0x68E4F0 / CreateSubTask 0x68C050 (FRONTIER-2 turn 2 lane A;
#                  frontier2-a-counts.gdb counts them): 0 blocked
# roadblocks (2000) the crossing run's Greenwood near Grove Street, the wanted-level cheat OSRBLHH typed twice in it (four
#                  stars: a road block chance), then driven: CRoadBlocks::GenerateRoadBlocks 0x4629E0's wanted-level path
#                  (whole port since FRONTIER-2 turn 2 lane A)
# quad (1200)     on foot at Grove Street, the quad cheat AKJJYGLC, CJ gets on the quad and drives it: the player quad's
#                  CQuadBike::ProcessControl 0x6CDCC0 (user-hit in the SA:MP web build, FRONTIER-2 turn 3 lane B)
# heli (1200)     on foot at Grove Street, the Hunter cheat OHDUDE, CJ gets in and lifts off (w held, then turns):
#                  CHeli::ProcessControl 0x6C7050 / ProcessFlyingCarStuff 0x6C4E60, the rotor, CVehicle::FlyingControl
#                  (FRONTIER-2 turn 4 lane B)
# plane (1200)    on foot at Grove Street, the stunt plane cheat URKQSRK, CJ gets in and throttles up along the street:
#                  CPlane::ProcessControl / ProcessFlyingCarStuff / PreRender, CVehicle::FlyingControl
# roadblock-script (1000) on foot at Grove Street; a script road block (aScriptRoadBlocks[0], 0xA43AB8) poked across the
#                  road 35 m west of CJ (SA_GAME_POKE), as SET_ROAD_BLOCK-style script state: GenerateRoadBlocks creates it
#                  (CRoadBlocks::CreateRoadBlockBetween2Points 0x4619C0, FRONTIER-2 turn 5 lane A)
# roadblock-wanted (2000) the roadblocks run's car with four stars taken to Idlewood (five road block nodes within 90 m)
#                  and the road block chance (CWanted +0x1C) poked to 127: every node coming in makes a block
#                  (GenerateRoadBlocks' wanted path)
# gangwar  (2000)  on foot in Ballas-held Idlewood; gang wars switched on (0x96AB90) and the provocation timer (0x96AB5C)
#                  poked above 2.1: CGangWars::Update starts an offensive war (StartOffensiveGangWar 0x446050, the
#                  attack waves 0x444810)
# WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier2-a5-counts.gdb --args" counts the road block / gang war calls.
# boat (1200)     the script's boat car generators at the Bayside marina (-2227, 2446): CJ taken to Grove Street, then onto
#                  the dock next to the Squalo / Marquis / Jetmax, `f` to get in, w held: CBoat::ProcessControl 0x6F1770
#                  and CVehicle::ProcessBoatControl 0x6DBCE0 for every boat there (FRONTIER-2 turn 6 lane B; the Santa
#                  Maria pier has no boat and its teleport hung in the vorbis stream seek until ece2d244)
#                  attack waves 0x444810, CGangWars::TellGangMembersTo 0x444530)
# jetpack  (1000)  on foot at Grove Street, the jet pack cheat ROCKETMAN, then lift-off (space), forward (w) and strafes:
#                  CTaskSimpleJetPack::RenderJetPack 0x67F6A0 every frame (FRONTIER-2 turn 6 lane A)
# cinema   (1200)  the crossing run's Greenwood driven along Grove Street with the in-car camera on the cinematic
#                  zoom (TheCamera +0xB4 m_nCarZoom = 5, poked every 10 iterations as the camera key would set it):
#                  CCamera::ProcessObbeCinemaCameraCar's IsItTimeForNewcam 0x51D770 / TryToStartNewCamMode 0x51E560
#                  and the DW cameras (Process_DW_HeliChaseCam 0x51A740, Process_DW_BirdyCam 0x51B850, ...)
#                  (FRONTIER-2 turn 9 lane B)
# monster  (1200)  on foot at Grove Street, the monster truck cheat AGBDLCID (a CMonsterTruck in front of CJ: its
#                  constructor's SetupSuspensionLines 0x6C7FB0), `f` to get in, driven with turns:
#                  CMonsterTruck::ProcessSuspension 0x6C83A0 every step (FRONTIER-2 turn 10 lane B)
# tanker   (1200)  on foot at Grove Street, the tanker cheat AMOMHRER (a Petro with its trailer hooked up), `f` to get
#                  in, driven: CVehicle::UpdateTrailerLink 0x6DFC50 / UpdateTractorLink 0x6E0050 (FRONTIER-2 turn 10)
# tank     (1200)  on foot at Grove Street, the Rhino cheat AIWPRTON, `f` to get in, driven with the turret turned
#                  (mouse) and fired (left button): CAutomobile::TankControl 0x6AE850
# hunter   (1200)  the heli run with CJ put next to the Hunter first (the plain heli run's `f` never gets him in:
#                  it spawns 12 m away), firing once airborne: left ctrl held alone (VEHICLE_FIREWEAPON_ALT, the
#                  LeftShoulder1 with ButtonCircle up: CPad::GetCarGunFired returns 2) fires the Hunter's gun
#                  (CVehicle::FirePlaneGuns 0x6D4D30, GetPlaneGunsPosition 0x6D4290, DoPlaneGunFireFX 0x6D4AD0), then
#                  left button taps (CarGunJustDown 1: ordnance 1) fire its rockets (FireUnguidedMissile 0x6D5110)
#                  (FRONTIER-2 turn 12 lane B; frontier2-b12-counts.gdb counts them)
# nitro    (1200)  the crossing run's Greenwood with the all-cars-have-nitro cheat SPEEDFREAK typed in it, driven with
#                  the left button held (VEHICLE_FIREWEAPON fires the nitro): CAutomobile::NitrousControl and
#                  DoNitroEffect 0x6A3BD0 (FRONTIER-2 turn 12 lane B; frontier2-b12-counts.gdb)
# replay   (2400)  the cinema run's Greenwood driven along Grove Street (CReplay records every 26 ms), then F1:
#                  CReplay::TriggerPlayback 0x4600F0 (StoreStuffInMem, the conversion tables, CreatePlayerPed), every
#                  frame's PlayBackThisFrame / PlayBackThisFrameInterpolation with the replay cameras, and
#                  FinishPlayback / RestoreStuffFromMem when the buffers run out near iteration 1770
#                  (frontier2-b31-counts.gdb / frontier2-b32-counts.gdb count them)
# interior (1200)  CJ put inside the VGSHS2 burglary house (interior 15, the enex exit at 328.5, 1480.6, 1083.5) with
#                  his area and the current area poked to 15: the interior manager sees the house shell's interior
#                  effects (gen_int2.ide model 14700: a bedroom, a kitchen and a lounge) and furnishes them
#                  (Interior_c::Init, FurnishBedroom 0x593FC0, FurnishKitchen / Kitchen_FurnishEdges 0x596930,
#                  FurnishLounge 0x597740 with Lounge_AddTV / AddSofaInfo); then walks through the rooms
# streammem (1200) the cinema run's Greenwood driven along Grove Street with CStreaming::ms_memoryAvailable (0x8A5A80)
#                  poked to 8 MB every 10 iterations: MakeSpaceFor runs out of least-used models and calls
#                  CStreaming::DeleteRwObjectsBehindCamera 0x40D7C0
# WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier2-b35-counts.gdb --args" counts the interior and streaming calls.
# WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier2-b10-counts.gdb --args" counts the turn 10 lane B ports' calls
# (monster: SetupSuspensionLines 1, ProcessSuspension 282; tanker: TankerCheat 1, UpdateTrailerLink 1996,
# UpdateTractorLink 1498; tank: TankControl 998).
# monster  (1200)  on foot at Grove Street, the monster truck cheat AGBDLCID (a CMonsterTruck in front of CJ: its
#                  constructor's SetupSuspensionLines 0x6C7FB0), `f` to get in, driven with turns:
#                  CMonsterTruck::ProcessSuspension 0x6C83A0 every step, CCollision::ProcessColModels' A-disk path
#                  (the truck's wheel disks) (FRONTIER-2 turn 10 lane B, turn 13 lane A)
# postfx   (1000)  on foot at Grove Street, the sand storm cheat CWJXUOC (CWeather::AddSandStormParticles 0x72A820), then
#                  CPostEffects' fog (0xC402C6), infrared (0xC402B9) and grain (0xC402B4) flags poked on every 10 iterations
#                  from 300: CPostEffects::Fog 0x704150, InfraredVision 0x703F80 / SetFilterMainColour 0x703520 and Grain
#                  0x7037C0 every frame (FRONTIER-2 turn 11 lane C)
# WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier2-a5-counts.gdb --args" counts the road block / gang war / jet pack
# calls.
# shotgun  (1200)  the shootdriver run with three `e` presses (the sawn-off shotgun of KJKSZPJ): the pellet hits on the
#                  car (CWeapon::SetUpPelletCol 0x73C710, FRONTIER-2 turn 14 lane A)
# flamer   (1200)  on foot at Grove Street, KJKSZPJ and seven `e` presses (the flamethrower), aimed and fired along the
#                  street: CWeapon::FireAreaEffect 0x73E800 (the creeping fires of the flamethrower)
# driveby  (1200)  next to the crossing run's Greenwood: KJKSZPJ and four `e` presses (the Tec-9) on foot, `f` to get in,
#                  then `q` held (look left) with the fire button: the driver's drive-by (CVehicle::DoDriveByShootings,
#                  CWeapon::FireFromCar / FireInstantHitFromCar, DoDriveByAutoAiming 0x73D720)
# escalator (800)  CJ taken to the Verona Mall escalators (1130, -1460) and walked onto one: CEscalator::Update 0x717D30
#                  creates the step objects when the camera comes near and moves them every frame
# bump     (600)   the MatFX bump-map render 0x814460 / 0x8149E0. The game's only bump materials (the Las Venturas tiki
#                  torch tikitorch01_lvs, BUMPENVMAP, and the kitchen fridge kit_cab_frdg, BUMPMAP) come with night
#                  colours, so CCustomBuildingRenderer::AtomicSetup gives them a building pipeline and MatFX never
#                  draws them. The run points both building pipeline globals (0xC02C1C DN, 0xC02C68 plain) at the
#                  MatFX atomic pipeline (0xC9AB8C) before the world loads, then puts CJ west of the torches at
#                  (2441.8, 1483.4) facing east. The torch's material has no bump texture and its texture no alpha
#                  (0x814460 would fall back to the default render), so the texture's raster gets the alpha flag
#                  once the model is loaded (bump-counts.gdb counts the calls)
# photo    (800)   CJ put on the camera pickup main.scm creates in San Fierro (-1945, -1088, 31; the camera is
#                  selected on pick-up), aims (right button) and shoots (left button): CWeapon::TakePhotograph, then
#                  CPostEffects' gallery photo (psGrabScreen's front-buffer read-back, the JPEG) in
#                  DOCS/GTA San Andreas User Files/Gallery/gallery1.jpg (DOCS: --documents, kept after the run)
# usertracks (3500) usertrack-tones.sh's test tones in DOCS' User Tracks (DOCS required; TONES picks them), the pause
#                  menu's scan (WriteUserTracksThread), CJ into the Grove Street car and Insert to the User Track
#                  Player; with SA_GAME_AUDIO_WAV=FILE, usertrack-tones-found.py FILE lists the tones heard
# WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier2-counts.gdb --args" counts the FRONTIER-2 ports' calls
# (frontier2-3-counts.gdb: those of part 2).
# Env: SA_ROOT (checkout holding wine/gta-sa; default ~/sa-engine), SA_GAME (binary; default this checkout's
# i686-unknown-linux-gnu release build), WRAP (a command prefix, e.g. WRAP="gdb -q -batch -x tools/e2e/scenarios/frontier-counts.gdb --args"
# to count the ports' calls), plus any SA_GAME_* (SA_GAME_PRESENT_GAME=1 + PRESENT_DIR for frames).
# SA_GAME_IMAGE=exe|builtin|check passes `--image`; GAME_DIR names another game folder (e.g. one without gta_sa.exe).
set -eu
HERE=$(cd "$(dirname "$0")/../../.." && pwd)
NAME=$1; OUT=$2
B=${SA_GAME:-$HERE/target/i686-unknown-linux-gnu/release/sa-game}
GAME=${GAME_DIR:-${SA_ROOT:-$HOME/sa-engine}/wine/gta-sa}
mkdir -p "$OUT"
export GLIBC_TUNABLES=glibc.malloc.mmap_max=0
run() { # run FRAMES [args]
    n=$1; shift
    # SCENARIO_ENV=FILE: no run; the scenario's SA_GAME_* variables, frame count and arguments go to FILE (KEY=VALUE
    # lines) for another front end (tools/e2e/native_sp.py --web)
    if [ -n "${SCENARIO_ENV:-}" ]; then
        { env | grep '^SA_GAME_' || true; echo "FRAMES=$n"; echo "ARGS=$*"; } > "$SCENARIO_ENV"
        exit 0
    fi
    if [ -n "${PRESENT_DIR:-}" ]; then set -- "$@" --present-dir "$PRESENT_DIR"; fi
    if [ -n "${SA_GAME_IMAGE:-}" ]; then set -- "$@" --image "$SA_GAME_IMAGE"; fi
    if [ -n "${DOCS:-}" ]; then set -- "$@" --documents "$DOCS"; fi
    # shellcheck disable=SC2086
    exec systemd-run --user --scope -q -p MemoryMax=6G setarch i686 -R ${WRAP:-} "$B" --game "$GAME" --fixed-step 40 \
        --frames "$n" --report "$OUT/report.md" "$@" > "$OUT/stdout.txt" 2> "$OUT/stderr.txt"
}
case $NAME in
newgame)
    # the main menu's Start Game / New Game (the synthetic Enter of the offscreen mode, until gGameState is IDLE),
    # then the intro with nobody at the keys: the intro cutscene, the police-car ride and the drop-off
    run "${3:-6000}" ;;
cities)
    # the crossing run's Greenwood driven in Los Santos, then the car teleported to San Fierro (Downtown, near the
    # SFPD) and to Las Venturas (the Strip, northwards) and driven there; CJ gets out on the Strip and walks, is
    # teleported on foot to Angel Pine (the countryside) and back to Grove Street and walks again
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;300:2200.6:-1850.0:13.6:3.1416;700:-1606.0:720.0:12.0;1300:2040.0:1260.0:10.8:0.0;2200:-2150.0:-2400.0:31.0;2700:2488.6:-1666.8:13.4"
    export SA_GAME_KEYS="f:100:103,w:330:560,w:800:1100,a:900:940,w:1400:1700,d:1500:1530,f:1800:1803,w:1900:2100,w:2300:2500,w:2800:2950"
    run "${3:-3000}" --start-in-world ;;
enex)
    # CJ put 3.9 m north of the Binco door in Ganton facing it (enex CSCHP: the marker at 2244.47, -1665.36) and
    # walked into the marker: the fade, the shop interior's load and CJ placed inside (area 15); then turned back
    # (s: towards the camera) into the interior's exit marker, out onto the street (area 0), and in again (w)
    export SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-60:2244.47:-1661.5:13.6:3.1416}"
    export SA_GAME_KEYS="${SA_GAME_KEYS:-w:300:340,s:700:780,w:1100:1160}"
    run "${3:-1400}" --start-in-world ;;
saveload)
    # the save-load corpus program's menu path (tools/e2e/programs/save-load.txt) without the cheat: the save menu
    # request ACTIVATE_SAVE_MENU sets at a save point (0xBA67A7, poked), slot 1, Yes, "Save Successful" OK; then the
    # pause menu with its screen poked to Load Game (0xBA68A5 = 9), slot 1, Yes: the game restarts from the save
    # (DOCS keeps GTASAsf1.b)
    export SA_GAME_POKE="300:0xBA67A7:1:1;960:0xBA68A5:9:1"
    export SA_GAME_KEYS="w:120:200,enter:400:402,down:460:462,enter:520:522,enter:640:642,esc:900:902,enter:1020:1022,down:1080:1082,enter:1140:1142,w:1600:1700"
    run "${3:-1900}" --start-in-world ;;
loadgame)
    # the main menu's Start Game / Load Game with DOCS' slot 1 (e.g. a save the original wrote): Start Game, Load
    # Game, slot 1, Yes; then CJ walks (a no-op key at 16 stops the synthetic Enter after the logos)
    [ -n "${DOCS:-}" ] || { echo "loadgame needs DOCS (with GTA San Andreas User Files/GTASAsf1.b)" >&2; exit 2; }
    export SA_GAME_KEYS="${SA_GAME_KEYS:-x:16:17,enter:40:42,down:70:72,enter:100:102,enter:140:142,down:180:182,enter:210:212,w:500:620}"
    run "${3:-800}" ;;
mission)
    # loadgame with the save-load corpus program's save (the first mission failed, CJ at County General): CJ put
    # 4 m north of the mission marker in front of his house (radar trace sprite 15, RADAR_SPRITE_CJ, at 2495.2,
    # -1687.0) facing it and walked in: the mission starts (ScriptSpace[OnAMissionFlag] = 1) with its cutscene
    [ -n "${DOCS:-}" ] || { echo "mission needs DOCS (with GTA San Andreas User Files/GTASAsf1.b)" >&2; exit 2; }
    export SA_GAME_KEYS="${SA_GAME_KEYS:-x:16:17,enter:40:42,down:70:72,enter:100:102,enter:140:142,down:180:182,enter:210:212,w:340:420}"
    export SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-300:2495.2:-1683.0:13.4:3.1416}"
    run "${3:-3000}" ;;
pausemenu)
    export SA_GAME_SCRIPT_SKIP=1
    export SA_GAME_KEYS="esc:100:102,down:130:132,down:136:138,down:142:144,enter:170:172,down:200:202,enter:210:212,enter:240:242"
    run "${3:-400}" --start-in-world ;;
solicit)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;300:2470.0:-1665.0:13.6:-2.246;400:2470.0:-1665.0:13.6:-2.364;530:2497.35:-1678.6:13.6:3.1416"
    export SA_GAME_KEYS=f:100:103,w:301:360,w:401:450,w:531:553
    run "${3:-4000}" --start-in-world ;;
crossing|crossing-long)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;300:2200.6:-1850.0:13.6:3.1416"
    export SA_GAME_KEYS=f:100:103,w:330:420,s:520:560
    if [ "$NAME" = crossing ]; then n=1200; else n=4000; fi
    run "${3:-$n}" --start-in-world ;;
roadblocks)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    keys="f:100:103"; i=150; for c in o s r b l h h o s r b l h h; do keys="$keys,$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,w:300:900,a:600:640,w:1000:1600,d:1200:1240"
    run "${3:-2000}" --start-in-world ;;
roadblock-script)
    export SA_GAME_SCRIPT_SKIP=1 SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    # aScriptRoadBlocks[0] (0xA43AB8): A (x, y, z), B (x, y, z), active +0x18, safe to create +0x19, gang +0x1A
    export SA_GAME_POKE="200:0xA43AB8:2470.0;200:0xA43ABC:-1655.0;200:0xA43AC0:13.4;200:0xA43AC4:2470.0;200:0xA43AC8:-1677.0;200:0xA43ACC:13.4;200:0xA43AD0:0x101"
    run "${3:-1000}" --start-in-world ;;
roadblock-wanted)
    # the roadblocks run's car (four stars), taken at 400 to Idlewood's east-west road (2060, -1752.3, heading west):
    # five road block nodes (ROADBLOX.DAT; 1981.5 / 2125.75 / 2058.4 / 2051.5, -1752 .. -1812) come within 90 m at once
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;400:2060.0:-1752.3:13.5:1.5708"
    keys="f:100:103"; i=150; for c in o s r b l h h o s r b l h h; do keys="$keys,$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,w:300:380,w:420:900"
    # the chance (CWanted +0x1C) is recomputed whenever the chaos level changes: poked every 10 iterations
    p=; i=240; while [ $i -le "${3:-2000}" ]; do p="$p${p:+;}$i:[0xB7CD9C]+0x1C:127:2"; i=$((i + 10)); done
    export SA_GAME_POKE="$p"
    run "${3:-2000}" --start-in-world ;;
gangwar)
    export SA_GAME_TELEPORT="60:2070.0:-1730.0:13.5"
    export SA_GAME_POKE="200:0x96AB90:1:1;200:0x96AB5C:3.0"
    run "${3:-2000}" --start-in-world ;;
jetpack)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in r o c k e t m a n; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,space:300:520,w:360:700,a:540:600,d:640:700,s:760:800"
    run "${3:-1000}" --start-in-world ;;
postfx)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in c w j x u o c; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys"
    p=; i=300; while [ $i -le "${3:-1000}" ]; do p="$p${p:+;}$i:0xC402C6:1:1;$i:0xC402B9:1:1;$i:0xC402B4:1:1"; i=$((i + 10)); done
    export SA_GAME_POKE="$p"
    run "${3:-1000}" --start-in-world ;;
melee)
    # the PEDHIT foot run's sprint into the Grove Street peds (they are next to CJ at ~905), then punches every 25
    # iterations: CTaskSimpleFight::FightHitPed lands (7 hits by 2600); stops on HandlePedHit 0x4E1CC0 and
    # CEventDamage::ComputeDamageAnim 0x4B3FC0 (not ported yet)
    export SA_GAME_SCRIPT_SKIP=1 SA_GAME_KEYS="w:100:910,space:120:900"
    export SA_GAME_MOUSE="15:0:200:400,-20:3:500:700,25:-2:800:1000"
    export SA_GAME_LMB="${SA_GAME_LMB:-$(i=905; s=; while [ $i -lt 2400 ]; do s="$s${s:+,}$i:$((i + 4))"; i=$((i + 25)); done; echo "$s")}"
    run "${3:-2600}" --start-in-world --system-heap ;;
sniper)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in k j k s z p j; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    i=240; while [ $i -le 340 ]; do keys="$keys,e:$i:$((i + 2))"; i=$((i + 20)); done
    export SA_GAME_KEYS="$keys"
    export SA_GAME_RMB="${SA_GAME_RMB:-400:1150}"
    export SA_GAME_MOUSE="10:0:500:600,0:-6:650:700,-12:4:750:850"
    run "${3:-1200}" --start-in-world ;;
shootcar)
    # the crossing scenario's Greenwood, taken to the level crossing road (2200.6, -1850) and left there; CJ then stands
    # 7 m south of it facing north, takes the weapon cheat KJKSZPJ, two `e` presses (the pistol slot), aims and fires
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;300:2200.6:-1850.0:13.6:3.1416;450:2200.6:-1857.0:13.6:0.0"
    keys="f:100:103,f:340:343"; i=470; for c in k j k s z p j; do keys="$keys,$c:$i:$((i + 2))"; i=$((i + 6)); done
    keys="$keys,e:540:542,e:560:562"
    export SA_GAME_KEYS="$keys"
    export SA_GAME_RMB="${SA_GAME_RMB:-600:1150}" SA_GAME_LMB="${SA_GAME_LMB:-640:1150}"
    run "${3:-1200}" --start-in-world ;;
shootdriver)
    # on foot at Grove Street: the weapon cheat KJKSZPJ, two `e` presses (the pistol slot), then CJ is put 7 m in front
    # of the nearest car with a driver (SA_GAME_JACK), aims (right button) and fires (left button) at it
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in k j k s z p j; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    keys="$keys,e:240:242,e:260:262"
    export SA_GAME_KEYS="$keys" SA_GAME_JACK="${SA_GAME_JACK:-400:7}" SA_GAME_MOUSE="${SA_GAME_MOUSE:--3:-4:425:445}"
    export SA_GAME_RMB="${SA_GAME_RMB:-420:1150}" SA_GAME_LMB="${SA_GAME_LMB:-450:1150}"
    run "${3:-1200}" --start-in-world ;;
quad)
    # on foot at Grove Street: the quad cheat AKJJYGLC (CCheat::VehicleCheat puts a quad in front of CJ), CJ gets on it
    # (`f`) and drives (w, then a left and a right turn): CQuadBike::ProcessControl 0x6CDCC0 for the player's quad
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in a k j j y g l c; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,f:260:263,w:400:900,a:600:640,d:750:790"
    run "${3:-1200}" --start-in-world ;;
heli|hunter)
    # the Hunter cheat OHDUDE (CCheat::VehicleCheat, model info type 3: a CHeli in front of CJ), `f` to get in, w held
    # (the rotor spins up and the heli lifts), then a left and a right turn; hunter: CJ put next to the heli, ctrl
    # held alone (the gun), then left button taps (the rockets)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in o h d u d e; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    if [ "$NAME" = hunter ]; then
        # CJ stands 12 m from the cheat Hunter (2485.7, -1678.7): put next to its left side before `f`
        export SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-240:2486.6:-1674.5:13.4:2.93}"
        export SA_GAME_LMB="${SA_GAME_LMB:-$(i=860; s=; while [ $i -lt 1150 ]; do s="$s${s:+,}$i:$((i + 4))"; i=$((i + 30)); done; echo "$s")}"
    fi
    if [ "$NAME" = hunter ]; then keys="$keys,ctrl:600:820"; fi
    export SA_GAME_KEYS="$keys,f:260:263,w:400:1150,a:700:760,d:850:910"
    run "${3:-1200}" --start-in-world ;;
plane)
    # the stunt plane cheat URKQSRK (model info type 4: a CPlane in front of CJ), `f` to get in, w held (throttle)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in u r k q s r k; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,f:260:263,w:400:1150,a:800:840"
    run "${3:-1200}" --start-in-world ;;
nitro)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    keys="f:100:103"; i=150; for c in s p e e d f r e a k; do keys="$keys,$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,w:300:1150,a:700:740"
    export SA_GAME_LMB="${SA_GAME_LMB:-400:1100}"
    run "${3:-1200}" --start-in-world ;;
cinema)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    export SA_GAME_KEYS="f:100:103,w:330:700,a:500:540,w:760:1150,d:900:940"
    p=; i=200; while [ $i -le "${3:-1200}" ]; do p="$p${p:+;}$i:0xB6F0DC:5"; i=$((i + 10)); done
    export SA_GAME_POKE="$p"
    run "${3:-1200}" --start-in-world ;;
monster|tanker|tank)
    # a cheat vehicle in front of CJ at Grove Street, `f` to get in, then driven (w) with a left and a right turn
    export SA_GAME_SCRIPT_SKIP=1
    case $NAME in monster) c="a g b d l c i d";; tanker) c="a m o m h r e r";; *) c="a i w p r t o n";; esac
    keys=; i=150; for k in $c; do keys="$keys${keys:+,}$k:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,f:260:263,w:400:1150,a:600:660,d:800:860"
    if [ "$NAME" = tank ]; then
        export SA_GAME_MOUSE="${SA_GAME_MOUSE:-12:0:500:560,-12:0:700:760}" SA_GAME_LMB="${SA_GAME_LMB:-520:1100}"
    fi
    run "${3:-1200}" --start-in-world ;;
boat)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4;150:-2240.0:2420.0:8.0"
    export SA_GAME_KEYS="f:200:203,w:300:1100,a:700:760"
    run "${3:-1200}" --start-in-world ;;
copsf|coplv)
    # the user's crash report: CJ teleported to San Fierro (Downtown, near the SFPD) or Las Venturas (the Strip, near
    # the LVPD) and left there: the city's cops (CCopPed::ProcessControl) point their guns (CPedIK::MoveLimb 0x5FDB60)
    if [ "$NAME" = copsf ]; then t="60:-1606.0:720.0:12.0"; else t="60:2287.0:2425.0:10.8"; fi
    export SA_GAME_TELEPORT="$t" SA_GAME_KEYS="w:300:500"
    run "${3:-2000}" --start-in-world ;;
samsite)
    # Area 51 (Restricted Area): CJ teleported into the base, the jet pack cheat ROCKETMAN, lift-off (space) and forward:
    # the base's SAM sites (mil_samsite) turn towards a jet-pack player and fire (CObject::ProcessSamSiteBehaviour 0x5A07D0)
    export SA_GAME_SCRIPT_SKIP=1 SA_GAME_TELEPORT="60:220.0:1800.0:18.0"
    keys=; i=150; for c in r o c k e t m a n; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,space:300:700,w:500:900,a:900:960"
    run "${3:-1600}" --start-in-world ;;
monster)
    # a cheat vehicle in front of CJ at Grove Street, `f` to get in, then driven (w) with a left and a right turn
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for k in a g b d l c i d; do keys="$keys${keys:+,}$k:$i:$((i + 2))"; i=$((i + 6)); done
    export SA_GAME_KEYS="$keys,f:260:263,w:400:1150,a:600:660,d:800:860"
    run "${3:-1200}" --start-in-world ;;
shotgun|flamer)
    # on foot at Grove Street: the weapon cheat KJKSZPJ, then `e` presses to the slot (3 the sawn-off, 7 the
    # flamethrower), aiming (right button) and firing (left button); the shotgun is fired at the
    # nearest car with a driver (SA_GAME_JACK, as shootdriver)
    export SA_GAME_SCRIPT_SKIP=1
    keys=; i=150; for c in k j k s z p j; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    if [ "$NAME" = shotgun ]; then ne=3; else ne=7; fi
    i=240; k=0; while [ $k -lt $ne ]; do keys="$keys,e:$i:$((i + 2))"; i=$((i + 16)); k=$((k + 1)); done
    export SA_GAME_KEYS="$keys"
    if [ "$NAME" = shotgun ]; then
        export SA_GAME_JACK="${SA_GAME_JACK:-420:7}" SA_GAME_MOUSE="${SA_GAME_MOUSE:--3:-4:445:465}"
    fi
    export SA_GAME_RMB="${SA_GAME_RMB:-440:1150}" SA_GAME_LMB="${SA_GAME_LMB:-470:1150}"
    run "${3:-1200}" --start-in-world ;;
driveby)
    # next to the crossing scenario's Greenwood: KJKSZPJ and four `e` presses (the Tec-9) on foot, `f` gets CJ in, then
    # `q` (look left) with the fire button, later `e` (look right)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    keys=; i=80; for c in k j k s z p j; do keys="$keys${keys:+,}$c:$i:$((i + 2))"; i=$((i + 6)); done
    i=140; k=0; while [ $k -lt 4 ]; do keys="$keys,e:$i:$((i + 2))"; i=$((i + 16)); k=$((k + 1)); done
    export SA_GAME_KEYS="$keys,f:220:223,q:400:750,e:850:1150"
    export SA_GAME_LMB="${SA_GAME_LMB:-420:750,870:1150}"
    run "${3:-1200}" --start-in-world ;;
escalator)
    # the Verona Mall's escalators (the first starts at 1128.05, -1470.09, 14.93 and climbs south): CJ 4 m north of
    # it facing south, then walked onto it
    export SA_GAME_SCRIPT_SKIP=1 SA_GAME_TELEPORT="60:1128.0:-1466.0:15.0:3.1416" SA_GAME_KEYS="w:300:420"
    run "${3:-800}" --start-in-world ;;
replay)
    # the cinema run's Greenwood driven along Grove Street while CReplay records, then F1 (CReplay::Update's
    # rsF1 just-down) plays the buffers back until FinishPlayback
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    export SA_GAME_KEYS="f:100:103,w:330:700,a:500:540,w:760:850,d:780:820,f1:900:903"
    run "${3:-2400}" --start-in-world ;;
interior)
    export SA_GAME_SCRIPT_SKIP=1
    t=; for i in 60 100 140 180; do t="$t${t:+;}$i:328.5:1480.6:1083.5:0.0"; done
    export SA_GAME_TELEPORT="$t"
    p=; for i in 50 60 100 140 180; do p="$p${p:+;}$i:[0xB7CD98]+0x2F:15:1;$i:0xB72914:15"; done
    export SA_GAME_POKE="$p" SA_GAME_KEYS="w:400:470,a:500:540,w:560:640,d:700:760,w:800:900"
    run "${3:-1200}" --start-in-world ;;
bump)
    export SA_GAME_SCRIPT_SKIP=1 SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-60:2434.0:1483.4:12.0:4.7124;120:2434.0:1483.4:12.0:4.7124}"
    p=; for i in $(seq 1 59); do p="$p${p:+;}$i:0xC02C1C:[0xC9AB8C];$i:0xC02C68:[0xC9AB8C]"; done
    # the torch's material texture (metalic_64) gets the D3D9 raster alpha flag, so it is its own bump map
    alpha='[[[[[[[[0xA9E6DC]+0x1C]+0x18]+0x20]]]]]+[0xB4E9E0]+8'
    for i in $(seq 150 10 "${3:-600}"); do p="$p;$i:$alpha:1:1"; done
    export SA_GAME_POKE="$p"
    run "${3:-600}" --start-in-world ;;
photo)
    export SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-60:-1945.0:-1088.0:31.0}"
    export SA_GAME_RMB="${SA_GAME_RMB:-360:700}" SA_GAME_LMB="${SA_GAME_LMB:-500:504}"
    run "${3:-800}" --start-in-world ;;
usertracks)
    [ -n "${DOCS:-}" ] || { echo "usertracks needs DOCS (the documents folder the test tones go to)" >&2; exit 2; }
    sh "$HERE/tools/e2e/scenarios/usertrack-tones.sh" "$DOCS"
    # the pause menu's user-track scan (CMenuManager +0x1AEB, m_bScanningUserTracks), then the menu closed; the player
    # stays in its default radio mode (user tracks in a random order with adverts in between)
    export SA_GAME_POKE="${SA_GAME_POKE:-150:0xBA8233:1:1}"
    keys="esc:100:102,esc:350:352,f:440:443"
    # the next-station key (Insert) every 150 iterations: K-Jah West at 820 ... the User Track Player at 1270
    i=520; while [ $i -le 1270 ]; do keys="$keys,insert:$i:$((i + 2))"; i=$((i + 150)); done
    export SA_GAME_KEYS="${SA_GAME_KEYS:-$keys}" SA_GAME_TELEPORT="${SA_GAME_TELEPORT:-400:2505.0:-1666.4:13.4}"
    run "${3:-3500}" --start-in-world ;;
streammem)
    export SA_GAME_TELEPORT="60:2505.0:-1666.4:13.4"
    export SA_GAME_KEYS="f:100:103,w:330:700,a:500:540,w:760:1150,d:900:940"
    p=; i=200; while [ $i -le "${3:-1200}" ]; do p="$p${p:+;}$i:0x8A5A80:0x800000"; i=$((i + 10)); done
    export SA_GAME_POKE="$p"
    run "${3:-1200}" --start-in-world ;;
*)
    echo "usage: $0 newgame|cities|enex|saveload|loadgame|mission|pausemenu|solicit|crossing|crossing-long|roadblocks|melee|sniper|shootcar|shootdriver|quad|heli|plane|roadblock-script|roadblock-wanted|gangwar|boat|jetpack|copsf|coplv|samsite|cinema|monster|tanker|tank|hunter|nitro|postfx|shotgun|flamer|driveby|escalator|replay|interior|bump|streammem|photo|usertracks OUTDIR [FRAMES]" >&2
    exit 2 ;;
esac
