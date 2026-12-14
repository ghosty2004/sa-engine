//! `CCutsceneMgr::DeleteCutsceneData_overlay` (batch `mvpn-anim-1`): tears a loaded cutscene down and gives the world
//! back to the player. Ported from the 1.0 US bytes (gta-reversed `CutsceneMgr.cpp` as a reading aid; the bytes win:
//! the pad is cleared after the audio and memory tidy-up, the weapons are restored per entry with their models
//! streamed in). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{g, rd, wr};

use sa_core::bindings::camera_get_screen_fade_status;
use sa_core::bindings::camera_restore_with_jump_cut;
use sa_core::bindings::camera_set_wide_screen_off;
use sa_core::bindings::destroy_fx_system as fx_manager_destroy_fx_system;
use sa_core::bindings::enable_all_ped_speech as ped_speech_enable_all;
use sa_core::bindings::entity_clean_up_old_reference;
use sa_core::bindings::find_player_coors;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::game_drastic_tidy_up_memory;
use sa_core::bindings::get_pad as pad_get_pad;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_core::bindings::load_all_requested_models as streaming_load_all_requested_models;
use sa_core::bindings::messages_clear_messages;
use sa_core::bindings::pad_clear;
use sa_core::bindings::ped_give_weapon;
use sa_core::bindings::player_info_make_player_safe;
use sa_core::bindings::rubbish_set_visibility;
use sa_core::bindings::set_mission_doesnt_require_model as streaming_set_mission_doesnt_require_model;
use sa_core::bindings::set_model_is_deletable as streaming_set_model_is_deletable;
use sa_core::bindings::start_extra_colour as time_cycle_start_extra_colour;
use sa_core::bindings::stream_zone_models as streaming_stream_zone_models;
use sa_core::bindings::streaming_load_initial_peds;
use sa_core::bindings::streaming_load_initial_vehicles;
use sa_core::bindings::streaming_load_initial_weapons;
use sa_core::bindings::stricmp as crt_stricmp;
use sa_core::bindings::time_cycle_stop_extra_colour;
use sa_core::bindings::timer_resume;
use sa_core::bindings::timer_suspend;
use sa_core::bindings::world_remove;
use crate::bindings::assoc_group_destroy_associations;
use sa_core::bindings::audio_stop_cutscene_track;
use sa_core::bindings::camera_delete_cut_scene_cam_data_memory;
use sa_core::bindings::streaming_request_model;
use sa_core::shared_globals::CUTSCENE_RUNNING;
use sa_core::shared_globals::CUTSCENE_PROCESSING;
use crate::globals::CAR_DENSITY_MULTIPLIER;
use crate::globals::PED_DENSITY_MULTIPLIER;
use crate::globals::ANIM_LOADED;
use crate::globals::B5F853;
use crate::globals::PROCESS_CUTSCENE_ONLY;
use crate::globals::PREV_CAR_DENSITY;
use crate::globals::PREV_PED_DENSITY;
use crate::globals::OBJ_COUNT;
use crate::globals::MODEL_COUNT;
use crate::globals::UNCOMPRESSED_COUNT;
use crate::globals::HIDDEN_COUNT;
use crate::globals::FX_COUNT;
use crate::globals::PREV_EXTRA;
use crate::globals::PREV_EXTRA_ON;
use crate::globals::BC4005;
use crate::globals::DATA_FILE_LOADED;
use crate::cutscene::CUTSCENE_ASSOCIATIONS;
use crate::globals::NAME;
orig! {
    /// `CEntity::DeleteRwObject()` (vtable +0x20)
    fn v_delete_rw_object(e: GPtr<u8>) = thiscall vslot 0x20 => unported;
    /// scalar deleting destructor (vtable +0, `ret 4`)
    fn v_scalar_deleting_dtor(e: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CAnimManager::RemoveLastAnimFile()` (0x4D3ED0)
    fn anim_manager_remove_last_anim_file() = cdecl 0x4D3ED0 => unported;
    /// `CIplStore::ClearIplsNeededAtPosn()` (0x4045E0)
    fn ipl_store_clear_ipls_needed_at_posn() = cdecl 0x4045E0 => unported;
    /// `CAudioEngine::EnableEffectsLoading()` (0x506E90)
    fn audio_enable_effects_loading(e: GPtr<u8>) = thiscall 0x506E90 => unported;
    /// `CScriptResourceManager::HasResourceBeenRequested(int32, int32)` (0x470620, `ret 8`), AL
    fn script_resource_has_been_requested(m: GPtr<u8>, id: i32, ty: u32) -> u8 = thiscall 0x470620 => unported;
    /// `CStreaming::ForceLayerToRead(int32)` (0x407A10)
    fn streaming_force_layer_to_read(layer: i32) = cdecl 0x407A10 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `ms_useCutsceneShadows`
    pub(crate) static AFTER_CUTSCENE_FLAG @ 0x8AC158: u8 = 1;
    pub(crate) static WEAPON_COUNT @ 0xBC1CFC: u32 = 0;
}

/// `CCutsceneMgr` state: load status (0xB5F84C), running (u8 0xB5F851), processing / LOD multiplier (u8 0xB5F852 /
/// 0xB5F853), anim loaded (u8 0xB5F850), data file loaded (u8 0xBC4006), restore everything (u8 0xBC4005), name
/// (0xBC3F0C), the finale's name (0x8689B4)
const LOAD_STATUS: usize = 0xB5F84C;
const FINALE: usize = 0x8689B4;
const HIDDEN: usize = 0xBC2968;
const FX: usize = 0xBC1D90;
const OBJS: usize = 0xBC3F18;
const UNCOMPRESSED_ANIMS: usize = 0xBC2CC0;
const FX_MAN: usize = 0xA9AE80;
const THE_CAMERA: usize = 0xB6F028;
const AUDIO_ENGINE: usize = 0xB6BC90;
/// `CWorld::PlayerInFocus` (u8 0xB7CD74), `CWorld::Players` (0xB7CD98, 0x190 each)
const PLAYER_IN_FOCUS: usize = 0xB7CD74;
const PLAYERS: usize = 0xB7CD98;
/// `CStreaming::ms_disableStreaming` (u8 0x9654B0), `CWorld::bProcessCutsceneOnly` (u8 0xB7CD6D)
const DISABLE_STREAMING: usize = 0x9654B0;
const WEAPON_TYPES: usize = 0xBC1D34;
const WEAPON_AMMO: usize = 0xBC1D00;
/// `CStreaming::ms_aInfoForModel[].m_nFlags` (0x8E4CC6, 0x14 each)
const MODEL_INFO_FLAGS: usize = 0x8E4CC6;
const MODELS: usize = 0xBC31C0;
const SCRIPT_RESOURCES: usize = 0xA485A8;

fn gu32(a: usize) -> GPtr<u32> {
    g::<u32>(a)
}
fn gu8(a: usize) -> GPtr<u8> {
    g::<u8>(a)
}
use sa_core::field::pa as p;

/// `CCutsceneMgr::DeleteCutsceneData_overlay()` (0x5AFD60, cdecl).
///
/// Nothing when the load status is 0. Else, between `CTimer::Suspend` / `Resume`: the saved ped / car densities come
/// back, the saved extra colour restarts (`StartExtraColour(c, false)`) or `StopExtraColour(false)`; every hidden
/// entity still referenced gets `CleanUpOldReference(&slot)` and its visible bit (+0x1C bit 7) set; every particle
/// system is destroyed (`g_fxMan.DestroyFxSystem`) and its slot cleared (counts re-read per entry, then 0);
/// `ClearMessages(false)`, `CRubbish::SetVisibility(true)`, processing and LOD flags 0, 0x8AC158 = 1. The cutscene
/// objects go last to first: `CWorld::Remove`, `DeleteRwObject`, deleting destructor (non-null), slot 0 (until the
/// count is 0). The last anim file is removed when loaded, the cutscene associations destroyed, the uncompressed anim
/// list emptied; with a data file the camera restores with a jump cut, wide screen off, its cutscene data freed.
/// `ClearIplsNeededAtPosn`, status 0, not running; the player ped becomes visible, pad 0 loses its "safe for
/// cutscene" bit (+0x10E bit 7), `MakePlayerSafe(false, 10000)`. Outside the finale the cutscene track stops, effects
/// loading and ped speech come back. Streaming and the world run normally again; with a data file
/// `DrasticTidyUpMemory(fade status == 2)`. Pad 0 is cleared (`Clear(false, false)`). When everything must be
/// restored the initial peds / weapons / vehicles load and each saved weapon is given back (its model and second model
/// requested and loaded; the first made deletable unless its streaming flags had bit 1), count 0. Models the scripts
/// did not request stop being mission models, then model 1; the zone models around the player stream and layer 1 is
/// forced.
#[hook(addr = 0x5afd60, conv = cdecl, name = "CCutsceneMgr::DeleteCutsceneData_overlay", expect = "A1 4C F8 B5 00",
       route = "L3-only", hazards = "heap-writes",
       note = "once per cutscene end; streams models, frees the cutscene objects and camera data")]
pub fn cutscene_delete_cutscene_data_overlay() {
    if gu32(LOAD_STATUS).read() == 0 {
        return;
    }
    timer_suspend();
    PED_DENSITY_MULTIPLIER.ptr().cast::<u32>().write(PREV_PED_DENSITY.get());
    CAR_DENSITY_MULTIPLIER.ptr().cast::<u32>().write(PREV_CAR_DENSITY.get());
    if PREV_EXTRA_ON.get() != 0 {
        time_cycle_start_extra_colour(PREV_EXTRA.get(), 0);
    } else {
        time_cycle_stop_extra_colour(0);
    }
    let mut i = 0usize;
    while (i as i32) < HIDDEN_COUNT.get() as i32 {
        let slot = p(HIDDEN + 4 * i);
        let e = rd::<GPtr<u8>>(slot, 0);
        if !e.is_null() {
            entity_clean_up_old_reference(e, slot.cast::<u8>());
            let e = rd::<GPtr<u8>>(slot, 0);
            wr::<u32>(e, 0x1C, rd::<u32>(e, 0x1C) | 0x80);
        }
        i += 1;
    }
    HIDDEN_COUNT.set(0);
    let mut i = 0usize;
    while (i as i32) < FX_COUNT.get() as i32 {
        let slot = p(FX + 0x6C * i);
        let s = rd::<GPtr<u8>>(slot, 0);
        if !s.is_null() {
            fx_manager_destroy_fx_system(p(FX_MAN), s);
        }
        wr::<u32>(slot, 0, 0);
        i += 1;
    }
    FX_COUNT.set(0);
    messages_clear_messages(0);
    rubbish_set_visibility(1);
    gu8(CUTSCENE_PROCESSING.ptr().addr()).write(0);
    B5F853.set(0);
    AFTER_CUTSCENE_FLAG.set(1);
    let count = OBJ_COUNT.ptr();
    if count.read() != 0 {
        loop {
            let n = count.read().wrapping_sub(1);
            count.write(n);
            world_remove(rd::<GPtr<u8>>(p(OBJS), 4 * n as i32 as isize));
            v_delete_rw_object(rd::<GPtr<u8>>(p(OBJS), 4 * count.read() as i32 as isize));
            let k = count.read();
            let o = rd::<GPtr<u8>>(p(OBJS), 4 * k as i32 as isize);
            let k = if !o.is_null() {
                v_scalar_deleting_dtor(o, 1);
                count.read()
            } else {
                k
            };
            wr::<u32>(p(OBJS), 4 * k as i32 as isize, 0);
            if k == 0 {
                break;
            }
        }
    }
    count.write(0);
    if ANIM_LOADED.get() != 0 {
        anim_manager_remove_last_anim_file();
    }
    ANIM_LOADED.set(0);
    assoc_group_destroy_associations(CUTSCENE_ASSOCIATIONS.ptr().cast());
    gu8(UNCOMPRESSED_ANIMS).write(0);
    UNCOMPRESSED_COUNT.ptr().cast::<u32>().write(0);
    let cam = p(THE_CAMERA);
    if DATA_FILE_LOADED.get() != 0 {
        camera_restore_with_jump_cut(cam);
        camera_set_wide_screen_off(cam);
        camera_delete_cut_scene_cam_data_memory(cam);
    }
    ipl_store_clear_ipls_needed_at_posn();
    gu32(LOAD_STATUS).write(0);
    gu8(CUTSCENE_RUNNING.ptr().addr()).write(0);
    let player = find_player_ped(-1);
    let info = p(PLAYERS + 0x190 * gu8(PLAYER_IN_FOCUS).read() as usize);
    wr::<u32>(player, 0x1C, rd::<u32>(player, 0x1C) | 0x80);
    let pad = pad_get_pad(0);
    wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) & 0x7F);
    player_info_make_player_safe(info, 0, 10000.0);
    if crt_stricmp(NAME.ptr().cast(), p(FINALE)) != 0 {
        let a = p(AUDIO_ENGINE);
        audio_stop_cutscene_track(a, 1);
        audio_enable_effects_loading(a);
        ped_speech_enable_all();
    }
    gu8(DISABLE_STREAMING).write(0);
    PROCESS_CUTSCENE_ONLY.set(0);
    if DATA_FILE_LOADED.get() != 0 {
        game_drastic_tidy_up_memory((camera_get_screen_fade_status(cam) as i32 == 2) as u32);
    }
    pad_clear(pad_get_pad(0), 0, 0);
    if BC4005.get() != 0 {
        streaming_load_initial_peds();
        streaming_load_initial_weapons();
        streaming_load_initial_vehicles();
        BC4005.set(0);
        let ped = find_player_ped(-1);
        let mut i = 0usize;
        while (i as i32) < WEAPON_COUNT.get() as i32 {
            let ty = gu32(WEAPON_TYPES + 4 * i).read();
            let model = rd::<i32>(weapon_info_get(ty as i32, 1), 0xC);
            let flags = gu8(MODEL_INFO_FLAGS + 0x14 * model as usize).read();
            streaming_request_model(model, 2);
            streaming_load_all_requested_models(0);
            if rd::<i32>(weapon_info_get((gu32(WEAPON_TYPES + 4 * i).read()) as i32, 1), 0x10) != -1 {
                let m2 = rd::<i32>(weapon_info_get((gu32(WEAPON_TYPES + 4 * i).read()) as i32, 1), 0x10);
                streaming_request_model(m2, 0);
                streaming_load_all_requested_models(0);
            }
            if flags & 2 == 0 {
                streaming_set_model_is_deletable(model);
            }
            ped_give_weapon(ped, ((gu32(WEAPON_TYPES + 4 * i).read()) as i32) as u32, gu32(WEAPON_AMMO + 4 * i).read(), 1);
            i += 1;
        }
        WEAPON_COUNT.set(0);
    }
    let mut i = 0usize;
    while (i as i32) < MODEL_COUNT.get() as i32 {
        let id = g::<i32>(MODELS + 4 * i).read();
        if script_resource_has_been_requested(p(SCRIPT_RESOURCES), id, 2) == 0 {
            streaming_set_mission_doesnt_require_model(g::<i32>(MODELS + 4 * i).read());
        }
        i += 1;
    }
    streaming_set_mission_doesnt_require_model(1);
    let mut pos = [0u32; 3];
    let at = GPtr::<f32>::cast::<u8>(find_player_coors(GPtr::<u8>::cast::<f32>(GPtr::from_raw(pos.as_mut_ptr()).cast()), -1));
    streaming_stream_zone_models(at);
    timer_resume();
    streaming_force_layer_to_read(1);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CUTSCENE_DELETE_CUTSCENE_DATA_OVERLAY];
