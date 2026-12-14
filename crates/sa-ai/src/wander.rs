//! PORT-AI-4 (helper B): `CTaskComplexWander` / `CTaskComplexWanderStandard` / `CTaskComplexWanderCop`,
//! `CTaskComplexAvoidOtherPedWhileWandering`, `CTaskComplexFollowNodeRoute` and `CTaskComplexFollowPointRoute`.
//! Ported from the 1.0 US bytes (the EXE wins over gta-reversed and the specs). Every call to another
//! catalogued function goes through `orig!` at the original address; task objects keep their original
//! vtables and come from the original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;

use crate::bindings::acquaintance_ped_ctor;
use crate::bindings::car_drive_timed_ctor;
use crate::bindings::dtor_4af0a0 as sexy_vehicle_dtor;
use crate::bindings::fnr_get_last_waypoint;
use crate::bindings::fnr_set_target_orig;
use crate::bindings::gang_follower_calculate_offset_position;
use crate::bindings::go_to_point_ctor;
use crate::bindings::go_to_point_fine_base_ratio;
use crate::bindings::go_to_point_update_point as goto_point_update_point_ws;
use crate::bindings::go_to_point_update_point;
use crate::bindings::ik_get_look_at_entity as ik_get_look_at_entity_ws;
use crate::bindings::leave_group_ctor;
use crate::bindings::path_take_width_for_wandering as path_take_width_into_account_for_wandering;
use sa_world::bindings::ped_scanner_get_closest_ped_in_range;
use crate::bindings::point_route_assign as point_route_copy_63a040;
use crate::bindings::point_route_new;
use crate::bindings::police_pursuit_ctor;
use crate::bindings::scanner_closest_vehicle as scanner_get_closest_5ffee0;
use crate::bindings::task_is_go_to_task;
use crate::bindings::task_timer_is_out_of_time as task_timer_is_out_of_time_ws;
use crate::bindings::task_timer_is_out_of_time;
use crate::bindings::wander_create_first_sub_task as wander_create_first_sub_task_orig;
use crate::bindings::wander_set_next_min_scan_time as ws_set_next_min_scan_time;
use sa_world::bindings::wanted_can_cop_join_pursuit;
use sa_world::bindings::col_sphere_set;
use sa_world::bindings::entity_get_is_on_screen as entity_get_is_on_screen_ws;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::general_random_int_in_range as gen_random_in_range;
use sa_input::bindings::get_pad as pad_get_pad_ws;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_core::bindings::vector_dot_product as vector_dot_product_ws;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::find_player_wanted;
use sa_world::bindings::count_members_excluding_leader as membership_count_members_excluding_leader;
use sa_world::bindings::ctor_48df30 as scratch_head_ctor_48df30;
use sa_world::bindings::event_acquaintance_ped_dtor as acquaintance_ped_dtor;
use sa_world::bindings::go_to_point_and_stand_still_ctor;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ped_groups_are_in_same_group;
use crate::bindings::ped_groups_get_peds_group;
use sa_world::bindings::player_set_wanted_level_no_drop;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use sa_world::bindings::stand_still_ctor as stand_still_ctor_ws;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::task_wander_cop_ctor as wander_cop_ctor;
use sa_world::bindings::task_wander_criminal_ctor as wander_criminal_ctor;
use sa_world::bindings::vector_add as vector_add_ws;
use sa_world::bindings::vector_magnitude_sqr as vector_magnitude_sqr_ws;
use sa_world::bindings::vector_mul_scalar as vector_mul_ws;
use sa_world::bindings::vector_ne as vectors_differ_509760;
use sa_world::bindings::vector_sub;
use sa_world::bindings::wander_standard_ctor;
use sa_core::bindings::world_get_is_line_of_sight_clear as world_los_clear;
use crate::bindings::ctor_4af010 as sexy_vehicle_ctor;
use crate::bindings::is_wander_path_clear;
use sa_anim::bindings::ik_abort_look_at;
use sa_world::bindings::ik_look_at as ik_look_at_ws;
use sa_world::bindings::intel_find_task_by_type as intel_find_task_by_type_ws;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::node_eq as node_address_eq_420920;
use sa_world::bindings::ped_say;
use crate::bindings::fpr_get_last_waypoint;
use crate::bindings::go_to_point_fine_ctor_b as go_to_point_fine_ctor;
use crate::bindings::geom_compute_route_round_sphere;
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x24 => unported;

    // ---- CTaskComplexFollowPointRoute ----
    /// `CTaskComplexFollowPointRoute::GetSubTaskType()` (0x668FE0)
    fn fpr_get_sub_task_type_orig(t: GPtr<u8>) -> u32 = thiscall 0x668FE0 => unported;
    /// `CTaskComplexFollowPointRoute::CreateTask(eTaskType, CPed*)` (0x669090, `ret 8`)
    fn fpr_create_task_orig(t: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> = thiscall 0x669090 => unported;
    /// `CTaskComplexFollowPointRoute::CalcGoToTaskType(CPed*, eTaskType)` (0x66E150, `ret 8`)
    fn fpr_calc_go_to_task_type(t: GPtr<u8>, ped: Ped, ty: u32) -> u32 = thiscall 0x66E150 => unported;
    /// `CTaskComplexFollowPointRoute::CalcBlendRatio(CPed*, bool)` (0x66E710, `ret 8`, float in ST0)
    fn fpr_calc_blend_ratio(t: GPtr<u8>, ped: Ped, slowing: u32) -> f64 = thiscall 0x66E710 => unported;
    /// 0x667720 (`CPointRoute` reversal, `this` = the route, `ret`)
    fn point_route_667720(r: GPtr<u8>) = thiscall 0x667720 => unported;
    /// `CTaskSimpleGoToPointFine::SetMoveRatio(float)` (0x65F3A0, `ret 4`)
    fn go_to_point_fine_set_move_ratio(t: GPtr<u8>, ratio: u32) = thiscall 0x65F3A0 => unported;

    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CEvent::GetEventType` (CEvent vtable +4)
    fn v_event_get_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEntity::Teleport(CVector by value, bool)` (vtable +0x38)
    fn v_entity_teleport(e: GPtr<u8>, vx: u32, vy: u32, vz: u32, clear: u32) = thiscall vslot 0x38 => unported;
    /// `CPedGeometryAnalyser::IsEntityBlockingTarget(CEntity*, const CVector&, float)` (0x5F3970, cdecl)
    fn is_entity_blocking_target(e: GPtr<u8>, target: GPtr<u8>, radius: u32) -> u8 = cdecl 0x5F3970 => unported;

    /// `CTaskComplexWander::UpdatePathNodes(CPed*, int8 dir, CNodeAddress*, CNodeAddress*, int8*)` (vtable +0x38)
    fn v_wander_update_path_nodes(t: GPtr<u8>, ped: Ped, dir: u32, last: GPtr<u8>, cur: GPtr<u8>, out_dir: GPtr<u8>) = thiscall vslot 0x38 => unported;
    /// `CPathFind::FindNextNodeWandering(type, CVector by value, CNodeAddress*, CNodeAddress*, dir, int8*)`
    /// (0x451B70, `ret 0x20`)
    fn path_find_next_node_wandering(pf: GPtr<u8>, ty: u32, x: u32, y: u32, z: u32, last: GPtr<u8>, cur: GPtr<u8>, dir: u32, out_dir: GPtr<u8>) = thiscall 0x451B70 => unported;

    /// `CTaskComplexFollowNodeRoute::GetSubTaskType(int32, bool, const CPointRoute*)` (0x669650, cdecl)
    fn fnr_get_sub_task_type_orig(idx: i32, flag: u32, route: GPtr<u8>) -> u32 = cdecl 0x669650 => unported;

    /// `CTaskComplexWander::UpdateDir(CPed*)` (vtable +0x34)
    fn v_wander_update_dir(t: GPtr<u8>, ped: Ped) = thiscall vslot 0x34 => unported;
    /// `CTaskComplexWander::ScanForStuff(CPed*)` (vtable +0x30)
    fn v_wander_scan_for_stuff(t: GPtr<u8>, ped: Ped) = thiscall vslot 0x30 => unported;
    /// `CTaskComplexCrossRoadLookAndAchieveHeading` constructor (0x631AE0, `ret 8`)
    fn cross_road_look_ctor(t: GPtr<u8>, time: u32, heading: u32) -> GPtr<u8> = thiscall 0x631AE0 => unported;
    /// `CPathFind::TestForPedTrafficLight(CNodeAddress, CNodeAddress)` (0x44D480, `ret 8`)
    fn path_test_for_ped_traffic_light(pf: GPtr<u8>, a: u32, b: u32) -> u8 = thiscall 0x44D480 => unported;
    /// `CPathFind::TestCrossesRoad(CNodeAddress, CNodeAddress)` (0x44D790, `ret 8`)
    fn path_test_crosses_road(pf: GPtr<u8>, a: u32, b: u32) -> u8 = thiscall 0x44D790 => unported;

    /// `CTask::Clone()` (vtable +4)
    fn v_clone(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x4 => unported;
    /// `CTaskComplexFollowPointRoute::GetNextWaypoint(CVector* out, CPed*)` (0x669420, `ret 8`)
    fn fpr_get_next_waypoint(t: GPtr<u8>, out: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x669420 => unported;
    /// `CTaskComplexFollowNodeRoute::GetNextWaypoint(CVector* out, CPed*)` (0x669980, `ret 8`)
    fn fnr_get_next_waypoint(t: GPtr<u8>, out: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x669980 => unported;
    /// `CColSphere::IntersectSphere(const CColSphere&)` (0x410090, `ret 4`, AL)
    fn col_sphere_intersect_sphere(s: GPtr<u8>, o: GPtr<u8>) -> u8 = thiscall 0x410090 => unported;
    /// `CTaskComplexWanderMedic::CTaskComplexWanderMedic(int32, uint8, bool)` (0x658770, `ret 0xC`)
    fn wander_medic_ctor(t: GPtr<u8>, ms: u32, dir: u32, b: u32) -> GPtr<u8> = thiscall 0x658770 => unported;
    /// `CTaskComplexWanderProstitute::CTaskComplexWanderProstitute(int32, uint8, bool)` (0x672690, `ret 0xC`)
    fn wander_prostitute_ctor(t: GPtr<u8>, ms: u32, dir: u32, b: u32) -> GPtr<u8> = thiscall 0x672690 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_task_type_ws(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CEventPedToChase::CEventPedToChase(CPed*)` (0x4AF130, `ret 4`)
    fn ped_to_chase_ctor(e: GPtr<u8>, p: GPtr<u8>) -> GPtr<u8> = thiscall 0x4AF130 => unported;
    /// `CEventPedToChase::~CEventPedToChase` (0x4AF1C0)
    fn ped_to_chase_dtor(e: GPtr<u8>) = thiscall 0x4AF1C0 => unported;
    /// `CEventPedToFlee::CEventPedToFlee(CPed*)` (0x4AF240, `ret 4`)
    fn ped_to_flee_ctor(e: GPtr<u8>, p: GPtr<u8>) -> GPtr<u8> = thiscall 0x4AF240 => unported;
    /// `CEventPedToFlee::~CEventPedToFlee` (0x4AF2D0)
    fn ped_to_flee_dtor(e: GPtr<u8>) = thiscall 0x4AF2D0 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable_ws(t: GPtr<u8>, ped: Ped, prio: u32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    impl TaskComplexWalkRoundCar {
    }
    impl TaskComplexFollowNodeRoute {
    }
    impl TaskComplexWander {
        /// `CTaskComplexWander::ComputeTargetHeading(CPed*)` (0x66F530, `ret 4`, float in ST0)
        pub fn compute_target_heading(self, ped: Ped) -> f64 = thiscall 0x66F530 => unported;
    }
    impl TaskComplexObserveTrafficLightsAndAchieveHeading {
        /// `CTaskComplexObserveTrafficLightsAndAchieveHeading` constructor (0x631910, `ret 8`)
        pub fn constructor(self, time: u32, heading: u32) -> GPtr<u8> = thiscall 0x631910 => unported;
    }
    impl TaskComplexWanderStandard {
        /// `CTaskComplexWanderStandard::LookForChatPartners(CPed*)` (0x66FDA0, `ret 4`, AL)
        pub fn look_for_chat_partners(self, ped: Ped) -> u8 = thiscall 0x66FDA0 => unported;
    }
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as ent_pos;
use sa_core::views::Vector;
use crate::views::TaskComplexFollowPointRouteFlags;
use crate::views::TaskComplexFollowPointRoute;
use sa_world::views::NodeAddress;
use sa_stream::views::ColSphere;
use crate::views::TaskComplexFollowNodeRouteFlags;
use sa_world::views::PedFlags4;
use sa_core::rdata::ZERO;
use sa_core::gameinit::THE_PATHS;
use sa_core::rdata::ONE;
use sa_core::rdata::THREE;
use sa_core::rdata::FIFTY;
use sa_core::rdata::NINE_AT_85EED4;
use sa_core::rdata::ZERO_POINT_707;
use sa_core::rdata::TWO_POINT_5;
use sa_core::rdata::ZERO_POINT_923;
use sa_core::rdata::ZERO_POINT_015625;
use sa_core::rdata::HALF_AT_86FC78;
use sa_core::rdata::THREE_AT_86FCBC;
use sa_core::rdata::ONE_POINT_05;
use sa_core::rdata::FIVE_AT_86FCD8;
use sa_core::rdata::TEN_AT_86FCE8;
use sa_core::rdata::TWENTY_AT_86FCEC;
use sa_core::rdata::ZERO_POINT_61;
use sa_core::rdata::ZERO_POINT_58582306;
use sa_core::rdata::ONE_AT_870140;
use sa_core::rdata::QUARTER_AT_870144;
use sa_pop::pathfind::FORBIDDEN_NONE;
use sa_core::timer::FRAME_COUNTER;
use sa_core::gameinit::INTERIOR_MAN;
use sa_core::shared_globals::G_IK_CHAIN_MAN;
use crate::globals::STAND_STILL_TIME;

/// `fcomp` + `fnstsw` + `test ah, 0x41` + `jne` (taken unless ST0 > m).
fn gt(a: X87, b: X87) -> bool {
    a.fcom(b) == Cmp::Greater
}

/// `fcomp` + `test ah, 5` + `jp` not taken (ST0 < m).
fn lt(a: X87, b: X87) -> bool {
    a.fcom(b) == Cmp::Less
}

// =====================================================================================================
// CTaskComplexFollowPointRoute
// =====================================================================================================

/// `CTaskComplexFollowPointRoute::GetSubTaskType()` (0x668FE0, `ret`): 0x516 for an empty route, 0x384
/// while points remain, 0x387/0x384 (flag 4) at the last point; past the end it counts a traversal (+0x10)
/// and switches on the mode (+0xC, jump table 0x66907C): 0 clears flags 0x70 when flag 8 is set and
/// returns 0x516; 1 returns 0x516 after the first traversal; 1/2 reverse the route (0x667720), 2/3 reset
/// the index and tail-jump to the entry (re-entering through the hook); an index beyond the end returns the
/// 0xC8 the protection island at 0x401163 loads. The island is straight code.
#[hook(addr = 0x668FE0, conv = thiscall, name = "CTaskComplexFollowPointRoute::GetSubTaskType", expect = "56 8B F1 8B 4E 20")]
pub fn fpr_get_sub_task_type(this: GPtr<u8>) -> u32 {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let route = task_complex_follow_point_route.route().read();
    let n = rd::<i32>(route, 0);
    if n == 0 {
        return 0x516;
    }
    let idx = task_complex_follow_point_route.curr_point_idx().read() as i32;
    let nx = idx.wrapping_add(1);
    if nx < n {
        return 0x384;
    }
    if nx == n {
        return if task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::STAND_STILL_AFTER_MOVE) { 0x387 } else { 0x384 };
    }
    if idx != n {
        return 0xC8;
    }
    let c = task_complex_follow_point_route.route_traversals().read().wrapping_add(1);
    task_complex_follow_point_route.route_traversals().write(c);
    match task_complex_follow_point_route.mode().read() as u32 {
        0 => {
            let f = task_complex_follow_point_route.flags_28().read().bits();
            if f & 8 != 0 {
                task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f & 0xFFFF_FF8F));
            }
            0x516
        }
        1 if c != 1 => 0x516,
        1 | 2 => {
            point_route_667720(route);
            task_complex_follow_point_route.curr_point_idx().write(0);
            fpr_get_sub_task_type_orig(this)
        }
        3 => {
            task_complex_follow_point_route.curr_point_idx().write(0);
            fpr_get_sub_task_type_orig(this)
        }
        _ => 0xC8,
    }
}

/// The current route point (`route + 4 + 12 * index`).
fn fpr_point(this: GPtr<u8>) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let i = task_complex_follow_point_route.curr_point_idx().read() as i32;
    task_complex_follow_point_route.route().read().byte_add((i as isize).wrapping_mul(12).wrapping_add(4))
}

/// `CTaskComplexFollowPointRoute::CreateTask(eTaskType, CPed*)` (0x669090, `ret 8`): 0x2C0 leave car
/// (`CTaskComplexLeaveCar(veh, 0, 0, 1, 0)`), 0xC8 leave group, 0xCB stand still (`[0x86DB24]`, 8.0 blend),
/// 0x384 go to point (radius `[0x86FC78]`, flag bit 0), 0x387 go to point and stand still (slow-down
/// distance zeroed by mode/traversals; the bool is the ped argument slot with its low byte replaced, pushed
/// as a dword, kept), 0x39E go to point fine (copies the low nibble of byte +0x1C from a 0x384 sub-task when
/// flag 0x20 is set; that write happens through a null pointer when the pool is full, kept), else null.
#[hook(addr = 0x669090, conv = thiscall, name = "CTaskComplexFollowPointRoute::CreateTask", expect = "6A FF 68 D2 4F 84 00")]
pub fn fpr_create_task(this: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    match ty {
        0x2C0 => {
            let t = task_new(0x34);
            if t.is_null() {
                return t;
            }
            leave_car_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0, 0, 1, 0)
        }
        0xC8 => {
            let t = task_new(8);
            if t.is_null() {
                return t;
            }
            leave_group_ctor(t)
        }
        0xCB => {
            let t = task_new(0x20);
            if t.is_null() {
                return t;
            }
            stand_still_ctor(t, (STAND_STILL_TIME.get()) as i32, 0, 0, f32::from_bits(0x41000000))
        }
        0x384 => {
            let t = task_new(0x30);
            if t.is_null() {
                return t;
            }
            let flag = u32::from(task_complex_follow_point_route.flags_28().byte(0).read()) & 1;
            go_to_point_ctor(t, task_complex_follow_point_route.move_state().read() as u32, fpr_point(this), HALF_AT_86FC78.ptr().cast::<u32>().read(), 0, flag as u8)
        }
        0x387 => {
            let mut slow = task_complex_follow_point_route.slow_down_distance().bits().read();
            match task_complex_follow_point_route.mode().read() as u32 {
                1 => {
                    if task_complex_follow_point_route.route_traversals().read() == 0 {
                        slow = 0;
                    }
                }
                2 | 3 => slow = 0,
                _ => {}
            }
            let mut door = (ped.ptr().addr() as u32) & 0xFFFF_FF00;
            let parent = GPtr::<u8>::from(task_complex_follow_point_route.parent().read());
            if !parent.is_null() && v_get_task_type(parent) == 0x1FC && TaskComplexWalkRoundCar::from(GPtr::<u8>::from(task_complex_follow_point_route.parent().read())).going_for_door() != 0 {
                door |= 1;
            }
            let t = task_new(0x28);
            if t.is_null() {
                return t;
            }
            go_to_point_and_stand_still_ctor(t, task_complex_follow_point_route.move_state().read() as u32, GPtr::<u8>::cast::<u32>(fpr_point(this)), f32::from_bits(task_complex_follow_point_route.target_radius().bits().read()), f32::from_bits(slow), 0, door)
        }
        0x39E => {
            let t = task_new(0x24);
            let t = if t.is_null() {
                t
            } else {
                let p = fpr_point(this);
                let (vx, vy, vz) = (rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8));
                let r = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(task_complex_follow_point_route.move_state().read() as u32)));
                go_to_point_fine_ctor(t, r.to_bits(), vx, vy, vz, HALF_AT_86FC78.ptr().cast::<u32>().read(), 0)
            };
            if task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::SLOWING_DOWN) {
                let sub = GPtr::<u8>::from(task_complex_follow_point_route.sub_task().read());
                if !sub.is_null() && v_get_task_type(sub) == 0x384 {
                    let c = rd::<u8>(GPtr::<u8>::from(task_complex_follow_point_route.sub_task().read()), 0x1C);
                    let a = rd::<u8>(t, 0x1C);
                    wr::<u8>(t, 0x1C, (a & 0xF0) | (c & 0x0F));
                }
            }
            t
        }
        _ => GPtr::NULL,
    }
}

/// `CTaskComplexFollowPointRoute::CreateFirstSubTask(CPed*)` (0x66E320, `ret 4`): clears flag 2 (and the
/// blend fields when flag 8 is set); empty route → 0xC8, in a car → 0x2C0; for a mode other than 0 picks
/// the start index: the end point of the first segment the ped projects onto (inside the segment), the
/// closest by squared distance; else the closest point. Both minimum searches store the squared distance
/// and compare the next one against its square (original behaviour, kept). The search loops follow the
/// x87 sequence (registers vs stored f32 values) of the original; the second loop is unrolled by four in
/// the original, the order of the compares is the same.
#[hook(addr = 0x66E320, conv = thiscall, name = "CTaskComplexFollowPointRoute::CreateFirstSubTask", expect = "83 EC 3C 53 8B D9")]
pub fn fpr_create_first_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let f = task_complex_follow_point_route.flags_28().read().bits() & !2;
    task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f));
    if f & 8 != 0 {
        for o in [0x2C, 0x30, 0x34, 0x38] {
            wr::<u32>(this, o, 0);
        }
    }
    let n = rd::<i32>(task_complex_follow_point_route.route().read(), 0);
    if n == 0 {
        return fpr_create_task_orig(this, 0xC8, ped);
    }
    if ped.ped_flags().read().bits() & 0x100 != 0 {
        return fpr_create_task_orig(this, 0x2C0, ped);
    }
    if task_complex_follow_point_route.mode().read() as u32 != 0 {
        let pos = ent_pos(ped.into());
        let (qx, qy, qz) = (rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8));
        let mut best: i32 = -1;
        let mut best_d = f32::from_bits(0x7F7F_FFFF);
        let mut i: i32 = 0;
        while i < n {
            let a = i.wrapping_add(1).wrapping_rem(n);
            let b = i.wrapping_rem(n);
            let route = task_complex_follow_point_route.route().read();
            let pb = route.byte_add((b as isize) * 12 + 4);
            let pa = route.byte_add((a as isize) * 12 + 4);
            let mut d = [0u32; 3];
            let dv = buf(&mut d);
            let dx = f32_of(x(rd::<f32>(pa, 0)).fsub_m(rd::<f32>(pb, 0)));
            let dy = f32_of(x(rd::<f32>(pa, 4)).fsub_m(rd::<f32>(pb, 4)));
            let dzr = x(rd::<f32>(pa, 8)).fsub_m(rd::<f32>(pb, 8));
            let dz = f32_of(dzr);
            let len2 = f32_of(dzr.fmul_m(dz).fadd(x(dx).fmul_m(dx)).fadd(x(dy).fmul_m(dy)));
            wr::<f32>(dv, 0, dx);
            wr::<f32>(dv, 4, dy);
            wr::<f32>(dv, 8, dz);
            vector_normalise(dv.cast::<[f32;3]>());
            let (nx, ny, nz) = (rd::<f32>(dv, 0), rd::<f32>(dv, 4), rd::<f32>(dv, 8));
            let ra = x(qx).fsub_m(rd::<f32>(pb, 0));
            let rb = x(qy).fsub_m(rd::<f32>(pb, 4));
            let rc = x(qz).fsub_m(rd::<f32>(pb, 8));
            let t = rc.fmul_m(nz).fadd(rb.fmul_m(ny)).fadd(ra.fmul_m(nx));
            let tf = f32_of(t);
            if gt(t, x(rdata::ZERO.get())) && gt(x(len2).fsqrt(), x(tf)) {
                let sx = x(nx).fmul_m(tf);
                let sy = x(ny).fmul_m(tf);
                let sz = f32_of(x(nz).fmul_m(tf));
                let px = f32_of(sx.fadd_m(rd::<f32>(pb, 0)));
                let py = sy.fadd_m(rd::<f32>(pb, 4));
                let pz = x(sz).fadd_m(rd::<f32>(pb, 8));
                let ex = f32_of(x(qx).fsub_m(px));
                let ey = f32_of(x(qy).fsub(py));
                let ez = x(qz).fsub(pz);
                let d2 = ez.fmul(ez).fadd(x(ey).fmul_m(ey)).fadd(x(ex).fmul_m(ex));
                if lt(d2, x(best_d).fmul_m(best_d)) {
                    best_d = f32_of(d2);
                    best = a;
                }
            }
            i += 1;
        }
        if best == -1 {
            let mut k = x(g::<f32>(0x863A3C).read());
            let route = task_complex_follow_point_route.route().read();
            let mut j: i32 = 0;
            while j < n {
                let p = route.byte_add((j as isize) * 12 + 4);
                let ra = x(qx).fsub_m(rd::<f32>(p, 0));
                let rb = x(qy).fsub_m(rd::<f32>(p, 4));
                let rc = x(qz).fsub_m(rd::<f32>(p, 8));
                let d2 = rc.fmul(rc).fadd(rb.fmul(rb)).fadd(ra.fmul(ra));
                let d2f = f32_of(d2);
                if lt(d2, k.fmul(k)) {
                    best = j;
                    k = x(d2f);
                }
                j += 1;
            }
        }
        task_complex_follow_point_route.curr_point_idx().write(best as u32);
    }
    let mut ty = fpr_get_sub_task_type_orig(this);
    if task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::USE_BLENDING) {
        ty = fpr_calc_go_to_task_type(this, ped, ty);
    }
    fpr_create_task_orig(this, ty, ped)
}

/// `CTaskComplexFollowPointRoute::ControlSubTask(CPed*)` (0x66E860, `ret 4`): keeps a leave-car sub-task;
/// null when the ped's intelligence +0x274 is above `[0x86C938]` or the route is empty; restarts on flag 2;
/// with flag 8 drives the speed blending of a `CTaskSimpleGoToPointFine` sub-task (`CalcBlendRatio`,
/// `SetMoveRatio`, switching between 0x384 and 0x39E). The ratio lives in the original's ped argument slot
/// (a local here).
#[hook(addr = 0x66E860, conv = thiscall, name = "CTaskComplexFollowPointRoute::ControlSubTask", expect = "56 8B F1 8B 4E 08")]
pub fn fpr_control_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let sub = || GPtr::<u8>::from(task_complex_follow_point_route.sub_task().read());
    if v_get_task_type(sub()) == 0x2C0 {
        return sub();
    }
    let lim = g::<i32>(0x86C938).read();
    if PedIntelligence::from(ped.intelligence().read()).another_static_counter().read() > lim {
        return GPtr::NULL;
    }
    if rd::<i32>(task_complex_follow_point_route.route().read(), 0) <= 0 {
        return GPtr::NULL;
    }
    let f = task_complex_follow_point_route.flags_28().read().bits();
    if f & 2 != 0 {
        return v_create_first_sub_task(this, ped);
    }
    if f & 8 != 0 && v_get_task_type(sub()) == 0xC8 {
        task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(task_complex_follow_point_route.flags_28().read().bits() & 0xFFFF_FF8F));
        return sub();
    }
    let f = task_complex_follow_point_route.flags_28().read().bits();
    if f & 8 == 0 {
        return sub();
    }
    if f & 0x20 != 0 && v_get_task_type(sub()) == 0x39E {
        let r = X87::from_f64_exact(fpr_calc_blend_ratio(this, ped, 1));
        let mut ratio = f32_of(r);
        if lt(r, x(rdata::ZERO.get())) {
            ratio = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(task_complex_follow_point_route.move_state().read() as u32)));
        }
        go_to_point_fine_set_move_ratio(sub(), ratio.to_bits());
    } else if task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::SPEEDING_UP) && v_get_task_type(sub()) == 0x39E {
        let r = X87::from_f64_exact(fpr_calc_blend_ratio(this, ped, 0));
        let ratio = f32_of(r);
        if r.fcom(x(rdata::ZERO.get())).c0() {
            let f = task_complex_follow_point_route.flags_28().read().bits();
            let ms = task_complex_follow_point_route.move_state().read() as u32;
            task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f & 0xFFFF_FFBF));
            let b = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(ms)));
            go_to_point_fine_set_move_ratio(sub(), b.to_bits());
            return fpr_create_task_orig(this, 0x384, ped);
        }
        go_to_point_fine_set_move_ratio(sub(), ratio.to_bits());
    }
    // 0x66E933
    let f = task_complex_follow_point_route.flags_28().read().bits();
    if f & 0x10 == 0 || f & 0x20 != 0 {
        return sub();
    }
    let r = X87::from_f64_exact(fpr_calc_blend_ratio(this, ped, 1));
    let ratio = f32_of(r);
    if r.fcom(x(rdata::ZERO.get())).c0() {
        return sub();
    }
    task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain((task_complex_follow_point_route.flags_28().read().bits() & 0xFFFF_FFAF) | 0x20));
    if v_get_task_type(sub()) == 0x39E {
        go_to_point_fine_set_move_ratio(sub(), ratio.to_bits());
        return sub();
    }
    let t = fpr_create_task_orig(this, 0x39E, ped);
    go_to_point_fine_set_move_ratio(t, ratio.to_bits());
    t
}

/// `CTaskComplexFollowPointRoute::CTaskComplexFollowPointRoute(moveState, const CPointRoute&, mode, radius,
/// slowDown, overshoot, blending, standStill)` (0x671510, `ret 0x20`): the flags dword (+0x28) keeps the
/// pool slot's old bits outside 0x0D (and 0x02/0x20/0x40 as set below); a new `CPointRoute` (0x64 bytes,
/// count zeroed) is copied from the argument by 0x63A040 (with a null `this` when the allocation fails,
/// kept). The entry continues through the island at 0x401D9D (`pushfd; stc; sbb`: the SEH handler push).
/// Not hookable: its entry bytes are read as data by the protection (0x4022BB, `catalog/code-data-reads.csv`).
#[allow(clippy::too_many_arguments)]
#[sa_core::native(addr = 0x671510, conv = thiscall, name = "CTaskComplexFollowPointRoute::Constructor")]
pub fn fpr_ctor(this: GPtr<u8>, ms: u32, route: GPtr<u8>, mode: u32, radius: u32, slow: u32, overshoot: u32, blending: u32, stand_still: u32) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    task_complex_ctor(this.addr() as u32);
    task_complex_follow_point_route.mode().write(mode as i32);
    task_complex_follow_point_route.move_state().write(ms as i32);
    let bits = ((((blending & 1) << 1) | (stand_still & 1)) << 2) | (overshoot & 1);
    let f = bits | (task_complex_follow_point_route.flags_28().read().bits() & 0xFFFF_FFF2);
    task_complex_follow_point_route.vtable().write(0x870078);
    task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f));
    if f & 8 != 0 {
        task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f & 0xFFFF_FF9F));
        for o in [0x2C, 0x30, 0x34, 0x38] {
            wr::<u32>(this, o, 0);
        }
    }
    let r = point_route_new(0x64);
    if !r.is_null() {
        wr::<u32>(r, 0, 0);
    }
    task_complex_follow_point_route.route().write(r);
    point_route_copy_63a040(r, route);
    task_complex_follow_point_route.slow_down_distance().bits().write(slow);
    let f = task_complex_follow_point_route.flags_28().read().bits() | 2;
    task_complex_follow_point_route.target_radius().bits().write(radius);
    task_complex_follow_point_route.curr_point_idx().write(0);
    task_complex_follow_point_route.route_traversals().write(0);
    task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f));
    if f & 8 != 0 {
        for o in [0x2C, 0x30, 0x34, 0x38] {
            wr::<u32>(this, o, 0);
        }
        task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain((f & 0xFFFF_FFDF) | 0x40));
    }
    this
}

/// `CTaskComplexFollowPointRoute::CreateNextSubTask(CPed*)` (0x671630, `ret 4`): one `GetTaskType` call per
/// compare (0x516 → null, 0x2C0 → null in a car else `CreateFirstSubTask`, 0xC8/0xCB → 0x516, 0x384 at the
/// last point without flag 4 → 0x516); otherwise advances the index and creates the next go-to task.
#[hook(addr = 0x671630, conv = thiscall, name = "CTaskComplexFollowPointRoute::CreateNextSubTask", expect = "56 8B F1 8B 4E 08")]
pub fn fpr_create_next_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let sub = || GPtr::<u8>::from(task_complex_follow_point_route.sub_task().read());
    if v_get_task_type(sub()) == 0x516 {
        return GPtr::NULL;
    }
    if v_get_task_type(sub()) == 0x2C0 {
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            return GPtr::NULL;
        }
        return v_create_first_sub_task(this, ped);
    }
    if v_get_task_type(sub()) == 0xC8 {
        return fpr_create_task_orig(this, 0x516, ped);
    }
    if v_get_task_type(sub()) == 0xCB {
        return fpr_create_task_orig(this, 0x516, ped);
    }
    if v_get_task_type(sub()) == 0x384
        && (task_complex_follow_point_route.curr_point_idx().read() as i32).wrapping_add(1) == rd::<i32>(task_complex_follow_point_route.route().read(), 0)
        && !task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::STAND_STILL_AFTER_MOVE)
    {
        return fpr_create_task_orig(this, 0x516, ped);
    }
    task_complex_follow_point_route.curr_point_idx().write(((task_complex_follow_point_route.curr_point_idx().read() as i32).wrapping_add(1)) as u32);
    let mut ty = fpr_get_sub_task_type_orig(this);
    if task_complex_follow_point_route.flags_28().byte_intersects(TaskComplexFollowPointRouteFlags::USE_BLENDING) {
        ty = fpr_calc_go_to_task_type(this, ped, ty);
    }
    fpr_create_task_orig(this, ty, ped)
}

/// Shared body of the two route `MakeAbortable`s: for a damage-type event (type 1 or 0x38) whose
/// entity (+0x14) moves slower than `[0x86FC74]` (squared speed) and blocks a go-to-point sub-task's
/// target, the sub-task's radius (+0x18) becomes the 2D distance between the ped and that entity. The
/// original overwrites its own event argument slot with the radius it passes (not read again).
fn route_abort_widen_radius(this: GPtr<u8>, ped: Ped, event: GPtr<u8>) {
    let ty = v_event_get_type(event);
    let ent = if ty == 1 || ty == 0x38 { rd::<GPtr<u8>>(event, 0x14) } else { GPtr::NULL };
    let st = v_get_task_type(rd::<GPtr<u8>>(this, 8));
    if st != 0x384 && st != 0x39E {
        return;
    }
    let sub = rd::<GPtr<u8>>(this, 8);
    if sub.is_null() || ent.is_null() {
        return;
    }
    let vz = x(rd::<f32>(ent, 0x4C));
    let vy = x(rd::<f32>(ent, 0x48));
    let vx = x(rd::<f32>(ent, 0x44));
    let s2 = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz));
    if !lt(s2, x(ZERO_POINT_015625.get())) {
        return;
    }
    if is_entity_blocking_target(ent, sub.byte_add(0xC), rd::<u32>(sub, 0x18)) == 0 {
        return;
    }
    let ep = ent_pos(ent);
    let pp = ent_pos(ped.into());
    let mut d = [0u32; 3];
    let r = vector_sub(buf(&mut d), pp, ep);
    let y = x(rd::<f32>(r, 4));
    let xx = x(rd::<f32>(r, 0));
    wr::<f32>(sub, 0x18, f32_of(xx.fmul(xx).fadd(y.fmul(y)).fsqrt()));
}

/// `CTaskComplexFollowPointRoute::MakeAbortable(CPed*, int32, const CEvent*)` (0x668EC0, `ret 0xC`): with
/// an event and points left (index + 1 < count) widens a blocked go-to-point radius
/// (`route_abort_widen_radius`); priority 0 empties the route (count = 0); then the sub-task's
/// `MakeAbortable`.
#[hook(addr = 0x668EC0, conv = thiscall, name = "CTaskComplexFollowPointRoute::MakeAbortable", expect = "83 EC 0C 53 55")]
pub fn fpr_make_abortable(this: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    if !event.is_null() && (task_complex_follow_point_route.curr_point_idx().read() as i32).wrapping_add(1) < rd::<i32>(task_complex_follow_point_route.route().read(), 0) {
        route_abort_widen_radius(this, ped, event);
    }
    if priority == 0 {
        wr::<i32>(task_complex_follow_point_route.route().read(), 0, 0);
    }
    v_make_abortable(GPtr::<u8>::from(task_complex_follow_point_route.sub_task().read()), ped, priority, event)
}

// =====================================================================================================
// CTaskComplexFollowNodeRoute
// =====================================================================================================

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::MakeAbortable(CPed*, int32, const CEvent*)` (0x669520, `ret 0xC`): with an
    /// event and the index not at the last point (index + 1 != count) widens a blocked go-to-point radius
    /// (`route_abort_widen_radius`), then the sub-task's `MakeAbortable`.
    #[hook(addr = 0x669520, conv = thiscall, name = "CTaskComplexFollowNodeRoute::MakeAbortable", expect = "83 EC 0C 53 55")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if !event.is_null() && (self.curr_pt_idx().read() as i32).wrapping_add(1) != rd::<i32>(self.pt_route().read(), 0) {
            route_abort_widen_radius(self.into(), ped, event);
        }
        v_make_abortable(self.sub_task().read().into(), ped, priority, event)
    }
}

/// `CTaskComplexFollowNodeRoute::GetSubTaskType(int32 index, bool, const CPointRoute*)` (0x669650, static
/// cdecl): 0x384 when the bool is false; else 0x516 at index == count, 0x387 at index + 1 == count, 0x384.
#[hook(addr = 0x669650, conv = cdecl, name = "CTaskComplexFollowNodeRoute::GetSubTaskType", expect = "8A 44 24 08 84 C0", preserve = "edx")]
pub fn fnr_get_sub_task_type(idx: i32, flag: u32, route: GPtr<u8>) -> u32 {
    if flag as u8 == 0 {
        return 0x384;
    }
    let n = rd::<i32>(route, 0);
    if idx == n {
        return 0x516;
    }
    if idx.wrapping_add(1) == n { 0x387 } else { 0x384 }
}

impl TaskComplexFollowNodeRoute {
    /// The current node-route point (`route(+0x30) + 4 + 12 * index(+0x38)`).
    fn fnr_point(self) -> GPtr<u8> {
        let i = self.curr_pt_idx().read() as i32;
        self.pt_route().read().byte_add((i as isize).wrapping_mul(12).wrapping_add(4))
    }
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::CreateSubTask(eTaskType, CPed*)` (0x669690, `ret 8`): 0x384 go to point
    /// (radius `[0x86FC78]`), 0x2C0 leave car, 0xCB stand still (then teleports the ped to the target +0xC
    /// through the ped's vtable +0x38, also when the pool is full), 0x387 go to point and stand still, 0x39E
    /// go to point fine; anything else null.
    #[hook(addr = 0x669690, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CreateSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_sub_task(self, ty: u32, ped: Ped) -> GPtr<u8> {
        match ty {
            0x384 => {
                let t = task_new(0x30);
                if t.is_null() {
                    return t;
                }
                go_to_point_ctor(t, self.move_state().read() as u32, self.fnr_point(), HALF_AT_86FC78.ptr().cast::<u32>().read(), 0, 0)
            }
            0x2C0 => {
                let t = task_new(0x34);
                if t.is_null() {
                    return t;
                }
                leave_car_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0, 0, 1, 0)
            }
            0xCB => {
                let t = task_new(0x20);
                let t = if t.is_null() { t } else { stand_still_ctor(t, 0, 0, 0, f32::from_bits(0x41000000)) };
                v_entity_teleport(ped.into(), self.target_pt().x().read().to_bits(), self.target_pt().y().read().to_bits(), self.target_pt().z().read().to_bits(), 0);
                t
            }
            0x387 => {
                let t = task_new(0x28);
                if t.is_null() {
                    return t;
                }
                go_to_point_and_stand_still_ctor(t, self.move_state().read() as u32, GPtr::<u8>::cast::<u32>(self.fnr_point()), self.target_tolerance().read(), self.slow_down_dist().read(), 0, 0)
            }
            0x39E => {
                let t = task_new(0x24);
                if t.is_null() {
                    return t;
                }
                let p = self.fnr_point();
                let (vx, vy, vz) = (rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8));
                let r = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(self.move_state().read() as u32)));
                go_to_point_fine_ctor(t, r.to_bits(), vx, vy, vz, HALF_AT_86FC78.ptr().cast::<u32>().read(), 0)
            }
            _ => GPtr::NULL,
        }
    }
}

/// `ThePaths.m_pPathNodes[area]` (0x96F854)
const PATH_NODES: usize = 0x96F854;

/// `ThePaths.m_pPathNodes[area]` of a `CNodeAddress` dword (area = low word).
fn area_nodes(addr: u32) -> GPtr<u8> {
    g::<GPtr<u8>>(PATH_NODES + ((addr & 0xFFFF) as usize) * 4).read()
}

/// The path node of a `CNodeAddress` dword (node = high word, 0x1C bytes each); the area must be loaded.
fn path_node(addr: u32) -> GPtr<u8> {
    area_nodes(addr).byte_add(((addr >> 16) as isize) * 0x1C)
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::ComputeRoute()` (0x6699E0, `ret`): empties the point route (+0x30) and
    /// appends the position of every loaded node of the node route (+0x2C; `int16` coordinates times
    /// `[0x858C48]`) while it holds fewer than 8 points, then the target (+0xC) if there is room; bit 1 of
    /// +0x4C = target appended. The original unrolls the node loop by four (same order). EAX is left as a
    /// masked scratch value (not a result).
    #[hook(addr = 0x6699E0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::ComputeRoute", expect = "8B 41 30 83 EC 10")]
    pub fn compute_route(self) {
        wr::<u32>(self.pt_route().read(), 0, 0);
        let n = rd::<i32>(self.node_route().read(), 0);
        let k = rdata::ONE_EIGHTH.get();
        let mut i: i32 = 0;
        while i < n {
            let a = rd::<u32>(self.node_route().read(), 4 + (i as isize) * 4);
            if !area_nodes(a).is_null() {
                let node = path_node(a);
                let px = f32_of(xi(i32::from(rd::<i16>(node, 8))).fmul_m(k));
                let py = f32_of(xi(i32::from(rd::<i16>(node, 0xA))).fmul_m(k));
                let pz = f32_of(xi(i32::from(rd::<i16>(node, 0xC))).fmul_m(k));
                let r = self.pt_route().read();
                let c = rd::<i32>(r, 0);
                if c < 8 {
                    let p = r.byte_add((c as isize) * 12 + 4);
                    wr::<f32>(p, 0, px);
                    wr::<f32>(p, 4, py);
                    wr::<f32>(p, 8, pz);
                    wr::<i32>(r, 0, rd::<i32>(r, 0).wrapping_add(1));
                }
            }
            i += 1;
        }
        let r = self.pt_route().read();
        let c = rd::<i32>(r, 0);
        let added = if c < 8 {
            let p = r.byte_add((c as isize) * 12 + 4);
            for o in [0, 4, 8] {
                wr::<u32>(p, o, rd::<u32>(self.ptr(), 0xC + o));
            }
            wr::<i32>(r, 0, rd::<i32>(r, 0).wrapping_add(1));
            2
        } else {
            0
        };
        self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain((self.flags_4c().read().bits() & !2) | added));
    }
}

// =====================================================================================================
// CTaskComplexWander
// =====================================================================================================

#[hook]
impl TaskComplexWander {
    /// `CTaskComplexWander::UpdateDir(CPed*)` (0x669DA0, `ret 4`): at a current node (+0x1C) whose flags byte
    /// (+0x18) has a low nibble >= 3, once per frame (`[0xB7CB4C]` vs +0x20) and with bit 0 of +0x24, rolls
    /// `(ped +0x20 + 3 * frame) % 100` (no `rand`): > 90 turns the direction (+0x10) by +6, > 80 by +2 (mod 8).
    /// A changed direction asks the virtual `UpdatePathNodes` (+0x38) for the node's direction (the out byte is
    /// the original's ped argument slot, which holds the node address dword at that point; the direction
    /// argument is pushed as a dword whose upper bytes are a stale stack slot, passed zero-extended here) and
    /// keeps the new direction only when it is within 3 steps of the returned one.
    #[hook(addr = 0x669DA0, conv = thiscall, name = "CTaskComplexWander::UpdateDir", expect = "83 EC 0C 53 56")]
    pub fn update_dir(self, ped: Ped) {
        let dir = self.dir().read();
        let mut nd = dir;
        let mut slot = [ped.ptr().addr() as u32];
        if self.next_node().area_id().read() != 0xFFFF {
            let a = self.next_node().ptr().cast::<u32>().read();
            if !area_nodes(a).is_null() {
                slot[0] = a;
                let node = path_node(a);
                if !node.is_null() && rd::<u8>(node, 0x18) & 0xF >= 3 {
                    let frame = FRAME_COUNTER.get();
                    if frame != self.last_update_dir_frame_count().read() && self.flags().read().bits() & 1 != 0 {
                        self.last_update_dir_frame_count().write(frame);
                        let v = u32::from(ped.random_seed().read()).wrapping_add(frame.wrapping_mul(3));
                        let m = (v % 100) as u8;
                        if m > 0x5A {
                            nd = dir.wrapping_add(6) & 7;
                        } else if m > 0x50 {
                            nd = dir.wrapping_add(10) & 7;
                        }
                    }
                }
            }
        }
        if nd == dir {
            return;
        }
        // [0] = current node (the original's [esp+0x10]), [1] = last node ([esp+0x14])
        let mut nodes = [self.next_node().ptr().cast::<u32>().read(), self.last_node().ptr().cast::<u32>().read()];
        let np = buf(&mut nodes);
        let sp = buf(&mut slot);
        v_wander_update_path_nodes(self.into(), ped, u32::from(nd), np.byte_add(4), np, sp);
        let dl = rd::<u8>(sp, 0);
        let al = self.dir().read();
        let (hi, lo) = if dl > al { (dl, al) } else { (al, dl) };
        let diff = (i32::from(hi) - i32::from(lo) + 8) & 7;
        if diff <= 3 {
            self.dir().write(nd);
        }
    }

    /// `CTaskComplexWander::UpdatePathNodes(CPed*, int8 dir, CNodeAddress* last, CNodeAddress* cur, int8* outDir)`
    /// (0x669ED0, `ret 0x14`): `*last = *cur`, clears the current node's area word, then
    /// `ThePaths.FindNextNodeWandering(1, ped position, last, cur, dir, outDir)` (the direction dword passed
    /// on as received). `this` is not read.
    #[hook(addr = 0x669ED0, conv = thiscall, name = "CTaskComplexWander::UpdatePathNodes", expect = "8B 4C 24 10 8B 01")]
    pub fn update_path_nodes(self, ped: Ped, dir: u32, last: GPtr<u8>, cur: GPtr<u8>, out_dir: GPtr<u8>) {
        let cur_node_address = NodeAddress::from(cur);
        wr::<u32>(last, 0, rd::<u32>(cur, 0));
        cur_node_address.area_id().write(0xFFFF);
        let p = ent_pos(ped.into());
        path_find_next_node_wandering(THE_PATHS.ptr().cast(), 1, rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8), last, cur, dir, out_dir);
    }

    /// `CTaskComplexWander::ValidNodes()` (0x669F30, `ret`): 1 when both node addresses (+0x18 last, +0x1C
    /// current) have an area word other than 0xFFFF and differ; else 0 (EAX set in full).
    #[hook(addr = 0x669F30, conv = thiscall, name = "CTaskComplexWander::ValidNodes", expect = "B8 FF FF 00 00")]
    pub fn valid_nodes(self) -> u32 {
        if self.next_node().area_id().read() == 0xFFFF || self.last_node().area_id().read() == 0xFFFF {
            return 0;
        }
        if self.next_node().area_id().read() == self.last_node().area_id().read() && self.next_node().node_id().read() == self.last_node().node_id().read() {
            return 0;
        }
        1
    }

    /// `CTaskComplexWander::ComputeTargetPos(CPed*, CVector* out, const CNodeAddress*)` (0x669F60, `ret 0xC`):
    /// `ThePaths.TakeWidthIntoAccountForWandering(node, ped +0x20)` into a local, copied to `out`, then
    /// `out.z += [0x858624]`. `this` is not read.
    #[hook(addr = 0x669F60, conv = thiscall, name = "CTaskComplexWander::ComputeTargetPos", expect = "8B 44 24 04 8B 54 24 0C")]
    pub fn compute_target_pos(self, ped: Ped, out: GPtr<u8>, node: GPtr<u8>) {
        let vector = Vector::from(out);
        let seed = u32::from(ped.random_seed().read());
        let mut l = [0u32; 3];
        let r = path_take_width_into_account_for_wandering(THE_PATHS.ptr().cast(), buf(&mut l), rd::<u32>(node, 0), seed);
        for o in [0, 4, 8] {
            wr::<u32>(out, o, rd::<u32>(r, o));
        }
        vector.z().write(f32_of(x(vector.z().read()).fadd_m(rdata::ONE.get())));
    }
}

// =====================================================================================================
// CTaskComplexAvoidOtherPedWhileWandering
// =====================================================================================================

#[hook]
impl TaskComplexAvoidOtherPedWhileWandering {
    /// `CTaskComplexAvoidOtherPedWhileWandering::QuitIK(CPed*)` (0x66A230, `ret 4`): with bit 0 of +0x5C, aborts
    /// the ped's look-at (blend 250) when it is looking.
    #[hook(addr = 0x66A230, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::QuitIK", expect = "F6 41 5C 01 74 25")]
    pub fn quit_ik(self, ped: Ped) {
        if self.flags_5c().byte(0).read() & 1 == 0 {
            return;
        }
        let m = G_IK_CHAIN_MAN.ptr().cast();
        if ik_is_looking(m, ped.into()) != 0 {
            ik_abort_look_at(m, ped.into(), 0xFA);
        }
    }
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::SetTarget(CPed*, const CVector* target, float radius, float slowDown,
    /// float followDist, bool force)` (0x671750, `ret 0x18`): unless forced, returns when 0x509760 says the
    /// target (+0xC) is unchanged and the three floats (+0x1C/+0x20/+0x24) compare equal; otherwise stores
    /// them (resetting the blend fields when flag 8 is set), recomputes the path nodes and the route and sets
    /// flag 4.
    #[hook(addr = 0x671750, conv = thiscall, name = "CTaskComplexFollowNodeRoute::SetTarget", expect = "8A 44 24 18 53")]
    pub fn set_target(self, ped: Ped, target: GPtr<u8>, radius: u32, slow: u32, follow: u32, force: u32) {
        if force as u8 == 0
            && vectors_differ_509760(self.ptr().byte_add(0xC), target) == 0
            && x(self.target_tolerance().read()).fcom(x(f32::from_bits(radius))) == Cmp::Equal
            && x(self.slow_down_dist().read()).fcom(x(f32::from_bits(slow))) == Cmp::Equal
            && x(self.follow_node_threshold_height_change().read()).fcom(x(f32::from_bits(follow))) == Cmp::Equal
        {
            return;
        }
        for o in [0, 4, 8] {
            wr::<u32>(self.ptr(), 0xC + o, rd::<u32>(target, o));
        }
        self.target_tolerance().write(f32::from_bits(radius));
        let f = self.flags_4c().read().bits();
        self.slow_down_dist().write(f32::from_bits(slow));
        self.follow_node_threshold_height_change().write(f32::from_bits(follow));
        if f & 8 != 0 {
            for o in [0x50, 0x54, 0x58, 0x5C] {
                wr::<u32>(self.ptr(), o, 0);
            }
            self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain((f & 0xFFFF_FFDF) | 0x40));
        }
        self.compute_path_nodes(ped);
        self.compute_route();
        self.flags_4c().update(|f| f | TaskComplexFollowNodeRouteFlags::NEW_TARGET);
    }

    /// `CTaskComplexFollowNodeRoute::CreateFirstSubTask(CPed*)` (0x671800, `ret 4`): starts the give-up timer
    /// (+0x40 start, +0x44 duration, +0x48 set) when +0x3C >= 0, resets the blend fields on flag 8; in a car
    /// → 0x2C0; otherwise forces `SetTarget` with the stored target, clears flag 4 and creates the sub-task
    /// type of the (inlined) `GetSubTaskType`, through `CalcGoToTaskType` on flag 8.
    #[hook(addr = 0x671800, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CreateFirstSubTask", expect = "56 8B F1 8B 46 3C")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let d = self.time_to_finish_ms().read();
        if d >= 0 {
            self.finished_timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.finished_timer().interval().write(d);
            self.finished_timer().started().write_raw(1);
        }
        if self.flags_4c().byte(0).read() & 8 != 0 {
            for o in [0x50, 0x54, 0x58, 0x5C] {
                wr::<u32>(self.ptr(), o, 0);
            }
        }
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            return self.create_sub_task(0x2C0, ped);
        }
        fnr_set_target_orig(self.into(), ped.into(), self.ptr().byte_add(0xC), self.target_tolerance().read().to_bits(), self.slow_down_dist().read().to_bits(), self.follow_node_threshold_height_change().read().to_bits(), 1);
        let f = self.flags_4c().read().bits() & !4;
        let idx = self.curr_pt_idx().read() as i32;
        self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain(f));
        let route = self.pt_route().read();
        let mut ty = if (f >> 1) & 1 != 0 {
            let n = rd::<i32>(route, 0);
            if idx == n {
                0x516
            } else if idx.wrapping_add(1) == n {
                0x387
            } else {
                0x384
            }
        } else {
            0x384
        };
        if f & 8 != 0 {
            ty = self.calc_go_to_task_type(ped, ty);
        }
        self.create_sub_task(ty, ped)
    }

    /// The give-up timer of the node route (+0x40 start, +0x44 duration, +0x48 set, +0x49 restart):
    /// a pending restart takes the current time; true when `time >= start + duration` (unsigned).
    fn fnr_timer_out(self) -> bool {
        if self.finished_timer().stopped().read_raw() != 0 {
            self.finished_timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.finished_timer().stopped().write_raw(0);
        }
        let end = (self.finished_timer().interval().read() as u32).wrapping_add(self.finished_timer().start_time().read());
        g::<u32>(0xB7CB84).read() >= end
    }

    /// `CTaskComplexFollowNodeRoute::CreateNextSubTask(CPed*)` (0x6718D0, `ret 4`): when the timer ran out
    /// with a stand-still sub-task, teleports the ped to the target (vtable +0x38) and finishes (0x516); a
    /// leave-car sub-task finishes in a car or restarts; with a built route (flag 2) advances the index
    /// (+0x38, and the node +0x34 while in range) per sub-task type (0x387 / 0x384 / 0x39E; 0xCB → 0x516;
    /// other types null); without it, the end of the route forces `SetTarget` and restarts, else advances
    /// (node read without a bounds check) and asks `GetSubTaskType` with the shifted flags dword (low bit 0).
    #[hook(addr = 0x6718D0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CreateNextSubTask", expect = "53 56 8B F1 8A 46 48")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get();
        if self.finished_timer().started().read_raw() != 0 && self.fnr_timer_out() && v_get_task_type(sub().into()) == 0xCB {
            v_entity_teleport(ped.into(), self.target_pt().x().read().to_bits(), self.target_pt().y().read().to_bits(), self.target_pt().z().read().to_bits(), 0);
            return self.create_sub_task(0x516, ped);
        }
        if v_get_task_type(sub().into()) == 0x2C0 {
            if ped.ped_flags().read().bits() & 0x100 != 0 {
                return self.create_sub_task(0x516, ped);
            }
            return v_create_first_sub_task(self.into(), ped);
        }
        let f = self.flags_4c().read().bits();
        let (mut ty, flags) = if (f >> 1) & 1 != 0 {
            let idx = match v_get_task_type(sub().into()) {
                0x387 => {
                    let i = (self.curr_pt_idx().read() as i32).wrapping_add(1);
                    self.curr_pt_idx().write(i as u32);
                    i
                }
                0xCB => return self.create_sub_task(0x516, ped),
                0x384 | 0x39E => {
                    let i = (self.curr_pt_idx().read() as i32).wrapping_add(1);
                    self.curr_pt_idx().write(i as u32);
                    let nodes = self.node_route().read();
                    if i < rd::<i32>(nodes, 0) {
                        self.curr_node().ptr().cast::<u32>().write(rd::<u32>(nodes, 4 + (i as isize) * 4));
                    }
                    i
                }
                _ => return GPtr::NULL,
            };
            let route = self.pt_route().read();
            let f2 = self.flags_4c().read().bits();
            (fnr_get_sub_task_type_orig(idx, (f2 >> 1) & 0xFFFF_FF01, route), f2)
        } else {
            let i = (self.curr_pt_idx().read() as i32).wrapping_add(1);
            let route = self.pt_route().read();
            if i == rd::<i32>(route, 0) {
                fnr_set_target_orig(self.into(), ped.into(), self.ptr().byte_add(0xC), self.target_tolerance().read().to_bits(), self.slow_down_dist().read().to_bits(), self.follow_node_threshold_height_change().read().to_bits(), 1);
                return v_create_first_sub_task(self.into(), ped);
            }
            self.curr_pt_idx().write(i as u32);
            let nodes = self.node_route().read();
            self.curr_node().ptr().cast::<u32>().write(rd::<u32>(nodes, 4 + (i as isize) * 4));
            (fnr_get_sub_task_type_orig(i, (f >> 1) & 0xFFFF_FF01, route), f)
        };
        if flags & 8 != 0 {
            ty = self.calc_go_to_task_type(ped, ty);
        }
        self.create_sub_task(ty, ped)
    }

    /// `CTaskComplexFollowNodeRoute::ControlSubTask(CPed*)` (0x671AB0, `ret 4`): a new target (flag 4)
    /// restarts unless leaving a car; a run-out timer aborts the sub-task (`MakeAbortable(ped, 1, null)`) for a
    /// stand-still; with flag 8 drives the speed blending like the point route (no blend-in while the
    /// sub-task is a 0x387). The ratio lives in the original's ped argument slot (a local here).
    #[hook(addr = 0x671AB0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::ControlSubTask", expect = "56 8B F1 F6 46 4C 04")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get();
        if self.flags_4c().byte(0).read() & 4 != 0 && v_get_task_type(sub().into()) != 0x2C0 {
            return v_create_first_sub_task(self.into(), ped);
        }
        if self.finished_timer().started().read_raw() != 0 && self.fnr_timer_out() && v_get_task_type(sub().into()) != 0xCB {
            if v_make_abortable(sub().into(), ped, 1, GPtr::NULL) != 0 {
                return self.create_sub_task(0xCB, ped);
            }
            return sub().into();
        }
        let f = self.flags_4c().read().bits();
        if f & 8 == 0 {
            return sub().into();
        }
        if f & 0x20 != 0 && v_get_task_type(sub().into()) == 0x39E {
            let r = self.calc_blend_ratio(ped, 1);
            let mut ratio = f32_of(r);
            if lt(r, x(rdata::ZERO.get())) {
                ratio = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(self.move_state().read() as u32)));
            }
            go_to_point_fine_set_move_ratio(sub().into(), ratio.to_bits());
        } else if self.flags_4c().byte(0).read() & 0x40 != 0 && v_get_task_type(sub().into()) == 0x39E {
            let r = self.calc_blend_ratio(ped, 0);
            let ratio = f32_of(r);
            if r.fcom(x(rdata::ZERO.get())).c0() {
                self.flags_4c().update(|f| f - TaskComplexFollowNodeRouteFlags::SPEEDING_UP);
                let b = f32_of(X87::from_f64_exact(go_to_point_fine_base_ratio(self.move_state().read() as u32)));
                go_to_point_fine_set_move_ratio(sub().into(), b.to_bits());
                return self.create_sub_task(0x384, ped);
            }
            go_to_point_fine_set_move_ratio(sub().into(), ratio.to_bits());
        }
        // 0x671BA8
        let f = self.flags_4c().read().bits();
        if f & 0x10 == 0 || f & 0x20 != 0 || v_get_task_type(sub().into()) == 0x387 {
            return sub().into();
        }
        let r = self.calc_blend_ratio(ped, 1);
        let ratio = f32_of(r);
        if r.fcom(x(rdata::ZERO.get())).c0() {
            return sub().into();
        }
        self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain((self.flags_4c().read().bits() & 0xFFFF_FFAF) | 0x20));
        if v_get_task_type(sub().into()) == 0x39E {
            go_to_point_fine_set_move_ratio(sub().into(), ratio.to_bits());
            return sub().into();
        }
        let t = self.create_sub_task(0x39E, ped);
        go_to_point_fine_set_move_ratio(t, ratio.to_bits());
        t
    }
}

/// `new` + `CTaskSimpleScratchHead` (0x1A5) through the 0x48DF30 stub; null when the pool is full.
fn new_scratch_head() -> GPtr<u8> {
    let t = task_new(0x20);
    if t.is_null() { t } else { scratch_head_ctor_48df30(t) }
}

#[hook]
impl TaskComplexWander {
    /// `CTaskComplexWander::CreateSubTask(CPed*, eTaskType)` (0x671CB0, `ret 8`; the ped comes first): 0x2C0
    /// leave car, 0xE1 observe traffic lights / 0xE3 cross-road look (2000 ms, `ComputeTargetHeading` after
    /// the allocation), 0x1A5 scratch head, 0x2CF timed car drive (2000 ms), 0x384 go to the node target
    /// (`ComputeTargetPos` into a local before the allocation, move state +0xC, radius +0x14); else null.
    #[hook(addr = 0x671CB0, conv = thiscall, name = "CTaskComplexWander::CreateSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_sub_task(self, ped: Ped, ty: u32) -> GPtr<u8> {
        match ty {
            0x2C0 => {
                let t = task_new(0x34);
                if t.is_null() {
                    return t;
                }
                leave_car_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0, 0, 1, 0)
            }
            0xE1 | 0xE3 => {
                let t = task_new(0x14);
                if t.is_null() {
                    return t;
                }
                let h = f32_of(X87::from_f64_exact(self.compute_target_heading(ped)));
                if ty == 0xE1 {
                    TaskComplexObserveTrafficLightsAndAchieveHeading::from(t).constructor(0x7D0, h.to_bits())
                } else {
                    cross_road_look_ctor(t, 0x7D0, h.to_bits())
                }
            }
            0x1A5 => new_scratch_head(),
            0x2CF => {
                let t = task_new(0x70);
                if t.is_null() {
                    return t;
                }
                car_drive_timed_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0x7D0)
            }
            0x384 => {
                let mut l = [0u32; 3];
                let lp = buf(&mut l);
                self.compute_target_pos(ped, lp, self.ptr().byte_add(0x1C));
                let t = task_new(0x30);
                if t.is_null() {
                    return t;
                }
                go_to_point_ctor(t, self.move_state().read() as u32, lp, self.target_radius().read().to_bits(), 0, 0)
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexWander::CreateFirstSubTask(CPed*)` (0x6740E0, `ret 4`): in a car → 0x2C0; else the
    /// virtual `UpdateDir` and `UpdatePathNodes(ped, dir, &last, &cur, &dir)` (+0x34 / +0x38), then 0x384.
    #[hook(addr = 0x6740E0, conv = thiscall, name = "CTaskComplexWander::CreateFirstSubTask", expect = "56 57 8B 7C 24 0C")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            return self.create_sub_task(ped, 0x2C0);
        }
        v_wander_update_dir(self.into(), ped);
        let d = u32::from(self.dir().read());
        v_wander_update_path_nodes(self.into(), ped, d, self.ptr().byte_add(0x18), self.ptr().byte_add(0x1C), self.ptr().byte_add(0x10));
        self.create_sub_task(ped, 0x384)
    }

    /// `CTaskComplexWander::CreateNextSubTask(CPed*)` (0x674140, `ret 4`; re-read from the bytes, the spec
    /// row is medium): one `GetTaskType` call, then: 0xE1/0xE3 → 0x384; 0x1A5 turns the direction (+0x10)
    /// by one, asks `UpdatePathNodes` and walks on (0x384) with valid nodes (inlined `ValidNodes`), else
    /// scratches the head again; 0x2C0 → timed car drive in a car, else `CreateFirstSubTask`; 0x2CF →
    /// `CreateFirstSubTask`; 0x384 / 0xF4: a pending flag 8 (+0x24) is cleared for a scratch head; else
    /// `UpdateDir`, `UpdatePathNodes`, and a new current node equal to the old last node (dead end) builds a
    /// `CTaskComplexSequence` (stand still 500 ms, run anim 4 of the ped's anim group, scratch head, go to the
    /// node target; `AddTask` also with null tasks, the sequence pointer is not checked), invalid nodes
    /// scratch the head, a ped traffic light (flag 1) → 0xE1, a road crossing (flag 1 re-read) → cross-road
    /// look (`ComputeTargetHeading` after the allocation), else 0x384; other types null. The epilogue passes
    /// through the island at 0x407E8D (the SEH frame restore).
    #[hook(addr = 0x674140, conv = thiscall, name = "CTaskComplexWander::CreateNextSubTask", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        match v_get_task_type(self.sub_task().read().into()) {
            0xE1 | 0xE3 => self.create_sub_task(ped, 0x384),
            0x1A5 => {
                let d = self.dir().read().wrapping_add(1);
                self.dir().write(d);
                let d = u32::from(self.dir().read());
                v_wander_update_path_nodes(self.into(), ped, d, self.ptr().byte_add(0x18), self.ptr().byte_add(0x1C), self.ptr().byte_add(0x10));
                let valid = self.next_node().area_id().read() != 0xFFFF
                    && self.last_node().area_id().read() != 0xFFFF
                    && (self.next_node().area_id().read() != self.last_node().area_id().read() || self.next_node().node_id().read() != self.last_node().node_id().read());
                if valid {
                    self.create_sub_task(ped, 0x384)
                } else {
                    new_scratch_head()
                }
            }
            0x2C0 => {
                if ped.ped_flags().read().bits() & 0x100 == 0 {
                    return v_create_first_sub_task(self.into(), ped);
                }
                let t = task_new(0x70);
                if t.is_null() {
                    return t;
                }
                car_drive_timed_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0x7D0)
            }
            0x2CF => v_create_first_sub_task(self.into(), ped),
            0x384 | 0xF4 => self.wander_next_walk(ped),
            _ => GPtr::NULL,
        }
    }

    /// The 0x384 / 0xF4 branch of `CTaskComplexWander::CreateNextSubTask` (0x67425A..).
    fn wander_next_walk(self, ped: Ped) -> GPtr<u8> {
        let fl = self.flags().read().bits();
        if fl & 8 != 0 {
            self.flags().write(TaskComplexWanderFlags::from_bits_retain(fl & 0xF7));
            return new_scratch_head();
        }
        v_wander_update_dir(self.into(), ped);
        let old_last = self.last_node().ptr().cast::<u32>().read();
        let d = u32::from(self.dir().read());
        v_wander_update_path_nodes(self.into(), ped, d, self.ptr().byte_add(0x18), self.ptr().byte_add(0x1C), self.ptr().byte_add(0x10));
        if self.next_node().area_id().read() == old_last as u16 && self.next_node().node_id().read() == (old_last >> 16) as u16 {
            let s = task_new(0x40);
            let seq = if s.is_null() { s } else { sequence_ctor(s) };
            let t = task_new(0x20);
            let t = if t.is_null() { t } else { stand_still_ctor(t, 0x1F4, 0, 0, f32::from_bits(0x41000000)) };
            sequence_add_task(seq, t);
            let t = task_new(0x20);
            let t = if t.is_null() { t } else { run_anim_ctor(t, ped.anim_group().read(), 4, f32::from_bits(0x40800000), 0) };
            sequence_add_task(seq, t);
            sequence_add_task(seq, new_scratch_head());
            let mut l = [0u32; 3];
            let lp = buf(&mut l);
            self.compute_target_pos(ped, lp, self.ptr().byte_add(0x1C));
            let t = task_new(0x30);
            let t = if t.is_null() { t } else { go_to_point_ctor(t, self.move_state().read() as u32, lp, self.target_radius().read().to_bits(), 0, 0) };
            sequence_add_task(seq, t);
            return seq;
        }
        if self.valid_nodes() as u8 == 0 {
            return new_scratch_head();
        }
        let paths = THE_PATHS.ptr().cast();
        if self.flags().read().bits() & 1 != 0 {
            if path_test_for_ped_traffic_light(paths, self.last_node().ptr().cast::<u32>().read(), self.next_node().ptr().cast::<u32>().read()) != 0 {
                return self.create_sub_task(ped, 0xE1);
            }
            if self.flags().read().bits() & 1 != 0 && path_test_crosses_road(paths, self.last_node().ptr().cast::<u32>().read(), self.next_node().ptr().cast::<u32>().read()) != 0 {
                let t = task_new(0x14);
                if t.is_null() {
                    return t;
                }
                let h = f32_of(X87::from_f64_exact(self.compute_target_heading(ped)));
                return cross_road_look_ctor(t, 0x7D0, h.to_bits());
            }
        }
        self.create_sub_task(ped, 0x384)
    }

    /// `CTaskComplexWander::ScanForBlockedNodes(CPed*)` (0x674560, `ret 4`): while walking to a node (0x384)
    /// whose current node is blocked (`ScanForBlockedNode-`), aborts the sub-task (`MakeAbortable(ped, 0,
    /// null)`, result unused), asks `UpdatePathNodes` for the next node into locals (current = the original's
    /// ped argument slot; the direction is pushed as a dword whose upper bytes are a stale stack slot, passed
    /// zero-extended here) and sets flag 8 (+0x24) when that node is blocked too or equals the last node
    /// (0x420920). EAX is not a result.
    #[hook(addr = 0x674560, conv = thiscall, name = "CTaskComplexWander::ScanForBlockedNodes", expect = "83 EC 08 56 8B F1")]
    pub fn scan_for_blocked_nodes(self, ped: Ped) {
        if v_get_task_type(self.sub_task().read().into()) != 0x384 || self.next_node().area_id().read() == 0xFFFF {
            return;
        }
        if self.scan_for_blocked_node(ped, self.ptr().byte_add(0x1C)) == 0 {
            return;
        }
        v_make_abortable(self.sub_task().read().into(), ped, 0, GPtr::NULL);
        // [0] = direction byte ([esp+0x10]), [1] = last node, [2] = current node (the ped argument slot)
        let mut l = [0u32; 3];
        let lp = buf(&mut l);
        let cur = self.next_node().ptr().cast::<u32>().read();
        let d = self.dir().read();
        let last = self.last_node().ptr().cast::<u32>().read();
        wr::<u32>(lp, 8, cur);
        wr::<u8>(lp, 0, d);
        wr::<u32>(lp, 4, last);
        v_wander_update_path_nodes(self.into(), ped, u32::from(d), lp.byte_add(4), lp.byte_add(8), lp);
        if self.scan_for_blocked_node(ped, lp.byte_add(8)) != 0 || (node_address_eq_420920(lp.byte_add(8), self.ptr().byte_add(0x18)) as u32) as u8 != 0 {
            self.flags().write(TaskComplexWanderFlags::from_bits_retain(self.flags().read().bits() | 8));
        }
    }

    /// `CTaskComplexWander::ScanForBlockedNode-(CPed*, const CNodeAddress*)` (0x671EF0, `ret 8`): when the
    /// node's wander position (`TakeWidthIntoAccountForWandering`, z + `[0x858624]`) is within `[0x86FCBC]`
    /// of the ped in 2D (`K*K < d*d` → false; unordered continues), true when the closest ped (intelligence
    /// +0x124) or the closest entity of the scanner at +0xD4 blocks it (`ScanForBlockedNode-1`).
    #[hook(addr = 0x671EF0, conv = thiscall, name = "CTaskComplexWander::ScanForBlockedNode-", expect = "83 EC 18 56 8B 74 24 20")]
    pub fn scan_for_blocked_node(self, ped: Ped, node: GPtr<u8>) -> u8 {
        let seed = u32::from(ped.random_seed().read());
        let mut w = [0u32; 3];
        let r = path_take_width_into_account_for_wandering(THE_PATHS.ptr().cast(), buf(&mut w), rd::<u32>(node, 0), seed);
        let mut v = [0u32; 3];
        let vp = buf(&mut v);
        wr::<u32>(vp, 0, rd::<u32>(r, 0));
        wr::<u32>(vp, 4, rd::<u32>(r, 4));
        wr::<f32>(vp, 8, f32_of(x(rd::<f32>(r, 8)).fadd_m(rdata::ONE.get())));
        let p = ent_pos(ped.into());
        let dx = x(rd::<f32>(vp, 0)).fsub_m(rd::<f32>(p, 0));
        let dy = x(rd::<f32>(vp, 4)).fsub_m(rd::<f32>(p, 4));
        let d2 = dy.fmul(dy).fadd(dx.fmul(dx));
        let k = THREE_AT_86FCBC.get();
        if lt(x(k).fmul_m(k), d2) {
            return 0;
        }
        let e = ped_scanner_get_closest_ped_in_range(ped.intelligence().read().byte_add(0x124));
        if self.scan_for_blocked_node_1(vp, e) as u8 != 0 {
            return 1;
        }
        let e = scanner_get_closest_5ffee0(ped.intelligence().read().byte_add(0xD4));
        if self.scan_for_blocked_node_1(vp, e) as u8 != 0 {
            return 1;
        }
        0
    }

    /// `CTaskComplexWander::ScanForBlockedNode-1(const CVector* pos, CEntity*)` (0x66F4C0, `ret 8`): 0 for a
    /// null entity; else 1 when the 2D distance from the entity to `pos` is below its collision bounding
    /// radius (model info `[0xA9B0C8 + 4 * model]` +0x14 → +0x24) + `[0x858624]` (`r*r > d*d`). EAX is 0/1 in
    /// full on every path (the null path's `xor al, al` leaves the null pointer's upper bytes). `this` is not
    /// read.
    #[hook(addr = 0x66F4C0, conv = thiscall, name = "CTaskComplexWander::ScanForBlockedNode-1", expect = "8B 44 24 08 85 C0")]
    pub fn scan_for_blocked_node_1(self, pos: GPtr<u8>, e: GPtr<u8>) -> u32 {
        if e.is_null() {
            return 0;
        }
        let mi = g::<GPtr<u8>>(0xA9B0C8u32.wrapping_add((i32::from(rd::<i16>(e, 0x22)) as u32).wrapping_mul(4)) as usize).read();
        let r = x(rd::<f32>(rd::<GPtr<u8>>(mi, 0x14), 0x24)).fadd_m(rdata::ONE.get());
        let ep = ent_pos(e);
        let a = x(rd::<f32>(pos, 0)).fsub_m(rd::<f32>(ep, 0));
        let b = x(rd::<f32>(pos, 4)).fsub_m(rd::<f32>(ep, 4));
        let d2 = a.fmul(a).fadd(b.fmul(b));
        u32::from(gt(r.fmul(r), d2))
    }

    /// `CTaskComplexWander::ControlSubTask(CPed*)` (0x674C30, `ret 4`): keeps a leave-car / timed-drive
    /// sub-task (two `GetTaskType` calls); flag 2 (+0x24) with a 0x384 sub-task clears the nodes and restarts;
    /// flag 4 with a 0x384 sub-task re-targets it (`ComputeTargetPos`, `UpdatePoint` radius `[0x86FC78]`),
    /// else `ScanForBlockedNodes` and the virtual `ScanForStuff` (+0x30); a 0x384 sub-task gets the move
    /// state (+0xC → sub +8) and a walking ped (state <= 4) says 0x2D; above the intelligence limit
    /// (`[0x86C938]`) an abortable sub-task becomes a scratch head. The returned sub-task is the one read
    /// before the scans (the original keeps it in EBP).
    #[hook(addr = 0x674C30, conv = thiscall, name = "CTaskComplexWander::ControlSubTask", expect = "83 EC 0C 55 56")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get();
        if v_get_task_type(sub().into()) == 0x2C0 || v_get_task_type(sub().into()) == 0x2CF {
            return sub().into();
        }
        let mut ret = sub();
        if self.flags().read().bits() & 2 != 0 && v_get_task_type(ret.into()) == 0x384 {
            let f = self.flags().read().bits();
            self.next_node().area_id().write(0xFFFF);
            self.last_node().area_id().write(0xFFFF);
            self.flags().write(TaskComplexWanderFlags::from_bits_retain(f & 0xFD));
            return v_create_first_sub_task(self.into(), ped);
        }
        if self.flags().read().bits() & 4 != 0 && v_get_task_type(sub().into()) == 0x384 {
            self.flags().write(TaskComplexWanderFlags::from_bits_retain(self.flags().read().bits() & 0xFB));
            let mut l = [0u32; 3];
            let lp = buf(&mut l);
            self.compute_target_pos(ped, lp, self.ptr().byte_add(0x1C));
            go_to_point_update_point(sub().into(), lp, f32::from_bits(HALF_AT_86FC78.ptr().cast::<u32>().read()), 0);
            ret = sub();
        } else {
            self.scan_for_blocked_nodes(ped);
            v_wander_scan_for_stuff(self.into(), ped);
        }
        if v_get_task_type(sub().into()) == 0x384 {
            wr::<u32>(sub().into(), 8, self.move_state().read() as u32);
            if self.move_state().read() <= 4 {
                ped_say(ped.into(), 0x2D, 0, f32::from_bits(0x3DCCCCCD), 0, 0, 0);
            }
        }
        if PedIntelligence::from(ped.intelligence().read()).another_static_counter().read() > g::<i32>(0x86C938).read() && v_make_abortable(sub().into(), ped, 1, GPtr::NULL) != 0 {
            ret = Task::from(self.create_sub_task(ped, 0x1A5));
        }
        ret.into()
    }
}

// =====================================================================================================
// CTaskComplexWanderCop
// =====================================================================================================

#[hook]
impl TaskComplexWanderCop {
    /// `CTaskComplexWanderCop::ShouldPursuePlayer(CPed*)` (0x66B160, `ret 4`): 1 when the player's wanted
    /// level (+0x2C) is positive, the sub-task is not a police pursuit (0x44F; null sub-task allowed) and
    /// `CWanted::CanCopJoinPursuit(ped)` (`FindPlayerWanted` called again); else 0 (EAX in full).
    #[hook(addr = 0x66B160, conv = thiscall, name = "CTaskComplexWanderCop::ShouldPursuePlayer", expect = "56 6A FF 8B F1")]
    pub fn should_pursue_player(self, ped: Ped) -> u32 {
        if rd::<i32>(find_player_wanted(-1), 0x2C) <= 0 {
            return 0;
        }
        let sub = self.sub_task().get();
        if !sub.is_null() && v_get_task_type(sub.into()) == 0x44F {
            return 0;
        }
        u32::from(wanted_can_cop_join_pursuit(find_player_wanted(-1), ped.into()) != 0)
    }

    /// `CTaskComplexWanderCop::LookForCarAlarms(CPed*)` (0x66B1B0, `ret 4`): when the player's vehicle (asked
    /// four times, `FindPlayerVehicle(-1, false)`) is an automobile (+0x590 == 0) with a sounding alarm
    /// (+0x45C not 0 / 0xFFFF), a status (+0x36 & 0xF8) other than 0x28, and within `[0x86FCEC]` of the cop
    /// (`K*K > d*d`, 3D), sets the player's wanted level to at least 1.
    #[hook(addr = 0x66B1B0, conv = thiscall, name = "CTaskComplexWanderCop::LookForCarAlarms", expect = "6A 00 6A FF E8 17 2F F0 FF")]
    pub fn look_for_car_alarms(self, ped: Ped) {
        if find_player_vehicle(-1, 0).is_null() {
            return;
        }
        if rd::<u32>(find_player_vehicle(-1, 0), 0x590) != 0 {
            return;
        }
        let v = find_player_vehicle(-1, 0);
        let alarm = rd::<u16>(v, 0x45C);
        if alarm == 0 || alarm == 0xFFFF || rd::<u8>(v, 0x36) & 0xF8 == 0x28 {
            return;
        }
        let pp = ent_pos(ped.into());
        let vp = ent_pos(find_player_vehicle(-1, 0));
        let dx = x(rd::<f32>(vp, 0)).fsub_m(rd::<f32>(pp, 0));
        let dy = x(rd::<f32>(vp, 4)).fsub_m(rd::<f32>(pp, 4));
        let dz = x(rd::<f32>(vp, 8)).fsub_m(rd::<f32>(pp, 8));
        let d2 = dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy));
        let k = TWENTY_AT_86FCEC.get();
        if !gt(x(k).fmul_m(k), d2) {
            return;
        }
        player_set_wanted_level_no_drop(find_player_ped(-1), 1);
    }

    /// `CTaskComplexWanderCop::LookForStolenCopCars(CPed*)` (0x66B290, `ret 4`): when the player (asked four
    /// times) has no wanted level (wanted read through +0x480 → [0] without a check of the wanted pointer),
    /// sits in a vehicle (+0x58C) whose byte +0x428 has bit 0 (a law-enforcement vehicle), sets the wanted
    /// level to at least 1. Neither `this` nor the ped is read.
    #[hook(addr = 0x66B290, conv = thiscall, name = "CTaskComplexWanderCop::LookForStolenCopCars", expect = "6A FF E8 79 2F F0 FF")]
    pub fn look_for_stolen_cop_cars(self, _ped: GPtr<u8>) {
        let pd = rd::<GPtr<u8>>(find_player_ped(-1), 0x480);
        let w = if pd.is_null() { pd } else { rd::<GPtr<u8>>(pd, 0) };
        if rd::<u32>(w, 0x2C) != 0 {
            return;
        }
        if rd::<u32>(find_player_ped(-1), 0x58C) == 0 {
            return;
        }
        if rd::<u8>(rd::<GPtr<u8>>(find_player_ped(-1), 0x58C), 0x428) & 1 == 0 {
            return;
        }
        player_set_wanted_level_no_drop(find_player_ped(-1), 1);
    }

    /// `CTaskComplexWanderCop::ScanForStuff(CPed*)` (0x6702B0, `ret 4`): a 50 ms scan timer (+0x2C start,
    /// +0x30 duration, +0x34 set, +0x35 restart); when it runs out (unsigned) and the sub-task is not a police
    /// pursuit, restarts it and, by the times at +0x3C / +0x38 (unsigned, the clock read again for each),
    /// looks for car alarms and stolen cop cars, then for criminals.
    #[hook(addr = 0x6702B0, conv = thiscall, name = "CTaskComplexWanderCop::ScanForStuff", expect = "56 8B F1 8A 46 34")]
    pub fn scan_for_stuff(self, ped: Ped) {
        let now = || g::<u32>(0xB7CB84).read();
        if self.scan_for_stuff_timer().started().read_raw() == 0 {
            self.scan_for_stuff_timer().start_time().write(now());
            self.scan_for_stuff_timer().interval().write(0x32);
            self.scan_for_stuff_timer().started().write_raw(1);
        }
        if v_get_task_type(self.sub_task().read().into()) == 0x44F || self.scan_for_stuff_timer().started().read_raw() == 0 {
            return;
        }
        if self.scan_for_stuff_timer().stopped().read_raw() != 0 {
            self.scan_for_stuff_timer().start_time().write(now());
            self.scan_for_stuff_timer().stopped().write_raw(0);
        }
        let end = (self.scan_for_stuff_timer().interval().read() as u32).wrapping_add(self.scan_for_stuff_timer().start_time().read());
        let t = now();
        if t < end {
            return;
        }
        self.scan_for_stuff_timer().interval().write(0x32);
        self.scan_for_stuff_timer().start_time().write(t);
        self.scan_for_stuff_timer().started().write_raw(1);
        if now() >= self.time_passed_since_last_looked_for_car_alarms_and_stolen_cop_cars().read() {
            self.look_for_car_alarms(ped);
            self.look_for_stolen_cop_cars(ped.into());
        }
        if now() >= self.time_passed_since_last_looked_for_criminals().read() {
            self.look_for_criminals(ped);
        }
    }
}

/// `new` + `CTaskComplexPolicePursuit` (0x18 bytes); null when the pool is full.
fn new_police_pursuit() -> GPtr<u8> {
    let t = task_new(0x18);
    if t.is_null() { t } else { police_pursuit_ctor(t) }
}

#[hook]
impl TaskComplexWanderCop {
    /// `CTaskComplexWanderCop::CreateFirstSubTask(CPed*)` (0x674750, `ret 4`): for a cop (ped +0x598 == 6):
    /// a flagged cop (+0x79C) stands still (100000 ms, looped); a pursuing one gets a police pursuit; a stored
    /// task (+0x28) is cloned; otherwise (and for other peds) `CTaskComplexWander::CreateFirstSubTask`.
    #[hook(addr = 0x674750, conv = thiscall, name = "CTaskComplexWanderCop::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped.ped_type().read() == 6 {
            if rd::<u8>(ped.ptr(), 0x79C) != 0 {
                let t = task_new(0x20);
                if t.is_null() {
                    return t;
                }
                return stand_still_ctor(t, 0x186A0, 1, 0, f32::from_bits(0x41000000));
            }
            if self.should_pursue_player(ped) as u8 != 0 {
                return new_police_pursuit();
            }
            let s = self.go_to_point_and_stand_still_task().get();
            if !s.is_null() {
                return v_clone(s.into());
            }
        }
        wander_create_first_sub_task_orig(self.into(), ped.into())
    }

    /// `CTaskComplexWanderCop::CreateNextSubTask(CPed*)` (0x674860, `ret 4`): other peds → the wander version;
    /// a flagged cop (+0x79C) → null; after a police pursuit (0x44F) starts a 3000 ms timer (+0x44/+0x48/+0x4C)
    /// and resumes the stored task (+0x28, cloned) or the first wander sub-task; a sub-task of the stored
    /// task's type → null (two `GetTaskType` calls, sub-task first); else the stored task cloned or the next
    /// wander sub-task.
    #[hook(addr = 0x674860, conv = thiscall, name = "CTaskComplexWanderCop::CreateNextSubTask", expect = "53 8B 5C 24 08")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped.ped_type().read() != 6 {
            return TaskComplexWander::from(self).create_next_sub_task(ped);
        }
        if rd::<u8>(ped.ptr(), 0x79C) != 0 {
            return GPtr::NULL;
        }
        if v_get_task_type(self.sub_task().read().into()) == 0x44F {
            self.sub_task_created_timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.sub_task_created_timer().interval().write(0xBB8);
            self.sub_task_created_timer().started().write_raw(1);
            let s = self.go_to_point_and_stand_still_task().get();
            if !s.is_null() {
                return v_clone(s.into());
            }
            return wander_create_first_sub_task_orig(self.into(), ped.into());
        }
        let s = self.go_to_point_and_stand_still_task().get();
        if !s.is_null() {
            let a = v_get_task_type(self.sub_task().read().into());
            if a == v_get_task_type(s.into()) {
                return GPtr::NULL;
            }
        }
        let s = self.go_to_point_and_stand_still_task().get();
        if !s.is_null() {
            return v_clone(s.into());
        }
        TaskComplexWander::from(self).create_next_sub_task(ped)
    }

    /// `CTaskComplexWanderCop::ControlSubTask(CPed*)` (0x674D80, `ret 4`): other peds → the wander version; a
    /// cop that should pursue keeps the sub-task while the timer (+0x44, set flag +0x4C) runs, else aborts it
    /// (`MakeAbortable(ped, 1, null)`) for a police pursuit; a pursuit sub-task is kept (re-read); with a
    /// stored task (+0x28) the sub-task read at entry is returned; else the wander version.
    #[hook(addr = 0x674D80, conv = thiscall, name = "CTaskComplexWanderCop::ControlSubTask", expect = "64 A1 00 00 00 00")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub0 = self.sub_task().get();
        if ped.ped_type().read() != 6 {
            return TaskComplexWander::from(self).control_sub_task(ped);
        }
        if self.should_pursue_player(ped) as u8 != 0 {
            if self.sub_task_created_timer().started().read_raw() != 0 && task_timer_is_out_of_time(self.ptr().byte_add(0x44)) == 0 {
                return sub0.into();
            }
            if v_make_abortable(self.sub_task().read().into(), ped, 1, GPtr::NULL) == 0 {
                return sub0.into();
            }
            return new_police_pursuit();
        }
        if v_get_task_type(self.sub_task().read().into()) == 0x44F {
            return self.sub_task().read().into();
        }
        if !self.go_to_point_and_stand_still_task().get().is_null() {
            return sub0.into();
        }
        TaskComplexWander::from(self).control_sub_task(ped)
    }
}

/// Field offsets of the shared corner-slowing code of the two routes' `CalcGoToTaskType`.
struct BlendLayout {
    ms: isize,
    route: isize,
    idx: isize,
    flags: isize,
    /// speed-decrease distance; +4 increase distance, +8 decrease amount, +0xC its copy
    blend: isize,
    last: fn(GPtr<u8>, GPtr<u8>, GPtr<u8>) -> GPtr<u8>,
    next: fn(GPtr<u8>, GPtr<u8>, GPtr<u8>) -> GPtr<u8>,
}

/// The shared body (0x66E157.. / 0x66EBF5..): copies the decrease amount to its copy, clears flag 0x10;
/// for a move state above 4 and a valid index (clamped to the last point; a negative one returns `None` =
/// the caller returns the type unchanged), compares the 2D turn at the current point (normalised last →
/// point and point → next) with `[0x863C1C]`: a sharper turn sets the blend distances (5.0 for state 7, else
/// 4.0), the amount `clamp(1 - (dot + 1) * [0x8700A4], 0, 1) * [0x858B3C] / [0x858CE8]` and flag 0x10,
/// otherwise clears flag 0x10.
fn route_corner_blend(this: GPtr<u8>, ped: Ped, l: &BlendLayout) -> Option<()> {
    wr::<u32>(this, l.blend + 0xC, rd::<u32>(this, l.blend + 8));
    wr::<u32>(this, l.flags, rd::<u32>(this, l.flags) & 0xFFFF_FFEF);
    if rd::<i32>(this, l.ms) <= 4 {
        return Some(());
    }
    let route = rd::<GPtr<u8>>(this, l.route);
    let n = rd::<i32>(route, 0);
    let mut i = rd::<i32>(this, l.idx);
    if i >= n {
        i = n.wrapping_sub(1);
    }
    if i < 0 {
        return None;
    }
    let off = (i as isize) * 12;
    // [0..3] = v1, [3..6] = v2, [6..9] = waypoint out
    let mut v = [0u32; 9];
    let vp = buf(&mut v);
    let w = (l.last)(this, vp.byte_add(0x18), ped.into());
    let p = route.byte_add(off + 4);
    let dx = f32_of(x(rd::<f32>(p, 0)).fsub_m(rd::<f32>(w, 0)));
    let dy = f32_of(x(rd::<f32>(p, 4)).fsub_m(rd::<f32>(w, 4)));
    wr::<f32>(vp, 0, dx);
    wr::<f32>(vp, 4, dy);
    wr::<u32>(vp, 8, 0);
    vector_normalise(vp.cast::<[f32;3]>());
    let p = rd::<GPtr<u8>>(this, l.route).byte_add(off + 4);
    let w = (l.next)(this, vp.byte_add(0x18), ped.into());
    let ny = x(rd::<f32>(w, 4)).fsub_m(rd::<f32>(p, 4));
    let nx = x(rd::<f32>(w, 0)).fsub_m(rd::<f32>(p, 0));
    wr::<u32>(vp, 0x14, 0);
    wr::<f32>(vp, 0xC, f32_of(nx));
    wr::<f32>(vp, 0x10, f32_of(ny));
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp.byte_add(0xC)));
    let f = |o: isize| rd::<f32>(vp, o);
    let dot = x(f(4)).fmul_m(f(0x10)).fadd(x(f(0)).fmul_m(f(0xC))).fadd(x(f(0x14)).fmul_m(f(8)));
    let one = rdata::ONE.get();
    let zero = rdata::ZERO.get();
    if dot.fcom(x(ZERO_POINT_707.get())) != Cmp::Less {
        wr::<u32>(this, l.flags, rd::<u32>(this, l.flags) & 0xFFFF_FFEF);
        return Some(());
    }
    let mut s = dot.fadd_m(one).fmul_m(ZERO_POINT_58582306.get()).fsubr_m(one);
    if s.fcom(x(zero)) == Cmp::Less {
        s = x(zero);
    } else if s.fcom(x(one)) == Cmp::Greater {
        s = x(one);
    }
    let (k, d) = if rd::<i32>(this, l.ms) == 7 { (0x858B3C, 0x40A0_0000u32) } else { (0x858CE8, 0x4080_0000u32) };
    let s = s.fmul_m(g::<f32>(k).read());
    wr::<u32>(this, l.blend, d);
    wr::<u32>(this, l.blend + 4, d);
    let fl = rd::<u32>(this, l.flags);
    wr::<f32>(this, l.blend + 8, f32_of(s));
    wr::<u32>(this, l.flags, fl | 0x10);
    Some(())
}

/// `CTaskComplexFollowPointRoute::CalcGoToTaskType(CPed*, eTaskType)` (0x66E150, `ret 8`): the corner
/// blending above (move state +0x14, route +0x20, index +0x24, flags +0x28, blend fields +0x2C..+0x38);
/// then flag 0x20 with a 0x384 / 0x387 type switches to 0x39E (flags 0x20 → 0x40), else clears 0x60. A
/// negative clamped index returns the type before any of that.
#[hook(addr = 0x66E150, conv = thiscall, name = "CTaskComplexFollowPointRoute::CalcGoToTaskType", expect = "83 EC 24 53 56 8B F1")]
pub fn fpr_calc_go_to_task_type_port(this: GPtr<u8>, ped: Ped, ty: u32) -> u32 {
    let task_complex_follow_point_route = TaskComplexFollowPointRoute::from(this);
    let l = BlendLayout { ms: 0x14, route: 0x20, idx: 0x24, flags: 0x28, blend: 0x2C, last: fpr_get_last_waypoint, next: fpr_get_next_waypoint };
    if route_corner_blend(this, ped, &l).is_none() {
        return ty;
    }
    let f = task_complex_follow_point_route.flags_28().read().bits();
    if f & 0x20 != 0 && (ty == 0x384 || ty == 0x387) {
        task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain((f & 0xFFFF_FFDF) | 0x40));
        return 0x39E;
    }
    task_complex_follow_point_route.flags_28().write(TaskComplexFollowPointRouteFlags::from_bits_retain(f & 0xFFFF_FF9F));
    ty
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::CalcGoToTaskType(CPed*, eTaskType)` (0x66EBE0, `ret 8`): only for 0x384
    /// (other types are returned untouched): the corner blending (move state +0x18, route +0x30, index +0x38,
    /// flags +0x4C, blend fields +0x50..+0x5C), then flag 0x20 switches to 0x39E (0x20 → 0x40), else clears
    /// 0x60.
    #[hook(addr = 0x66EBE0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CalcGoToTaskType", expect = "8B 44 24 08 83 EC 24")]
    pub fn calc_go_to_task_type(self, ped: Ped, ty: u32) -> u32 {
        if ty != 0x384 {
            return ty;
        }
        let l = BlendLayout { ms: 0x18, route: 0x30, idx: 0x38, flags: 0x4C, blend: 0x50, last: fnr_get_last_waypoint, next: fnr_get_next_waypoint };
        if route_corner_blend(self.into(), ped, &l).is_none() {
            return 0x384;
        }
        let f = self.flags_4c().read().bits();
        if f & 0x20 != 0 {
            self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain((f & 0xFFFF_FFDF) | 0x40));
            return 0x39E;
        }
        self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain(f & 0xFFFF_FF9F));
        ty
    }

    /// `CTaskComplexFollowNodeRoute::CanGoStraightThere(CPed*, const CVector* from, const CVector* to, float
    /// maxDist)` (0x66EF20, `ret 0x10`): false (AL) when the 3D distance exceeds `maxDist`; true (AL) for a
    /// ped with bit 0x8000 of +0x478; else `IsWanderPathClear(from, to, +0x24, 4) == 4` (EAX 0/1).
    #[hook(addr = 0x66EF20, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CanGoStraightThere", expect = "8B 54 24 08 D9 02")]
    pub fn can_go_straight_there(self, ped: Ped, from: GPtr<u8>, to: GPtr<u8>, max: u32) -> u8 {
        let from_vector = Vector::from(from);
        let to_vector = Vector::from(to);
        let a = x(from_vector.x().read()).fsub_m(to_vector.x().read());
        let b = x(from_vector.y().read()).fsub_m(to_vector.y().read());
        let c = x(from_vector.z().read()).fsub_m(to_vector.z().read());
        let d = c.fmul(c).fadd(a.fmul(a)).fadd(b.fmul(b)).fsqrt();
        if gt(d, x(f32::from_bits(max))) {
            return 0;
        }
        if ped.ped_flags4().read().contains(PedFlags4::IGNORE_HEIGHT_DIFFERENCE_FOLLOWING_NODES) {
            return 1;
        }
        u8::from(is_wander_path_clear(from, to, self.follow_node_threshold_height_change().read(), 4) as i32 == 4)
    }
}

// ---- CTaskComplexAvoidOtherPedWhileWandering (PORT-AI-4 main agent) -------------------------------------

#[hook]
impl TaskComplexAvoidOtherPedWhileWandering {
    /// `CTaskComplexAvoidOtherPedWhileWandering::NearbyPedsInSphere(CPed*, const CColSphere&, CPed** cand, CPed** out)`
    /// (0x671FE0, `ret 0x10`; `this` and the ped unused): every candidate (16 slots) whose [0x86FCC0]-radius sphere at
    /// its position intersects the sphere moves to the first free slot of `out` (none free: it stays); true when one
    /// moved.
    #[hook(addr = 0x671FE0, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::NearbyPedsInSphere", expect = "83 EC 18 53 8B 5C 24 28")]
    pub fn nearby_peds_in_sphere(self, _ped: GPtr<u8>, s: GPtr<u8>, cand: GPtr<u8>, out: GPtr<u8>) -> u8 {
        let mut moved = 0u8;
        for i in 0..16isize {
            let p = rd::<GPtr<u8>>(cand, i * 4);
            if p.is_null() {
                continue;
            }
            let mut sp = [0u32; 5];
            let spp = buf(&mut sp);
            col_sphere_set(spp, f32::from_bits(ONE_POINT_05.ptr().cast::<u32>().read()).to_bits(), GPtr::<u8>::cast::<u32>(ent_pos(p)), 0, 0, 0xFF);
            if col_sphere_intersect_sphere(s, spp) == 0 {
                continue;
            }
            if let Some(j) = (0..16isize).find(|&j| rd::<u32>(out, j * 4) == 0) {
                wr::<u32>(cand, i * 4, 0);
                moved = 1;
                wr::<GPtr<u8>>(out, j * 4, p);
            }
        }
        moved
    }

    /// `CTaskComplexAvoidOtherPedWhileWandering::ComputeAvoidSphere(CPed*, CColSphere& out)` (0x672080, `ret 8`): the
    /// sphere starts as the [0x86FCC0]-radius sphere round the ped to avoid (+0xC); the candidates are the ped's
    /// scanned peds (intelligence +0x130, 16) except that ped and members of the ped's group (`AreInSameGroup`), the
    /// in-sphere list starts with the avoided ped; while `NearbyPedsInSphere` moves peds in, `ComputeSphere` grows the
    /// sphere round the list.
    #[hook(addr = 0x672080, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::ComputeAvoidSphere", expect = "8B 44 24 04 81 EC 80 00 00 00")]
    pub fn compute_avoid_sphere(self, ped: Ped, s: GPtr<u8>) {
        let list = ped.intelligence().read().byte_add(0x130);
        col_sphere_set(s, f32::from_bits(ONE_POINT_05.ptr().cast::<u32>().read()).to_bits(), GPtr::<u8>::cast::<u32>(ent_pos(GPtr::<u8>::from(self.ped_to_avoid().read()))), 0, 0, 0xFF);
        let mut a = [0u32; 16];
        let mut b = [0u32; 16];
        for (i, slot) in b.iter_mut().enumerate() {
            let e = rd::<GPtr<u8>>(list, i as isize * 4);
            *slot = if e == GPtr::<u8>::from(self.ped_to_avoid().read()) || ped_groups_are_in_same_group(ped.into(), e) != 0 {
                0
            } else {
                rd::<u32>(list, i as isize * 4)
            };
        }
        a[0] = self.ped_to_avoid().bits().read();
        let (ap, bp) = (buf(&mut a), buf(&mut b));
        if self.nearby_peds_in_sphere(ped.into(), s, bp, ap) != 0 {
            loop {
                self.compute_sphere(s, ap);
                if self.nearby_peds_in_sphere(ped.into(), s, bp, ap) == 0 {
                    break;
                }
            }
        }
    }

    /// `CTaskComplexAvoidOtherPedWhileWandering::ComputeRouteRoundSphere(CPed*, CColSphere&)` (0x66A7B0, `ret 8`): the
    /// start (+0x10) and target (+0x1C) copies and the sphere centre get the ped's z (position read three times);
    /// `CPedGeometryAnalyser::ComputeRouteRoundSphere(ped, sphere, start, target, +0x34, +0x28)`, its EAX returned.
    #[hook(addr = 0x66A7B0, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::ComputeRouteRoundSphere", expect = "83 EC 18 8D 41 10")]
    pub fn compute_route_round_sphere(self, ped: Ped, s: GPtr<u8>) -> u32 {
        let col_sphere = ColSphere::from(s);
        let mut from = [self.start_pt().x().read().to_bits(), self.start_pt().y().read().to_bits(), self.start_pt().z().read().to_bits()];
        let mut to = [self.target_pt().x().read().to_bits(), self.target_pt().y().read().to_bits(), self.target_pt().z().read().to_bits()];
        from[2] = rd::<u32>(ent_pos(ped.into()), 8);
        to[2] = rd::<u32>(ent_pos(ped.into()), 8);
        col_sphere.center().z().bits().write(rd::<u32>(ent_pos(ped.into()), 8));
        let (fp, tp) = (buf(&mut from), buf(&mut to));
        geom_compute_route_round_sphere(ped.into(), s, fp, tp, self.ptr().byte_add(0x34), self.ptr().byte_add(0x28))
    }

    /// `CTaskComplexAvoidOtherPedWhileWandering::ComputeDetourTarget(CPed*)` (0x672180, `ret 4`): `ComputeAvoidSphere`
    /// into a stack sphere, then `ComputeRouteRoundSphere` with it (its EAX returned).
    #[hook(addr = 0x672180, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::ComputeDetourTarget", expect = "83 EC 14 56 57")]
    pub fn compute_detour_target(self, ped: Ped) -> u32 {
        let mut sp = [0u32; 5];
        let spp = buf(&mut sp);
        self.compute_avoid_sphere(ped, spp);
        self.compute_route_round_sphere(ped, spp)
    }

    /// `CTaskComplexAvoidOtherPedWhileWandering::CreateFirstSubTask(CPed*)` (0x674610, `ret 4`): no ped to avoid (+0xC) →
    /// ped +0x478 bit 6 cleared, null. Else the start +0x10 = ped position, the avoid sphere and the route round it;
    /// no route → quit the look-at (+0x5C bit 0), clear bit 6, null; a route → bit 6 set, `CTaskSimpleGoToPoint(+0x58,
    /// &+0x28, [0x86FC78], false, false)` and the 2 s timer (+0x4C/+0x50/+0x54, also when the pool is full).
    #[hook(addr = 0x674610, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if !self.ped_to_avoid().is_some() {
            ped.ped_flags4().update(|f| f - PedFlags4::IGNORE_HEIGHT_CHECK_ON_GOTO_POINT_TASK);
            return GPtr::NULL;
        }
        let p = ent_pos(ped.into());
        self.start_pt().x().write(f32::from_bits(rd::<u32>(p, 0)));
        self.start_pt().y().write(f32::from_bits(rd::<u32>(p, 4)));
        self.start_pt().z().write(f32::from_bits(rd::<u32>(p, 8)));
        let mut sp = [0u32; 5];
        let spp = buf(&mut sp);
        self.compute_avoid_sphere(ped, spp);
        if self.compute_route_round_sphere(ped, spp) as u8 == 0 {
            if self.flags_5c().byte(0).read() & 1 != 0 {
                let ik = G_IK_CHAIN_MAN.ptr().cast();
                if ik_is_looking(ik, ped.into()) != 0 {
                    ik_abort_look_at(ik, ped.into(), 0xFA);
                }
            }
            ped.ped_flags4().update(|f| f - PedFlags4::IGNORE_HEIGHT_CHECK_ON_GOTO_POINT_TASK);
            return GPtr::NULL;
        }
        ped.ped_flags4().update(|f| f | PedFlags4::IGNORE_HEIGHT_CHECK_ON_GOTO_POINT_TASK);
        let t = task_new(0x30);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            let r = HALF_AT_86FC78.ptr().cast::<u32>().read();
            go_to_point_ctor(t, self.move_state().read() as u32, self.ptr().byte_add(0x28), r, 0, 0)
        };
        self.dont_quit_yet_timer().start_time().write(g::<u32>(0xB7CB84).read());
        self.dont_quit_yet_timer().interval().write(0x7D0);
        self.dont_quit_yet_timer().started().write_raw(1);
        t
    }
}

#[hook]
impl TaskComplexWanderStandard {
    /// `CTaskComplexWanderStandard::ScanForStuff(CPed*)` (0x672600, `ret 4`): starts the 50 ms scan timer (+0x28/+0x2C/
    /// +0x30) when stopped; from +0x34 on, an expired timer (restart flag +0x31) restarts and tries, in order,
    /// `LookForGangMembers`, `LookForChatPartners`, `LookForSexyCars` until one succeeds.
    #[hook(addr = 0x672600, conv = thiscall, name = "CTaskComplexWanderStandard::ScanForStuff", expect = "56 8B F1 8A 46 30")]
    pub fn scan_for_stuff(self, ped: Ped) {
        let now = || g::<u32>(0xB7CB84).read();
        if self.task_timer().started().read_raw() == 0 {
            self.task_timer().start_time().write(now());
            self.task_timer().interval().write(0x32);
            self.task_timer().started().write_raw(1);
        }
        let mut t = now();
        if t < self.min_next_scan_time().read() || self.task_timer().started().read_raw() == 0 {
            return;
        }
        if self.task_timer().stopped().read_raw() != 0 {
            self.task_timer().start_time().write(t);
            self.task_timer().stopped().write_raw(0);
            t = now();
        }
        if t < (self.task_timer().interval().read() as u32).wrapping_add(self.task_timer().start_time().read()) {
            return;
        }
        self.task_timer().interval().write(0x32);
        self.task_timer().start_time().write(t);
        self.task_timer().started().write_raw(1);
        if self.look_for_gang_members(ped) == 0 && self.look_for_chat_partners(ped) == 0 {
            self.look_for_sexy_cars(ped);
        }
    }
}

/// `CTaskComplexWander::GetWanderTaskByPedType(const CPed*)` (0x673D00, cdecl): by ped type (+0x598): 6 →
/// `CTaskComplexWanderCop(4, GetRandomNumberInRange(0, 8))`, 18 → `CTaskComplexWanderMedic(4, dir, true)`, 20 →
/// `CTaskComplexWanderCriminal(4, dir, true)`, 22 → `CTaskComplexWanderProstitute(4, dir, true)`, any other →
/// `CTaskComplexWanderStandard(4, _ftol((rand() & 0xFFFF)·[0x858B14]·[0x859000]), true)` (rand at 0x673E7A). The
/// direction is drawn only after a successful allocation; null when the pool is full.
#[hook(addr = 0x673D00, conv = cdecl, name = "CTaskComplexWander::GetWanderTaskByPedType", expect = "6A FF 68 A7 59 84 00")]
pub fn wander_get_wander_task_by_ped_type(ped: Ped) -> GPtr<u8> {
    let ty = ped.ped_type().read() as u32;
    let size = match ty {
        6 => 0x50,
        18 => 0x28,
        20 => 0x38,
        22 => 0x3C,
        _ => 0x38,
    };
    let t = task_new(size);
    if t.is_null() {
        return GPtr::NULL;
    }
    match ty {
        6 => wander_cop_ctor(t, 4, gen_random_in_range(0, 8) as u32),
        18 => wander_medic_ctor(t, 4, gen_random_in_range(0, 8) as u32, 1),
        20 => wander_criminal_ctor(t, 4, gen_random_in_range(0, 8) as u32, 1),
        22 => wander_prostitute_ctor(t, 4, gen_random_in_range(0, 8) as u32, 1),
        _ => {
            let r = sa_core::orig::at_site(0x673E7A, rand) & 0xFFFF;
            let d = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(rdata::EIGHT.get()));
            wander_standard_ctor(t, 4, d as u32, 1)
        }
    }
}

#[hook]
impl TaskComplexWanderStandard {
    /// `CTaskComplexWanderStandard::LookForSexyCars(CPed*)` (0x66AFD0, `ret 4`): the first scanned vehicle (intelligence
    /// +0xE0, 16) that is not the ped's own (+0x58C), is worth > 40000 (handling +0xD8, unsigned), has +0x4C0 >
    /// [0x858B58], is closer than [0x86FCD8] ((dz² + dy²) + dx² against c·c, unrounded), ahead of the ped (dot with the
    /// matrix forward > [0x858B50]) and in sight (`GetIsLineOfSightClear`, buildings + objects) raises a stack
    /// sexy-vehicle event (0x4AF010) in the ped's event group and `SetNextMinScanTime`; true. Else false.
    #[hook(addr = 0x66AFD0, conv = thiscall, name = "CTaskComplexWanderStandard::LookForSexyCars", expect = "6A FF 68 B8 50 84 00")]
    pub fn look_for_sexy_cars(self, ped: Ped) -> u8 {
        let pos = ent_pos(ped.into());
        let intel = PedIntelligence::from(ped.intelligence().read());
        for i in 0..16isize {
            let v = GPtr::<u8>::from(intel.vehicle_scanner().entities().at(i as usize).read());
            if v.is_null() || v == ped.vehicle().read() {
                continue;
            }
            if rd::<u32>(rd::<GPtr<u8>>(v, 0x384), 0xD8) <= 0x9C40 {
                continue;
            }
            if x(rd::<f32>(v, 0x4C0)).fcom(x(rdata::FIVE_HUNDRED.get())).test_any(0x41) {
                continue;
            }
            let vp = ent_pos(v);
            let dx = x(rd::<f32>(vp, 0)).fsub_m(rd::<f32>(pos, 0));
            let dy = x(rd::<f32>(vp, 4)).fsub_m(rd::<f32>(pos, 4));
            let dz = x(rd::<f32>(vp, 8)).fsub_m(rd::<f32>(pos, 8));
            let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            let c = FIVE_AT_86FCD8.get();
            if x(c).fmul_m(c).fcom(d2).test_any(0x41) {
                continue;
            }
            let m = ped.matrix().get();
            let dot = dz.fmul_m(m.forward().z().read()).fadd(dy.fmul_m(m.forward().y().read())).fadd(dx.fmul_m(m.forward().x().read()));
            if dot.fcom(x(rdata::ZERO.get())).test_any(0x41) {
                continue;
            }
            if world_los_clear(pos, vp, 1, 0, 0, 1, 0, 0, 0) == 0 {
                continue;
            }
            let mut ev = [0u32; 6];
            let ep = buf(&mut ev);
            sexy_vehicle_ctor(ep, v);
            EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(ep.into(), 0);
            ws_set_next_min_scan_time(self.into(), ped.into());
            sexy_vehicle_dtor(ep);
            return 1;
        }
        0
    }

    /// `CTaskComplexWanderStandard::LookForGangMembers(CPed*)` (0x670100, `ret 4`): only for a ped without a group. With
    /// the wander target T (`ComputeTargetPos(ped, &T, +0x1C)`), the first scanned ped (intelligence +0x130, 16) that
    /// lies ahead ((e - T)·(pos - T) > [0x858B50], e - T stored as f32, its z kept unrounded for the dot) within
    /// [0x858FE8] (|e - T|² from the f32 copies) and leads a group with members raises a stack
    /// `CEventAcquaintancePed(e)` with vtable 0x86CAC8 and +0xE = 0x3AC in the ped's event group and
    /// `SetNextMinScanTime`; true. Else false.
    #[hook(addr = 0x670100, conv = thiscall, name = "CTaskComplexWanderStandard::LookForGangMembers", expect = "6A FF 68 A8 55 84 00")]
    pub fn look_for_gang_members(self, ped: Ped) -> u8 {
        if !GPtr::<u8>::from_addr(ped_groups_get_peds_group(ped.ptr().addr() as u32) as usize).is_null() {
            return 0;
        }
        let mut t = [0u32; 3];
        let tp = buf(&mut t);
        TaskComplexWander::from(self).compute_target_pos(ped, tp, self.ptr().byte_add(0x1C));
        let (tx, ty, tz) = (f32::from_bits(t[0]), f32::from_bits(t[1]), f32::from_bits(t[2]));
        let pos = ent_pos(ped.into());
        let intel = PedIntelligence::from(ped.intelligence().read());
        for i in 0..16isize {
            let e = GPtr::<u8>::from(intel.ped_scanner().entities().at(i as usize).read());
            if e.is_null() {
                continue;
            }
            let ax = x(rd::<f32>(pos, 0)).fsub_m(tx);
            let ay = x(rd::<f32>(pos, 4)).fsub_m(ty);
            let az = x(rd::<f32>(pos, 8)).fsub_m(tz);
            let ep = ent_pos(e);
            let bx = f32_of(x(rd::<f32>(ep, 0)).fsub_m(tx));
            let by = f32_of(x(rd::<f32>(ep, 4)).fsub_m(ty));
            let bz87 = x(rd::<f32>(ep, 8)).fsub_m(tz);
            let bz = f32_of(bz87);
            let dot = bz87.fmul(az).fadd(x(by).fmul(ay)).fadd(x(bx).fmul(ax));
            if dot.fcom(x(rdata::ZERO.get())).test_any(0x41) {
                continue;
            }
            let b2 = x(bz).fmul_m(bz).fadd(x(by).fmul_m(by)).fadd(x(bx).fmul_m(bx));
            if b2.fcom(x(rdata::TWENTY_FIVE.get())).test_parity(5) {
                continue;
            }
            let grp = GPtr::from_addr(ped_groups_get_peds_group(e.addr() as u32) as usize);
            if grp.is_null() || (membership_count_members_excluding_leader(grp.byte_add(8)) as i32) <= 0 {
                continue;
            }
            let mut ev = [0u32; 6];
            let evp = buf(&mut ev);
            acquaintance_ped_ctor(evp.addr() as u32, e.addr() as u32);
            wr::<u32>(evp, 0, 0x86CAC8);
            wr::<u16>(evp, 0xE, 0x3AC);
            EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(evp.into(), 0);
            ws_set_next_min_scan_time(self.into(), ped.into());
            wr::<u32>(evp, 0, 0x86CAC8);
            acquaintance_ped_dtor(evp.cast::<u32>());
            return 1;
        }
        0
    }
}

#[hook]
impl TaskComplexWanderCop {
    /// `CTaskComplexWanderCop::LookForCriminals(CPed*)` (0x66B300, `ret 4`): the first scanned ped (intelligence +0x130,
    /// 16) of type 7..16, or type 0x14 other than the last one chased (+0x40), whose active task has this task's type,
    /// that is closer than [0x86FCE8] ((dz² + dy²) + dx² against c·c), ahead of the cop (dot with the matrix forward >
    /// [0x858B50]) and in sight: a stack `CEventPedToChase(criminal)` goes to the cop's event group, a stack
    /// `CEventPedToFlee(cop)` to the criminal's; +0x38 = now + 30000, +0x40 = the criminal; true. Else false.
    #[hook(addr = 0x66B300, conv = thiscall, name = "CTaskComplexWanderCop::LookForCriminals", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn look_for_criminals(self, ped: Ped) -> u8 {
        let pos = ent_pos(ped.into());
        let intel = PedIntelligence::from(ped.intelligence().read());
        for i in 0..16isize {
            let e = GPtr::<u8>::from(intel.ped_scanner().entities().at(i as usize).read());
            if e.is_null() {
                continue;
            }
            let ty = rd::<i32>(e, 0x598);
            let ok = (7..=0x10).contains(&ty) || (ty == 0x14 && e != self.last_criminal_ped_looked_for().read());
            if !ok {
                continue;
            }
            let tm = rd::<GPtr<u8>>(e, 0x47C).byte_add(4);
            if tm_get_active_task(tm).is_null() {
                continue;
            }
            let a = tm_get_active_task(rd::<GPtr<u8>>(e, 0x47C).byte_add(4));
            let at = v_task_type_ws(a);
            if at != v_task_type_ws(self.into()) {
                continue;
            }
            let ep = ent_pos(e);
            let dx = x(rd::<f32>(ep, 0)).fsub_m(rd::<f32>(pos, 0));
            let dy = x(rd::<f32>(ep, 4)).fsub_m(rd::<f32>(pos, 4));
            let dz = x(rd::<f32>(ep, 8)).fsub_m(rd::<f32>(pos, 8));
            let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            let c = TEN_AT_86FCE8.get();
            if x(c).fmul_m(c).fcom(d2).test_any(0x41) {
                continue;
            }
            let m = ped.matrix().get();
            let dot = dz.fmul_m(m.forward().z().read()).fadd(dy.fmul_m(m.forward().y().read())).fadd(dx.fmul_m(m.forward().x().read()));
            if dot.fcom(x(rdata::ZERO.get())).test_any(0x41) {
                continue;
            }
            if world_los_clear(pos, ep, 1, 0, 0, 1, 0, 0, 0) == 0 {
                continue;
            }
            let mut chase = [0u32; 6];
            let mut flee = [0u32; 6];
            let (cp, fp) = (buf(&mut chase), buf(&mut flee));
            ped_to_chase_ctor(cp, e);
            EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(cp.into(), 0);
            ped_to_flee_ctor(fp, ped.into());
            EventGroup::from(rd::<GPtr<u8>>(e, 0x47C).byte_add(0x68)).add(fp.into(), 0);
            self.time_passed_since_last_looked_for_criminals().write(g::<u32>(0xB7CB84).read().wrapping_add(0x7530));
            self.last_criminal_ped_looked_for().write(e.into());
            ped_to_flee_dtor(fp);
            ped_to_chase_dtor(cp);
            return 1;
        }
        0
    }
}

#[hook]
impl TaskComplexAvoidOtherPedWhileWandering {
    /// `CTaskComplexAvoidOtherPedWhileWandering::SetUpIK(CPed*)` (0x66A850, `ret 4`): the `CTaskSimpleGoTo::SetUpIK`
    /// shape with the checks in this order: the player with pad 0 word +0x10E = 0, off screen, already looking (+0x5C
    /// bit 0), a look-at entity, secondary task 5, parent 0x395/0x3AB (two `GetTaskType` calls). Direction = detour
    /// target (+0x1C) - position, squared length > [0x85EED4], normalised, dot with the matrix forward (no null check) <
    /// [0xC18D48]; look at (t.x + 2d.x, t.y + 2d.y, (2d.z + pos.z) + [0x86FD40]) for 5 s ("0x86FEF0"); +0x5C |= 1.
    #[hook(addr = 0x66A850, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::SetUpIK", expect = "83 EC 24 53 56 57")]
    pub fn set_up_ik(self, ped: Ped) {
        let pad = pad_get_pad_ws(0);
        if ped == find_player_ped(-1) && rd::<u16>(pad, 0x10E) == 0 {
            return;
        }
        if entity_get_is_on_screen_ws(ped.into()) == 0 || self.flags_5c().byte(0).read() & 1 != 0 {
            return;
        }
        let ik = G_IK_CHAIN_MAN.ptr().cast();
        if GPtr::<u8>::addr(ik_get_look_at_entity_ws(ik, ped.into())) as u32 != 0 {
            return;
        }
        if TaskManager::from(ped.intelligence().read().byte_add(4)).get_task_secondary(5).is_some() {
            return;
        }
        let parent = self.parent().get();
        if !parent.is_null() && (v_task_type_ws(parent.into()) == 0x395 || v_task_type_ws(self.parent().read().into()) == 0x3AB) {
            return;
        }
        let mut d = [0u32; 3];
        let dp = buf(&mut d);
        vector_sub(dp, self.ptr().byte_add(0x1C), ent_pos(ped.into()));
        let m2 = X87::from_f64_exact(vector_magnitude_sqr_ws(dp.cast::<u8>()).to_f64());
        if m2.fcom(x(NINE_AT_85EED4.get())).test_any(0x41) {
            return;
        }
        vector_normalise(dp.cast::<[f32;3]>());
        let (vx, vy, vz) = (rd::<f32>(dp, 0), rd::<f32>(dp, 4), rd::<f32>(dp, 8));
        let m = ped.matrix().get();
        let dot = x(vz).fmul_m(m.forward().z().read()).fadd(x(vy).fmul_m(m.forward().y().read())).fadd(x(vx).fmul_m(m.forward().x().read()));
        if dot.fcom(x(g::<f32>(0xC18D48).read())).test_parity(5) {
            return;
        }
        let (tx, ty) = (self.target_pt().x().read(), self.target_pt().y().read());
        let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
        let pz = x(rd::<f32>(pos, 8));
        let vz2 = f32_of(x(vz).fadd(x(vz)));
        let nx = f32_of(x(vx).fadd(x(vx)).fadd_m(tx));
        let ny = f32_of(x(ty).fadd(x(vy).fadd(x(vy))));
        let nz = f32_of(x(vz2).fadd(pz).fadd_m(ZERO_POINT_61.get()));
        let mut posn = [nx.to_bits(), ny.to_bits(), nz.to_bits()];
        ik_look_at_ws(ik, GPtr::from_addr(0x86FEF0), ped.into(), GPtr::NULL, 0x1388, -1, buf(&mut posn), 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
        self.flags_5c().byte_insert(TaskComplexAvoidOtherPedWhileWanderingFlags::IS_DOING_IK);
    }

    /// `CTaskComplexAvoidOtherPedWhileWandering::ControlSubTask(CPed*)` (0x6721B0, `ret 4`; re-read from the bytes, the
    /// spec row is medium). No ped to avoid: quit the look-at (+0x5C bit 0), clear ped +0x478 bit 6, null. A pending
    /// abort (+0x5C bit 1) that the sub-task accepts (`MakeAbortable(ped, 1, null)`) → clear, null. Starts the 200 ms
    /// timer (+0x40), `SetUpIK`; a stand-still sub-task (0xCB) is kept. A ped whose intelligence +0x274 > [0x86C938]
    /// quits the IK and stands still for `GetRandomNumberInRange(0, 2000) + 500` ms. Too far apart in z (|dz| >
    /// [0x858B3C]) → quit, clear, null. With D = f32(dy² + dx²) to the other ped: the other ped's simplest active task
    /// being a go-to task once the timer +0x4C ran out, both facing the same way (forward dot >= [0x86CD98]), the
    /// ped no faster than the other (|50·v|² <= |50·v_other|² + [0x870144], z dropped) and D > [0x870140] → quit; D >
    /// [0xC18D24] (lazily set to [0x86C8C0]² + [0x858624], flag bit 0 of 0xC18D28) → quit. Else every 200 ms: a gang
    /// follower (+0x5C bit 2, task 0x4B7 with a leader) re-targets +0x1C to leader position + offset, a new detour
    /// (`ComputeDetourTarget`, none → quit) is passed to the go-to-point (`UpdatePoint(&+0x28, [0x86FC78], false)`).
    /// The original keeps D in its ped argument slot (a local here).
    #[hook(addr = 0x6721B0, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::ControlSubTask", expect = "64 A1 00 00 00 00")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let ik = G_IK_CHAIN_MAN.ptr().cast();
        let flags = self.flags_5c().byte(0).read();
        let clear = |ped: GPtr<u8>| wr::<u32>(ped, 0x478, rd::<u32>(ped, 0x478) & 0xFFFF_FFBF);
        if rd::<u32>(self.ptr(), 0xC) == 0 {
            if flags & 1 != 0 && ik_is_looking(ik, ped.into()) != 0 {
                ik_abort_look_at(ik, ped.into(), 0xFA);
            }
            clear(ped.into());
            return GPtr::NULL;
        }
        if flags & 2 != 0 && v_make_abortable_ws(self.sub_task().read().into(), ped, 1, 0) != 0 {
            clear(ped.into());
            return GPtr::NULL;
        }
        if self.timer().started().read_raw() == 0 {
            self.timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.timer().interval().write(0xC8);
            self.timer().started().write_raw(1);
        }
        self.set_up_ik(ped);
        if v_task_type_ws(self.sub_task().read().into()) == 0xCB {
            return self.sub_task().read().into();
        }
        if PedIntelligence::from(ped.intelligence().read()).another_static_counter().read() > g::<i32>(0x86C938).read() {
            self.quit_ik(ped);
            let t = task_new(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            let ms = gen_random_in_range(0, 0x7D0).wrapping_add(0x1F4);
            return stand_still_ctor_ws(t, (ms as u32) as i32, 0, 0, f32::from_bits(0x4100_0000));
        }
        let quit = |task: TaskComplexAvoidOtherPedWhileWandering, ped: GPtr<u8>| -> GPtr<u8> {
            task.quit_ik(Ped::from(ped));
            wr::<u32>(ped, 0x478, rd::<u32>(ped, 0x478) & 0xFFFF_FFBF);
            GPtr::NULL
        };
        let pm = ped.matrix().get();
        let pp = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
        let other = rd::<GPtr<u8>>(self.ptr(), 0xC);
        let op = ent_pos(other);
        let dz = x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(op, 8));
        if !X87::from_f64_exact(dz.to_f64().abs()).fcom(x(rdata::THREE.get())).test_any(0x41) {
            return quit(self, ped.into());
        }
        let op = ent_pos(other);
        let pp = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
        let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(op, 0));
        let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(op, 4));
        let d = f32_of(dy.fmul(dy).fadd(dx.fmul(dx)));
        let simplest = tm_get_simplest_active_task(rd::<GPtr<u8>>(other, 0x47C).byte_add(4));
        if !simplest.is_null()
            && task_timer_is_out_of_time_ws(self.ptr().byte_add(0x4C)) != 0
            && task_is_go_to_task(simplest) != 0
        {
            let o = rd::<GPtr<u8>>(self.ptr(), 0xC);
            let dot = X87::from_f64_exact(vector_dot_product_ws(
                ped.matrix().get().ptr().byte_add(0x10),
                rd::<GPtr<u8>>(o, 0x14).byte_add(0x10),
            ).to_f64());
            if !dot.fcom(x(ZERO_POINT_923.get())).test_any(1) {
                let mut a = [0u32; 3];
                let mut b = [0u32; 3];
                let (ap, bp) = (buf(&mut a), buf(&mut b));
                vector_mul_ws(ap, ped.ptr().byte_add(0x44), 50.0);
                vector_mul_ws(bp, o.byte_add(0x44), 50.0);
                wr::<u32>(ap, 8, 0);
                wr::<u32>(bp, 8, 0);
                let m1 = f32_of(X87::from_f64_exact(vector_magnitude_sqr_ws(bp.cast::<u8>()).to_f64()).fadd_m(QUARTER_AT_870144.get()));
                let m2 = X87::from_f64_exact(vector_magnitude_sqr_ws(ap.cast::<u8>()).to_f64());
                if !m2.fcom(x(m1)).test_parity(0x41) && !x(d).fcom(x(ONE_AT_870140.get())).test_any(0x41) {
                    return quit(self, ped.into());
                }
            }
        }
        let flag = g::<u32>(0xC18D28);
        if flag.read() & 1 == 0 {
            let c = TWO_POINT_5.get();
            let f = flag.read();
            let v = x(c).fmul_m(c);
            flag.write(f | 1);
            g::<f32>(0xC18D24).write(f32_of(v.fadd_m(rdata::ONE.get())));
        }
        if !x(d).fcom(x(g::<f32>(0xC18D24).read())).test_any(0x41) {
            return quit(self, ped.into());
        }
        if task_timer_is_out_of_time_ws(self.ptr().byte_add(0x40)) == 0 {
            return self.sub_task().read().into();
        }
        self.timer().start_time().write(g::<u32>(0xB7CB84).read());
        self.timer().interval().write(0xC8);
        self.timer().started().write_raw(1);
        if self.flags_5c().byte(0).read() & 4 != 0 {
            let t = intel_find_task_by_type_ws(ped.intelligence().read(), 0x4B7);
            if !t.is_null() {
                let leader = rd::<GPtr<u8>>(t, 0x10);
                if !leader.is_null() {
                    let mut off = [0u32; 3];
                    let mut w = [0u32; 3];
                    let offp = buf(&mut off);
                    gang_follower_calculate_offset_position(t, offp);
                    let r = vector_add_ws(buf(&mut w), ent_pos(leader), offp);
                    self.target_pt().x().write(f32::from_bits(rd::<u32>(r, 0)));
                    self.target_pt().y().write(f32::from_bits(rd::<u32>(r, 4)));
                    self.target_pt().z().write(f32::from_bits(rd::<u32>(r, 8)));
                }
            }
        }
        if self.compute_detour_target(ped) as u8 == 0 {
            return quit(self, ped.into());
        }
        let r = HALF_AT_86FC78.ptr().cast::<u32>().read();
        goto_point_update_point_ws(self.sub_task().read().into(), self.ptr().byte_add(0x28), f32::from_bits(r), 0);
        self.sub_task().read().into()
    }
}

use sa_world::world::common::entity_pos as avoid_entity_pos;

#[hook]
impl TaskComplexAvoidOtherPedWhileWandering {
    /// `CTaskComplexAvoidOtherPedWhileWandering::ComputeSphere(CColSphere& out, CPed** peds)` (0x66A320, thiscall, `ret 8`;
    /// `this` unused). x87. Over the 16 entries of `peds`: the centre is the f32 running sum of the present peds'
    /// positions times `1 / count` (register; no peds → 1/0); the radius `f32(sqrt(max) + 1.05)` where `max` starts at 0.0
    /// and becomes `f32(dy² + dx²)` of a ped (x/y from the centre, register differences) whose register value is above it.
    /// `out.Set(radius, centre, 0, 0, 0xFF)`. The original keeps each `dy² + dx²` in its own `peds` argument slot (popped by
    /// `ret 8`).
    #[hook(addr = 0x66a320, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::ComputeSphere",
           expect = "83 EC 10 53 56 57", route = "L2", hazards = "x87-transcendental,stack-residue",
           recs = "grove-walk", note = "FSQRT of the squared spread; argument slot overwritten (see doc)")]
    pub fn compute_sphere(self, out: GPtr<u8>, peds: GPtr<u8>) {
        let mut sum = [0f32; 3];
        let mut count = 0i32;
        for i in 0..16isize {
            let e = rd::<GPtr<u8>>(peds, 4 * i);
            if e.is_null() {
                continue;
            }
            count += 1;
            let p = avoid_entity_pos(e);
            for (k, s) in sum.iter_mut().enumerate() {
                *s = x(*s).fadd_m(rd::<f32>(p, 4 * k as isize)).to_f32();
            }
        }
        let inv = X87::from_i32(count).fdivr_m(ONE.get());
        let mut centre = [x(sum[0]).fmul(inv).to_f32(), x(sum[1]).fmul(inv).to_f32(), x(sum[2]).fmul(inv).to_f32()];
        let mut max = x(ZERO.get());
        for i in 0..16isize {
            let e = rd::<GPtr<u8>>(peds, 4 * i);
            if e.is_null() {
                continue;
            }
            let p = avoid_entity_pos(e);
            let dx = x(rd::<f32>(p, 0)).fsub_m(centre[0]);
            let dy = x(rd::<f32>(p, 4)).fsub_m(centre[1]);
            let d2 = dy.fmul(dy).fadd(dx.fmul(dx));
            if !d2.fcom(max).test_any(0x41) {
                max = x(d2.to_f32());
            }
        }
        let r = max.fsqrt().fadd_m(ONE_POINT_05.get()).to_f32();
        col_sphere_set(out, f32::from_bits(r.to_bits()).to_bits(), GPtr::<u8>::cast::<u32>(GPtr::from_raw(centre.as_mut_ptr()).cast()), 0, 0, 0xFF);
    }
}

use sa_core::bindings::vector_difference;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::find_ground_z_for_3d_coord as world_find_ground_z_for_3d_coord;
use sa_world::bindings::get_peds_interior_group as interior_get_peds_interior_group;
use sa_pop::bindings::path_find_these_2_nodes_are_adjacent;
use crate::views::{EventGroup, TaskManager};
use crate::views::{PedIntelligence, TaskComplexAvoidOtherPedWhileWandering, TaskComplexAvoidOtherPedWhileWanderingFlags, TaskComplexFollowNodeRoute, TaskComplexObserveTrafficLightsAndAchieveHeading, TaskComplexWalkRoundCar, TaskComplexWander, TaskComplexWanderCop, TaskComplexWanderFlags, TaskComplexWanderStandard};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::Task;
use sa_core::rdata;
orig! {
    /// `CPathFind::ComputeRoute(uint8 type, const CVector& from, const CVector& to, const CNodeAddress& hint, CNodeRoute&)`
    /// (0x452760, `ret 0x14`)
    fn path_find_compute_route(pf: GPtr<u8>, ty: u32, from: GPtr<u8>, to: GPtr<u8>, hint: GPtr<u8>, route: GPtr<u8>) = thiscall 0x452760 => unported;
    /// `CPathNode::GetNodeCoors(CVector* out)` (0x667310, `ret 4`)
    fn path_node_get_coors(node: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> = thiscall 0x667310 => unported;
    /// `InteriorManager_c::GetPedsInterior(CPed*)` (0x598620, `ret 4`)
    fn interior_get_peds_interior(m: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall 0x598620 => unported;
    /// `InteriorManager_c::GetVectorsInterior(const CVector&)` (0x5983D0, `ret 4`)
    fn interior_get_vectors_interior(m: GPtr<u8>, v: GPtr<u8>) -> GPtr<u8> = thiscall 0x5983D0 => unported;
    /// `CNodeRoute::Reverse()` (0x667900)
    fn node_route_reverse(r: GPtr<u8>) = thiscall 0x667900 => unported;
}

/// `ThePaths.m_pPathNodes[area]` (0x96F854)
const ROUTE_PATH_NODES: usize = 0x96F854;

/// The `CPathNode` of a node address (area +0 u16, index +2 u16; 0x1C bytes per node), or None for area 0xFFFF or an
/// unloaded area.
fn route_path_node(addr: u32) -> Option<GPtr<u8>> {
    let area = addr & 0xFFFF;
    if area == 0xFFFF {
        return None;
    }
    let base = GPtr::<GPtr<u8>>::from_addr(ROUTE_PATH_NODES + 4 * area as usize).read();
    if base.is_null() {
        return None;
    }
    Some(base.byte_add((addr >> 16) as isize * 0x1C))
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::ComputePathNodes(const CPed*)` (0x66EFA0, thiscall, `ret 4`). x87.
    ///
    /// The node route (+0x2C: count +0, node addresses +4) is emptied; `FindGroundZFor3DCoord(target x, y, z + 1, &found,
    /// NULL)` found → target z (+0x14) = f32(ground + 1). Unless `CanGoStraightThere(ped, ped position, target (+0xC),
    /// intelligence +0xCC)`: `ThePaths.ComputeRoute(1, ped position, target, +0x28, route)` and +0x28 = the dword at
    /// 0x8A5F44. Then with a route whose first node is loaded and flag +0x4C bit 0 clear: |ped z - target z| below the
    /// slack +0x24 → the route is dropped when `|first node - target|` (2D, `Magnitude`) is above `|target - ped|` (2D
    /// `Difference`, z zeroed) + 3 (f32 compares); else when `sqrt(dx² + dy²)` (target - first node, f32) is above
    /// `sqrt(a² + b²) + 50` (target - ped, register).
    ///
    /// Outside an interior group: for each node i, its position (+1 to z; an unloaded node keeps the previous position:
    /// uninitialised before the first) and `CanGoStraightThere(ped, node, target, intelligence +0xCC)` → the route keeps
    /// i + 1 nodes when i + 1 is at most 8, and the scan ends. In one: the first node's position (+1 z); the ped's
    /// interior and the position's interior (`GetVectorsInterior`); the ped's interior: the same one or its node (+0x3F0)
    /// adjacent to the first node → keep; else the route is recomputed from the ped to the target via that node; else the
    /// position's interior: unless adjacent, recomputed from the target to the ped and reversed.
    ///
    /// Last: +0x38 = the index of the node +0x34 in the route (0 when +0x34 is 0xFFFF or not found); a non-empty route →
    /// +0x34 = node[+0x38]. The original keeps several values in its own `ped` argument slot (popped by `ret 4`).
    #[hook(addr = 0x66efa0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::ComputePathNodes", expect = "83 EC 20 53 55",
           route = "L2", hazards = "x87-transcendental,stack-residue,uninit-locals", recs = "grove-walk",
           note = "an unloaded route node reuses the previous (initially uninitialised) position; FSQRT distances; argument slot overwritten")]
    #[allow(clippy::collapsible_if)]
    pub fn compute_path_nodes(self, ped: Ped) {
        let route = self.node_route().read();
        wr::<u32>(route, 0, 0);
        let mut found: u8 = 0;
        let gz = world_find_ground_z_for_3d_coord(
            self.target_pt().x().read(),
            self.target_pt().y().read(),
            x(self.target_pt().z().read()).fadd_m(ONE.get()).to_f32(),
            GPtr::from_raw(&raw mut found),
            GPtr::NULL,
        );
        if found != 0 {
            self.target_pt().z().write(X87::from_f64_exact(gz).fadd_m(ONE.get()).to_f32());
        }
        let target = self.ptr().byte_add(0xC);
        let max_dist = || PedIntelligence::from(ped.intelligence().read()).follow_node_threshold_distance().read().to_bits();
        let paths = THE_PATHS.ptr().cast();
        let md = max_dist();
        if self.can_go_straight_there(ped, avoid_entity_pos(ped.into()), target, md) == 0 {
            path_find_compute_route(paths, 1, avoid_entity_pos(ped.into()), target, self.ptr().byte_add(0x28), self.node_route().read());
            self.start_node().ptr().cast::<u32>().write(FORBIDDEN_NONE.get());
        }
        // [S+0x18..0x20]: the node position local (uninitialised until written)
        let mut s18 = [0f32; 3];
        let mut s24 = [0f32; 3];
        let pp = avoid_entity_pos(ped.into());
        let route = self.node_route().read();
        let not_below = x(rd::<f32>(pp, 8)).fsub_m(self.target_pt().z().read()).fabs().fcom(x(self.follow_node_threshold_height_change().read())).test_parity(5);
        let first = || route_path_node(rd::<u32>(route, 4));
        if !not_below {
            if rd::<i32>(route, 0) > 0 && self.flags_4c().byte(0).read() & 1 == 0 {
                if let Some(node) = first() {
                    path_node_get_coors(node, GPtr::from_raw(s24.as_mut_ptr()).cast());
                    s18[0] = x(self.target_pt().x().read()).fsub_m(s24[0]).to_f32();
                    s18[1] = x(self.target_pt().y().read()).fsub_m(s24[1]).to_f32();
                    s18[2] = 0.0;
                    vector_difference(GPtr::from_raw(s24.as_mut_ptr()).cast(), target, pp);
                    s24[2] = 0.0;
                    let m1 = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(GPtr::from_raw(s18.as_mut_ptr()).cast()))).to_f32();
                    let m2 = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(GPtr::from_raw(s24.as_mut_ptr()).cast())))
                        .fadd_m(THREE.get());
                    if !m2.fcom(x(m1)).test_parity(5) {
                        wr::<u32>(self.node_route().read(), 0, 0);
                    }
                }
            }
        } else if rd::<i32>(route, 0) > 0 && self.flags_4c().byte(0).read() & 1 == 0 {
            if let Some(node) = first() {
                path_node_get_coors(node, GPtr::from_raw(s24.as_mut_ptr()).cast());
                s18[0] = x(self.target_pt().x().read()).fsub_m(s24[0]).to_f32();
                s18[1] = x(self.target_pt().y().read()).fsub_m(s24[1]).to_f32();
                let a = x(self.target_pt().x().read()).fsub_m(rd::<f32>(pp, 0));
                let b = x(self.target_pt().y().read()).fsub_m(rd::<f32>(pp, 4));
                let d1 = x(s18[0]).fmul_m(s18[0]).fadd(x(s18[1]).fmul_m(s18[1])).fsqrt();
                let d2 = a.fmul(a).fadd(b.fmul(b)).fsqrt().fadd_m(FIFTY.get());
                if !d2.fcom(d1).test_parity(5) {
                    wr::<u32>(route, 0, 0);
                }
            }
        }
        let im = INTERIOR_MAN.ptr().cast();
        if interior_get_peds_interior_group(im, ped.into()).is_null() {
            let mut i = 0;
            while i < rd::<i32>(self.node_route().read(), 0) {
                let addr = rd::<u32>(self.node_route().read(), 4 + 4 * i as isize);
                if let Some(node) = route_path_node(addr) {
                    path_node_get_coors(node, GPtr::from_raw(s18.as_mut_ptr()).cast());
                }
                s18[2] = x(s18[2]).fadd_m(ONE.get()).to_f32();
                let md = max_dist();
                let ok = self.can_go_straight_there(ped, GPtr::from_raw(s18.as_mut_ptr()).cast(), target, md);
                i += 1;
                if ok != 0 {
                    if i <= 8 {
                        wr::<i32>(self.node_route().read(), 0, i);
                    }
                    break;
                }
            }
        } else {
            let route = self.node_route().read();
            let n0 = rd::<u32>(route, 4);
            if rd::<u32>(route, 0) != 0 {
                if let Some(node) = route_path_node(n0) {
                    let ped_int = interior_get_peds_interior(im, ped);
                    path_node_get_coors(node, GPtr::from_raw(s18.as_mut_ptr()).cast());
                    s18[2] = x(s18[2]).fadd_m(ONE.get()).to_f32();
                    let vec_int = interior_get_vectors_interior(im, GPtr::from_raw(s18.as_mut_ptr()).cast());
                    if !ped_int.is_null() {
                        if ped_int != vec_int
                            && path_find_these_2_nodes_are_adjacent(paths, rd::<u32>(route, 4), rd::<u32>(ped_int, 0x3F0)) == 0
                        {
                            wr::<u32>(self.node_route().read(), 0, 0);
                            path_find_compute_route(paths, 1, avoid_entity_pos(ped.into()), target, ped_int.byte_add(0x3F0), self.node_route().read());
                        }
                    } else if !vec_int.is_null()
                        && path_find_these_2_nodes_are_adjacent(paths, rd::<u32>(route, 4), rd::<u32>(vec_int, 0x3F0)) == 0
                    {
                        wr::<u32>(self.node_route().read(), 0, 0);
                        path_find_compute_route(paths, 1, target, avoid_entity_pos(ped.into()), vec_int.byte_add(0x3F0), self.node_route().read());
                        node_route_reverse(self.node_route().read());
                    }
                }
            }
        }
        let route = self.node_route().read();
        self.curr_pt_idx().write(0);
        let n = rd::<i32>(route, 0);
        if self.curr_node().area_id().read() != 0xFFFF {
            for i in 0..n.max(0) {
                let e = route.byte_add(4 + 4 * i as isize);
                if rd::<u16>(e, 0) == self.curr_node().area_id().read() && rd::<u16>(e, 2) == self.curr_node().node_id().read() {
                    self.curr_pt_idx().write(i as u32);
                    break;
                }
            }
        }
        if rd::<i32>(route, 0) > 0 {
            self.curr_node().ptr().cast::<u32>().write(rd::<u32>(route, 4 + 4 * (self.curr_pt_idx().read() as i32) as isize));
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_COMPUTE_SPHERE,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_COMPUTE_PATH_NODES,
    HOOK_FPR_GET_SUB_TASK_TYPE,
    HOOK_FPR_CREATE_TASK,
    HOOK_FPR_CREATE_FIRST_SUB_TASK,
    HOOK_FPR_CONTROL_SUB_TASK,
    HOOK_FPR_CREATE_NEXT_SUB_TASK,
    HOOK_FPR_MAKE_ABORTABLE,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_MAKE_ABORTABLE,
    HOOK_FNR_GET_SUB_TASK_TYPE,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_COMPUTE_ROUTE,
    HOOK_TASK_COMPLEX_WANDER_UPDATE_DIR,
    HOOK_TASK_COMPLEX_WANDER_UPDATE_PATH_NODES,
    HOOK_TASK_COMPLEX_WANDER_VALID_NODES,
    HOOK_TASK_COMPLEX_WANDER_COMPUTE_TARGET_POS,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_QUIT_IK,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_SET_TARGET,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_SCAN_FOR_BLOCKED_NODES,
    HOOK_TASK_COMPLEX_WANDER_SCAN_FOR_BLOCKED_NODE,
    HOOK_TASK_COMPLEX_WANDER_SCAN_FOR_BLOCKED_NODE_1,
    HOOK_TASK_COMPLEX_WANDER_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_COP_SHOULD_PURSUE_PLAYER,
    HOOK_TASK_COMPLEX_WANDER_COP_LOOK_FOR_CAR_ALARMS,
    HOOK_TASK_COMPLEX_WANDER_COP_LOOK_FOR_STOLEN_COP_CARS,
    HOOK_TASK_COMPLEX_WANDER_COP_SCAN_FOR_STUFF,
    HOOK_TASK_COMPLEX_WANDER_COP_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_COP_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_COP_CONTROL_SUB_TASK,
    HOOK_FPR_CALC_GO_TO_TASK_TYPE_PORT,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CALC_GO_TO_TASK_TYPE,
    HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CAN_GO_STRAIGHT_THERE,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_NEARBY_PEDS_IN_SPHERE,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_COMPUTE_AVOID_SPHERE,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_COMPUTE_ROUTE_ROUND_SPHERE,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_COMPUTE_DETOUR_TARGET,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_SCAN_FOR_STUFF,
    HOOK_WANDER_GET_WANDER_TASK_BY_PED_TYPE,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_LOOK_FOR_SEXY_CARS,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_LOOK_FOR_GANG_MEMBERS,
    HOOK_TASK_COMPLEX_WANDER_COP_LOOK_FOR_CRIMINALS,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_SET_UP_IK,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_CONTROL_SUB_TASK,
];
