//! WRITER-MVP-D (helper-world) WORLD ports, batch `mvpd-world-1`: `CWorld::Process` and the per-frame
//! managers it and the game loop drive. Ported from the 1.0 US bytes (the exe wins over gta-reversed).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use sa_math::x87::X87;

use super::common::{ftol32, g, rd, wr, x, xi};

use crate::bindings::apply_move_speed as physical_apply_move_speed;
use crate::bindings::apply_turn_speed as physical_apply_turn_speed;
use crate::bindings::eg_flush as event_group_flush;
use crate::bindings::entity_update_anim;
use crate::bindings::get_event_global_group;
use crate::bindings::ped_scripted_task_record_process;
use crate::bindings::population_remove_ped;
use crate::bindings::simple_transform_update_rw_matrix;
use crate::bindings::entity_update_rw_frame;
use sa_core::bindings::load_monitor_end as load_monitor_end_timer;
use sa_core::bindings::load_monitor_start as load_monitor_start_timer;
use sa_core::bindings::matrix_update_rw_matrix;
use crate::bindings::ped_position_attached_ped;
use crate::bindings::remove_from_moving_list;
use sa_core::bindings::find_player_ped;
use crate::world::garages::MESSAGE_ID_STRING;
use sa_core::shared_globals::CUTSCENE_PROCESSING;
use sa_core::timer::CODE_PAUSE;
use sa_core::timer::USER_PAUSE;
use sa_core::game::MENU_ACTIVE;
use sa_core::rdata::TWO_HUNDRED_THIRTY;
use sa_core::rdata::ONE_OVER_640;
use sa_core::rdata::ONE_OVER_448;
use sa_core::rdata::EIGHTY_FIVE;
use sa_core::rdata::ONE_HUNDRED_FIFTY_FIVE;
use sa_core::rdata::THREE_THOUSAND;
use sa_core::rdata::ONE_HUNDRED_TWENTY_SEVEN_POINT_5;
use sa_core::rdata::SIXTY_THREE_POINT_75;
use crate::globals::REPLAY_ENABLED;
use crate::globals::REC_POS;
use crate::globals::REC_BASE;
use sa_core::mvpb_app::LOAD_MONITOR;
use sa_anim::globals::PROCESS_CUTSCENE_ONLY;
use crate::globals::FORCE_PROCESS_CONTROL;
use crate::physical::shared::MOVING_LIST_HEAD;
use crate::world::object::OBJECTS_WITH_CONTROL_CODE;
use crate::globals::VIDEO_CAM;
use crate::globals::LIFT_CAM;
use sa_core::shared_globals::INTERPOLATION_VALUE;
use sa_core::shared_globals::NEW_WEATHER_TYPE;
use sa_core::shared_globals::OLD_WEATHER_TYPE;
orig! {
    /// `CEventGlobalGroup::AddEventsToPed(CPed*)` (0x4AB9C0, `ret 4`)
    fn add_events_to_ped(grp: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x4AB9C0 => unported;
    /// `CEventGlobalGroup::AddEventsToGroup(CPedGroup*)` (0x4AB8A0, `ret 4`)
    fn add_events_to_group(grp: GPtr<u8>, pg: GPtr<u8>) = thiscall 0x4AB8A0 => unported;
    /// `CInformFriendsEventQueue::Process()` (0x4AC2E0, cdecl)
    fn inform_friends_process() = cdecl 0x4AC2E0 => unported;
    /// `CInformGroupEventQueue::Process()` (0x4B2AE0, cdecl)
    fn inform_group_process() = cdecl 0x4B2AE0 => unported;
    /// `CReferences::PruneAllReferencesInWorld()` (0x571CC0, cdecl)
    fn prune_all_references_in_world() = cdecl 0x571CC0 => unported;
    /// entity virtual +0x0 (scalar deleting destructor)
    fn v_delete(e: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// entity virtual +0xC (`Remove`)
    fn v_remove(e: GPtr<u8>) = thiscall vslot 0xC => unported;
    /// entity virtual +0x28 (`ProcessControl`)
    fn v_process_control(e: GPtr<u8>) = thiscall vslot 0x28 => unported;
    /// entity virtual +0x2C (`ProcessCollision`)
    fn v_process_collision(e: GPtr<u8>) = thiscall vslot 0x2C => unported;
    /// entity virtual +0x30 (`ProcessShift`)
    fn v_process_shift(e: GPtr<u8>) = thiscall vslot 0x30 => unported;
    /// `CObject::ProcessControlLogic()` (0x5A29A0)
    fn object_process_control_logic(o: GPtr<u8>) = thiscall 0x5A29A0 => unported;
    /// `CVehicleRecording::SaveOrRetrieveDataForThisFrame()` (0x45A610, cdecl)
    fn vehicle_recording_save_or_retrieve() = cdecl 0x45A610 => unported;
    /// `IKChainManager_c::Update(float)` (0x6186D0, `ret 4`)
    fn ik_chain_manager_update(m: GPtr<u8>, dt: f32) = thiscall 0x6186D0 => unported;
    /// `CWorld::ProcessAttachedEntities()` (0x5647F0, cdecl)
    fn world_process_attached_entities() = cdecl 0x5647F0 => unported;
    /// `CPedIntelligence::ProcessAfterProcCol()` (0x6018F0)
    fn ped_intelligence_process_after_proc_col(i: GPtr<u8>) = thiscall 0x6018F0 => unported;
    /// `CMessages::Process()` (0x69EE60, cdecl)
    fn messages_process() = cdecl 0x69EE60 => unported;
    /// `CPlayerInfo::Process(int32)` (0x56F8D0, `ret 4`)
    fn player_info_process(p: GPtr<u8>, id: i32) = thiscall 0x56F8D0 => unported;
    /// `CPedGroups::Process()` (0x5FC800, cdecl)
    fn ped_groups_process() = cdecl 0x5FC800 => unported;
    /// `CWorld::RemoveFallenPeds()` (0x565CB0, cdecl)
    fn world_remove_fallen_peds() = cdecl 0x565CB0 => unported;
    /// `CWorld::RemoveFallenCars()` (0x565E80, cdecl)
    fn world_remove_fallen_cars() = cdecl 0x565E80 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `s_FrameRecordCounter`
    pub(crate) static FRAME_RECORD_COUNTER @ 0x97FB40: u32 = 0;
    /// `WORLD_PLAYER_SHIFT_DAMPING`
    pub(crate) static WORLD_PLAYER_SHIFT_DAMPING @ 0x8CDEEC: f32 = 0.707;
}

use crate::world::common::entity_type as ent_type;

/// The inlined `CEntity::UpdateRwMatrix` (0x446F90) followed by `CEntity::UpdateRwFrame` (0x532B00): with an
/// RW object, its frame matrix (`rw+4 -> +0x10`) from the entity matrix (+0x14) or the simple transform (+4).
pub(crate) fn update_rw_matrix_and_frame(e: GPtr<u8>) {
    let rw = rd::<GPtr<u8>>(e, 0x18);
    if !rw.is_null() {
        let m = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let mat = rd::<GPtr<u8>>(e, 0x14);
        if mat.is_null() {
            simple_transform_update_rw_matrix(e.byte_add(4), m);
        } else {
            matrix_update_rw_matrix(mat, m);
        }
    }
    entity_update_rw_frame(e.into());
}

/// Walks a `CPtrList` (node = `{item, next}`), reading `next` before the item's work, as the original does.
fn walk(head: usize, mut f: impl FnMut(GPtr<u8>)) {
    let mut node = g::<GPtr<u8>>(head).read();
    while !node.is_null() {
        let e = rd::<GPtr<u8>>(node, 0);
        node = rd::<GPtr<u8>>(node, 4);
        f(e);
    }
}

/// The deletion / control step `CWorld::Process` runs for a moving entity (twice: all entities, then those with
/// flag `+0x1C` bit 6 again): flagged for removal (`+0x1C & 0x800`), non-peds are removed (`vslot 0xC`), taken
/// off the moving list when physical (type 2..4) and deleted (`vslot 0`); the local player ped is only removed
/// and taken off the list; other peds go through `CPopulation::RemovePed`. Otherwise `ProcessControl`
/// (`vslot 0x28`) and, when static (`+0x1C & 4`) or flag 0x40000, off the moving list.
fn process_control_or_remove(e: GPtr<u8>) {
    if rd::<u32>(e, 0x1C) & 0x800 != 0 {
        if ent_type(e) != 3 {
            v_remove(e);
            let t = ent_type(e);
            if t > 1 && t < 5 {
                remove_from_moving_list(e);
            }
            v_delete(e, 1);
        } else if find_player_ped(-1) == e {
            v_remove(e);
            let t = ent_type(e);
            if t > 1 && t < 5 {
                remove_from_moving_list(e);
            }
        } else {
            population_remove_ped(e);
        }
    } else {
        v_process_control(e);
        let f = rd::<u32>(e, 0x1C);
        if f & 4 != 0 || f & 0x40000 != 0 {
            remove_from_moving_list(e);
        }
    }
}

/// `CWorld::Process()` (0x5684A0, cdecl): the per-frame world update.
///
/// 1. Global events to every moving ped (`AddEventsToPed`) and to the 8 active ped groups (0xC09920, 0x2D4
///    bytes, active byte 0xC098E0+i), the inform queues, `CEventGroup::Flush(false)`; every 64 frames
///    `PruneAllReferencesInWorld`.
/// 2. Cutscene-only mode (`0xB7CD6D` and `CCutsceneMgr::ms_running` 0xB5F851): the 50 cutscene objects
///    (0xBC3F18) with a non-null `+0xB0` get `UpdateAnim`, `ProcessControl`, `ProcessCollision` and
///    their RW frame updated; nothing else runs.
/// 3. Otherwise: `UpdateAnim` for moving entities not flagged for removal, the control/removal pass (above),
///    again for entities with `+0x1C` bit 6 under `0xB7CD6E = 1`, `ProcessControlLogic` for the control-code
///    objects, then (load monitor timer 1) either the replay path (`CReplay::Mode` 0xA43088 == 1: every moving
///    entity flagged `+0x1C |= 0x20` and its frame updated) or the collision passes: one `ProcessCollision` pass
///    with `0xB7CD72 = 0`, four with 1, one more setting `+0x1C |= 0x10` around it, then two `ProcessShift`
///    passes (`0xB7CD6C` = 0 then 1); in the last one entities still not flagged 0x20 with status bits
///    (`+0x36 & 0xF8`) zero have their move speed (+0x44..+0x4C) scaled by `pow([0x8CDEEC], timestep)` and
///    get `ApplyMoveSpeed` / `ApplyTurnSpeed`. Entities with `+0x1C & 0x20` skip every pass.
/// 4. Vehicle recordings, `IKChainManager_c::Update(timestep * 0.02)`, attached entities, ped post-collision
///    (`ProcessAfterProcCol`; peds attached to `+0xFC` copy it to `+0x128` and are positioned), messages, both
///    players' `CPlayerInfo::Process`, scripted task records, ped groups, and on frame `& 7` == 1 / 5
///    `RemoveFallenPeds` / `RemoveFallenCars` (tail calls).
#[hook(addr = 0x5684A0, conv = cdecl, name = "CWorld::Process", expect = "56 8B 35 C8 AC B9 00",
       route = "L3-only", hazards = "heap-writes",
       recs = "grove-walk", note = "drives the whole frame: every call is a nested catalogued function")]
pub fn world_process() {
    walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
        if ent_type(e) == 3 {
            let grp = get_event_global_group();
            add_events_to_ped(grp, e);
        }
    });
    for i in 0..8usize {
        if g::<u8>(0xC098E0 + i).read() != 0 {
            let grp = get_event_global_group();
            add_events_to_group(grp, GPtr::from_addr(0xC09920 + 0x2D4 * i));
        }
    }
    inform_friends_process();
    inform_group_process();
    let grp = get_event_global_group();
    event_group_flush(grp, 0);
    if FRAME_COUNTER.get() & 0x3F == 0 {
        prune_all_references_in_world();
    }

    if PROCESS_CUTSCENE_ONLY.get() != 0 && CUTSCENE_RUNNING.get() != 0 {
        for i in 0..50usize {
            let e = g::<GPtr<u8>>(0xBC3F18 + 4 * i).read();
            if e.is_null() || rd::<u32>(e, 0xB0) == 0 {
                continue;
            }
            entity_update_anim(e);
            v_process_control(e);
            v_process_collision(e);
            update_rw_matrix_and_frame(e);
        }
        return;
    }

    walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
        if rd::<u32>(e, 0x1C) & 0x800 == 0 {
            entity_update_anim(e);
        }
    });
    walk(MOVING_LIST_HEAD.ptr().addr(), process_control_or_remove);
    FORCE_PROCESS_CONTROL.set(1);
    walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
        if (rd::<u32>(e, 0x1C) >> 6) & 1 != 0 {
            process_control_or_remove(e);
        }
    });
    FORCE_PROCESS_CONTROL.set(0);
    walk(OBJECTS_WITH_CONTROL_CODE.ptr().addr(), object_process_control_logic);
    load_monitor_start_timer(LOAD_MONITOR.ptr().cast(), 1);

    let not_skipped = |e: GPtr<u8>| (rd::<u32>(e, 0x1C) >> 5) & 1 == 0;
    let mark_10 = |e: GPtr<u8>| {
        let f = rd::<u32>(e, 0x1C);
        if (f >> 5) & 1 == 0 {
            wr::<u32>(e, 0x1C, f | 0x10);
            true
        } else {
            false
        }
    };
    if REPLAY_MODE.get() == 1 {
        walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
            wr::<u32>(e, 0x1C, rd::<u32>(e, 0x1C) | 0x20);
            update_rw_matrix_and_frame(e);
        });
    } else {
        NO_MORE_COLLISION_TORQUE.set(0);
        walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
            if not_skipped(e) {
                v_process_collision(e);
                update_rw_matrix_and_frame(e);
            }
        });
        NO_MORE_COLLISION_TORQUE.set(1);
        for _ in 0..4 {
            walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
                if not_skipped(e) {
                    v_process_collision(e);
                    update_rw_matrix_and_frame(e);
                }
            });
        }
        walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
            if mark_10(e) {
                v_process_collision(e);
                update_rw_matrix_and_frame(e);
                mark_10(e);
            }
        });
        SECOND_SHIFT.set(0);
        walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
            if not_skipped(e) {
                v_process_shift(e);
                update_rw_matrix_and_frame(e);
                mark_10(e);
            }
        });
        SECOND_SHIFT.set(1);
        walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
            if !not_skipped(e) {
                return;
            }
            v_process_shift(e);
            update_rw_matrix_and_frame(e);
            if !mark_10(e) || rd::<u8>(e, 0x36) & 0xF8 != 0 {
                return;
            }
            let k = X87::from_f64_exact(sa_core::orig::x87_binary(
                0x822130,
                f64::from(WORLD_PLAYER_SHIFT_DAMPING.get()),
                f64::from(TIME_STEP.get()),
            ));
            wr::<f32>(e, 0x44, k.fmul_m(rd::<f32>(e, 0x44)).to_f32());
            wr::<f32>(e, 0x48, k.fmul_m(rd::<f32>(e, 0x48)).to_f32());
            wr::<f32>(e, 0x4C, k.fmul_m(rd::<f32>(e, 0x4C)).to_f32());
            physical_apply_move_speed(e);
            physical_apply_turn_speed(e);
        });
    }
    load_monitor_end_timer(LOAD_MONITOR.ptr().cast(), 1);
    vehicle_recording_save_or_retrieve();
    let dt = x(TIME_STEP.get()).fmul_m(ONE_FIFTIETH.get()).to_f32();
    ik_chain_manager_update(GPtr::from_addr(0xC15448), dt);
    world_process_attached_entities();
    walk(MOVING_LIST_HEAD.ptr().addr(), |e| {
        if ent_type(e) != 3 {
            return;
        }
        ped_intelligence_process_after_proc_col(rd::<GPtr<u8>>(e, 0x47C));
        let att = rd::<u32>(e, 0xFC);
        if att != 0 {
            wr::<u32>(e, 0x128, att);
            ped_position_attached_ped(e);
            update_rw_matrix_and_frame(e);
        }
    });
    messages_process();
    for i in 0..2usize {
        let p = GPtr::<u8>::from_addr(0xB7CD98 + 0x190 * i);
        if rd::<u32>(p, 0) != 0 {
            player_info_process(p, i as i32);
        }
    }
    ped_scripted_task_record_process();
    ped_groups_process();
    match FRAME_COUNTER.get() & 7 {
        1 => world_remove_fallen_peds(),
        5 => world_remove_fallen_cars(),
        _ => {}
    }
}

use crate::bindings::make_vehicle_update_data;
use crate::bindings::mark_everything_as_new as replay_mark_everything_as_new;
use sa_core::bindings::find_player_coors;
use sa_core::bindings::font_print_string;
use sa_core::bindings::font_set_background;
use sa_core::bindings::font_set_color;
use sa_core::bindings::font_set_font_style;
use sa_core::bindings::font_set_orientation;
use sa_core::bindings::font_set_proportional;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::replay_finish_playback;
use sa_core::bindings::replay_init;
use sa_core::bindings::rgba_ctor;
use sa_core::bindings::text_get;
use sa_stream::bindings::ped_is_player;
use sa_core::bindings::font_set_centre_size;
use sa_core::bindings::font_set_scale;
orig! {
    /// `CReplay::PlayBackThisFrame()` (0x4604A0, cdecl)
    fn replay_play_back_this_frame() = cdecl 0x4604A0 => unported;
    /// `CReplay::RecordThisFrame()` (0x45E300, cdecl)
    fn replay_record_this_frame_o() = cdecl 0x45E300 => crate::world::mvpd_w1::replay_record_this_frame;
    /// `CControllerConfigManager::GetIsKeyboardKeyJustDown(RsKeyCodes)` (0x52E450, `ret 4`)
    fn get_is_keyboard_key_just_down(m: GPtr<u8>, key: u32) -> u8 = thiscall 0x52E450 => unported;
    /// `CReplay::TriggerPlayback(eReplayCamMode, CVector fixedCamPos, bool loadScene)` (0x4600F0, cdecl)
    pub fn replay_trigger_playback(mode: u32, px: f32, py: f32, pz: f32, load_scene: u32) = cdecl 0x4600F0 => crate::world::replay_playback::trigger_playback;
    /// `CReplay::SaveReplayToHD()` (0x45C340, cdecl)
    fn replay_save_replay_to_hd() = cdecl 0x45C340 => unported;
    /// `CReplay::PlayReplayFromHD()` (0x460390, cdecl)
    fn replay_play_replay_from_hd() = cdecl 0x460390 => unported;
    /// `CMatrix::CopyOnlyMatrix(const CMatrix&)` (0x59ADD0, `ret 4`)
    fn matrix_copy_only_matrix(m: GPtr<u8>, src: GPtr<u8>) = thiscall 0x59ADD0 => unported;
    /// `tReplayBmxBlock::MakeBmxUpdateData(CBmx*, int32)` (0x45BF90, `ret 8`)
    fn make_bmx_update_data(b: GPtr<u8>, v: GPtr<u8>, i: i32) = thiscall 0x45BF90 => crate::world::mvpb_world::replay_make_bmx_update_data;
    /// `tReplayBikeBlock::MakeBikeUpdateData(CBike*, int32)` (0x45C070, `ret 8`)
    fn make_bike_update_data(b: GPtr<u8>, v: GPtr<u8>, i: i32) = thiscall 0x45C070 => crate::world::mvpb_world::replay_make_bike_update_data;
    /// `tReplayTrainBlock::MakeTrainUpdateData(CTrain*, int32)` (0x45CD10, `ret 8`)
    fn make_train_update_data(b: GPtr<u8>, v: GPtr<u8>, i: i32) = thiscall 0x45CD10 => unported;
    /// `CReplay::StoreClothesDesc(const CPedClothesDesc&, tReplayClothesBlock*)` (0x45C750, cdecl)
    fn replay_store_clothes_desc(desc: GPtr<u8>, out: GPtr<u8>) = cdecl 0x45C750 => crate::world::mvpb_world::replay_store_clothes_desc;
    /// `CReplay::StorePedUpdate(CPed*, int32)` (0x45C940, cdecl)
    fn replay_store_ped_update(p: GPtr<u8>, i: i32) = cdecl 0x45C940 => unported;
    /// `RpAnimBlendClumpGetMainAssociation(RpClump*, CAnimBlendAssociation**, float*)` (0x4D6910, cdecl)
    fn clump_get_main_association(c: GPtr<u8>, second: GPtr<GPtr<u8>>, blend: GPtr<f32>) -> GPtr<u8> = cdecl 0x4D6910 => unported;
    /// `RpAnimBlendClumpGetMainPartialAssociation(RpClump*)` (0x4D69A0, cdecl)
    fn clump_get_main_partial_association(c: GPtr<u8>) -> GPtr<u8> = cdecl 0x4D69A0 => unported;
}

/// `ControlsManager` (0xB70198)
const CONTROLS_MANAGER: usize = 0xB70198;

/// `CReplay::Update()` (0x460500, cdecl): `Init` when a cutscene is processing (0xB5F852), pad 0's word
/// +0x10E is set, 0xBA67A4 or 0x96A7CC is set. Otherwise, unless the game is paused (`CTimer::m_UserPause` /
/// `m_CodePause` 0xB7CB48/0xB7CB49): playback mode plays the frame; recording mode records one when more
/// than 26 ms passed since 0x97FB40 (`CTimer::m_snTimeInMilliseconds` 0xB7CB84, unsigned difference). Then,
/// with 0xC3EFAB clear and the debug flag 0x8A6160 set, the keyboard keys 0x3E9/0x3EA/0x3EB trigger
/// playback / save to HD / play from HD while recording, and 0x3E9 or 0x3EB finish playback (all tail calls).
#[hook(addr = 0x460500, conv = cdecl, name = "CReplay::Update", expect = "A0 52 F8 B5 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn replay_update() {
    if CUTSCENE_PROCESSING.get() != 0
        || rd::<u16>(pad_get_pad(0), 0x10E) != 0
        || MENU_ACTIVE.ptr().cast::<u8>().read() != 0
        || (EXIT_ENTER_STATE.get() as u32) != 0
    {
        replay_init();
        return;
    }
    if CODE_PAUSE.ptr().cast::<u8>().read() != 0 || USER_PAUSE.ptr().cast::<u8>().read() != 0 {
        return;
    }
    match REPLAY_MODE.get() {
        0 => {
            let now = TIME_MS.get();
            let last = FRAME_RECORD_COUNTER.ptr();
            if now.wrapping_sub(last.read()) > 0x1A {
                last.write(now);
                replay_record_this_frame_o();
            }
        }
        1 => replay_play_back_this_frame(),
        _ => {}
    }
    if g::<u8>(0xC3EFAB).read() != 0 || REPLAY_ENABLED.get() == 0 {
        return;
    }
    let cm = GPtr::<u8>::from_addr(CONTROLS_MANAGER);
    match REPLAY_MODE.get() {
        0 => {
            if get_is_keyboard_key_just_down(cm, 0x3E9) != 0 {
                replay_trigger_playback(0, 0.0, 0.0, 0.0, 0);
            } else if get_is_keyboard_key_just_down(cm, 0x3EA) != 0 {
                replay_save_replay_to_hd();
            } else if get_is_keyboard_key_just_down(cm, 0x3EB) != 0 {
                replay_play_replay_from_hd();
            }
        }
        1 if get_is_keyboard_key_just_down(cm, 0x3E9) != 0 || get_is_keyboard_key_just_down(cm, 0x3EB) != 0 => {
            replay_finish_playback();
        }
        _ => {}
    }
}

/// `CReplay::Display()` (0x45C210, cdecl): outside recording mode the frame counter 0xA43240 advances
/// (`& 0xFFFF`); on frames with bit 5 set the font is set up (scale `width * 0.0015625 * 1.5`,
/// `height * 0.002232143 * 1.5` of `RsGlobal` 0xC17044/0xC17048, orientation 1, no background, centre size
/// `width - 20`, proportional, colour (255, 255, 200, 200) built through `CRGBA::CRGBA`, style 1) and in playback
/// mode the text of key 0x859C4C is printed at `(width / 10, height / 15)` (integer divisions).
#[hook(addr = 0x45C210, conv = cdecl, name = "CReplay::Display", expect = "51 A0 88 30 A4 00",
       route = "L2", hazards = "none")]
pub fn replay_display() {
    if REPLAY_MODE.get() == 0 {
        return;
    }
    let ctr = g::<u32>(0xA43240);
    let c = ctr.read().wrapping_add(1) & 0xFFFF;
    ctr.write(c);
    if c & 0x20 == 0 {
        return;
    }
    let w = RS_MAXIMUM_WIDTH.get();
    let h = RS_MAXIMUM_HEIGHT.get();
    let k = ONE_AND_A_HALF.get();
    let sy = xi(h).fmul_m(ONE_OVER_448.get()).fmul_m(k).to_f32();
    let sx = xi(w).fmul_m(ONE_OVER_640.get()).fmul_m(k).to_f32();
    font_set_scale(sx.to_bits(), sy.to_bits());
    font_set_orientation(1);
    font_set_background(0, 0);
    font_set_centre_size(xi(RS_MAXIMUM_WIDTH.get().wrapping_add(-0x14)).to_f32());
    font_set_proportional(1);
    let mut rgba = 0u32;
    let col = rgba_ctor(GPtr::from_raw(&mut rgba).cast(), 0xFF, 0xFF, 0xC8, 0xC8);
    font_set_color(rd::<u32>(col, 0));
    font_set_font_style(1);
    if REPLAY_MODE.get() != 1 {
        return;
    }
    let s = text_get(GPtr::from_addr(0xC1B340), GPtr::from_addr(0x859C4C));
    let py = xi(RS_MAXIMUM_HEIGHT.get() / 15).to_f32();
    let px = xi(RS_MAXIMUM_WIDTH.get() / 10).to_f32();
    font_print_string(px, py, s);
}

/// The replay buffer byte pointer at the current write position.
fn rec_ptr() -> GPtr<u8> {
    GPtr::from_addr(REC_BASE.get().wrapping_add(REC_POS.get()) as usize)
}

/// Advances the write position.
fn rec_advance(n: u32) {
    let p = REC_POS.ptr();
    p.write(p.read().wrapping_add(n));
}

/// Pool slot `i` of a `CPool` (`{objects, flags, size}`) when it is live (flag byte >= 0) and non-null.
fn pool_live(pool: GPtr<u8>, i: i32, size: isize) -> Option<GPtr<u8>> {
    if (rd::<u8>(rd::<GPtr<u8>>(pool, 4), i as isize) as i8) < 0 {
        return None;
    }
    let e = rd::<GPtr<u8>>(pool, 0).byte_add(size * i as isize);
    if e.is_null() { None } else { Some(e) }
}

/// `CReplay::RecordThisFrame()` (0x45E300, cdecl).
///
/// First the frame's size is computed: 0x74 + per live vehicle with an RW object (pool 0xB74494, 0xA18 bytes,
/// type `+0x594`) 0x34 (types 0, 1, 2, 5, 11), 0x38 (3, 9, 10), 0x3C (4), 0x4C (6), 0 (7, 8) + per live ped with
/// an RW object (pool 0xB74490, 0x7C4 bytes) 0x34, plus 8 (and 0x78 for a player) if it was not recorded yet
/// (`+0x470 & 0x2000` clear) + 0x1C per active bullet trace (16 of 0x2C bytes at 0xC7C748, active byte +0x18).
/// When `pos + size + 0x14 > 0x18690` the buffer is closed (byte 0), its slot state (0x97FB7C+i) set to 1 and the
/// next of the 8 buffers (0x97FB88 + 0x186A0*i) opened (state 2, pos 0, first byte 0) and `MarkEverythingAsNew`
/// runs.
///
/// Then the blocks: 5 (camera matrix 0xB6F99C copied with `CMatrix::CopyOnlyMatrix`, player position through
/// three `FindPlayerCoors` calls, and whether the current player's `CPlayerInfo` +0xB0 is set), 6 (bytes
/// 0xB70153 / 0xB70152), 7 (bytes 0xC81320 / 0xC8131C and the dword 0xC8130C), 9 (game time), one block per
/// vehicle (`MakeVehicleUpdateData` with type 1 / 0x10 (+`+0x84C`) / 0x11 (+`+0x9C4`/`+0x9C8`), the bmx, bike and
/// train writers), per ped a type 3 block (index, model with 0x122..=0x12C stored as 7, `+0x598`) and the
/// player's clothes on its first record (then `+0x470 |= 0x2000`) followed by `StorePedUpdate`, type 0xA per
/// active bullet trace (index, 0x18 bytes), type 0xC (0xB6F084, 0xB6F154, bit 0/1 of +0xD from 0xC7C70C/0xC7C70D
/// with the other bits of the buffer byte kept, +0xC from 0xB72914), the end block 8 and a zero byte after it.
/// The vehicle count is read once for the size pass and on every iteration of the record passes.
#[hook(addr = 0x45E300, conv = cdecl, name = "CReplay::RecordThisFrame", expect = "83 EC 14 53 8B 1D 90 44 B7 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the replay buffers 0x97FB88.. (8 x 0x186A0 bytes)")]
pub fn replay_record_this_frame() {
    let peds = g::<GPtr<u8>>(0xB74490).read();
    let vehs = g::<GPtr<u8>>(0xB74494).read();
    let mut size: u32 = 0x74;
    let nveh = rd::<i32>(vehs, 8);
    for i in 0..nveh.max(0) {
        if rd::<u8>(rd::<GPtr<u8>>(vehs, 4), i as isize) & 0x80 != 0 {
            continue;
        }
        let v = rd::<GPtr<u8>>(vehs, 0).byte_add(0xA18 * i as isize);
        if v.is_null() || rd::<u32>(v, 0x18) == 0 {
            continue;
        }
        size += match rd::<u32>(v, 0x594) {
            0 | 1 | 2 | 5 | 11 => 0x34,
            3 | 9 | 10 => 0x38,
            4 => 0x3C,
            6 => 0x4C,
            _ => 0,
        };
    }
    let mut i = 0;
    while i < rd::<i32>(peds, 8) {
        if let Some(p) = pool_live(peds, i, 0x7C4)
            && rd::<u32>(p, 0x18) != 0
        {
            if rd::<u32>(p, 0x470) & 0x2000 == 0 {
                size += 8;
                if ped_is_player(p) != 0 {
                    size += 0x78;
                }
            }
            size += 0x34;
        }
        i += 1;
    }
    for j in 0..16usize {
        if g::<u8>(0xC7C760 + 0x2C * j).read() != 0 {
            size += 0x1C;
        }
    }
    let pos = REC_POS.get();
    if pos.wrapping_add(size).wrapping_add(0x14) > 0x18690 {
        wr::<u8>(rec_ptr(), 0, 0);
        let slot = g::<u8>(0x97FB78);
        let cur = slot.read() as usize;
        g::<u8>(0x97FB7C + cur).write(1);
        let next = ((cur + 1) % 8) as u8;
        slot.write(next);
        g::<u8>(0x97FB7C + next as usize).write(2);
        let base = 0x97FB88u32 + 0x186A0 * next as u32;
        REC_BASE.set(base);
        REC_POS.set(0);
        g::<u8>(base as usize).write(0);
        replay_mark_everything_as_new();
    }

    // block 5: camera and player position
    let b = rec_ptr();
    wr::<u8>(b, 0, 5);
    matrix_copy_only_matrix(b.byte_add(4), GPtr::from_addr(0xB6F99C));
    let mut tmp = [0f32; 3];
    let t = GPtr::from_raw(&mut tmp).cast::<u8>();
    wr::<u32>(b, 0x4C, rd::<u32>(GPtr::<f32>::cast::<u8>(find_player_coors(t.cast::<f32>(), -1)), 0));
    wr::<u32>(b, 0x50, rd::<u32>(GPtr::<f32>::cast::<u8>(find_player_coors(t.cast::<f32>(), -1)), 4));
    wr::<u32>(b, 0x54, rd::<u32>(GPtr::<f32>::cast::<u8>(find_player_coors(t.cast::<f32>(), -1)), 8));
    let cur_player = PLAYER_IN_FOCUS.get() as usize;
    wr::<u8>(b, 1, (g::<u32>(0xB7CE48 + 0x190 * cur_player).read() != 0) as u8);
    rec_advance(0x58);
    // block 6
    let b = rec_ptr();
    wr::<u8>(b, 0, 6);
    wr::<u8>(b, 1, CLOCK_HOURS.get());
    wr::<u8>(b, 2, CLOCK_MINUTES.get());
    rec_advance(4);
    // block 7
    let b = rec_ptr();
    wr::<u8>(b, 0, 7);
    wr::<u8>(b, 1, OLD_WEATHER_TYPE.ptr().cast::<u8>().read());
    wr::<u8>(b, 2, NEW_WEATHER_TYPE.ptr().cast::<u8>().read());
    wr::<u32>(b, 4, INTERPOLATION_VALUE.ptr().cast::<u32>().read());
    rec_advance(8);
    // block 9: time
    let b = rec_ptr();
    wr::<u8>(b, 0, 9);
    wr::<u32>(b, 4, TIME_MS.get());
    rec_advance(8);

    let mut i = 0;
    while i < rd::<i32>(vehs, 8) {
        if let Some(v) = pool_live(vehs, i, 0xA18)
            && rd::<u32>(v, 0x18) != 0
        {
            let n = match rd::<u32>(v, 0x594) {
                0 | 1 | 2 | 5 | 11 => {
                    let b = rec_ptr();
                    wr::<u8>(b, 0, 1);
                    make_vehicle_update_data(b, v, i);
                    0x34
                }
                10 => {
                    make_bmx_update_data(rec_ptr(), v, i);
                    0x38
                }
                9 => {
                    make_bike_update_data(rec_ptr(), v, i);
                    0x38
                }
                4 => {
                    let b = rec_ptr();
                    wr::<u8>(b, 0, 0x11);
                    make_vehicle_update_data(b, v, i);
                    wr::<u32>(b, 0x38, rd::<u32>(v, 0x9C8));
                    wr::<u32>(b, 0x34, rd::<u32>(v, 0x9C4));
                    0x3C
                }
                3 => {
                    let b = rec_ptr();
                    wr::<u8>(b, 0, 0x10);
                    make_vehicle_update_data(b, v, i);
                    wr::<u32>(b, 0x34, rd::<u32>(v, 0x84C));
                    0x38
                }
                6 => {
                    make_train_update_data(rec_ptr(), v, i);
                    0x4C
                }
                _ => 0,
            };
            if n != 0 {
                rec_advance(n);
            }
        }
        i += 1;
    }

    let mut i = 0;
    while i < rd::<i32>(peds, 8) {
        if let Some(p) = pool_live(peds, i, 0x7C4)
            && rd::<u32>(p, 0x18) != 0
        {
            if rd::<u32>(p, 0x470) & 0x2000 == 0 {
                let b = rec_ptr();
                wr::<u8>(b, 0, 3);
                wr::<u8>(b, 1, i as u8);
                let m = rd::<i16>(p, 0x22);
                wr::<i16>(b, 2, m);
                if (0x122..=0x12C).contains(&m) {
                    wr::<u16>(b, 2, 7);
                }
                wr::<u8>(b, 4, rd::<u8>(p, 0x598));
                rec_advance(8);
                if ped_is_player(p) != 0 {
                    let desc = rd::<GPtr<u8>>(rd::<GPtr<u8>>(p, 0x480), 4);
                    replay_store_clothes_desc(desc, rec_ptr());
                    rec_advance(0x78);
                }
                wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) | 0x2000);
            }
            replay_store_ped_update(p, i);
        }
        i += 1;
    }

    for j in 0..16usize {
        let e = GPtr::<u8>::from_addr(0xC7C748 + 0x2C * j);
        if rd::<u8>(e, 0x18) == 0 {
            continue;
        }
        let b = rec_ptr();
        wr::<u8>(b, 0, 0xA);
        wr::<u8>(b, 3, j as u8);
        for k in 0..6isize {
            wr::<u32>(b, 4 + 4 * k, rd::<u32>(e, 4 * k));
        }
        rec_advance(0x1C);
    }

    let b = rec_ptr();
    wr::<u8>(b, 0, 0xC);
    wr::<u32>(b, 4, g::<u32>(0xB6F084).read());
    wr::<u32>(b, 8, g::<u32>(0xB6F154).read());
    let f = (rd::<u8>(b, 0xD) & !1) | (VIDEO_CAM.get() & 1);
    wr::<u8>(b, 0xD, f);
    let f = (f & !2) | ((LIFT_CAM.get() << 1) & 2);
    wr::<u8>(b, 0xD, f);
    wr::<u8>(b, 0xC, g::<u8>(0xB72914).read());
    rec_advance(0x10);
    wr::<u8>(rec_ptr(), 0, 8);
    rec_advance(4);
    wr::<u8>(rec_ptr(), 0, 0);
}

/// `std::clamp(v, lo, hi)` as compiled into `StorePedAnimation`: `hi` when `hi < v`, else `lo` when `lo > v`
/// (ordered), else `v` (NaN keeps `v`).
fn clamp_x(v: f32, lo: f32, hi: f32) -> X87 {
    if x(hi).fcom(x(v)).test_parity(5) {
        if x(lo).fcom(x(v)).test_any(0x41) { x(v) } else { x(lo) }
    } else {
        x(hi)
    }
}

/// `(uint8)_ftol(clamp(v, lo, hi) * k)`.
fn pack(v: f32, lo: f32, hi: f32, k: f32) -> u8 {
    ftol32(clamp_x(v, lo, hi).fmul_m(k)) as u8
}

/// `CReplay::StorePedAnimation(CPed*, CStoredAnimationState&)` (0x45B170, cdecl): the main and second
/// associations of the ped's clump (`RpAnimBlendClumpGetMainAssociation`) and the main partial association
/// (only with an animation id >= 0) are packed: id (+0x2C), time `clamp(+0x20, 0, 4) * 63.75`, speed
/// `clamp(+0x24, 0, 3) * 85`, blend `clamp(_, 0, 2) * 127.5` (second: the returned amount, partial: `+0x18`) and
/// group (+0xE). A missing main association stores id 3, speed 0x55; missing others store zeros. Kept original
/// detail: the second association's blend amount is returned into the caller-owned argument slot of `ped`
/// (modelled with a local; the slot is not written).
#[hook(addr = 0x45B170, conv = cdecl, name = "CReplay::StorePedAnimation", expect = "51 53 55 8B 6C 24 10",
       route = "L2", hazards = "stack-residue",
       note = "RpAnimBlendClumpGetMainAssociation writes the blend amount into the ped argument slot")]
pub fn replay_store_ped_animation(ped: Ped, st: GPtr<u8>) {
    let mut second = GPtr::<u8>::NULL;
    let mut blend = 0f32;
    let a = clump_get_main_association(ped.rw_object().read(), GPtr::from_raw(&mut second), GPtr::from_raw(&mut blend));
    let zero = ZERO.get();
    let two = TWO.get();
    let three = THREE.get();
    let four = FOUR.get();
    let kt = SIXTY_THREE_POINT_75.get();
    let ks = EIGHTY_FIVE.get();
    let kb = ONE_HUNDRED_TWENTY_SEVEN_POINT_5.get();
    if a.is_null() {
        wr::<u16>(st, 0, 3);
        wr::<u8>(st, 2, 0);
        wr::<u8>(st, 3, 0x55);
        wr::<u8>(st, 4, 0);
    } else {
        wr::<u16>(st, 0, rd::<u16>(a, 0x2C));
        wr::<u8>(st, 2, pack(rd::<f32>(a, 0x20), zero, four, kt));
        wr::<u8>(st, 3, pack(rd::<f32>(a, 0x24), zero, three, ks));
        wr::<u8>(st, 4, rd::<u8>(a, 0xE));
    }
    let a = second;
    if a.is_null() {
        wr::<u16>(st, 6, 0);
        wr::<u8>(st, 8, 0);
        wr::<u8>(st, 9, 0);
        wr::<u8>(st, 0xA, 0);
        wr::<u8>(st, 0xB, 0);
    } else {
        wr::<u16>(st, 6, rd::<u16>(a, 0x2C));
        wr::<u8>(st, 8, pack(rd::<f32>(a, 0x20), zero, four, kt));
        wr::<u8>(st, 9, pack(rd::<f32>(a, 0x24), zero, three, ks));
        wr::<u8>(st, 0xA, pack(blend, zero, two, kb));
        wr::<u8>(st, 0xB, rd::<u8>(a, 0xE));
    }
    let a = clump_get_main_partial_association(ped.rw_object().read());
    if a.is_null() || rd::<i16>(a, 0x2C) < 0 {
        wr::<u16>(st, 0xC, 0);
        wr::<u8>(st, 0xE, 0);
        wr::<u8>(st, 0xF, 0);
        wr::<u8>(st, 0x10, 0);
        wr::<u8>(st, 0x11, 0);
    } else {
        wr::<u16>(st, 0xC, rd::<u16>(a, 0x2C));
        wr::<u8>(st, 0xE, pack(rd::<f32>(a, 0x20), zero, four, kt));
        wr::<u8>(st, 0xF, pack(rd::<f32>(a, 0x24), zero, three, ks));
        wr::<u8>(st, 0x10, pack(rd::<f32>(a, 0x18), zero, two, kb));
        wr::<u8>(st, 0x11, rd::<u8>(a, 0xE));
    }
}

use crate::bindings::double_node_delete;
use crate::bindings::single_node_delete;
use sa_core::bindings::font_set_edge;
use sa_core::bindings::insert_number_in_string;
use sa_core::bindings::list_add_item_5335e0 as single_add_item;
use sa_core::bindings::list_delete_item as single_delete_item;
use sa_core::bindings::font_set_drop_color;
use sa_stream::bindings::hud_colours_get_rgb;
use crate::physical::attach::SECOND_SHIFT;
use crate::physical::collide::NO_MORE_COLLISION_TORQUE;
use crate::views::Ped;
use crate::world::cworld::PLAYER_IN_FOCUS;
use crate::world::garages::MESSAGE_END_TIME;
use crate::world::garages::MESSAGE_NUMBER_IN_STRING;
use crate::world::garages::MESSAGE_NUMBER_IN_STRING2;
use crate::world::garages::MESSAGE_START_TIME;
use sa_anim::cutscene::CUTSCENE_RUNNING;
use sa_core::light::CLOCK_HOURS;
use sa_core::light::CLOCK_MINUTES;
use sa_core::platform::RS_MAXIMUM_HEIGHT;
use sa_core::platform::RS_MAXIMUM_WIDTH;
use sa_core::rdata::FIFTEEN;
use sa_core::rdata::FOUR;
use sa_core::rdata::HALF;
use sa_core::rdata::MINUS_THREE_THOUSAND;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::ONE_AND_TWO_FIFTHS;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::ONE_OVER_200;
use sa_core::rdata::SIXTY;
use sa_core::rdata::THREE;
use sa_core::rdata::TWO;
use sa_core::rdata::ZERO;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::TIME_STEP;
use crate::world::replay_playback::REPLAY_MODE;
use crate::world::entryexit::EXIT_ENTER_STATE;
orig! {
    /// `CPtrListDoubleLink::AddItem(void*)` (0x533670, `ret 4`)
    fn double_add_item(l: GPtr<u8>, item: GPtr<u8>) -> GPtr<u8> = thiscall 0x533670 => unported;
    /// entity virtual +0x24 (`GetBoundRect`, hidden result pointer); returns the pointer
    fn v_get_bound_rect(e: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
}

/// `CGarages::PrintMessages()` (0x447790, cdecl): while `CTimer::m_snTimeInMilliseconds` is in
/// `[MessageStartTime 0x96C020, MessageEndTime 0x96C01C)` the garage message (key 0x96C014) is printed centred
/// at `(width / 2, height * 0.002232143 * 155)` with scale `(width * 0.0015625 * 0.5, height * 0.002232143 *
/// 1.4)`, proportional, no background, centre size `width - width * 0.0015625 * 230`, orientation 0, style 2,
/// HUD colour 3, edge 2 and drop colour (0, 0, 0, 255); the numbers 0x96C010 / 0x96C00C are inserted (into
/// 0xC1B100) when non-negative (0x96C00C >= 0: both, else 0x96C010 alone). Outside the window the key's first
/// byte is cleared.
#[hook(addr = 0x447790, conv = cdecl, name = "CGarages::PrintMessages", expect = "51 A1 84 CB B7 00",
       route = "L2", hazards = "none")]
pub fn garages_print_messages() {
    let now = TIME_MS.get();
    if now < MESSAGE_START_TIME.get() || now >= MESSAGE_END_TIME.get() {
        MESSAGE_ID_STRING.ptr().cast::<u8>().write(0);
        return;
    }
    let sw = ONE_OVER_640.get();
    let sh = ONE_OVER_448.get();
    let sy = xi(RS_MAXIMUM_HEIGHT.get()).fmul_m(sh).fmul_m(ONE_AND_TWO_FIFTHS.get()).to_f32();
    let sx = xi(RS_MAXIMUM_WIDTH.get()).fmul_m(sw).fmul_m(HALF.get()).to_f32();
    font_set_scale(sx.to_bits(), sy.to_bits());
    font_set_proportional(1);
    font_set_background(0, 0);
    let w = xi(RS_MAXIMUM_WIDTH.get());
    font_set_centre_size(w.fsub(x(sw).fmul(w).fmul_m(TWO_HUNDRED_THIRTY.get())).to_f32());
    font_set_orientation(0);
    font_set_font_style(2);
    let mut tmp = 0u32;
    let c = hud_colours_get_rgb(GPtr::from_addr(0xBAB22C), GPtr::from_raw(&mut tmp).cast(), 3);
    font_set_color(rd::<u32>(c, 0));
    font_set_edge(2);
    let mut drop = 0u32;
    let c = rgba_ctor(GPtr::from_raw(&mut drop).cast(), 0, 0, 0, 0xFF);
    font_set_drop_color(rd::<u32>(c, 0));
    let key = MESSAGE_ID_STRING.ptr().cast();
    let out = GPtr::<u8>::from_addr(0xC1B100);
    let text = GPtr::<u8>::from_addr(0xC1B340);
    let s = if MESSAGE_NUMBER_IN_STRING.get() >= 0 {
        let t = text_get(text, key);
        insert_number_in_string(t, MESSAGE_NUMBER_IN_STRING2.get(), MESSAGE_NUMBER_IN_STRING.get(), -1, -1, -1, -1, out);
        out
    } else if MESSAGE_NUMBER_IN_STRING2.get() >= 0 {
        let t = text_get(text, key);
        insert_number_in_string(t, MESSAGE_NUMBER_IN_STRING2.get(), -1, -1, -1, -1, -1, out);
        out
    } else {
        text_get(text, key)
    };
    let py = xi(RS_MAXIMUM_HEIGHT.get()).fmul_m(sh).fmul_m(ONE_HUNDRED_FIFTY_FIVE.get()).to_f32();
    let px = xi(RS_MAXIMUM_WIDTH.get() / 2).to_f32();
    font_print_string(px, py, s);
}

/// The world-rect clamps `CEntity::Add(const CRect&)` / `Remove` apply to the four rect floats: [0] and [3]
/// below -3000 become -3000, [2] not below 3000 becomes 2999, [1] above 3000 becomes 2999 (NaN kept).
fn clamp_world_rect(r: &mut [f32; 4]) {
    let lo = MINUS_THREE_THOUSAND.get();
    let hi = THREE_THOUSAND.get();
    if !x(r[0]).fcom(x(lo)).test_parity(5) {
        r[0] = f32::from_bits(0xC53B_8000);
    }
    if !x(r[2]).fcom(x(hi)).test_any(1) {
        r[2] = f32::from_bits(0x453B_7000);
    }
    if !x(r[3]).fcom(x(lo)).test_parity(5) {
        r[3] = f32::from_bits(0xC53B_8000);
    }
    if !x(r[1]).fcom(x(hi)).test_any(0x41) {
        r[1] = f32::from_bits(0x453B_7000);
    }
}

/// LOD sector index: `_ftol(v * 0.005 + 15)` (no floor).
fn lod_index(v: f32) -> i32 {
    ftol32(x(v).fmul_m(ONE_OVER_200.get()).fadd_m(FIFTEEN.get()))
}

/// Sector index: `_ftol(floor(v * 0.02 + 60))` (the sum rounded to a double for `floor`).
fn sector_index(v: f32) -> i32 {
    let s = x(v).fmul_m(ONE_FIFTIETH.get()).fadd_m(SIXTY.get());
    ftol32(X87::from_f64_exact(crate::physical::base::floor_f64(s.to_f64())))
}

/// The list a non-building entity of type `t` goes to in cell (xs, ys), or `stale` (the original's register
/// value) for types outside 1..=5: repeat-sector vehicles/peds/objects (0xB992B8, `& 15`), sector dummies
/// (0xB7D0BC, clamped).
fn double_list(t: u8, xs: i32, ys: i32, stale: GPtr<u8>) -> GPtr<u8> {
    let rep = 0xB992B8 + 12 * ((((ys & 0xF) << 4) + (xs & 0xF)) as usize);
    match t {
        2 => GPtr::from_addr(rep),
        3 => GPtr::from_addr(rep + 4),
        4 => GPtr::from_addr(rep + 8),
        5 => GPtr::from_addr(0xB7D0BC + 8 * (ys.clamp(0, 0x77) * 0x78 + xs.clamp(0, 0x77)) as usize),
        _ => stale,
    }
}

/// `CEntity::Add(const CRect&)` (0x5347D0, `ret 4`): the clamped rect (see `clamp_world_rect`) is registered in
/// the LOD lists (0xB99EB8, 30x30, `+0x1C` bit 8 big buildings, unclamped indices) or, for other entities, per
/// sector cell: buildings in the sector's building list (single link), vehicles/peds/objects in the repeat
/// sector lists, dummies in the sector dummy list (double link). Kept original detail: a type outside 1..=5
/// adds to the list register left by the previous cell, initially the x0 index used as a pointer. The original
/// stores x1 (LOD path) / x0 (sector path) into the caller-owned rect argument slot (not modelled).
#[hook(addr = 0x5347D0, conv = thiscall, name = "CEntity::Add-rect", this = "CEntity", expect = "83 EC 18 8B 44 24 1C",
       route = "L2", hazards = "stack-residue",
       note = "writes its own (caller-owned) rect argument slot with a sector index")]
pub fn entity_add_rect(this: Entity, rect: GPtr<u8>) {
    let mut r = [rd::<f32>(rect, 0), rd::<f32>(rect, 4), rd::<f32>(rect, 8), rd::<f32>(rect, 0xC)];
    clamp_world_rect(&mut r);
    if this.flags().read().bits() & 0x100 != 0 {
        let x0 = lod_index(r[0]);
        let x1 = lod_index(r[2]);
        let y1 = lod_index(r[1]);
        let y0 = lod_index(r[3]);
        if y0 > y1 {
            return;
        }
        for ys in y0..=y1 {
            if x0 <= x1 {
                for xs in x0..=x1 {
                    let l = 0xB99EB8u32.wrapping_add(4u32.wrapping_mul((ys.wrapping_mul(30)).wrapping_add(xs) as u32));
                    single_add_item(GPtr::from_addr(l as usize), this.into());
                }
            }
        }
        return;
    }
    let x0 = sector_index(r[0]);
    let y0 = sector_index(r[3]);
    let x1 = sector_index(r[2]);
    let y1 = sector_index(r[1]);
    if y0 > y1 {
        return;
    }
    let mut list = GPtr::<u8>::from_addr(x0 as u32 as usize);
    for ys in y0..=y1 {
        for xs in x0..=x1 {
            let t = this.info().kind().get();
            if t == 1 {
                let s = 0xB7D0B8 + 8 * (ys.clamp(0, 0x77) * 0x78 + xs.clamp(0, 0x77)) as usize;
                single_add_item(GPtr::from_addr(s), this.into());
            } else {
                list = double_list(t, xs, ys, list);
                double_add_item(list, this.into());
            }
        }
    }
}

/// The inlined `CPtrListDoubleLink::DeleteItem`: unlinks the first node holding `item` and frees it.
fn double_delete_inline(list: GPtr<u8>, item: GPtr<u8>) {
    let head = rd::<GPtr<u8>>(list, 0);
    let mut n = head;
    while !n.is_null() {
        if rd::<GPtr<u8>>(n, 0) == item {
            if head == n {
                wr::<GPtr<u8>>(list, 0, rd::<GPtr<u8>>(n, 4));
            }
            let prev = rd::<GPtr<u8>>(n, 8);
            if !prev.is_null() {
                wr::<GPtr<u8>>(prev, 4, rd::<GPtr<u8>>(n, 4));
            }
            let next = rd::<GPtr<u8>>(n, 4);
            if !next.is_null() {
                wr::<GPtr<u8>>(next, 8, rd::<GPtr<u8>>(n, 8));
            }
            double_node_delete(n);
            return;
        }
        n = rd::<GPtr<u8>>(n, 4);
    }
}

/// `CEntity::Remove()` (0x534AE0): the inverse of `Add(rect)` for the entity's `GetBoundRect` (vslot 0x24),
/// clamped as there: big buildings leave the LOD lists (inlined single-link delete), other entities their
/// sector lists (buildings through `CPtrListSingleLink::DeleteItem`, the rest with an inlined double-link
/// delete; the same stale-list quirk for types outside 1..=5).
#[hook(addr = 0x534AE0, conv = thiscall, name = "CEntity::Remove", this = "CEntity", expect = "83 EC 30 53 55 56 8B F1",
       route = "L2", hazards = "heap-writes")]
pub fn entity_remove(this: Entity) {
    let mut rb = [0f32; 4];
    v_get_bound_rect(this.into(), GPtr::from_raw(&mut rb).cast());
    let mut r = rb;
    clamp_world_rect(&mut r);
    if this.flags().read().bits() & 0x100 != 0 {
        let x0 = lod_index(r[0]);
        let x1 = lod_index(r[2]);
        let y1 = lod_index(r[1]);
        let y0 = lod_index(r[3]);
        if y0 > y1 {
            return;
        }
        for ys in y0..=y1 {
            if x0 > x1 {
                continue;
            }
            for xs in x0..=x1 {
                let l = 0xB99EB8u32.wrapping_add(4u32.wrapping_mul((ys.wrapping_mul(30)).wrapping_add(xs) as u32));
                let list = GPtr::<u8>::from_addr(l as usize);
                let head = rd::<GPtr<u8>>(list, 0);
                let mut prev = GPtr::<u8>::NULL;
                let mut n = head;
                while !n.is_null() {
                    if rd::<GPtr<u8>>(n, 0) == this.ptr() {
                        if head == n {
                            wr::<GPtr<u8>>(list, 0, rd::<GPtr<u8>>(n, 4));
                        } else if !prev.is_null() {
                            wr::<GPtr<u8>>(prev, 4, rd::<GPtr<u8>>(n, 4));
                        }
                        single_node_delete(n);
                        break;
                    }
                    prev = n;
                    n = rd::<GPtr<u8>>(n, 4);
                }
            }
        }
        return;
    }
    let x0 = sector_index(r[0]);
    let y0 = sector_index(r[3]);
    let x1 = sector_index(r[2]);
    let y1 = sector_index(r[1]);
    if y0 > y1 {
        return;
    }
    let mut list = GPtr::<u8>::from_addr(x0 as u32 as usize);
    for ys in y0..=y1 {
        for xs in x0..=x1 {
            let t = this.info().kind().get();
            if t == 1 {
                let s = 0xB7D0B8 + 8 * (ys.clamp(0, 0x77) * 0x78 + xs.clamp(0, 0x77)) as usize;
                single_delete_item(GPtr::from_addr(s), this.into());
            } else {
                list = double_list(t, xs, ys, list);
                double_delete_inline(list, this.into());
            }
        }
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_WORLD_PROCESS,
    HOOK_REPLAY_UPDATE,
    HOOK_REPLAY_DISPLAY,
    HOOK_REPLAY_RECORD_THIS_FRAME,
    HOOK_REPLAY_STORE_PED_ANIMATION,
    HOOK_GARAGES_PRINT_MESSAGES,
    HOOK_ENTITY_ADD_RECT,
    HOOK_ENTITY_REMOVE,
];
