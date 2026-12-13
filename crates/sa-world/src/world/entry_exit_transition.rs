//! PORT-VEH-4 (batch `world4-2`, SA:MP-executed rows): `CEntryExit::TransitionStarted` and
//! `CEntryExit::TransitionFinished`. Ported from the
//! 1.0 US bytes; gta-reversed as a reading aid (the bytes win: it uses `Magnitude`, not the squared
//! one, and goes through a door found near the entrance).
//!
//! `CEntryExit`: +8 entrance rectangle (left, bottom, right, top), +0x18 entrance z, +0x20 exit position,
//! +0x30 flags (u16), +0x34/+0x35 time on/off, +0x38 link.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use super::common::{f32_of, g, rd, wr, x};

use crate::bindings::add_entry_exit_to_stack;
use crate::bindings::area_codes_ctor as event_area_codes_ctor;
use crate::bindings::camera_get_fading;
use crate::bindings::camera_set_cam_position_for_fixed_mode as set_cam_position_for_fixed_mode;
use crate::bindings::can_player_start_mission;
use sa_stream::bindings::clock_get_is_time_in_range;
use crate::bindings::entry_exit_delete_one as entry_exit_manager_delete_one;
use crate::bindings::event_group_add;
use crate::bindings::event_group_event_ctor;
use crate::bindings::event_group_event_dtor;
use crate::bindings::event_new;
use crate::bindings::event_script_command_ctor;
use crate::bindings::event_script_command_dtor;
use crate::bindings::find_far_clip_for_coors;
use crate::bindings::garages_close_hide_out_garages_before_save as garages_close_hideouts_before_save;
use crate::bindings::group_intelligence_add_event;
use crate::bindings::hud_set_zone_name;
use crate::bindings::load_shop as shopping_load_shop;
use crate::bindings::ped_get_held_entity;
use crate::bindings::ped_groups_get_peds_group as get_peds_group;
use crate::bindings::population_remove_all_random_peds;
use crate::bindings::reset_area_code_for_visible_objects;
use crate::bindings::shopping_remove_loaded_shop;
use crate::bindings::task_facial_stop_all;
use crate::bindings::vector_add as vec_add;
use crate::bindings::vector_mul_scalar as vec_mul_scalar;
use crate::bindings::vector_sub as vec_sub;
use crate::bindings::water_find_nearest_water_and_flow;
use sa_core::bindings::audio_zones_update;
use sa_core::bindings::camera_fade;
use sa_core::bindings::camera_restore_with_jump_cut;
use sa_core::bindings::camera_set_fade_colour;
use sa_core::bindings::clothes_rebuild_player_if_needed;
use sa_core::bindings::game_tidy_up_memory;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::ipl_store_add_ipls_needed_at_posn as ipl_store_add_ipls_needed;
use sa_stream::bindings::load_all_requested_models as streaming_load_all_requested_models;
use sa_core::bindings::rubbish_set_visibility as fun_7204c0;
use sa_core::bindings::scripts_process as the_scripts_process;
use sa_core::bindings::streaming_load_scene;
use sa_core::bindings::streaming_set_flag_407a30;
use sa_core::bindings::task_new;
use sa_core::bindings::text_get;
use sa_core::bindings::time_cycle_stop_extra_colour;
use sa_core::bindings::timer_resume;
use sa_core::bindings::timer_suspend;
use sa_core::bindings::vector_magnitude;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::manage_all_population as population_manage_all;
use crate::bindings::clear_space_for_mission_entity;
use crate::bindings::take_control_no_entity;
use sa_core::bindings::interior_man_update as interior_manager_update;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_core::bindings::rw_camera_set_far_clip_plane;
use sa_core::bindings::start_extra_colour as time_cycle_start_extra_colour;
use sa_core::bindings::tm_get_task_secondary as task_manager_get_task_secondary;
use sa_stream::bindings::call_add_models_to_request_list as streaming_add_models_to_request_list;
use sa_stream::bindings::col_add_collision_needed_at_posn as col_store_add_collision_needed;
orig! {
    /// `CEntryExitManager::FindNearestDoor(const CEntryExit&, float)` (0x43F630)
    fn find_nearest_door(enex: GPtr<u8>, range: f32) -> GPtr<u8> = cdecl 0x43F630 => unported;
    /// `CTaskComplexGotoDoorAndOpen::CTaskComplexGotoDoorAndOpen(CObject* door)` (0x66BB20)
    fn task_goto_door_ctor_door(t: GPtr<u8>, door: GPtr<u8>) -> GPtr<u8> = thiscall 0x66BB20 => unported;
    /// `CTaskComplexGotoDoorAndOpen::CTaskComplexGotoDoorAndOpen(const CVector& start, const CVector& end)` (0x66BBA0)
    fn task_goto_door_ctor_points(t: GPtr<u8>, start: GPtr<u8>, end: GPtr<u8>) -> GPtr<u8> = thiscall 0x66BBA0 => unported;
    /// `CTaskSimpleUninterruptable::CTaskSimpleUninterruptable()` (0x43E2E0)
    fn task_uninterruptable_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x43E2E0 => unported;
    /// `CEntryExit::RequestObjectsInFrustum()` (0x43E690)
    fn entry_exit_request_objects_in_frustum(e: GPtr<u8>) = thiscall 0x43E690 => unported;
    /// `CPathFind::SetPathsNeededAtPosition(const CVector&)` (0x44DCD0) on `ThePaths`
    fn paths_set_needed_at_position(paths: GPtr<u8>, p: GPtr<u8>) = thiscall 0x44DCD0 => unported;
    /// `CEntryExitManager::SetAreaCodeForVisibleObjects()` (0x43ECF0)
    fn set_area_code_for_visible_objects() = cdecl 0x43ECF0 => unported;
    /// `CEventLeaderEntryExit::CEventLeaderEntryExit(CPed*)` (0x43E1C0)
    fn event_leader_entry_exit_ctor(e: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x43E1C0 => unported;
    /// `InteriorManager_c::SetEntryExitPtr(CEntryExit*)` (0x598180) on `g_interiorMan` (0xBAF670)
    fn interior_manager_set_entry_exit_ptr(m: GPtr<u8>, e: GPtr<u8>) = thiscall 0x598180 => unported;
    /// `CEntryExit::RequestAmbientPeds()` (0x43E6D0)
    fn entry_exit_request_ambient_peds(e: GPtr<u8>) = thiscall 0x43E6D0 => unported;
    /// `CEntryExit::GenerateAmbientPeds(const CVector&)` (0x43E8B0)
    fn entry_exit_generate_ambient_peds(e: GPtr<u8>, p: GPtr<u8>) = thiscall 0x43E8B0 => unported;
    /// `CStreaming::ClearFlagForAll(uint32)` (0x407A40)
    fn streaming_clear_flag_for_all(f: u32) = cdecl 0x407A40 => unported;
    /// virtual `CEntity::GetHeightAboveRoad()` (vtable +0xD4): ST0
    fn v_get_height_above_road(v: GPtr<u8>) -> f64 = thiscall vslot 0xD4 => unported;
    /// virtual `CPlaceable::Teleport(CVector, bool)` (vtable +0x38)
    fn v_teleport(e: GPtr<u8>, x: u32, y: u32, z: u32, clear: u32) = thiscall vslot 0x38 => unported;
    /// virtual `CTask::GetTaskType()` (vtable +0x10)
    fn v_task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CEntryExit::FindValidTeleportPoint(CVector*)` (0x43EAF0)
    fn entry_exit_find_valid_teleport_point(e: GPtr<u8>, p: GPtr<u8>) = thiscall 0x43EAF0 => unported;
    /// `CEntryExit::WarpGangWithPlayer(CPed*)` (0x43F1F0)
    fn entry_exit_warp_gang_with_player(e: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x43F1F0 => entry_exit_warp_gang_with_player_port;
    /// `CEntryExit::ProcessStealableObjects(CPed*)` (0x43E990)
    fn entry_exit_process_stealable_objects(e: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x43E990 => unported;
    /// `CEntryExit::GetEntryExitToDisplayNameOf()` (0x43E650)
    fn entry_exit_get_display_name_of(e: GPtr<u8>) -> GPtr<u8> = thiscall 0x43E650 => unported;
}

use sa_core::field::ptr_of as buf;
use crate::views::Ped;
use crate::world::common::CAM_ENTITY;
use crate::world::entryexit::POOL_ENTRY_EXITS;
use crate::world::misc2::NUM_VISIBLE_ENTITIES;
use crate::world::entryexit::EXIT_ENTER_STATE;
use crate::views::Object;
use sa_core::views::Entity;
use sa_core::shared_globals::CAM_VECTOR;
use sa_stream::globals::RENDERER_LOADING_PRIORITY;
use crate::globals::SPAWN_POINT;
use sa_core::shared_globals;
use sa_core::shared_globals::THE_CAMERA_RW;

sa_core::globals! {
    list GLOBALS;
    /// `ms_bWarping`
    pub(crate) static WARPING @ 0x96A7B8: u8 = 0;
    /// `ms_pDoor`
    pub(crate) static DOOR @ 0x96A7BC: GPtr<u8> = GPtr::NULL;
}

/// `CEntryExit::ms_spawnPoint` (0x96A7C0).
fn spawn_point() -> GPtr<GPtr<u8>> {
    SPAWN_POINT.ptr()
}

/// `CEntryExit::ms_bWarping` (0x96A7B8).
fn warping() -> GPtr<u8> {
    WARPING.ptr()
}

/// Adds `CEventScriptCommand(3, task, false)` to the ped's event group (intelligence +0x68) through a
/// local event, then destroys the local.
fn add_script_command(ped: Ped, task: GPtr<u8>) {
    let mut ev = [0u32; 8];
    let ep = buf(&mut ev);
    event_script_command_ctor(ep, 3, task, 0);
    event_group_add(ped.intelligence().read().byte_add(0x68), ep, 0);
    event_script_command_dtor(ep.cast::<u32>());
}

/// `CEntryExit::TransitionStarted(CPed* ped)` (0x43FFD0).
///
/// False unless access is enabled (flag 0x4000), no transition is running (0x96A7CC), the clock is in
/// the open hours and, in a vehicle, it is an automobile (flag 0x20) or a bike (type 9, flag 0x40) and
/// not a big one (handling flag 0x8 at +0xCC); on foot the exit must not be disabled (flag 0x800).
/// The spawn point is the link (which links back) or this; `d = exit - (rect centre, entrance z)`; false
/// when the player may not start a mission. Then entered-without-exit is set, the door cleared, the ped's
/// can-exit-car bit (+0x474 bit 26) cleared. With the pairing/food-date flags (0x202) or in a vehicle,
/// warping is set when `|d| > 10`. Otherwise warping = `|d| > 10`, `d` is normalised and a door within 10
/// units gives a go-to-door-and-open task (`d` then points from the centre to the door, flattened and
/// normalised); without a door a warp returns true at once (with flag 0x2 set), else the task walks
/// from the centre to `centre + d * 4`. Both set a fixed camera at `centre - d * k1` raised by `k3`,
/// looking at `centre + d * k2` (0x8A5E40/0x8A5E38/0x8A5E3C). Finally pad 0's controls are disabled
/// (+0x10E bit 3) and, on foot, the ped gets an uninterruptable task. True.
#[hook(addr = 0x43FFD0, conv = thiscall, name = "CEntryExit::TransitionStarted", this = "CEntryExit",
       expect = "6A FF 64 A1 00 00 00 00",
       route = "L2", hazards = "heap-writes",
       note = "allocates tasks (task pool) and adds script-command events (built on the Rust stack); writes TheCamera, pad 0, ms_spawnPoint/ms_pDoor/ms_bWarping; the SEH frame is not reproduced")]
pub fn entry_exit_transition_started(this: GPtr<u8>, ped: GPtr<u8>) -> u8 {
    if rd::<u8>(this, 0x31) & 0x40 == 0
        || (EXIT_ENTER_STATE.get() as u32) != 0
        || clock_get_is_time_in_range(u32::from(rd::<u8>(this, 0x34)), u32::from(rd::<u8>(this, 0x35))) == 0
    {
        return 0;
    }
    let in_vehicle = || rd::<u32>(ped, 0x46C) & 0x100 != 0;
    if in_vehicle() {
        let veh = rd::<GPtr<u8>>(ped, 0x58C);
        let vt = rd::<u32>(veh, 0x590);
        if vt != 0 && vt != 9 {
            return 0;
        }
        if rd::<u8>(rd::<GPtr<u8>>(veh, 0x384), 0xCC) & 8 != 0 {
            return 0;
        }
        let fl = rd::<u8>(this, 0x30);
        if fl & 0x20 == 0 && vt == 0 {
            return 0;
        }
        if fl & 0x40 == 0 && vt == 9 {
            return 0;
        }
    } else if rd::<u8>(this, 0x31) & 8 != 0 {
        return 0;
    }
    let link = rd::<GPtr<u8>>(this, 0x38);
    let spawn = if link.is_null() {
        spawn_point().write(this);
        this
    } else {
        spawn_point().write(link);
        wr::<GPtr<u8>>(rd::<GPtr<u8>>(this, 0x38), 0x38, this);
        spawn_point().read()
    };
    let half = 0.5f32;
    let cy = f32_of(x(rd::<f32>(this, 0x14)).fadd_m(rd::<f32>(this, 0xC)).fmul_m(half));
    let cx = f32_of(x(rd::<f32>(this, 0x10)).fadd_m(rd::<f32>(this, 8)).fmul_m(half));
    let z = rd::<f32>(this, 0x18);
    let mut centre = [cx.to_bits(), cy.to_bits(), z.to_bits()];
    let dz = x(z).fsubr_m(rd::<f32>(spawn, 0x28));
    let dy = x(rd::<f32>(spawn, 0x24)).fsub_m(cy);
    let dx = x(rd::<f32>(spawn, 0x20)).fsub_m(cx);
    let mut d = [f32_of(dx).to_bits(), f32_of(dy).to_bits(), f32_of(dz).to_bits()];
    if can_player_start_mission(ped) == 0 {
        return 0;
    }
    wr::<u8>(this, 0x31, rd::<u8>(this, 0x31) | 0x20);
    DOOR.ptr().cast::<u32>().write(0);
    wr::<u32>(ped, 0x474, rd::<u32>(ped, 0x474) & 0xFBFF_FFFF);
    let ten = x(10.0);
    if rd::<u16>(this, 0x30) & 0x202 != 0 || in_vehicle() {
        let m = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(buf(&mut d))));
        if !m.fcom(ten).test_any(0x41) {
            warping().write(1);
        }
    } else {
        let m = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(buf(&mut d))));
        warping().write(1);
        if m.fcom(ten).test_any(0x41) {
            warping().write(0);
        }
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut d)));
        let door = find_nearest_door(this, 10.0);
        if !door.is_null() {
            let mem = task_new(0x38);
            let task = if mem.is_null() { mem } else { task_goto_door_ctor_door(mem, door) };
            add_script_command_keep(ped.into(), task, |ep| {
                DOOR.set(door);
                let mtx = GPtr::<u8>::from(Object::from(door).matrix().read());
                let dp = if mtx.is_null() { door.byte_add(4) } else { mtx.byte_add(0x30) };
                let mut out = [0u32; 3];
                let r = vec_sub(buf(&mut out), dp, buf(&mut centre));
                d = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
                d[2] = 0;
                vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut d)));
                ep
            });
        } else {
            if warping().read() != 0 {
                wr::<u8>(this, 0x30, rd::<u8>(this, 0x30) | 2);
                return 1;
            }
            let mem = task_new(0x38);
            let task = if mem.is_null() {
                mem
            } else {
                let four = f32::from_bits(0x4080_0000);
                let (fx, fy, fz) = (f32::from_bits(d[0]), f32::from_bits(d[1]), f32::from_bits(d[2]));
                let sy = f32_of(x(fy).fmul_m(four));
                let sx = f32_of(x(fx).fmul_m(four));
                let ez = x(fz).fmul_m(four).fadd_m(z);
                let ey = x(cy).fadd_m(sy);
                let ex = x(sx).fadd_m(cx);
                let mut end = [f32_of(ex).to_bits(), f32_of(ey).to_bits(), f32_of(ez).to_bits()];
                task_goto_door_ctor_points(mem, buf(&mut centre), buf(&mut end))
            };
            add_script_command(ped.into(), task);
        }
        let mut dk1 = [0u32; 3];
        let r1 = vec_mul_scalar(buf(&mut dk1), buf(&mut d), g::<f32>(0x8A_5E40).read());
        let mut tmp = [0u32; 3];
        let r2 = vec_sub(buf(&mut tmp), buf(&mut centre), r1);
        let mut cam = [rd::<u32>(r2, 0), rd::<u32>(r2, 4), rd::<u32>(r2, 8)];
        cam[2] = f32_of(x(f32::from_bits(cam[2])).fadd_m(g::<f32>(0x8A_5E38).read())).to_bits();
        let mut dk2 = [0u32; 3];
        let r3 = vec_mul_scalar(buf(&mut dk2), buf(&mut d), g::<f32>(0x8A_5E3C).read());
        let mut tmp2 = [0u32; 3];
        let r4 = vec_add(buf(&mut tmp2), buf(&mut centre), r3);
        let mut look = [rd::<u32>(r4, 0), rd::<u32>(r4, 4), rd::<u32>(r4, 8)];
        let mut zero = [0u32; 3];
        let camera = GPtr::<u8>::from_addr(0xB6_F028);
        set_cam_position_for_fixed_mode(camera, buf(&mut cam), buf(&mut zero));
        take_control_no_entity(camera, buf(&mut look), 2, 1);
    }
    let pad = pad_get_pad(0);
    wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) | 8);
    if !in_vehicle() {
        let mem = task_new(8);
        let task = if mem.is_null() { mem } else { task_uninterruptable_ctor(mem) };
        add_script_command(ped.into(), task);
    }
    1
}

/// Like [`add_script_command`], with `between` run after the event is added and before it is
/// destroyed (the door branch computes its direction there, as the original does).
fn add_script_command_keep(ped: Ped, task: GPtr<u8>, between: impl FnOnce(GPtr<u8>) -> GPtr<u8>) {
    let mut ev = [0u32; 8];
    let ep = buf(&mut ev);
    event_script_command_ctor(ep, 3, task, 0);
    event_group_add(ped.intelligence().read().byte_add(0x68), ep, 0);
    let ep = between(ep);
    event_script_command_dtor(ep.cast::<u32>());
}

/// `CEntryExitManager::ms_exitEnterState` (0x96A7CC).
fn state() -> GPtr<u32> {
    shared_globals::EXIT_ENTER_STATE.ptr().cast::<u32>()
}

/// `CGame::currArea` (0xB72914).
fn curr_area() -> GPtr<u32> {
    g::<u32>(0xB7_2914)
}

/// `TheCamera` (0xB6F028).
fn camera() -> GPtr<u8> {
    GPtr::from_addr(0xB6_F028)
}

/// Sends a `CEventGroupEvent(ped, ev)` to the group's intelligence (group +0x30) through a local.
fn group_event(group: GPtr<u8>, ped: GPtr<u8>, ev: GPtr<u8>) {
    let mut ge = [0u32; 8];
    let gp = buf(&mut ge);
    event_group_event_ctor(gp, ped, ev);
    group_intelligence_add_event(group.byte_add(0x30), gp);
    event_group_event_dtor(gp);
}

/// The display-name tail (0x440B54): the zone name of the entry-exit to name, if any; false.
fn show_name(this: GPtr<u8>) -> u8 {
    let e = entry_exit_get_display_name_of(this);
    if !e.is_null() {
        let s = text_get(GPtr::from_addr(0xC1_B340), e);
        hud_set_zone_name(s.addr() as u32, 1);
    }
    0
}

/// `CEntryExit::TransitionFinished(CPed* ped)` (0x4404A0): the state machine (0x96A7CC) that completes
/// a transition to the spawn point's (`ms_spawnPoint`) exit.
///
/// The held entity takes the spawn point's area. On foot without the pairing flags (0x202): the
/// collision and IPLs at the exit are requested (and, when warping, the models, the frustum objects and
/// the paths); state 0 sets the visible objects' area, goes to 1, sets the current area and sends the
/// ped's group a leader-entry-exit event (false); state 1 fades out and goes to 2 unless the ped's
/// primary task has type 0x3A4 (false, the name shown either way); state 2 waits for the fade, then 3.
/// In a vehicle or with the pairing flags: state 0 fades out over 0.5 s, goes to 2 and sends the group a
/// leader-entry-exit event (built as an area-codes event with the leader vtable 0x859540) (false, name
/// shown); state 2 waits for the fade then goes to 3 (false); other states set the area and clear the
/// visible entities, then finish. The finish (also state 3+ on foot): areas of the ped (and its
/// vehicle), the ped's +0x78C entry-exit (this outside area 0), the stack, can-exit-car, pad 0's
/// controls back, clothes; with flag 0x200 on this it returns true at once (entered-without-exit
/// cleared on the spawn point). Otherwise the camera jumps to the exit; audio zones, water, garages,
/// visible objects, the interior manager, random and ambient peds and the scene are reloaded with the
/// timer suspended (far clip from the time cycle in area 0); the extra colour is started or stopped;
/// the vehicle (`z - 1 + height above road`) or the ped (at a valid teleport point) is teleported and
/// turned to the exit angle; the camera fades in, space is cleared, the shop loaded or removed,
/// population and scripts run, the gang warped and stealable objects processed, the spawn point deleted
/// when flagged (0x8000), facial tasks stopped and memory tidied. True.
#[hook(addr = 0x4404A0, conv = thiscall, name = "CEntryExit::TransitionFinished", this = "CEntryExit",
       expect = "6A FF 68 06 78 83 00",
       route = "L3-only", hazards = "heap-writes",
       note = "drives streaming (LoadScene, LoadAllRequestedModels), the timer, the camera, events and population once per transition; group events built on the Rust stack; the original stores the exit heading into its own ped-argument slot; the SEH frame is not reproduced")]
pub fn entry_exit_transition_finished(this: GPtr<u8>, ped: GPtr<u8>) -> u8 {
    let sp = spawn_point().read();
    let mut pos = [rd::<u32>(sp, 0x20), rd::<u32>(sp, 0x24), rd::<u32>(sp, 0x28)];
    let held = ped_get_held_entity(ped);
    if !held.is_null() {
        Entity::from(held).area_code().write(rd::<u8>(spawn_point().read(), 0x32));
    }
    let in_vehicle = || rd::<u32>(ped, 0x46C) & 0x100 != 0;
    if rd::<u16>(this, 0x30) & 0x202 != 0 || in_vehicle() {
        match state().read() {
            0 => {
                camera_set_fade_colour(camera(), 0, 0, 0);
                camera_fade(camera(), 0.5, 0);
                state().write(2);
                let group = GPtr::from_addr(get_peds_group(ped.addr() as u32) as usize);
                if !group.is_null() {
                    let mem = event_new(0x10);
                    let ev = if mem.is_null() {
                        mem
                    } else {
                        event_area_codes_ctor(mem, ped);
                        wr::<u32>(mem, 0, 0x0085_9540);
                        mem
                    };
                    group_event(group, ped, ev);
                }
                return show_name(this);
            }
            2 => {
                if camera_get_fading(camera()) == 0 {
                    state().write(3);
                }
                return 0;
            }
            _ => {
                curr_area().write(u32::from(rd::<u8>(spawn_point().read(), 0x32)));
                NUM_VISIBLE_ENTITIES.set(0);
            }
        }
    } else {
        col_store_add_collision_needed(GPtr::<u8>::cast::<f32>(buf(&mut pos)));
        ipl_store_add_ipls_needed(buf(&mut pos));
        if warping().read() != 0 {
            RENDERER_LOADING_PRIORITY.set(0);
            streaming_add_models_to_request_list(GPtr::<u8>::cast::<f32>(buf(&mut pos)), 0x20);
            entry_exit_request_objects_in_frustum(spawn_point().read());
            paths_set_needed_at_position(GPtr::from_addr(0x96_F050), buf(&mut pos));
        }
        match state().read() {
            0 => {
                set_area_code_for_visible_objects();
                state().write(1);
                curr_area().write(u32::from(rd::<u8>(spawn_point().read(), 0x32)));
                let group = GPtr::from_addr(get_peds_group(ped.addr() as u32) as usize);
                if group.is_null() {
                    return 0;
                }
                let mem = event_new(0x10);
                let ev = if mem.is_null() { mem } else { event_leader_entry_exit_ctor(mem, ped) };
                group_event(group, ped, ev);
                return 0;
            }
            1 => {
                let task = rd::<GPtr<u8>>(rd::<GPtr<u8>>(ped, 0x47C), 0x10);
                if task.is_null() || v_task_get_type(task) != 0x3A4 {
                    camera_set_fade_colour(camera(), 0, 0, 0);
                    camera_fade(camera(), 1.0, 0);
                    state().write(2);
                }
                return show_name(this);
            }
            2 => {
                if camera_get_fading(camera()) != 0 {
                    return 0;
                }
                state().write(3);
            }
            _ => {}
        }
    }
    transition_finish(this, ped, &mut pos)
}

/// The common finish of `TransitionFinished` (0x4406AD).
fn transition_finish(this: GPtr<u8>, ped: GPtr<u8>, pos: &mut [u32; 3]) -> u8 {
    let in_vehicle = || rd::<u32>(ped, 0x46C) & 0x100 != 0;
    let veh = rd::<GPtr<u8>>(ped, 0x58C);
    wr::<u8>(ped, 0x2F, curr_area().read() as u8);
    if !veh.is_null() && in_vehicle() {
        wr::<u8>(veh, 0x2F, curr_area().read() as u8);
    }
    let area_this = if curr_area().read() != 0 { this } else { GPtr::NULL };
    wr::<GPtr<u8>>(ped, 0x78C, area_this);
    add_entry_exit_to_stack(this);
    wr::<u32>(ped, 0x474, rd::<u32>(ped, 0x474) | 0x400_0000);
    let pad = pad_get_pad(0);
    wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) & 0xF7);
    clothes_rebuild_player_if_needed(ped);
    if rd::<u8>(this, 0x31) & 2 != 0 {
        let sp = spawn_point().read();
        wr::<u8>(sp, 0x31, rd::<u8>(sp, 0x31) & 0xDF);
        return 1;
    }
    let m = CAM_ENTITY.get();
    if m.is_null() {
        CAM_VECTOR.ptr().cast::<u32>().write(pos[0]);
        g::<u32>(0xB6_F030).write(pos[1]);
        g::<u32>(0xB6_F034).write(pos[2]);
    } else {
        wr::<u32>(m, 0x30, pos[0]);
        wr::<u32>(CAM_ENTITY.get(), 0x34, pos[1]);
        wr::<u32>(CAM_ENTITY.get(), 0x38, pos[2]);
    }
    camera_restore_with_jump_cut(camera());
    audio_zones_update(1, pos[0], pos[1], pos[2]);
    water_find_nearest_water_and_flow();
    garages_close_hideouts_before_save();
    reset_area_code_for_visible_objects();
    let interiors = GPtr::<u8>::from_addr(0xBA_F670);
    interior_manager_set_entry_exit_ptr(interiors, this);
    population_remove_all_random_peds();
    entry_exit_request_ambient_peds(this);
    streaming_load_all_requested_models(0);
    timer_suspend();
    if curr_area().read() == 0 {
        let far = f32_of(X87::from_f64_exact(find_far_clip_for_coors(pos[0], pos[1], pos[2])));
        rw_camera_set_far_clip_plane(THE_CAMERA_RW.get(), far);
    }
    entry_exit_request_objects_in_frustum(spawn_point().read());
    streaming_load_scene(GPtr::<u8>::cast::<u32>(buf(pos)));
    streaming_load_all_requested_models(0);
    if sa_core::options::enabled(sa_core::options::Feature::AmbientPeds) {
        entry_exit_generate_ambient_peds(this, buf(pos));
    }
    if interior_manager_update(interiors) != 0 {
        streaming_set_flag_407a30(0);
        streaming_load_scene(GPtr::<u8>::cast::<u32>(buf(pos)));
        streaming_set_flag_407a30(1);
    }
    timer_resume();
    streaming_clear_flag_for_all(0x20);
    let extra = rd::<u8>(spawn_point().read(), 0x33);
    if extra != 0 {
        time_cycle_start_extra_colour((i32::from(extra) - 1) as u32, 0);
    } else {
        time_cycle_stop_extra_colour(0);
    }
    fun_7204c0(u32::from(rd::<u8>(spawn_point().read(), 0x30) & 1));
    let deg2rad = f32::from_bits(0x3C8E_FA35);
    if in_vehicle() {
        let v = rd::<GPtr<u8>>(ped, 0x58C);
        let (px, py, pz) = (pos[0], pos[1], f32::from_bits(pos[2]));
        let h = X87::from_f64_exact(v_get_height_above_road(v));
        let z = f32_of(x(pz).fsub_m(1.0).fadd(h));
        v_teleport(v, px, py, z.to_bits(), 0);
        let a = f32_of(x(rd::<f32>(spawn_point().read(), 0x2C)).fmul_m(deg2rad));
        let vm = rd::<GPtr<u8>>(v, 0x14);
        if vm.is_null() {
            wr::<f32>(v, 0x10, a);
        } else {
            matrix_set_rotate_z_only(vm, a);
        }
    } else {
        entry_exit_find_valid_teleport_point(spawn_point().read(), buf(pos));
        v_teleport(ped, pos[0], pos[1], pos[2], 0);
        let a = f32_of(x(rd::<f32>(spawn_point().read(), 0x2C)).fmul_m(deg2rad));
        wr::<f32>(ped, 0x558, a);
        wr::<f32>(ped, 0x55C, a);
        let pm = rd::<GPtr<u8>>(ped, 0x14);
        if pm.is_null() {
            wr::<f32>(ped, 0x10, a);
        } else {
            matrix_set_rotate_z_only(pm, a);
        }
    }
    camera_fade(camera(), 1.0, 1);
    let pm = rd::<GPtr<u8>>(ped, 0x14);
    let pp = if pm.is_null() { ped.byte_add(4) } else { pm.byte_add(0x30) };
    clear_space_for_mission_entity(pp, ped);
    let fl = rd::<u8>(spawn_point().read(), 0x30);
    if fl & 0x10 != 0 {
        shopping_remove_loaded_shop();
    } else if fl & 8 != 0 {
        shopping_load_shop(this);
        if rd::<u32>(this, 0x38) != 0 {
            wr::<u8>(this, 0x30, rd::<u8>(this, 0x30) | 0x10);
        }
    }
    population_manage_all();
    the_scripts_process();
    if rd::<u8>(spawn_point().read(), 0x31) & 1 != 0 {
        entry_exit_warp_gang_with_player(this, ped);
    }
    entry_exit_process_stealable_objects(this, ped);
    let sp = spawn_point().read();
    wr::<u8>(sp, 0x31, rd::<u8>(sp, 0x31) & 0xDF);
    let sp = spawn_point().read();
    if rd::<u8>(sp, 0x31) & 0x80 != 0 {
        let base = rd::<GPtr<u8>>(POOL_ENTRY_EXITS.get(), 0);
        let diff = (sp.addr() as u32).wrapping_sub(base.addr() as u32) as i32;
        entry_exit_manager_delete_one(diff / 0x3C);
    }
    let intel = rd::<GPtr<u8>>(ped, 0x47C);
    let facial = task_manager_get_task_secondary(intel.byte_add(4), 3);
    task_facial_stop_all(facial);
    game_tidy_up_memory(1, 1);
    1
}

/// This module's registrations.
/// `CTaskComplexFollowLeaderInFormation::ms_offsets` (8 `CVector2D`)
const FORMATION_OFFSETS: usize = 0xC1_96E8;

/// `CEntryExit::WarpGangWithPlayer(CPed* player)` (0x43F1F0, thiscall, `ret 4`; `this` unused). Only for an active
/// player group (`ms_activeGroups[playerData->m_nPlayerGroup]`) the player leads. One running formation offset index
/// (8 entries) is shared by all members: for each of the 7 members other than the player (skipped once the index is
/// spent), up to three tries `p = player pos + (offset, 0)` (the bytes start from the player's position, not the
/// member's as gta-reversed; the third try through `CVector::operator+`) until `IsTeleportPointValid(player pos, p)`;
/// a third failure, or running out of offsets before the second / third try, ends the whole warp. A placed member
/// faces the player: `LimitRadianAngle(GetRadianAngleBetweenPoints(normalised (player - member).xy, 0, 0))` goes to
/// both rotations (+0x558 / +0x55C) and the heading after `Teleport(p, false)` and `FlushImmediately(false)`; it
/// takes the player's area code (+0x2F) and entry-exit (+0x78C).
#[hook(addr = 0x43F1F0, conv = thiscall, name = "CEntryExit::WarpGangWithPlayer", this = "CEntryExit",
       expect = "83 EC 50 53 55 8B 6C 24 5C", route = "L2", hazards = "heap-writes",
       note = "entering / leaving an interior with gang members (TransitionFinished)")]
pub fn entry_exit_warp_gang_with_player_port(_this: GPtr<u8>, player: GPtr<u8>) {
    use super::common::entity_pos;
    use crate::bindings::{flush_immediately, membership_get_member, membership_is_leader};
    use sa_core::bindings::{
        general_get_radian_angle_between_points, general_limit_radian_angle, matrix_set_rotate_z_only, vector_normalise,
    };
    let group = rd::<i32>(rd::<GPtr<u8>>(player, 0x480), 0x38);
    let ms = GPtr::<u8>::from_addr(0xC0_9928 + group as usize * 0x2D4);
    if g::<u8>(0xC0_98E0 + group as usize).read() == 0 || membership_is_leader(ms, player) == 0 {
        return;
    }
    let off = |k: usize, c: usize| g::<f32>(FORMATION_OFFSETS + k * 8 + c * 4).read();
    let mut k = 0usize;
    for i in 0..7 {
        let mem = membership_get_member(ms, i);
        if mem.is_null() || mem == player || k >= 8 {
            continue;
        }
        let mut pt = [0u32; 3];
        let mut placed = false;
        for attempt in 0..3 {
            if attempt > 0 && k >= 8 {
                return;
            }
            let pp = entity_pos(player);
            if attempt < 2 {
                pt = [
                    f32_of(x(off(k, 0)).fadd_m(rd::<f32>(pp, 0))).to_bits(),
                    f32_of(x(off(k, 1)).fadd_m(rd::<f32>(pp, 4))).to_bits(),
                    f32_of(x(rd::<f32>(pp, 8))).to_bits(),
                ];
            } else {
                let mut o = [off(k, 0).to_bits(), sa_math::fpu::fld_fst(off(k, 1)).to_bits(), 0];
                let mut out = [0u32; 3];
                pt = vec_add(buf(&mut out), pp, buf(&mut o)).cast::<[u32; 3]>().read();
            }
            k += 1;
            if super::entryexit::is_teleport_point_valid(entity_pos(player), buf(&mut pt)) != 0 {
                placed = true;
                break;
            }
        }
        if !placed {
            return;
        }
        let (mp, pp) = (entity_pos(mem), entity_pos(player));
        let mut d = [
            f32_of(x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(mp, 0))),
            f32_of(x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(mp, 4))),
            0.0f32,
        ];
        vector_normalise(GPtr::from_raw(&mut d));
        let a = f32_of(general_get_radian_angle_between_points(d[0], d[1], 0.0, 0.0));
        let a = f32_of(X87::from_f64_exact(general_limit_radian_angle(a)));
        v_teleport(mem, pt[0], pt[1], pt[2], 0);
        flush_immediately(Ped::from(mem).intelligence().read(), 0);
        Ped::from(mem).current_rotation().write(a);
        Ped::from(mem).aiming_rotation().write(a);
        let m = GPtr::<u8>::from(Ped::from(mem).matrix().read());
        if m.is_null() {
            Ped::from(mem).placement().heading().write(a);
        } else {
            matrix_set_rotate_z_only(m, a);
        }
        Ped::from(mem).area_code().write(rd::<u8>(player, 0x2F));
        Ped::from(mem).enex().bits().write(rd::<u32>(player, 0x78C));
    }
}

pub const HOOKS: &[HookReg] =
    &[HOOK_ENTRY_EXIT_TRANSITION_STARTED, HOOK_ENTRY_EXIT_TRANSITION_FINISHED, HOOK_ENTRY_EXIT_WARP_GANG_WITH_PLAYER_PORT];
