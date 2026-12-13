//! WRITER-MVP-A batch `mvpa-core-2`: the `CGame` restart orchestrators (`ShutDownForRestart`,
//! `InitialiseWhenRestarting`, `ReInitGameObjectVariables`), on the new-game / load path. Ported from
//! the 1.0 US bytes: the same callees in the same order with the same arguments, every callee through
//! `orig!` at its original address. Unverified (docs/verify/HOWTO.md).

use crate::mem::GPtr;
use crate::{hook, orig};
use crate::bindings::skidmarks_clear;

use crate::game::{AUDIO_ENGINE, THE_PATHS};

use crate::bindings::clear_skip as game_logic_clear_skip;
use crate::bindings::conversations_clear;
use crate::bindings::d3d_set_use_resource_buffering;
use crate::bindings::p2p_conversations_clear;
use crate::bindings::player_info_clear;
use crate::bindings::radar_remove_radar_sections;
use crate::bindings::replay_finish_playback;
use crate::bindings::ropes_shutdown;
use crate::bindings::set_pieces_init;
use crate::bindings::find_player_ped as world_find_player_ped;
use crate::bindings::menu_unload_textures;
orig! {
    /// `CVehicleRecording::ShutDown()` (0x459400)
    fn vehicle_recording_shut_down() = cdecl 0x459400 => unported;
    /// `CReplay::EmptyReplayBuffer()` (0x45EC90)
    fn replay_empty_replay_buffer() = cdecl 0x45EC90 => unported;
    /// `CMovingThings::Shutdown()` (0x717C20)
    fn moving_things_shutdown() = cdecl 0x717C20 => unported;
    /// `CTheScripts::UndoBuildingSwaps()` (0x481290)
    fn scripts_undo_building_swaps() = cdecl 0x481290 => unported;
    /// `CTheScripts::UndoEntityInvisibilitySettings()` (0x4812D0)
    fn scripts_undo_entity_invisibility_settings() = cdecl 0x4812D0 => unported;
    /// `InteriorManager_c::Exit()` (0x598010)
    fn interior_manager_exit(m: u32) = thiscall 0x598010 => unported;
    /// `ProcObjectMan_c::Exit()` (0x5A3EE0)
    fn proc_object_man_exit(m: u32) = thiscall 0x5A3EE0 => unported;
    /// `WaterCreatureManager_c::Exit()` (0x6E3FD0)
    fn water_creature_manager_exit(m: u32) = thiscall 0x6E3FD0 => unported;
    /// `CWorld::ClearForRestart()` (0x564360)
    fn world_clear_for_restart() = cdecl 0x564360 => unported;
    /// `CTimer::Shutdown()` (0x5618C0)
    fn timer_shutdown() = cdecl 0x5618C0 => unported;
    /// `CStreaming::ReInit()` (0x40E560)
    fn streaming_re_init() = cdecl 0x40E560 => unported;
    /// `CPedType::Shutdown()` (0x608B00)
    fn ped_type_shutdown() = cdecl 0x608B00 => unported;
    /// `CSpecialFX::Shutdown()` (0x723390)
    fn special_fx_shutdown() = cdecl 0x723390 => unported;
    /// `CFireManager::Shutdown()` (0x539DD0)
    fn fire_manager_shutdown(m: u32) = thiscall 0x539DD0 => unported;
    /// `Fx_c::Reset()` (0x49EAE0)
    fn fx_reset(f: u32) = thiscall 0x49EAE0 => unported;
    /// `BreakManager_c::ResetAll()` (0x59E720)
    fn break_manager_reset_all(m: u32) = thiscall 0x59E720 => unported;
    /// `BoneNodeManager_c::Reset()` (0x617430)
    fn bone_node_manager_reset(m: u32) = thiscall 0x617430 => unported;
    /// `IKChainManager_c::Reset()` (0x618140)
    fn ik_chain_manager_reset(m: u32) = thiscall 0x618140 => unported;
    /// `CRealTimeShadowManager::Exit()` (0x706A60)
    fn real_time_shadow_manager_exit(m: u32) = thiscall 0x706A60 => unported;
    /// `CTheZones::ResetZonesRevealed()` (0x572110)
    fn zones_reset_zones_revealed() = cdecl 0x572110 => unported;
    /// `CEntryExitManager::ShutdownForRestart()` (0x440C40)
    fn entry_exit_shutdown_for_restart() = cdecl 0x440C40 => unported;
    /// `CShopping::ShutdownForRestart()` (0x49B640)
    fn shopping_shutdown_for_restart() = cdecl 0x49B640 => unported;
    /// `CTagManager::ShutdownForRestart()` (0x49CC60)
    fn tag_manager_shutdown_for_restart() = cdecl 0x49CC60 => unported;
    /// `CStuntJumpManager::ShutdownForRestart()` (0x49CB10)
    fn stunt_jump_manager_shutdown_for_restart() = cdecl 0x49CB10 => unported;
    /// `BreakManager_c::Exit()` (0x59E660)
    fn break_manager_exit(m: u32) = thiscall 0x59E660 => unported;
    /// `CStencilShadows::Shutdown()` (0x711390)
    fn stencil_shadows_shutdown() = cdecl 0x711390 => unported;
    /// `CPlantMgr::Shutdown()` (0x5DB940)
    fn plant_mgr_shutdown() = cdecl 0x5DB940 => unported;
    /// `CGrassRenderer::Shutdown()` (0x5DABA0)
    fn grass_renderer_shutdown() = cdecl 0x5DABA0 => unported;
    /// `CTrain::Shutdown()` (0x6F58D0)
    fn train_shutdown() = cdecl 0x6F58D0 => unported;
    /// `CBirds::Shutdown()` (0x712300)
    fn birds_shutdown() = cdecl 0x712300 => unported;
    /// `CGarages::Shutdown()` (0x4471B0)
    fn garages_shutdown() = cdecl 0x4471B0 => unported;
    /// `CStuntJumpManager::Shutdown()` (0x49CBC0)
    fn stunt_jump_manager_shutdown() = cdecl 0x49CBC0 => unported;
    /// `CWeapon::ShutdownWeapons()` (0x73A330)
    fn weapon_shutdown_weapons() = cdecl 0x73A330 => unported;
    /// `CRenderer::Shutdown()` (0x5531D0)
    fn renderer_shutdown() = cdecl 0x5531D0 => unported;
    /// `CWorld::ShutDown()` (0x564050)
    fn world_shut_down() = cdecl 0x564050 => unported;
    /// `CEntryExitManager::Shutdown()` (0x440B90)
    fn entry_exit_manager_shutdown() = cdecl 0x440B90 => unported;
    /// `Fx_c::Exit()` (0x4A1320)
    fn fx_exit(f: u32) = thiscall 0x4A1320 => unported;
    /// `BoneNodeManager_c::Exit()` (0x617420)
    fn bone_node_manager_exit(m: u32) = thiscall 0x617420 => unported;
    /// `CModelInfo::ShutDown()` (0x4C63E0)
    fn model_info_shut_down() = cdecl 0x4C63E0 => unported;
    /// `CAnimManager::Shutdown()` (0x4D4130)
    fn anim_manager_shutdown() = cdecl 0x4D4130 => unported;
    /// `CCutsceneMgr::Shutdown()` (0x4D5E60)
    fn cutscene_mgr_shutdown() = cdecl 0x4D5E60 => unported;
    /// `CVehicleModelInfo::DeleteVehicleColourTextures()` (0x4C8770)
    fn vehicle_model_info_delete_vehicle_colour_textures() = cdecl 0x4C8770 => unported;
    /// `CVehicleModelInfo::ShutdownEnvironmentMaps()` (0x4C87D0)
    fn vehicle_model_info_shutdown_environment_maps() = cdecl 0x4C87D0 => unported;
    /// `CRadar::Shutdown()` (0x585940)
    fn radar_shutdown() = cdecl 0x585940 => unported;
    /// `CStreaming::Shutdown()` (0x4084B0)
    fn streaming_shutdown() = cdecl 0x4084B0 => unported;
    /// `CTxdStore::GameShutdown()` (0x732060)
    fn txd_store_game_shutdown() = cdecl 0x732060 => unported;
    /// `CCollision::Shutdown()` (0x4162E0)
    fn collision_shutdown() = cdecl 0x4162E0 => unported;
    /// `CWaterLevel::Shutdown()` (0x6E59E0)
    fn water_level_shutdown() = cdecl 0x6E59E0 => unported;
    /// `CClouds::Shutdown()` (0x712FA0)
    fn clouds_shutdown() = cdecl 0x712FA0 => unported;
    /// `CShadows::Shutdown()` (0x706ED0)
    fn shadows_shutdown() = cdecl 0x706ED0 => unported;
    /// `CCoronas::Shutdown()` (0x6FAB00)
    fn coronas_shutdown() = cdecl 0x6FAB00 => unported;
    /// `CSkidmarks::Shutdown()` (0x720570)
    fn skidmarks_shutdown() = cdecl 0x720570 => unported;
    /// `CWeaponEffects::Shutdown()` (0x742B80)
    fn weapon_effects_shutdown() = cdecl 0x742B80 => unported;
    /// `CTimeCycle::Shutdown()` (0x5601E0)
    fn time_cycle_shutdown() = cdecl 0x5601E0 => unported;
    /// `CPedGroups::CleanUpForShutDown()` (0x5FB930)
    fn ped_groups_clean_up_for_shut_down() = cdecl 0x5FB930 => unported;
    /// `CTaskSequences::CleanUpForShutdown()` (0x632DD0)
    fn task_sequences_clean_up_for_shutdown() = cdecl 0x632DD0 => unported;
    /// `CCarFXRenderer::Shutdown()` (0x5D5AD0)
    fn car_fx_renderer_shutdown() = cdecl 0x5D5AD0 => unported;
    /// `CCustomBuildingRenderer::Shutdown()` (0x5D7EE0)
    fn custom_building_renderer_shutdown() = cdecl 0x5D7EE0 => unported;
    /// `CVehicleModelInfo::ShutdownLightTexture()` (0x4C7470)
    fn vehicle_model_info_shutdown_light_texture() = cdecl 0x4C7470 => unported;
    /// `CVehicle::Shutdown()` (0x6D0B40)
    fn vehicle_shutdown() = cdecl 0x6D0B40 => unported;
    /// `CCustomCarPlateMgr::Shutdown()` (0x6FD720)
    fn custom_car_plate_mgr_shutdown() = cdecl 0x6FD720 => unported;
    /// `CCustomRoadsignMgr::Shutdown()` (0x6FE180)
    fn custom_roadsign_mgr_shutdown() = cdecl 0x6FE180 => unported;
    /// `CTaskSimpleClimb::Shutdown()` (0x67A250)
    fn task_simple_climb_shutdown() = cdecl 0x67A250 => unported;
    /// `D3DResourceSystem::Shutdown()` (0x730A00)
    fn d3d_resource_system_shutdown() = cdecl 0x730A00 => unported;
}

use crate::bindings::collision_sort_out_collision_after_load;
use crate::bindings::init_trains as train_init_trains;
use crate::bindings::message_loop as win_message_loop;
use crate::bindings::rgba_ctor;
use crate::bindings::timer_stop;
use crate::bindings::timer_update;
use crate::bindings::weapon_effects_init;
use crate::bindings::audio_engine_restart as audio_restart;
use crate::bindings::audio_set_bass_enhance as audio_set_bass_enhance_on_off;
use crate::bindings::audio_set_effects_master_volume;
use crate::bindings::audio_set_music_master_volume;
use crate::bindings::audio_set_radio_auto_retune as audio_set_radio_auto_retune_on_off;
use crate::bindings::camera_set_fade_colour;
use crate::bindings::game_shut_down_for_restart;
use crate::bindings::menu_message_screen;
use crate::bindings::timer_initialise;
orig! {
    /// `CGenericGameStorage::RestoreForStartLoad()` (0x619000)
    fn storage_restore_for_start_load() = cdecl 0x619000 => unported;
    /// `CStreaming::RemoveBigBuildings()` (0x4093B0)
    fn streaming_remove_big_buildings() = cdecl 0x4093B0 => unported;
    /// `CGame::ReInitGameObjectVariables()` (0x53BCF0)
    fn game_re_init_game_object_variables() = cdecl 0x53BCF0 => re_init_game_object_variables;
    /// `CTimeCycle::InitForRestart()` (0x5601F0)
    fn time_cycle_init_for_restart() = cdecl 0x5601F0 => unported;
    /// `CPlane::InitPlaneGenerationAndRemoval()` (0x6CAD90)
    fn plane_init_plane_generation_and_removal() = cdecl 0x6CAD90 => unported;
    /// `CGenericGameStorage::InitRadioStationPositionList()` (0x618E70)
    fn storage_init_radio_station_position_list() = cdecl 0x618E70 => unported;
    /// `CGenericGameStorage::GenericLoad(bool& outFailed)` (0x5D17B0, AL)
    fn storage_generic_load(out: GPtr<u8>) -> u8 = cdecl 0x5D17B0 => unported;
    /// `CAudioEngine::ResetSoundEffects()` (0x507C30)
    fn audio_reset_sound_effects(a: u32) = thiscall 0x507C30 => unported;
    /// `CAudioEngine::InitialiseRadioStationID(int8)` (0x506FC0)
    fn audio_initialise_radio_station_id(a: u32, v: u32) = thiscall 0x506FC0 => unported;
}

use crate::bindings::car_generators_init;
use crate::bindings::clock_initialise;
use crate::bindings::cover_init;
use crate::bindings::darkel_init;
use crate::bindings::draw_set_fov;
use crate::bindings::game_logic_init_at_start_of_game;
use crate::bindings::gang_wars_init_at_start_of_game;
use crate::bindings::gangs_initialise;
use crate::bindings::garages_init_after_restart;
use crate::bindings::glass_init;
use crate::bindings::heli_init_helis;
use crate::bindings::messages_init;
use crate::bindings::moving_things_init;
use crate::bindings::ped_initialise;
use crate::bindings::pop_cycle_initialise;
use crate::bindings::population_initialise;
use crate::bindings::post_effects_script_reset_for_effects;
use crate::bindings::radar_initialise;
use crate::bindings::restart_initialise;
use crate::bindings::road_blocks_init;
use crate::bindings::scripts_init;
use crate::bindings::stats_init;
use crate::bindings::time_cycle_initialise;
use crate::bindings::user_display_init;
use crate::bindings::weapon_initialise_weapons;
use crate::bindings::weather_init;
use crate::bindings::camera_init;
use crate::bindings::camera_set_rw_camera;
use crate::bindings::hud_re_initialise;
orig! {
    /// `CWanted::InitialiseStaticVariables()` (0x561C70)
    fn wanted_initialise_static_variables() = cdecl 0x561C70 => unported;
    /// `CCarCtrl::ReInit()` (0x4213B0)
    fn car_ctrl_re_init() = cdecl 0x4213B0 => unported;
    /// `CPathFind::ReInit()` (0x44E4E0)
    fn path_find_re_init(p: u32) = thiscall 0x44E4E0 => unported;
    /// `CMenuSystem::Initialise()` (0x5822D0)
    fn menu_system_initialise() = cdecl 0x5822D0 => unported;
}

use crate::bindings::cranes_init_cranes;
use crate::bindings::interior_manager_init;
use crate::bindings::proc_object_man_init;
use crate::bindings::real_time_shadow_manager_init;
use crate::bindings::ropes_init;
use crate::bindings::scripts_process;
use crate::bindings::scripts_start_test_script;
use crate::bindings::special_fx_init;
use crate::bindings::streaming_disable_cop_bikes;
use crate::bindings::streaming_remove_inappropriate_ped_models;
use crate::bindings::vehicle_recording_init;
use crate::bindings::water_cannons_init;
use crate::bindings::water_creature_manager_init;
use crate::bindings::camera_process;
use crate::bindings::fire_manager_init;
use crate::bindings::get_pad as pad_get_pad;
use crate::bindings::pad_clear;
orig! {
    /// `CDecisionMakerTypesFileLoader::ReStart()` (0x607D00)
    fn decision_makers_restart() = cdecl 0x607D00 => unported;
    /// `CAudioEngine::ResetStatistics()` (0x506DA0)
    fn audio_reset_statistics(a: u32) = thiscall 0x506DA0 => unported;
}

/// `CGame::ShutDownForRestart()` (0x53C550, cdecl): resource buffering off, vehicle recordings, replay,
/// moving things, both `CPlayerInfo`s cleared, `CTheScripts::...` 0x19 dwords at 0xBA3730 zeroed, script
/// swaps undone, the interior/proc-object/water-creature managers' `Exit`, ropes, `CWorld::ClearForRestart`,
/// `ClearSkip(false)`, timer, streaming re-init, radar sections, menu textures, set pieces, conversations,
/// ped types, special FX, fires, `g_fx.Reset()`, the break/bone/IK managers' resets, real-time shadows,
/// revealed zones, entry-exits/shopping/tags/stunt jumps, `FindPlayerPed(0)` (result unused) and byte
/// 0xC1CC18 = 0.
#[hook(addr = 0x53C550, conv = cdecl, name = "CGame::ShutDownForRestart", expect = "56 57 6A 00 E8 67 45 1F 00",
       route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "new-game / load restart path")]
pub fn shut_down_for_restart() {
    d3d_set_use_resource_buffering(0);
    vehicle_recording_shut_down();
    replay_finish_playback();
    replay_empty_replay_buffer();
    moving_things_shutdown();
    player_info_clear(crate::pools::PLAYER0_PED.ptr().cast());
    player_info_clear(GPtr::from_addr((0xB7CD98 + 0x190) as usize));
    for i in 0..0x19usize {
        GPtr::<u32>::from_addr(0xBA3730 + 4 * i).write(0);
    }
    scripts_undo_building_swaps();
    scripts_undo_entity_invisibility_settings();
    interior_manager_exit(0xBAF670);
    proc_object_man_exit(0xBB7CB0);
    water_creature_manager_exit(0xC1DF30);
    ropes_shutdown();
    world_clear_for_restart();
    game_logic_clear_skip(0);
    timer_shutdown();
    streaming_re_init();
    radar_remove_radar_sections();
    menu_unload_textures(crate::input::FRONT_END_MENU_MANAGER.ptr().cast());
    set_pieces_init();
    conversations_clear();
    p2p_conversations_clear();
    ped_type_shutdown();
    special_fx_shutdown();
    fire_manager_shutdown(0xB71F80);
    fx_reset(0xA9AE00);
    break_manager_reset_all(0xBB4240);
    bone_node_manager_reset(0xC10820);
    ik_chain_manager_reset(0xC15448);
    real_time_shadow_manager_exit(0xC40350);
    zones_reset_zones_revealed();
    entry_exit_shutdown_for_restart();
    shopping_shutdown_for_restart();
    tag_manager_shutdown_for_restart();
    stunt_jump_manager_shutdown_for_restart();
    world_find_player_ped(0);
    FORCE_VEHICLE_LIGHTS_OFF.set(0);
}

/// `CGame::InitialiseWhenRestarting()` (0x53C680, cdecl). A `CRGBA(255, 255, 255, 255)` is built in a
/// local and not used; `CTimer::Initialise`; `gbLARiots`... dword 0xC0B038 = 0. When the menu is loading
/// a save (`m_bLoadingData`): the "loading" message screen (0x863AB4) and, still loading, the start-load
/// restore and `RemoveBigBuildings`. Then `ReInitGameObjectVariables`, time cycle, weapon effects, plane
/// generation. When loading: the flag is cleared, the radio position list initialised and
/// `GenericLoad(&failed)` (the flag byte is a local the callee writes); success → `CTrain::InitTrains`;
/// failure → 50 rounds of `Win::MessageLoop` + message screen (0x863AAC when the local byte is set, else
/// 0x863AA4), black fade colour, `ShutDownForRestart`, timer stop/initialise, flag cleared again,
/// `ReInitGameObjectVariables`, `currLevel` (0xB7290C) = 0, byte 0xB72910 = 0 and
/// `SortOutCollisionAfterLoad`. Finally `CTimer::Update`, the audio engine's restart and settings from
/// the menu bytes 0xBA6798 / 0xBA6797 / 0xBA6799 / 0xBA6795 / 0xBA679A, and resource buffering on.
#[hook(addr = 0x53C680, conv = cdecl, name = "CGame::InitialiseWhenRestarting", expect = "83 EC 08 53 68 FF 00 00 00",
       route = "L3-only", hazards = "uninit-locals", recs = "grove-walk",
       note = "new-game / load restart path; GenericLoad's out byte starts uninitialised in the original")]
pub fn initialise_when_restarting() {
    let mut frame = [0u8; 8];
    let fp = GPtr::<u8>::from_raw(frame.as_mut_ptr());
    rgba_ctor(fp.byte_add(4), 0xFF, 0xFF, 0xFF, 0xFF);
    timer_initialise();
    let loading = crate::game::MENU_LOADING_DATA.ptr().cast::<u8>();
    S_DEAD_PED_WALKING_TIMER.set(0);
    if loading.read() != 0 {
        menu_message_screen(crate::input::FRONT_END_MENU_MANAGER.ptr().cast(), STR_FELD_WR.ptr().cast(), 1, 0);
        if loading.read() != 0 {
            storage_restore_for_start_load();
            streaming_remove_big_buildings();
        }
    }
    game_re_init_game_object_variables();
    time_cycle_init_for_restart();
    weapon_effects_init();
    plane_init_plane_generation_and_removal();
    if loading.read() != 0 {
        loading.write(0);
        storage_init_radio_station_position_list();
        if storage_generic_load(fp.byte_add(3)) != 0 {
            train_init_trains();
        } else {
            for _ in 0..50 {
                win_message_loop();
                let key = if fp.byte_add(3).read() != 0 { 0x863AAC } else { 0x863AA4 };
                menu_message_screen(crate::input::FRONT_END_MENU_MANAGER.ptr().cast(), GPtr::from_addr(key as usize), 1, 0);
            }
            camera_set_fade_colour(crate::shared_globals::THE_CAMERA.ptr().cast(), 0, 0, 0);
            game_shut_down_for_restart();
            timer_stop();
            timer_initialise();
            loading.write(0);
            game_re_init_game_object_variables();
            crate::save::CURR_LEVEL.set(0);
            crate::save::MISSION_PACK_GAME.set(0);
            collision_sort_out_collision_after_load();
        }
    }
    timer_update();
    audio_reset_sound_effects(AUDIO_ENGINE);
    audio_restart(GPtr::from_addr(AUDIO_ENGINE as usize));
    let b = |a: usize| u32::from(GPtr::<u8>::from_addr(a).read());
    audio_set_music_master_volume(GPtr::from_addr(AUDIO_ENGINE as usize), b(0xBA6798));
    audio_set_effects_master_volume(GPtr::from_addr(AUDIO_ENGINE as usize), b(0xBA6797));
    audio_set_bass_enhance_on_off(GPtr::from_addr(AUDIO_ENGINE as usize), b(0xBA6799));
    audio_set_radio_auto_retune_on_off(GPtr::from_addr(AUDIO_ENGINE as usize), b(0xBA6795));
    audio_initialise_radio_station_id(AUDIO_ENGINE, b(0xBA679A));
    d3d_set_use_resource_buffering(1);
}

/// `CGame::ReInitGameObjectVariables()` (0x53BCF0, cdecl): camera init (twice, around game logic, gang
/// wars and wanted statics), `SetRwCamera(Scene.m_pRwCamera` 0xC1703C`)`, skidmarks, weather, cover, user
/// display, messages, restart points, post effects, `CWorld::bDoingCarCollisions`... byte 0xB7CD73 = 0,
/// HUD, radar, car control, paths, time cycle (`Initialise(false)`), pop cycle, FOV 70, far clip 500,
/// `currArea` = 0, peds, weapons, population, both `CPlayerInfo`s cleared, bytes 0xB7CD74, 0xB72959,
/// 0xB72958 = 0 (glass init in between), scripts, menu system, gangs, timer, clock (1000), car
/// generators, helis, moving things, darkel, stats, garages, road blocks, `DisableCopBikes(false)`,
/// special FX, ropes, water cannons, decision makers, vehicle recordings, fires, the four managers'
/// `Init`, inappropriate ped models, audio statistics; when not loading a save: cranes, the test script,
/// `CTheScripts::Process`, `TheCamera.Process()`, trains; finally pads 0 and 1 `Clear(true, true)`.
#[hook(addr = 0x53BCF0, conv = cdecl, name = "CGame::ReInitGameObjectVariables", expect = "53 56 57 B9 28 F0 B6 00",
       route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "new-game / load restart path")]
pub fn re_init_game_object_variables() {
    camera_init(crate::shared_globals::THE_CAMERA.ptr().cast());
    game_logic_init_at_start_of_game();
    gang_wars_init_at_start_of_game();
    wanted_initialise_static_variables();
    camera_init(crate::shared_globals::THE_CAMERA.ptr().cast());
    camera_set_rw_camera(crate::shared_globals::THE_CAMERA.ptr().cast(), GPtr::from_addr((crate::platform::SCENE_CAMERA.ptr().cast::<u32>().read()) as usize));
    skidmarks_clear();
    weather_init();
    cover_init();
    user_display_init();
    messages_init();
    restart_initialise();
    post_effects_script_reset_for_effects();
    DOING_CAR_COLLISIONS.set(0);
    hud_re_initialise();
    radar_initialise();
    car_ctrl_re_init();
    path_find_re_init(THE_PATHS);
    time_cycle_initialise(0);
    pop_cycle_initialise();
    draw_set_fov(f32::from_bits(0x42F0_0000));
    crate::gameinit::LOD_DISTANCE.set(0x43FA_0000);
    crate::game::CURR_AREA.ptr().cast::<u32>().write(0);
    ped_initialise();
    weapon_initialise_weapons();
    population_initialise();
    player_info_clear(crate::pools::PLAYER0_PED.ptr().cast());
    player_info_clear(GPtr::from_addr((0xB7CD98 + 0x190) as usize));
    crate::shared_globals::PLAYER_IN_FOCUS.set(0);
    glass_init();
    crate::save::LA_RIOTS_NO_POLICE_CARS.set(0);
    crate::save::LA_RIOTS.set(0);
    scripts_init();
    menu_system_initialise();
    gangs_initialise();
    timer_initialise();
    clock_initialise(1000);
    car_generators_init();
    heli_init_helis();
    moving_things_init();
    darkel_init();
    stats_init();
    garages_init_after_restart();
    road_blocks_init();
    streaming_disable_cop_bikes(0);
    special_fx_init();
    ropes_init();
    water_cannons_init();
    decision_makers_restart();
    vehicle_recording_init();
    fire_manager_init(crate::shared_globals::FIRE_MANAGER.ptr().cast());
    interior_manager_init(crate::gameinit::INTERIOR_MAN.ptr().cast());
    proc_object_man_init(crate::shared_globals::PROC_OBJ_MAN.ptr().cast());
    water_creature_manager_init(crate::shared_globals::WATER_CREATURE_MANAGER.ptr().cast());
    real_time_shadow_manager_init(crate::game::RT_SHADOW_INITIALISED.ptr().cast());
    streaming_remove_inappropriate_ped_models();
    audio_reset_statistics(AUDIO_ENGINE);
    if crate::game::MENU_LOADING_DATA.ptr().cast::<u8>().read() == 0 {
        cranes_init_cranes();
        scripts_start_test_script();
        scripts_process();
        camera_process(crate::shared_globals::THE_CAMERA.ptr().cast());
        train_init_trains();
    }
    pad_clear(GPtr::from_addr((GPtr::<u8>::addr(pad_get_pad(0)) as u32) as usize), 1, 1);
    pad_clear(GPtr::from_addr((GPtr::<u8>::addr(pad_get_pad(1)) as u32) as usize), 1, 1);
}

/// Every registration of this module.
pub const HOOKS: &[crate::abi::HookReg] = &[
    HOOK_SHUT_DOWN_FOR_RESTART,
    HOOK_INITIALISE_WHEN_RESTARTING,
    HOOK_RE_INIT_GAME_OBJECT_VARIABLES,
    HOOK_SHUTDOWN,
];

use crate::bindings::{cd_stream_remove_images, crt_free_8214bd, find_txd_slot, ik_chain_manager_exit,
                      ptr_list_double_link_flush, remove_script_texture_dictionary, remove_txd_slot, world_remove};
use crate::gameinit::{inform_friends_event_queue_flush, inform_group_event_queue_flush};

crate::globals! {
    list GLOBALS;
    /// `World::bDoingCarCollisions`
    pub static DOING_CAR_COLLISIONS @ 0xB7CD73: u8 = 0;
    /// `EventScanner::m_sDeadPedWalkingTimer`
    pub static S_DEAD_PED_WALKING_TIMER @ 0xC0B038: u32 = 0;
    /// `Vehicle::ms_forceVehicleLightsOff`
    pub static FORCE_VEHICLE_LIGHTS_OFF @ 0xC1CC18: u8 = 0;
    pub static STR_FELD_WR @ 0x863AB4: [u8; 8] = *b"FELD_WR\0";
}

/// `CGame::Shutdown()` (0x53C900, cdecl): the managers' `Exit` (break, interior, proc-object, water creature),
/// resource buffering off, then the subsystem shutdowns in the original's order. Each player (0xB7CD98, 0x190
/// apart, two): a ped is removed from the world and deleted through its vtable (scalar deleting destructor,
/// flag 1), the slot cleared, `CPlayerInfo::Clear`. Later: the dummy list (0xC1A2B8) flushed, the
/// "loadsc" (0xB728E8) and "particle" TXD slots removed, 0xC1785C / 0xC17850 cleared, the buffer 0xC09860
/// freed and 0xC09860..0xC09868 cleared. Returns true (`mov al, 1`; the upper EAX bytes are the last callee's, which no caller reads).
#[hook(addr = 0x53C900, conv = cdecl, name = "CGame::Shutdown", expect = "56 57 B9 40 42 BB 00",
       unverified = "frontier-rest-2", route = "L3-only", hazards = "ax-al-return,heap-writes",
       note = "exit path: needs an exit recording")]
pub fn shutdown() -> bool {
    break_manager_exit(0xBB4240);
    interior_manager_exit(0xBAF670);
    proc_object_man_exit(0xBB7CB0);
    water_creature_manager_exit(0xC1DF30);
    d3d_set_use_resource_buffering(0);
    stencil_shadows_shutdown();
    plant_mgr_shutdown();
    grass_renderer_shutdown();
    ropes_shutdown();
    vehicle_recording_shut_down();
    replay_finish_playback();
    replay_empty_replay_buffer();
    train_shutdown();
    birds_shutdown();
    special_fx_shutdown();
    garages_shutdown();
    stunt_jump_manager_shutdown();
    moving_things_shutdown();
    weapon_shutdown_weapons();
    ped_type_shutdown();
    for i in 0..2usize {
        let info = GPtr::<u8>::from_addr(0xB7CD98 + 0x190 * i);
        let slot = info.cast::<GPtr<u8>>();
        if !slot.read().is_null() {
            world_remove(slot.read());
            let ped = slot.read();
            if !ped.is_null() {
                crate::pools::call::delete_entity(ped, 1);
            }
            slot.write(GPtr::NULL);
        }
        player_info_clear(info);
    }
    renderer_shutdown();
    world_shut_down();
    entry_exit_manager_shutdown();
    fx_exit(0xA9AE00);
    bone_node_manager_exit(0xC10820);
    ik_chain_manager_exit(crate::shared_globals::G_IK_CHAIN_MAN.ptr().cast());
    real_time_shadow_manager_exit(0xC40350);
    model_info_shut_down();
    anim_manager_shutdown();
    cutscene_mgr_shutdown();
    vehicle_model_info_delete_vehicle_colour_textures();
    vehicle_model_info_shutdown_environment_maps();
    radar_shutdown();
    streaming_shutdown();
    txd_store_game_shutdown();
    collision_shutdown();
    water_level_shutdown();
    clouds_shutdown();
    shadows_shutdown();
    coronas_shutdown();
    skidmarks_shutdown();
    weapon_effects_shutdown();
    time_cycle_shutdown();
    ptr_list_double_link_flush(GPtr::from_addr(0xC1A2B8));
    ped_groups_clean_up_for_shut_down();
    task_sequences_clean_up_for_shutdown();
    inform_group_event_queue_flush();
    inform_friends_event_queue_flush();
    crate::pools::shut_down();
    car_fx_renderer_shutdown();
    custom_building_renderer_shutdown();
    vehicle_model_info_shutdown_light_texture();
    vehicle_shutdown();
    car_fx_renderer_shutdown();
    custom_car_plate_mgr_shutdown();
    custom_roadsign_mgr_shutdown();
    hud_re_initialise();
    remove_txd_slot(crate::gameinit::GAME_TXD_SLOT.get());
    remove_txd_slot(find_txd_slot(crate::rdata::STR_PARTICLE.ptr().cast()));
    GPtr::<u32>::from_addr(0xC1785C).write(0);
    GPtr::<u32>::from_addr(0xC17850).write(0);
    task_simple_climb_shutdown();
    let buf = GPtr::<GPtr<u8>>::from_addr(0xC09860);
    if !buf.read().is_null() {
        crt_free_8214bd(buf.read());
    }
    for k in 0..3usize {
        GPtr::<u32>::from_addr(0xC09860 + 4 * k).write(0);
    }
    remove_script_texture_dictionary();
    crate::platform::motion_blur_close();
    cd_stream_remove_images();
    d3d_resource_system_shutdown();
    true
}
