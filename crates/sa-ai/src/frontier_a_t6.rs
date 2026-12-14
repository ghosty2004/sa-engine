//! FRONTIER-2 turn 6, lane A (batch `frontier2-a9`): AI frontier entries ported from the 1.0 US bytes (gta-reversed
//! read as an aid; where it differs the bytes win, noted per function).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::bindings::clump_get_association;
use sa_core::filemgr::strcpy;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{can_sunbathe, go_to_point_ctor, in_air_ctor, simple_dead_ctor, task_new, task_simple_ctor};
use crate::bindings::{compute_clear_target, event_takes_priority_over, should_load_gang_anims};
use crate::bindings::{car_enter_exit_is_vehicle_stealable, run_anim_ctor2, scanner_closest_vehicle, task_timer_is_out_of_time};
use crate::common::X87;
use sa_core::bindings::entity_register_reference;
use sa_math::fpu::{fcom_any, fcom_ne};
use sa_core::bindings::{frame_get_ltm, fx_play};
use sa_world::bindings::{fx_copy_parent_matrix, fx_create_system, fx_set_const_time, fx_set_local_particles, fx_set_offset_pos, fx_system_set_matrix};
use sa_world::bindings::add_weapon_model;
use sa_world::bindings::{die_ctor, intel_find_task_by_type};
use crate::common::{ftol32, g, rd, task_get_type, task_make_abortable, wr, x, xi};
use sa_core::bindings::{
    find_player_ped, general_get_radian_angle_between_points, general_limit_radian_angle, vector_normalise,
};
use sa_core::crt::rand_at;
use sa_math::fpu::{fld_fst, st0};
use sa_pop::bindings::wander_gang_ctor;
use sa_stream::bindings::anim_remove_block_ref;
use sa_core::bindings::get_animation_block_index;
use sa_anim::bindings::anim_add_block_ref;
use crate::fall::fild_u32;
use sa_core::bindings::{
    clump_get_frame_from_name, get_anim_hierarchy_from_skin_clump, rp_hanim_hierarchy_get_matrix_array,
    rw_frame_update_objects, rw_matrix_rotate, rw_matrix_translate,
};
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt};
use sa_stream::bindings::streaming_request_model;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::{
    anim_blend_animation, follow_node_route_ctor, fx_kill, go_to_point_and_stand_still_ctor, intel_clear_tasks,
    ped_remove_weapon_model, ped_set_current_weapon, rp_clump_render, run_named_anim_ctor,
};
use crate::views::{EntitySeekPosCalculatorRadiusAngleOffset, EventGunAimedAt, PedGroupDefaultTaskAllocatorFollowAnyMeans, TaskComplexFallToDeath, TaskComplexFallToDeathFlags, TaskComplexGangJoinRespond, TaskComplexGoToPointAnyMeans, TaskComplexSunbathe, TaskComplexUseMobilePhone, TaskSimpleJetPack};
use sa_core::view::View;
use sa_core::rdata;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_world::views::Ped;
use sa_world::views::PedFlags2;
use sa_world::views::PedFlags3;
use sa_anim::views::PedIkFlags;
use sa_core::views::MatrixLink;
use sa_core::views::Entity;
use sa_core::views::RwMatrix;
use sa_world::views::PedFlags4;
use sa_core::rdata::FORTY_FIVE;
use sa_core::rdata::MINUS_NINETY;
use sa_core::rdata::ZERO_POINT_85;
use sa_core::rdata::ZERO_POINT_040000003;
use crate::globals::ROUTE_SLOW_DOWN;
use crate::globals::ROUTE_HEIGHT_CHANGE;
use sa_pop::globals::WANDER_ARG;
use sa_core::rdata::FIFTY_AT_86FD04;
use sa_world::views::Vehicle;
use crate::views::PedGroup;
use crate::views::TaskComplexFollowPatrolRoute;

orig! {
    /// `CTaskComplexGoToPointAnyMeans::CreateSubTask(int32 type, CPed*)` (0x6705D0, `ret 8`)
    fn go_to_point_any_means_create_sub_task_o(t: u32, ty: u32, ped: u32) -> u32 = thiscall 0x6705D0 => crate::gen_subtasks::g_task_complex_go_to_point_any_means_create_sub_task_6705d0;
    /// `CTaskSimplePlayerOnFoot::PlayerControlZelda(CPlayerPed*, bool)` (0x6883D0, `ret 8`)
    fn player_control_zelda_o(t: GPtr<u8>, ped: GPtr<u8>, b: u8) = thiscall 0x6883D0 => crate::views::TaskSimplePlayerOnFoot::player_control_zelda_port;
    /// `CEvent::GetSourceEntity()` (vtable +0x28)
    fn v_event_source_entity(e: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x28 => unported;
    /// `CEvent::GetEventPriority()` (vtable +8)
    fn v_event_priority(e: GPtr<u8>) -> i32 = thiscall vslot 0x8 => unported;
    /// `CTaskComplexFollowLeaderAnyMeans::Constructor(CPedGroup*, CPed* leader, const CVector& offset)` (0x694AA0,
    /// `ret 0xC`)
    fn follow_leader_any_means_ctor(t: u32, group: u32, leader: u32, offset: u32) -> u32 = thiscall 0x694AA0 => crate::gen_ctors::g_task_complex_follow_leader_any_means_constructor_694aa0;
    /// `CTaskSimpleJetPack::DoJetPackEffect(CPed*)` (0x67B7F0, `ret 4`)
    fn jet_pack_do_effect_o(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x67B7F0 => jet_pack_do_effect;
    /// `CEvent::GetEventType()` (vtable +4)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `FUN_006348f0` (0x6348F0, `ret 4`): the mobile phone task's weapon restore
    fn use_mobile_phone_restore_weapon_o(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x6348F0 => use_mobile_phone_restore_weapon;
    /// `FUN_0066d550` (0x66D550): reverses a patrol route
    fn patrol_route_reverse_o(r: GPtr<u8>) = thiscall 0x66D550 => patrol_route_reverse;
    /// `FUN_00670a70` (0x670A70): the patrol route task's next sub-task type
    fn follow_patrol_route_next_type_o(t: GPtr<u8>) -> i32 = thiscall 0x670A70 => follow_patrol_route_next_type;
    /// `FUN_00670b00` (0x670B00, `ret 4`): the patrol route task's CreateSubTask
    fn follow_patrol_route_create_sub_task_o(t: GPtr<u8>, ty: i32) -> GPtr<u8> = thiscall 0x670B00 => follow_patrol_route_create_sub_task;
    /// `CTaskComplexSunbathe::ShouldLoadSunbatheAnims()` (0x632190, AL)
    fn should_load_sunbathe_anims_o() -> u8 = cdecl 0x632190 => should_load_sunbathe_anims;
}

/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84)
const TIME_MS: usize = 0xB7CB84;

// ------------------------------------------------------------------------------------------- the mobile phone task

/// Clears `bIsTalking` (+0x478 bit 2) and the phone flag (+0x474 bit 0x400000) of the ped.
fn clear_phone_flags(ped: Ped) {
    let a = ped.ped_flags4().read().bits() & 0xFFFF_FFFD;
    let b = ped.ped_flags3().read().bits() & 0xFFBF_FFFF;
    ped.ped_flags4().write(PedFlags4::from_bits_retain(a));
    ped.ped_flags3().write(PedFlags3::from_bits_retain(b));
}

/// `FUN_006348f0` (0x6348F0, thiscall, `ret 4`; gta-reversed's spec name `CTaskComplexUseMobilePhone::sub_6348F0`):
/// the task itself is not read. `ped->RemoveWeaponModel(330)` (the cell phone), `SetCurrentWeapon(+0x70C)`, +0x70C =
/// 0x37 (none), and with player data (+0x480) its byte +0x85 cleared.
#[hook(addr = 0x6348F0, conv = thiscall, name = "FUN_006348f0", expect = "56 8B 74 24 08 68 4A 01",
       route = "L2", hazards = "none")]
pub fn use_mobile_phone_restore_weapon(_this: GPtr<u8>, ped: Ped) {
    ped_remove_weapon_model(ped.ptr(), 0x14A);
    ped_set_current_weapon(ped.ptr(), ped.saved_weapon().read());
    ped.saved_weapon().write(0x37);
    let pd = ped.player_data().read();
    if !pd.is_null() {
        wr::<u8>(pd, 0x85, 0);
    }
}

#[hook]
impl TaskComplexUseMobilePhone {
    /// `CTaskComplexUseMobilePhone::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x634930, `ret 0xC`).
    /// * Priority 2 (immediate): the sub-task's `MakeAbortable(ped, 2, event)`; when it agrees the ped's phone flags are
    ///   cleared and, with a weapon slot other than 0x37, 0x6348F0 restores the weapon. Returns the sub-task's answer.
    /// * A sub-task of type 0xCA: the flags cleared, true.
    /// * Otherwise: an event of type 0x3A on a player returns true at once; any other event sets +0x1C. Then +0x10 = now,
    ///   +0x14 = +0xC, +0x18 = 1 (the quit timer started), a sub-task of type 0x643 gets `MakeAbortable(ped, priority,
    ///   event)` (its answer ignored), false.
    #[hook(addr = 0x634930, conv = thiscall, name = "CTaskComplexUseMobilePhone::MakeAbortable",
           expect = "8B 44 24 08 53 56 8B F1", this = "CTaskComplexUseMobilePhone",
           route = "L2", hazards = "none")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        let sub = self.sub_task().get().ptr();
        if priority == 2 {
            let r = task_make_abortable(sub, ped.ptr(), 2, event);
            if r != 0 {
                clear_phone_flags(ped);
                if ped.saved_weapon().read() as u32 != 0x37 {
                    use_mobile_phone_restore_weapon_o(self.ptr(), ped.ptr());
                }
            }
            return r;
        }
        if task_get_type(sub) == 0xCA {
            clear_phone_flags(ped);
            return 1;
        }
        if !event.is_null() {
            if v_event_type(event) == 0x3A && ped_is_player(ped.ptr()) != 0 {
                return 1;
            }
            self.is_aborting().write(true);
        }
        self.timer().start_time().write(sa_core::timer::TIME_MS.get());
        self.timer().interval().write((self.duration().read() as u32) as i32);
        self.timer().started().write(true);
        if task_get_type(self.sub_task().get().ptr()) == 0x643 {
            task_make_abortable(self.sub_task().get().ptr(), ped.ptr(), priority, event);
        }
        0
    }
}

// ------------------------------------------------------------------------------------------- the patrol route task
//
// `CPatrolRoute` (the task's +0x1C): +0 the point count, +4 + i * 0x28 the point's anim name (0x18 bytes) and anim
// block name (+0x18, 0x10 bytes), +0x144 + i * 0xC the point's position. The task (vtable 0x870114): +0xC (i16) the
// route mode, +0xE (i16) the laps done, +0x10 (i16) the move state, +0x12 (i16) the current point, +0x14 the radius,
// +0x18 the move-state radius, +0x20 flags.

/// The position of point `i`.
pub(crate) fn route_pos(route: GPtr<u8>, i: i32) -> GPtr<u8> {
    route.byte_add(((i + 0x1B) * 0xC) as isize)
}

/// The anim name of point `i`.
fn route_name(route: GPtr<u8>, i: i32) -> GPtr<u8> {
    route.byte_add((i * 0x28 + 4) as isize)
}

/// `FUN_0066d550` (0x66D550, thiscall on the route): reverses the route in place. Points `i < j` from both ends are
/// swapped: the positions (dword by dword), then the two names through a stack buffer (0x18 + 0x10 bytes, `strcpy`
/// each way).
#[hook(addr = 0x66D550, conv = thiscall, name = "FUN_0066d550", expect = "83 EC 44 57 8B 39 4F 85",
       route = "L2", hazards = "none")]
pub fn patrol_route_reverse(route: GPtr<u8>) {
    let mut j = rd::<i32>(route, 0) - 1;
    let mut i = 0;
    if j <= 0 {
        return;
    }
    let mut tmp = [0u8; 0x28];
    let t = GPtr::<u8>::from_raw(tmp.as_mut_ptr());
    while i < j {
        let (pi, pj) = (route_pos(route, i), route_pos(route, j));
        let v = [rd::<u32>(pi, 0), rd::<u32>(pi, 4), rd::<u32>(pi, 8)];
        for k in 0..3 {
            wr::<u32>(pi, k * 4, rd::<u32>(pj, k * 4));
        }
        for (k, w) in v.iter().enumerate() {
            wr::<u32>(pj, k as isize * 4, *w);
        }
        let (ni, nj) = (route_name(route, i), route_name(route, j));
        strcpy(t, ni);
        strcpy(t.byte_add(0x18), ni.byte_add(0x18));
        strcpy(ni, nj);
        strcpy(ni.byte_add(0x18), nj.byte_add(0x18));
        strcpy(nj, t);
        strcpy(nj.byte_add(0x18), t.byte_add(0x18));
        i += 1;
        j -= 1;
    }
}

/// `FUN_00670a70` (0x670A70, thiscall): the patrol route task's next sub-task type. No points: 0x516 (finished).
/// Before the last point 0x384 (go to the next point), at it 0x387 (go there and stand still). Past it (the current
/// point equals the count) the lap counter (+0xE) goes up and the mode decides: 0 finished; 1 reverse once (on the
/// first lap only, else finished); 2 reverse; 3 start again; with the point reset to 0 and the type asked again (a
/// tail call). Any other state: 0xC8.
#[hook(addr = 0x670A70, conv = thiscall, name = "FUN_00670a70", expect = "56 8B F1 8B 4E 1C 8B 11",
       route = "L2", hazards = "none")]
pub fn follow_patrol_route_next_type(this: GPtr<u8>) -> i32 {
    let task_complex_follow_patrol_route = TaskComplexFollowPatrolRoute::from(this);
    let route = task_complex_follow_patrol_route.route().read();
    let n = rd::<i32>(route, 0);
    if n == 0 {
        return 0x516;
    }
    let cur = task_complex_follow_patrol_route.current_point().read() as i32;
    if cur + 1 < n {
        return 0x384;
    }
    if cur + 1 == n {
        return 0x387;
    }
    if cur != n {
        return 0xC8;
    }
    let mode = task_complex_follow_patrol_route.route_mode().read() as i32;
    let laps = (task_complex_follow_patrol_route.laps_done().read() as u16).wrapping_add(1);
    task_complex_follow_patrol_route.laps_done().write(laps as i16);
    match mode {
        0 => return 0x516,
        1 if laps != 1 => return 0x516,
        1 | 2 => patrol_route_reverse_o(route),
        3 => {}
        _ => return 0xC8,
    }
    task_complex_follow_patrol_route.current_point().write(0);
    follow_patrol_route_next_type_o(this)
}

/// `FUN_00670b00` (0x670B00, thiscall, `ret 4`): the patrol route task's CreateSubTask(type).
/// * 0x384: `CTaskSimpleGoToPoint(moveState, the point, radius, false, false)`;
/// * 0x191: `CTaskSimpleRunNamedAnim(name, block, 0x58, 4.0, -1, false, false, false, false)` of the point;
/// * 0xC8: a bare `CTaskSimple` with vtable 0x859CFC (8 bytes);
/// * 0x387: `CTaskComplexGoToPointAndStandStill(moveState, the point, radius, +0x18, false, false)`, the move-state
///   radius 0 in modes 2 and 3, and in mode 1 before the first lap is done;
/// * 0x38A: with points, the current point clamped to the last (when it equals the count), its position copied to the
///   stack, then `CTaskComplexFollowNodeRoute(moveState, that copy, [0x86FCA0], [0x86FCA4], [0x86FCA8], false, -1,
///   true)`;
/// * anything else (0x516 included): null. A failed allocation returns null.
#[hook(addr = 0x670B00, conv = thiscall, name = "FUN_00670b00", expect = "64 A1 00 00 00 00 6A FF",
       route = "L2", hazards = "heap-writes",
       note = "SEH frame not modelled")]
pub fn follow_patrol_route_create_sub_task(this: GPtr<u8>, ty: i32) -> GPtr<u8> {
    let task_complex_follow_patrol_route = TaskComplexFollowPatrolRoute::from(this);
    let ms = |t: GPtr<u8>| rd::<i16>(t, 0x10) as i32 as u32;
    let cur = |t: GPtr<u8>| rd::<i16>(t, 0x12) as i32;
    match ty {
        0x384 => {
            let m = task_new(0x30);
            if m.is_null() {
                return GPtr::NULL;
            }
            let pos = route_pos(task_complex_follow_patrol_route.route().read(), cur(this));
            go_to_point_ctor(m, ms(this), pos, task_complex_follow_patrol_route.target_radius().bits().read(), 0, 0)
        }
        0x191 => {
            let name = route_name(task_complex_follow_patrol_route.route().read(), cur(this));
            let m = task_new(0x64);
            if m.is_null() {
                return GPtr::NULL;
            }
            run_named_anim_ctor(m, name, name.byte_add(0x18), 0x58, 0x4080_0000, 0xFFFF_FFFF, 0, 0, 0, 0)
        }
        0xC8 => {
            let m = task_new(8);
            if m.is_null() {
                return GPtr::NULL;
            }
            task_simple_ctor(m);
            wr::<u32>(m, 0, 0x859CFC);
            m
        }
        0x387 => {
            let mode = task_complex_follow_patrol_route.route_mode().read() as i32;
            let mut msr = task_complex_follow_patrol_route.slow_down_distance().bits().read();
            if mode == 2 || mode == 3 || (mode == 1 && task_complex_follow_patrol_route.laps_done().read() == 0) {
                msr = 0;
            }
            let m = task_new(0x28);
            if m.is_null() {
                return GPtr::NULL;
            }
            let pos = route_pos(task_complex_follow_patrol_route.route().read(), cur(this));
            go_to_point_and_stand_still_ctor(m, ms(this), pos.cast(), f32::from_bits(task_complex_follow_patrol_route.target_radius().bits().read()),
                                             f32::from_bits(msr), 0, 0)
        }
        0x38A => {
            let route = task_complex_follow_patrol_route.route().read();
            let n = rd::<i32>(route, 0);
            if n == 0 {
                return GPtr::NULL;
            }
            let c = task_complex_follow_patrol_route.current_point().read() as u16;
            if c as i16 as i32 == n {
                task_complex_follow_patrol_route.current_point().write((c.wrapping_sub(1)) as i16);
            }
            let p = route_pos(route, cur(this));
            let mut v = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
            let m = task_new(0x60);
            if m.is_null() {
                return GPtr::NULL;
            }
            let (a, b, c) = (g::<u32>(0x86FCA0).read(), ROUTE_SLOW_DOWN.get(), ROUTE_HEIGHT_CHANGE.get());
            follow_node_route_ctor(m, ms(this), GPtr::from_raw(v.as_mut_ptr()).cast(), a, b, c, 0, 0xFFFF_FFFF, 1)
        }
        _ => GPtr::NULL,
    }
}

/// `CTaskComplexFollowPatrolRoute::CreateNextSubTask(CPed*)` (0x670D80, catalogue `vt_870114::CreateNextSubTask`,
/// `ret 4`; the ped is not read). After a follow-node-route sub-task (0x38A) the next type; after 0xC8 the finish
/// type 0x516; after the point's anim (0x191) the next point; after reaching a point, its anim when the point has one
/// (first byte not NUL, the `repe cmpsb` against "" at 0x858B54), else the next point. "The next point" increments
/// +0x12 first.
#[hook(addr = 0x670D80, conv = thiscall, name = "vt_870114::CreateNextSubTask", expect = "53 8B D9 8B 4B 08 8B 01",
       route = "L2", hazards = "heap-writes")]
pub fn follow_patrol_route_create_next_sub_task(this: GPtr<u8>, _ped: GPtr<u8>) -> GPtr<u8> {
    let task_complex_follow_patrol_route = TaskComplexFollowPatrolRoute::from(this);
    if task_get_type(GPtr::<u8>::from(task_complex_follow_patrol_route.sub_task().read())) != 0x38A {
        if task_get_type(GPtr::<u8>::from(task_complex_follow_patrol_route.sub_task().read())) == 0xC8 {
            return follow_patrol_route_create_sub_task_o(this, 0x516);
        }
        if task_get_type(GPtr::<u8>::from(task_complex_follow_patrol_route.sub_task().read())) != 0x191 {
            let name = route_name(task_complex_follow_patrol_route.route().read(), task_complex_follow_patrol_route.current_point().read() as i32);
            if name.read() != g::<u8>(0x858B54).read() {
                return follow_patrol_route_create_sub_task_o(this, 0x191);
            }
        }
        task_complex_follow_patrol_route.current_point().write(((task_complex_follow_patrol_route.current_point().read() as u16).wrapping_add(1)) as i16);
    }
    let ty = follow_patrol_route_next_type_o(this);
    follow_patrol_route_create_sub_task_o(this, ty)
}

// ------------------------------------------------------------------------------------------- fall to death

/// `|z| < k` as the original computes it: `fchs` only when `z < 0`, then `fcomp k`; NaN compares false.
fn abs_lt(z: f32, k: f32) -> bool {
    let a = if z < 0.0 { -z } else { z };
    a < k
}

#[hook]
impl TaskComplexFallToDeath {
    /// `CTaskComplexFallToDeath::CreateNextSubTask(CPed*)` (0x679270, `ret 4`). +0x18 the fall anim, +0x1C the second
    /// anim, +0x21 flags (bit 1 retried in air, bit 4 landed hard).
    /// * After CTaskSimpleInAir (0xF1): with the ped's move speed z (+0x4C) `|z| < 0.1` a `CTaskSimpleLand` (inlined:
    ///   `CTaskSimple`, vtable 0x8704FC, +8 = 0, +0xC = -1, flag byte +0x10 `(b & 0xFE) | 6`) and bit 4 cleared; else
    ///   one with anim 0x18 and `(b & 0xFC) | 4`, bit 4 set (the flag set even when `new` fails). gta-reversed has the
    ///   comparison the other way round; the bytes win.
    /// * After CTaskSimpleLand (0xF2): not yet retried and `|z| >= 0.01` (or NaN) with no contact entity (+0x584) or a
    ///   building: bit 1 set, a new `CTaskSimpleInAir(false, true, false)`. Otherwise, without bit 4, the fall anim's
    ///   association (when not -1) gets blend delta -1000, +0x1C = 0x18 and `BlendAnimation(clump, 0, 0x18, 8.0)`; then
    ///   `ClearTasks(false, true)` and a `CTaskSimpleDead(now, false)`.
    /// * Anything else: null.
    #[hook(addr = 0x679270, conv = thiscall, name = "CTaskComplexFallToDeath::CreateNextSubTask",
           expect = "64 A1 00 00 00 00 6A FF", this = "CTaskComplexFallToDeath",
           route = "L2", hazards = "heap-writes",
           note = "SEH frame not modelled")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        match task_get_type(self.sub_task().get().ptr()) {
            0xF1 => {
                let soft = abs_lt(ped.move_speed().z().read(), f32::from_bits(0x3DCC_CCCD));
                let m = task_new(0x14);
                if !m.is_null() {
                    task_simple_ctor(m);
                    let f = rd::<u8>(m, 0x10);
                    wr::<u8>(m, 0x10, if soft { (f & 0xFE) | 6 } else { (f & 0xFC) | 4 });
                    wr::<u32>(m, 0, 0x8704FC);
                    wr::<u32>(m, 8, 0);
                    wr::<u32>(m, 0xC, if soft { 0xFFFF_FFFF } else { 0x18 });
                }
                let b = self.flags().read().bits();
                self.flags().write(TaskComplexFallToDeathFlags::from_bits_retain(if soft { b & 0xFB } else { b | 4 }));
                m
            }
            0xF2 => {
                let fl = self.flags().read().bits();
                if fl & 1 == 0 && !abs_lt(ped.move_speed().z().read(), f32::from_bits(0x3C23_D70A)) {
                    let contact = ped.contact_entity().get().ptr();
                    if contact.is_null() || Entity::from(contact).info().kind().get() == 1 {
                        self.flags().write(TaskComplexFallToDeathFlags::from_bits_retain(fl | 1));
                        let m = task_new(0x3C);
                        if m.is_null() {
                            return GPtr::NULL;
                        }
                        return in_air_ctor(m, 0, 1, 0);
                    }
                }
                if fl & 4 == 0 {
                    let anim = self.anim_id().read() as u32;
                    if anim != 0xFFFF_FFFF {
                        let a = clump_get_association(ped.rw_object().read(), anim);
                        if !a.is_null() {
                            wr::<u32>(a, 0x1C, 0xC47A_0000);
                        }
                    }
                    self.anim_id1().write(0x18);
                    anim_blend_animation(ped.rw_object().read(), 0, 0x18, 8.0);
                }
                intel_clear_tasks(ped.intelligence().read(), 0, 1);
                let m = task_new(0x10);
                if m.is_null() {
                    return GPtr::NULL;
                }
                simple_dead_ctor(m, sa_core::timer::TIME_MS.get(), 0)
            }
            _ => GPtr::NULL,
        }
    }
}

// ------------------------------------------------------------------------------------------- sunbathe

/// `CTaskComplexSunbathe::ShouldLoadSunbatheAnims()` (0x632190, the entry a `nop; nop; jmp` to the island 0x402274
/// that reads `CWorld::PlayerInFocus` (0xB7CD74) and jumps back; ECX is not read). The player in focus's ped
/// (`CWorld::Players[i]`, 0xB7CD98 + i * 0x190): in a vehicle (+0x46C bit 0x100, +0x58C) whose move speed squared
/// (`x*x + y*y + z*z` on the x87 stack) is above 0.04 (0x863244): false; otherwise (NaN included) true.
#[hook(addr = 0x632190, conv = cdecl, name = "CTaskComplexSunbathe::ShouldLoadSunbatheAnims",
       expect = "90 90 E9 DD 00 DD FF",
       route = "L2", hazards = "none")]
pub fn should_load_sunbathe_anims() -> u8 {
    let i = PLAYER_IN_FOCUS.get() as u32;
    let ped = g::<GPtr<u8>>(0xB7CD98 + (i * 0x190) as usize).read();
    let veh = GPtr::<u8>::from(Ped::from(ped).vehicle().read());
    if Ped::from(ped).ped_flags().read().bits() & 0x100 == 0 || veh.is_null() {
        return 1;
    }
    let (vx, vy, vz) = (x(Vehicle::from(veh).move_speed().x().read()), x(Vehicle::from(veh).move_speed().y().read()), x(Vehicle::from(veh).move_speed().z().read()));
    let sq = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz));
    if le_or_nan(sq, x(ZERO_POINT_040000003.get())) {
        1
    } else {
        0
    }
}

#[hook]
impl TaskComplexSunbathe {
    /// `CTaskComplexSunbathe::ControlSubTask(CPed*)` (0x6381A0, `ret 4`). +0xD bathing, +0xE / +0xF the beach /
    /// sunbathe anim blocks referenced, +0x10 aborted, +0x14 / +0x18 / +0x1C / +0x1D the bathing timer (start, interval,
    /// started, stopped), +0x24 / +0x28 the anim blocks, +0x2C / +0x30 their indices.
    /// * Aborted: null.
    /// * The beach block referenced once loaded (`AddAnimBlockRef`), else requested (model 0x63E7 + index, flags 8); the
    ///   sunbathe block likewise, but only while `ShouldLoadSunbatheAnims()`.
    /// * Bathing: ped +0x528 |= 8, +0x474 |= 0x100000.
    /// * When `CanSunbathe()` fails: a started timer is stopped (+0x1D = 1, the interval reduced by the time elapsed) and a
    ///   sub-task of type 0x1A2 gets `MakeAbortable(ped, 0, null)`.
    ///
    /// Returns the sub-task (+8, read last).
    #[hook(addr = 0x6381A0, conv = thiscall, name = "CTaskComplexSunbathe::ControlSubTask", expect = "56 8B F1 8A 46 10 84 C0",
           this = "CTaskComplexSunbathe",
           route = "L2", hazards = "none")]
    pub fn control_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let ped_view = Ped::from(ped);
        if self.aborted().read() {
            return GPtr::NULL;
        }
        if !self.beach_anims_referenced().read() {
            if self.beach_anim_block().get().is_loaded().read_raw() != 0 {
                anim_add_block_ref(self.beach_anim_block_index().read());
                self.beach_anims_referenced().write(true);
            } else {
                streaming_request_model(self.beach_anim_block_index().read().wrapping_add(0x63E7), 8);
            }
        }
        if !self.sunbathe_anims_referenced().read() && should_load_sunbathe_anims_o() != 0 {
            if self.sunbathe_anim_block().get().is_loaded().read_raw() != 0 {
                anim_add_block_ref(self.sunbathe_anim_block_index().read());
                self.sunbathe_anims_referenced().write(true);
            } else {
                streaming_request_model(self.sunbathe_anim_block_index().read().wrapping_add(0x63E7), 8);
            }
        }
        if self.bathing().read() {
            ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
            ped_view.ped_flags3().update(|f| f | PedFlags3::FALLEN_DOWN);
        }
        if can_sunbathe() as u8 == 0 {
            if self.bathing_timer().started().read() {
                let start = self.bathing_timer().start_time().read();
                let interval = self.bathing_timer().interval().read() as u32;
                self.bathing_timer().stopped().write(true);
                let elapsed = sa_core::timer::TIME_MS.get().wrapping_sub(start);
                self.bathing_timer().interval().write((interval.wrapping_sub(elapsed)) as i32);
            }
            if task_get_type(self.sub_task().get().ptr()) == 0x1A2 {
                task_make_abortable(self.sub_task().get().ptr(), ped, 0, GPtr::NULL);
            }
        }
        self.sub_task().get().ptr()
    }
}

// ------------------------------------------------------------------------------------------- jet pack

/// Rotates a jet ball frame's matrix (`RwMatrixRotate(X axis 0x8D232C, rx, replace)`, then `(Y axis 0x8D2338, ry,
/// preconcat)`) and puts its saved position back.
fn rotate_jet_ball(m: GPtr<u8>, pos: [u32; 3], rx: f32, ry: f32) {
    rw_matrix_rotate(m, GPtr::from_addr(0x8D232C), rx, 0);
    rw_matrix_rotate(m, GPtr::from_addr(0x8D2338), ry, 1);
    for (k, v) in pos.iter().enumerate() {
        wr::<u32>(m, 0x30 + k as isize * 4, *v);
    }
}

/// `v` clamped to [-90, 90] as the original tests it (`90 < v` → 90, else `-90 > v` → -90, else `v`; NaN stays).
fn clamp_90(v: f32) -> f32 {
    if lt(x(rdata::NINETY.get()), x(v)) {
        rdata::NINETY.get()
    } else if gt(x(MINUS_NINETY.get()), x(v)) {
        f32::from_bits(0xC2B4_0000)
    } else {
        v
    }
}

#[hook]
impl TaskSimpleJetPack {
    /// `CTaskSimpleJetPack::RenderJetPack(CPed*)` (0x67F6A0, `ret 4`). +8 finished, +0xD thrust stop, +0x10 strafe, +0x14
    /// thrust angle, +0x3C the previous heading, +0x40 the jet pack clump, +0x64 / +0x68 the effect systems.
    /// * No clump or finished: both effects killed (`FxSystem_c::Kill`, slot cleared).
    /// * Otherwise the clump's frame matrix becomes the ped's skin bone matrix 3 (16 dwords), translated by 0x8D2F68 and
    ///   rotated 90 degrees about 0x8D2F74 (both preconcat). The heading change: the ped's aiming rotation (+0x55C)
    ///   brought within pi of the previous heading (`cur > prev + pi` → -2pi, else `cur < prev - pi` → +2pi; gta-reversed
    ///   has `>=` / `<=`), minus it, clamped to [-0.2, 0.2] on the x87 stack, times 57.2958 and 10 (f32 `r`). The jet
    ///   balls (`jetball1`, `jetball2`; skipped when absent), their position kept: with thrust stop `t = time /
    ///   79.577469`, rotations `(sin t * 45, cos t * 45)` (`-45` for the second); otherwise `(clamp_90(angle * 57.2958 +
    ///   r), max(0, strafe * 45))` for the first and `(clamp_90(angle * 57.2958 - r), min(0, strafe * 45))` for the
    ///   second (gta-reversed uses `angle - r` for both). Then `RwFrameUpdateObjects`, `RpClumpRender`,
    ///   `DoJetPackEffect(ped)`.
    ///
    /// Both paths end with +0x3C = the ped's current rotation (+0x558).
    #[hook(addr = 0x67F6A0, conv = thiscall, name = "CTaskSimpleJetPack::RenderJetPack", expect = "83 EC 1C 55 8B E9 8B 45 40",
           this = "CTaskSimpleJetPack",
           unverified = "frontier2-a9-r", route = "L2", hazards = "x87-transcendental,heap-writes")]
    pub fn render_jet_pack(self, ped: Ped) {
        if self.jet_pack_clump().read().is_none() || self.is_finished().read() {
            for o in [0x64, 0x68] {
                let fx = rd::<GPtr<u8>>(self.ptr(), o);
                if !fx.is_null() {
                    fx_kill(fx);
                    wr::<u32>(self.ptr(), o, 0);
                }
            }
            self.prev_heading().bits().write(ped.current_rotation().bits().read());
            return;
        }
        let hier = get_anim_hierarchy_from_skin_clump(ped.rw_object().read());
        let src = rp_hanim_hierarchy_get_matrix_array(hier).byte_add(0xC0);
        let frame = rd::<GPtr<u8>>(self.jet_pack_clump().read().into(), 4);
        let m = frame.byte_add(0x10);
        for k in 0..16 {
            wr::<u32>(m, k * 4, rd::<u32>(src, k * 4));
        }
        rw_matrix_translate(m, GPtr::from_addr(0x8D2F68), 1);
        rw_matrix_rotate(m, GPtr::from_addr(0x8D2F74), 90.0, 1);

        let pi = rdata::PI.get();
        let two_pi = rdata::TWO_PI.get();
        let prev = self.prev_heading().read();
        let mut cur = x(ped.aiming_rotation().read());
        if gt(cur, x(prev).fadd_m(pi)) {
            cur = cur.fsub_m(two_pi);
        } else if lt(cur, x(prev).fsub_m(pi)) {
            cur = cur.fadd_m(two_pi);
        }
        let mut d = cur.fsub_m(prev);
        let lim = g::<f32>(0x8D2F88).read();
        if gt(d, x(lim)) {
            d = x(lim);
        } else if lt(d, x(-lim)) {
            d = x(-lim);
        }
        let r = d.fmul_m(rdata::FIFTY_SEVEN_POINT_295776.get()).fmul_m(g::<f32>(0x8D2F84).read()).to_f32();

        for (name, left) in [(0x8705F4usize, true), (0x8705E8, false)] {
            let jb = clump_get_frame_from_name(self.jet_pack_clump().read().into(), GPtr::from_addr(name));
            if jb.is_null() {
                continue;
            }
            let jm = jb.byte_add(0x10);
            let pos = [RwMatrix::from(jm).pos().x().bits().read(), RwMatrix::from(jm).pos().y().bits().read(), RwMatrix::from(jm).pos().z().bits().read()];
            let (rx, ry) = if self.thrust_stop().read() {
                let t = fild_u32(g::<i32>(TIME_MS).read()).fdiv_m(g::<f32>(0x8D2F80).read());
                let k = if left { 0x858CB4 } else { 0x87063C };
                let rx = t.fsin().fmul_m(g::<f32>(k).read()).to_f32();
                let ry = t.fcos().fmul_m(FORTY_FIVE.get()).to_f32();
                (rx, ry)
            } else {
                let a = x(self.thrust_angle().read()).fmul_m(rdata::FIFTY_SEVEN_POINT_295776.get());
                let v = if left { a.fadd_m(r) } else { a.fsub_m(r) }.to_f32();
                let rx = clamp_90(v);
                let y = x(self.thrust_strafe().read()).fmul_m(FORTY_FIVE.get());
                let zero = x(rdata::ZERO.get());
                let ry = if left {
                    if le_or_nan(zero, y) { y.to_f32() } else { 0.0 }
                } else if ge_or_nan(zero, y) {
                    y.to_f32()
                } else {
                    0.0
                };
                (rx, ry)
            };
            rotate_jet_ball(jm, pos, rx, ry);
        }
        rw_frame_update_objects(frame);
        rp_clump_render(self.jet_pack_clump().read().into());
        jet_pack_do_effect_o(self.ptr(), ped.ptr());
        self.prev_heading().bits().write(ped.current_rotation().bits().read());
    }
}

// ------------------------------------------------------------------------------------------- small virtuals

#[hook]
impl EventGunAimedAt {
    /// `CEventGunAimedAt::TakesPriorityOver(const CEvent&)` (0x4B0810, `ret 4`). With a player as the aimer (+0x14): an
    /// event from that same source entity (`other.GetSourceEntity()`, vtable +0x28) compares priorities (`this >=
    /// other`, the other's read first); otherwise events of type 9, 0x24 and 0x27 lose to it and the rest go to
    /// `CEvent::TakesPriorityOver`. Without a player aimer: the priority comparison.
    #[hook(addr = 0x4B0810, conv = thiscall, name = "CEventGunAimedAt::TakesPriorityOver", expect = "56 57 8B F9 8B 4F 14 85 C9",
           this = "CEventGunAimedAt",
           route = "L2", hazards = "none")]
    pub fn takes_priority_over(self, other: GPtr<u8>) -> u8 {
        let aimer = self.aimed_by().get().ptr();
        if !aimer.is_null() && ped_is_player(aimer) != 0 {
            if v_event_source_entity(other).addr() as u32 == self.aimed_by().bits().read() {
                let o = v_event_priority(other);
                return u8::from(v_event_priority(self.ptr()) >= o);
            }
            return match v_event_type(other) {
                9 | 0x24 | 0x27 => 1,
                _ => event_takes_priority_over(self.ptr(), other),
            };
        }
        let o = v_event_priority(other);
        u8::from(v_event_priority(self.ptr()) >= o)
    }
}

#[hook]
impl EntitySeekPosCalculatorRadiusAngleOffset {
    /// `CEntitySeekPosCalculatorRadiusAngleOffset::ComputeEntitySeekPos(const CPed&, const CEntity&, CVector&)` (0x6946F0,
    /// `ret 0xC`). +4 the radius, +8 the angle offset. The entity's forward (matrix +0x10, or `(-sin h, cos h)` of its
    /// heading +0x10 without a matrix, stored as f32) gives `a = LimitRadianAngle(f32(LimitRadianAngle(f32(
    /// GetRadianAngleBetweenPoints(f.x, f.y, 0, 0))) + offset))`; the target is the entity's position plus `(-sin a * r, r
    /// * cos a, r * 0)` (each sum stored as f32; FSIN / FCOS of the x87 result), and
    /// `CPedGeometryAnalyser::ComputeClearTarget(ped, target, out)` writes the result.
    #[hook(addr = 0x6946F0, conv = thiscall, name = "CEntitySeekPosCalculatorRadiusAngleOffset::ComputeEntitySeekPos",
           expect = "83 EC 18 56 8B 74 24 24", this = "CEntitySeekPosCalculatorRadiusAngleOffset",
           route = "L2", hazards = "x87-transcendental")]
    pub fn compute_entity_seek_pos(self, ped: GPtr<u8>, entity: GPtr<u8>, out: GPtr<u8>) {
        let entity_view = Entity::from(entity);
        let m = GPtr::<u8>::from(entity_view.matrix().read());
        let (fx, fy) = if !m.is_null() {
            (MatrixLink::from(m).forward().x().read(), MatrixLink::from(m).forward().y().read())
        } else {
            let h = x(entity_view.placement().heading().read());
            (h.fsin().fchs().to_f32(), h.fcos().to_f32())
        };
        let a0 = general_get_radian_angle_between_points(fx, fy, 0.0, 0.0).to_f32();
        let a1 = st0(general_limit_radian_angle(a0)).fadd_m(self.angle().read()).to_f32();
        let a = st0(general_limit_radian_angle(a1));
        let r = self.radius().read();
        let s = a.fsin().fchs();
        let c = a.fcos().to_f32();
        let dx = s.fmul_m(r);
        let dy = x(r).fmul_m(c);
        let dz = x(r).fmul_m(rdata::ZERO.get()).to_f32();
        let m = GPtr::<u8>::from(entity_view.matrix().read());
        let p = if m.is_null() { entity.byte_add(4) } else { m.byte_add(0x30) };
        let mut t = [
            dx.fadd_m(rd::<f32>(p, 0)).to_f32(),
            dy.fadd_m(rd::<f32>(p, 4)).to_f32(),
            x(dz).fadd_m(rd::<f32>(p, 8)).to_f32(),
        ];
        compute_clear_target(ped, GPtr::from_raw(t.as_mut_ptr()).cast(), out);
    }
}

#[hook]
impl TaskComplexGangJoinRespond {
    /// `CTaskComplexGangJoinRespond::ControlSubTask(CPed*)` (0x661950, `ret 4`). The ped turns to the player: `(player -
    /// ped)` in x / y (f32, z 0) normalised, `+0x55C = LimitRadianAngle(f32(GetRadianAngleBetweenPoints(d.x, d.y, 0,
    /// 0)))`. The "gangs" anim block (+0xD referenced): not referenced and `ShouldLoadGangAnims()`: referenced once loaded
    /// (state byte == 1), else requested (model 0x63E7 + index, flags 8); referenced and no longer wanted: released. Returns
    /// the sub-task.
    #[hook(addr = 0x661950, conv = thiscall, name = "CTaskComplexGangJoinRespond::ControlSubTask", expect = "83 EC 0C 53 8B 5C 24 14",
           this = "CTaskComplexGangJoinRespond",
           route = "L2", hazards = "none")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let pm = ped.matrix().get().ptr();
        let pp = if pm.is_null() { ped.placement().ptr() } else { pm.byte_add(0x30) };
        let pl = find_player_ped(-1);
        let lm = rd::<GPtr<u8>>(pl, 0x14);
        let lp = if lm.is_null() { pl.byte_add(4) } else { lm.byte_add(0x30) };
        let mut d = [
            x(rd::<f32>(lp, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32(),
            x(rd::<f32>(lp, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32(),
            0.0,
        ];
        vector_normalise(GPtr::from_raw(d.as_mut_ptr()).cast());
        let a = general_get_radian_angle_between_points(d[0], d[1], 0.0, 0.0).to_f32();
        ped.aiming_rotation().write(st0(general_limit_radian_angle(a)).to_f32());
        let gangs = GPtr::<u8>::from_addr(0x86F92C);
        if !self.anims_referenced().read() {
            if should_load_gang_anims() != 0 {
                let idx = get_animation_block_index(gangs);
                if g::<u8>(0xB5D4B0 + ((idx as u32) << 5) as usize).read() == 1 {
                    anim_add_block_ref(idx);
                    self.anims_referenced().write(true);
                } else {
                    streaming_request_model(idx.wrapping_add(0x63E7), 8);
                }
            }
        } else if should_load_gang_anims() == 0 {
            let idx = get_animation_block_index(gangs);
            anim_remove_block_ref(idx as u32);
            self.anims_referenced().write(false);
        }
        self.sub_task().get().ptr()
    }
}

#[hook]
impl PedGroupDefaultTaskAllocatorFollowAnyMeans {
    /// `CPedGroupDefaultTaskAllocatorFollowAnyMeans::AllocateDefaultTasks(CPedGroup*, CPed*)` (0x5F6B40, `ret 8`; `this`
    /// unused). The group intelligence's seven follower slots (+0x21C, 0x14 each): a member (all, or only `ped` when given)
    /// gets `CTaskComplexFollowLeaderAnyMeans(group, leader +0x28, offset k)` with the offset `(x, y)` of the formation
    /// table 0xC196E8 (y through `fld` / `fstp`), stored at the slot +4 (null when `new` fails). The leader slot (+0x2A8)
    /// likewise gets `CTaskComplexWanderGang(4, ftol((rand() & 0xFFFF) * [0x858B14] * [0x859000]), 5000, true,
    /// [0x86FCB0])` at +0x2AC.
    #[hook(addr = 0x5F6B40, conv = thiscall, name = "CPedGroupDefaultTaskAllocatorFollowAnyMeans::AllocateDefaultTasks",
           expect = "64 A1 00 00 00 00 6A FF 68 26 DF 83 00",
           route = "L2", hazards = "heap-writes",
           note = "rand() through rand_at (0x5F6C12); SEH frame not modelled")]
    pub fn allocate_default_tasks(self, group: GPtr<u8>, ped: GPtr<u8>) {
        let ped_group = PedGroup::from(group);
        for k in 0..7usize {
            let slot = group.byte_add(0x21C + k as isize * 0x14);
            let m = rd::<GPtr<u8>>(slot, 0);
            if m.is_null() || (!ped.is_null() && m != ped) {
                continue;
            }
            let mem = task_new(0x24);
            let t = if mem.is_null() {
                GPtr::NULL
            } else {
                let mut off = [g::<u32>(0xC196E8 + k * 8).read(), fld_fst(g::<f32>(0xC196EC + k * 8).read()).to_bits()];
                GPtr::from_addr(follow_leader_any_means_ctor(
                    mem.addr() as u32,
                    group.addr() as u32,
                    ped_group.group_membership().members().at(7).bits().read(),
                    GPtr::<u32>::from_raw(off.as_mut_ptr()).addr() as u32,
                ) as usize)
            };
            wr::<GPtr<u8>>(slot, 4, t);
        }
        let m = GPtr::<u8>::from(ped_group.group_intelligence().default_ped_task_pairs().at(7).ped().read());
        if m.is_null() || (!ped.is_null() && m != ped) {
            return;
        }
        let mem = task_new(0x38);
        let t = if mem.is_null() {
            GPtr::NULL
        } else {
            let r = rand_at(0x5F6C12) & 0xFFFF;
            let f = WANDER_ARG.get();
            let dir = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(rdata::EIGHT.get()));
            wander_gang_ctor(mem, 4, dir, 5000, 1, f)
        };
        ped_group.group_intelligence().default_ped_task_pairs().at(7).task().set_raw(t);
    }
}

#[hook]
impl TaskComplexGoToPointAnyMeans {
    /// `CTaskComplexGoToPointAnyMeans::ControlSubTask(CPed*)` (0x672A50, `ret 4`). Only a follow-node-route sub-task
    /// (0x38A) is controlled. +0xC the target, +0x20 the vehicle to steal, +0x24 the timer flag (-1: no timer), +0x28 /
    /// +0x2C / +0x30 / +0x31 the task timer. With a timer (started at 3000 ms when not yet) that is out of time (`now >=
    /// start + interval`, unsigned; a pending restart (+0x31) restarts it first): `CreateSubTask(0x340)` and the timer
    /// restarted. Otherwise, more than 50 m (`50 * 50 < d²`, x87) from the target, the ped's closest scanned vehicle
    /// (`FUN_005ffee0` on the intelligence +0xD4), when not the remembered one and `CCarEnterExit::IsVehicleStealable`,
    /// is remembered (+0x20, with `RegisterReference`) and `CreateSubTask(0x2BD)` returned. Else the sub-task.
    #[hook(addr = 0x672A50, conv = thiscall, name = "CTaskComplexGoToPointAnyMeans::ControlSubTask", expect = "51 53 55 56 8B F1 57 8B 7E 08",
           this = "CTaskComplexGoToPointAnyMeans",
           route = "L2", hazards = "none")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get().ptr();
        if task_get_type(sub) != 0x38A {
            return sub;
        }
        if self.model_id().read() != -1 && !self.refresh_time().read() {
            self.start_time_in_ms().write(sa_core::timer::TIME_MS.get());
            self.time_offset_in_ms().write(3000);
            self.refresh_time().write(true);
        }
        if self.refresh_time().read() {
            if self.reset_start_time().read() {
                self.start_time_in_ms().write(sa_core::timer::TIME_MS.get());
                self.reset_start_time().write(false);
            }
            let end = self.time_offset_in_ms().read().wrapping_add(self.start_time_in_ms().read());
            if sa_core::timer::TIME_MS.get() >= end {
                let t = go_to_point_any_means_create_sub_task_o(self.ptr().addr() as u32, 0x340, ped.ptr().addr() as u32);
                self.time_offset_in_ms().write(3000);
                self.refresh_time().write(true);
                self.start_time_in_ms().write(sa_core::timer::TIME_MS.get());
                return GPtr::from_addr(t as usize);
            }
        }
        let m = ped.matrix().get().ptr();
        let p = if m.is_null() { ped.placement().ptr() } else { m.byte_add(0x30) };
        let dx = x(rd::<f32>(p, 0)).fsub_m(self.pos().x().read());
        let dy = x(rd::<f32>(p, 4)).fsub_m(self.pos().y().read());
        let dz = x(rd::<f32>(p, 8)).fsub_m(self.pos().z().read());
        let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        let k = FIFTY_AT_86FD04.get();
        if ge_or_nan(x(k).fmul_m(k), d2) {
            return sub;
        }
        let veh = scanner_closest_vehicle(ped.intelligence().read().byte_add(0xD4));
        if veh.is_null() || veh.addr() as u32 == self.vehicle().bits().read() {
            return sub;
        }
        if car_enter_exit_is_vehicle_stealable(veh, ped.ptr()) == 0 {
            return sub;
        }
        self.vehicle().write(veh.into());
        let t = go_to_point_any_means_create_sub_task_o(self.ptr().addr() as u32, 0x2BD, ped.ptr().addr() as u32);
        entity_register_reference(self.vehicle().get().ptr(), self.vehicle().ptr());
        GPtr::from_addr(t as usize)
    }
}

#[hook]
impl TaskComplexUseMobilePhone {
    /// `CTaskComplexUseMobilePhone::ControlSubTask(CPed*)` (0x634D60, `ret 4`). With player data (+0x480) its +0x85 is set
    /// first. Unless the sub-task is a pause (0xCA): the phone anims 0x91 (take out) and 0x92 (put away): while taking it
    /// out, from anim time 0.85 the phone model (330) is added; while putting it away, at time >= 1.566 and with `time -
    /// delta` below it, 0x6348F0 restores the weapon; with neither, once the task timer (+0x10) is out of time, a
    /// `CTaskSimpleRunAnim(0, 0x92, 4.0, 0x643, 0x86E48C, false)` replaces the sub-task (null when `new` fails). Then, with
    /// player data: +0x84 set, a negative +0x18 cleared, `PlayerControlZelda(ped, true)` on the ped's task of type 0 (when
    /// found), +0x84 cleared.
    #[hook(addr = 0x634D60, conv = thiscall, name = "CTaskComplexUseMobilePhone::ControlSubTask", expect = "64 A1 00 00 00 00 6A FF 68 2B 09 84 00",
           this = "CTaskComplexUseMobilePhone",
           route = "L2", hazards = "heap-writes",
           note = "SEH frame not modelled")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let mut res = self.sub_task().get().ptr();
        let pd = ped.player_data().read();
        if !pd.is_null() {
            wr::<u8>(pd, 0x85, 1);
        }
        if task_get_type(self.sub_task().get().ptr()) != 0xCA {
            let a1 = clump_get_association(ped.rw_object().read(), 0x91);
            let a2 = clump_get_association(ped.rw_object().read(), 0x92);
            let k = X87::from_f64_exact(g::<f64>(0x86E4A0).read());
            if !a1.is_null() {
                if !fcom_any(x(rd::<f32>(a1, 0x20)), x(ZERO_POINT_85.get()), 1) {
                    add_weapon_model(ped.ptr(), 0x14A);
                }
            } else if !a2.is_null() {
                if !fcom_any(x(rd::<f32>(a2, 0x20)), k, 1)
                    && lt(x(rd::<f32>(a2, 0x20)).fsub_m(rd::<f32>(a2, 0x28)), k)
                {
                    use_mobile_phone_restore_weapon_o(self.ptr(), ped.ptr());
                }
            } else if task_timer_is_out_of_time(self.timer().ptr()) != 0 {
                let m = task_new(0x20);
                res = if m.is_null() {
                    GPtr::NULL
                } else {
                    run_anim_ctor2(m, 0, 0x92, 0x4080_0000, 0x643, 0x86E48C, 0)
                };
            }
        }
        if !ped.player_data().read().is_null() {
            wr::<u8>(ped.player_data().read(), 0x84, 1);
            let pd = ped.player_data().read();
            if lt(x(rd::<f32>(pd, 0x18)), x(rdata::ZERO.get())) {
                wr::<u32>(pd, 0x18, 0);
            }
            let t = intel_find_task_by_type(ped.intelligence().read(), 0);
            if !t.is_null() {
                player_control_zelda_o(t, ped.ptr(), 1);
            }
            wr::<u8>(ped.player_data().read(), 0x84, 0);
        }
        res
    }
}

#[hook]
impl TaskComplexFallToDeath {
    /// `CTaskComplexFallToDeath::ControlSubTask(CPed*)` (0x679510, `ret 4`). A ped flagged +0x40 bit 0x100 (once, +0x21 bit
    /// 2): +0x470 |= 0x80000 and a `CTaskComplexDie(0x35, 0, 0x8C, 4.0, 1.0, false, false, 0, false)` (null when `new`
    /// fails). Otherwise, retried in air (bit 1) but not yet down (bit 2), with a sub-task other than 0xDA and `|z| < 0.01`
    /// (move speed +0x4C): bits 2 and 4 set, both fall anims (+0x18, +0x1C, when not -1) get blend delta -1000, and an
    /// inlined `CTaskSimpleLand(0x18)` (flags `(b & 0xFC) | 4`) replaces the sub-task (null when `new` fails). Else the
    /// sub-task.
    #[hook(addr = 0x679510, conv = thiscall, name = "CTaskComplexFallToDeath::ControlSubTask", expect = "64 A1 00 00 00 00 6A FF 68 96 60 84 00",
           this = "CTaskComplexFallToDeath",
           route = "L2", hazards = "heap-writes",
           note = "SEH frame not modelled")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get().ptr();
        if ped.physical_flags().read().bits() & 0x100 != 0 && self.flags().read().bits() & 2 == 0 {
            self.flags().write(TaskComplexFallToDeathFlags::from_bits_retain(self.flags().read().bits() | 2));
            ped.ped_flags2().write(PedFlags2::from_bits_retain(ped.ped_flags2().read().bits() | 0x8_0000));
            let m = task_new(0x28);
            if m.is_null() {
                return GPtr::NULL;
            }
            return die_ctor(m, 0x35, 0, 0x8C, 4.0, 1.0, 0, 0, 0, 0);
        }
        let fl = self.flags().read().bits();
        if fl & 1 == 0 || fl & 2 != 0 || task_get_type(sub) == 0xDA {
            return sub;
        }
        if !abs_lt(ped.move_speed().z().read(), f32::from_bits(0x3C23_D70A)) {
            return sub;
        }
        self.flags().write(TaskComplexFallToDeathFlags::from_bits_retain(self.flags().read().bits() | 6));
        for o in [0x18, 0x1C] {
            let anim = rd::<u32>(self.ptr(), o);
            if anim != 0xFFFF_FFFF {
                let a = clump_get_association(ped.rw_object().read(), anim);
                if !a.is_null() {
                    wr::<u32>(a, 0x1C, 0xC47A_0000);
                }
            }
        }
        let m = task_new(0x14);
        if m.is_null() {
            return GPtr::NULL;
        }
        task_simple_ctor(m);
        wr::<u8>(m, 0x10, (rd::<u8>(m, 0x10) & 0xFC) | 4);
        wr::<u32>(m, 0, 0x8704FC);
        wr::<u32>(m, 8, 0);
        wr::<u32>(m, 0xC, 0x18);
        m
    }
}

/// `CTaskSimpleJetPack::DoJetPackEffect(CPed*)` (0x67B7F0, `ret 4`). With a ped clump whose frame matrix pointer is
/// not null, each missing thruster effect (+0x64, then +0x68) is created (`g_fxMan.CreateFxSystem("jetpack", (0, 0,
/// 0), that matrix, false)`), played, set to local particles and to copy its parent matrix, the key time +0x6C reset.
/// The static offset 0xC195D8 = (0, 0, -0.15) is set up once (guard 0xC195E4 bit 0). Each live effect follows its
/// jet ball frame's LTM with that offset. The key time moves by 0.1 towards 1 when thrusting (+0xE, or a strafe +0x10
/// that is not 0, NaN included) and towards 0 otherwise (compared on the x87 value before the f32 store, clamped to
/// 1 / 0), and becomes each live effect's constant time.
#[hook(addr = 0x67B7F0, conv = thiscall, name = "CTaskSimpleJetPack::DoJetPackEffect", expect = "8B 44 24 04 8B 40 18 83 EC 0C",
       this = "CTaskSimpleJetPack",
       unverified = "frontier2-a9-r", route = "L2", hazards = "heap-writes")]
pub fn jet_pack_do_effect(this: GPtr<u8>, ped: Ped) {
    let task_simple_jet_pack = TaskSimpleJetPack::from(this);
    let clump = ped.rw_object().read();
    if !clump.is_null() {
        let mat = rd::<GPtr<u8>>(clump, 4).byte_add(0x10);
        if !mat.is_null() {
            for o in [0x64, 0x68] {
                if rd::<u32>(this, o) != 0 {
                    continue;
                }
                let mut zero = [0u32; 3];
                let fx = fx_create_system(GPtr::from_addr(0xA9AE80), GPtr::from_addr(0x870600),
                                          GPtr::from_raw(zero.as_mut_ptr()).cast(), mat, 0);
                wr::<GPtr<u8>>(this, o, fx);
                if !fx.is_null() {
                    fx_play(fx);
                    fx_set_local_particles(rd::<GPtr<u8>>(this, o), 1);
                    fx_copy_parent_matrix(rd::<GPtr<u8>>(this, o));
                    task_simple_jet_pack.fx_key_time().write(0.0);
                }
            }
        }
    }
    if g::<u32>(0xC195E4).read() & 1 == 0 {
        g::<u32>(0xC195E4).write(g::<u32>(0xC195E4).read() | 1);
        g::<u32>(0xC195D8).write(0);
        g::<u32>(0xC195DC).write(0);
        g::<u32>(0xC195E0).write(0xBE19_999A);
    }
    for (o, name) in [(0x64, 0x8705F4usize), (0x68, 0x8705E8)] {
        if rd::<u32>(this, o) == 0 {
            continue;
        }
        let f = clump_get_frame_from_name(GPtr::<u8>::from(task_simple_jet_pack.jet_pack_clump().read()), GPtr::from_addr(name));
        let ltm = frame_get_ltm(f);
        fx_system_set_matrix(rd::<GPtr<u8>>(this, o), ltm);
        fx_set_offset_pos(rd::<GPtr<u8>>(this, o), GPtr::from_addr(0xC195D8));
    }
    let on = task_simple_jet_pack.thrust_fwd().read() as u8 != 0 || fcom_ne(x(task_simple_jet_pack.thrust_strafe().read()), x(rdata::ZERO.get()));
    let v = xi(i32::from(on));
    let key = task_simple_jet_pack.fx_key_time().read();
    let step = rdata::ONE_TENTH.get();
    if gt(v, x(key)) {
        let n = x(key).fadd_m(step);
        task_simple_jet_pack.fx_key_time().write(n.to_f32());
        if gt(n, x(rdata::ONE.get())) {
            task_simple_jet_pack.fx_key_time().write(1.0);
        }
    } else if lt(v, x(key)) {
        let n = x(key).fsub_m(step);
        task_simple_jet_pack.fx_key_time().write(n.to_f32());
        if lt(n, x(rdata::ZERO.get())) {
            task_simple_jet_pack.fx_key_time().write(0.0);
        }
    }
    for o in [0x64, 0x68] {
        let fx = rd::<GPtr<u8>>(this, o);
        if !fx.is_null() {
            fx_set_const_time(fx, 1, task_simple_jet_pack.fx_key_time().read());
        }
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_USE_MOBILE_PHONE_RESTORE_WEAPON,
    HOOK_TASK_COMPLEX_USE_MOBILE_PHONE_MAKE_ABORTABLE,
    HOOK_PATROL_ROUTE_REVERSE,
    HOOK_FOLLOW_PATROL_ROUTE_NEXT_TYPE,
    HOOK_FOLLOW_PATROL_ROUTE_CREATE_SUB_TASK,
    HOOK_FOLLOW_PATROL_ROUTE_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_FALL_TO_DEATH_CREATE_NEXT_SUB_TASK,
    HOOK_SHOULD_LOAD_SUNBATHE_ANIMS,
    HOOK_TASK_COMPLEX_SUNBATHE_CONTROL_SUB_TASK,
    HOOK_TASK_SIMPLE_JET_PACK_RENDER_JET_PACK,
    HOOK_EVENT_GUN_AIMED_AT_TAKES_PRIORITY_OVER,
    HOOK_ENTITY_SEEK_POS_CALCULATOR_RADIUS_ANGLE_OFFSET_COMPUTE_ENTITY_SEEK_POS,
    HOOK_TASK_COMPLEX_GANG_JOIN_RESPOND_CONTROL_SUB_TASK,
    HOOK_PED_GROUP_DEFAULT_TASK_ALLOCATOR_FOLLOW_ANY_MEANS_ALLOCATE_DEFAULT_TASKS,
    HOOK_TASK_COMPLEX_GO_TO_POINT_ANY_MEANS_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_USE_MOBILE_PHONE_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_FALL_TO_DEATH_CONTROL_SUB_TASK,
    HOOK_JET_PACK_DO_EFFECT,
];
