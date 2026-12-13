//! PORT-AI-4: locomotion tasks — `CTaskSimpleStandStill`, `CTaskSimpleGoTo` / `CTaskSimpleGoToPoint`,
//! `CTaskSimpleAchieveHeading`, `CTaskComplexGoToPointAndStandStill`, `CTaskComplexTurnToFaceEntityOrCoord`.
//! Ported from the 1.0 US bytes (gta-reversed and `docs/re/specs/AI` as reading aids only).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::views::Vector;
use crate::views::TaskSimpleHoldEntity;
use sa_anim::views::PedIkFlags;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE;
use sa_core::rdata::THREE;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::ONE_AND_ONE_TENTH;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::SIXTEEN;
use sa_core::rdata::NINE_AT_85EED4;
use sa_core::rdata::ZERO_POINT_99;
use crate::globals::K_ROUTE_RADIUS;
use crate::globals::K_ROUTE_SLOW;
use sa_core::rdata::ZERO_POINT_61;
use sa_anim::manager::ANIM_ASSOC_GROUPS;

/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;
/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;

use sa_anim::bindings::assoc_group_get_animation_4ce090 as assoc_group_get_animation;
use crate::bindings::car_door_create_sub_task;
use crate::bindings::car_door_is_vehicle_in_range;
use crate::bindings::car_wait_for_door_ctor;
use sa_core::bindings::clump_get_association;
use crate::bindings::duck_control_duck_move;
use crate::bindings::go_to_point_ctor as goto_point_ctor_call;
use crate::bindings::goto_has_circled_target;
use crate::bindings::goto_quit_ik;
use crate::bindings::goto_set_up_ik;
use crate::bindings::ik_get_look_at_entity;
use sa_world::bindings::ped_set_move_state;
use sa_world::bindings::player_control_button_sprint;
use crate::bindings::stand_still_dtor;
use crate::bindings::stand_still_process_ped;
use sa_world::bindings::entity_get_is_on_screen;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_core::bindings::vector2d_normalise;
use sa_core::bindings::vector_dot_product;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::intel_get_task_duck;
use sa_world::bindings::intel_get_task_hold;
use sa_world::bindings::ped_restore_heading_rate;
use sa_world::bindings::player_set_real_move_anim;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::surface_cant_sprint_on;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::vector_ne;
use sa_world::bindings::vector_sub;
use crate::bindings::get_nearest_car_passenger_door;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_anim::bindings::ik_abort_look_at;
use sa_world::bindings::anim_blend_animation;
use sa_world::bindings::car_enter_exit_compute_passenger_index_from_car_door as compute_passenger_index_from_car_door;
use sa_world::bindings::car_enter_exit_get_position_to_open_car_door as get_position_to_open_car_door;
use sa_world::bindings::follow_point_route_ctor;
use sa_world::bindings::get_nearest_car_door;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::path_to_door_blocked;
use sa_world::bindings::pause_ctor;
use sa_world::bindings::task_turn_to_face_ctor as turn_ctor_coords;
use sa_world::bindings::turn_to_face_entity_ctor as turn_ctor_entity;
orig! {
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CPlayerPed::SetPlayerMoveBlendRatio(CVector*)` (0x60C520, `ret 4`)
    fn player_set_move_blend_ratio(p: GPtr<u8>, v: GPtr<u8>) = thiscall 0x60C520 => unported;
    /// `CPed` vtable +0x5C (`SetMoveAnim`, no stack arguments)
    fn v_ped_set_move_anim(p: GPtr<u8>) = thiscall vslot 0x5C => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: u32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CTaskSimpleCarGoToPointNearDoorUntilDoorNotInUse` constructor (0x646D70, `ret 0x10`)
    fn car_go_near_door_ctor(t: GPtr<u8>, veh: u32, door: u32, pos: GPtr<u8>, ms: u32) -> GPtr<u8> = thiscall 0x646D70 => unported;
    impl EventScanner {
        /// `CEventScanner::ScanForEventsNow(const CPed&, bool)` (0x6053D0, `ret 8`)
        pub fn scan_for_events_now(self, ped: Ped, dont_scan_cars: u32) = thiscall 0x6053D0 => unported;
    }
    impl TaskComplexGoToCarDoorAndStandStill {
    }
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as ent_pos;

use sa_world::world::garage_update::now as time_ms;
use sa_core::field::gx as gf;

use sa_math::fpu::fabs;
use crate::views::TaskManager;
use crate::views::{EventScanner, TaskComplexGoToCarDoorAndStandStill, TaskComplexGoToPointAndStandStill, TaskComplexGoToPointAndStandStillFlags, TaskComplexTurnToFaceEntityOrCoord, TaskSimpleAchieveHeading, TaskSimpleAchieveHeadingFlags, TaskSimpleGoTo, TaskSimpleGoToFlags, TaskSimpleGoToPoint, TaskSimpleGoToPointFlags, TaskSimpleStandStill};
use sa_world::views::{Ped, PedFlags3};
use sa_core::view::View;
use sa_core::rdata;

fn ped_intel(ped: Ped) -> GPtr<u8> {
    ped.intelligence().read()
}

use sa_anim::ik::ik_chain_man as ik;

/// The inlined `QuitIK` body: bit 0x10 of +0x1C set and the ped is looking → abort the look-at (250 ms).
fn quit_ik_inline(this: GPtr<u8>, ped: Ped) {
    if rd::<u8>(this, 0x1C) & 0x10 != 0 && ik_is_looking(ik(), ped.into()) != 0 {
        ik_abort_look_at(ik(), ped.into(), 0xFA);
    }
}

// ---- CTaskSimpleStandStill ------------------------------------------------------------------------------

#[hook]
impl TaskSimpleStandStill {
    /// `CTaskSimpleStandStill::CTaskSimpleStandStill(int32 time, bool looped, bool keepAnim, float delta)` (0x62F310,
    /// `ret 0x10`): `CTaskSimple` base, vtable 0x86DD2C, +8 = time, timer +0xC/+0x10 = 0 and its flags +0x14/+0x15
    /// clear, +0x18/+0x19 = the bools, +0x1C = delta.
    #[hook(addr = 0x62F310, conv = thiscall, name = "CTaskSimpleStandStill::Constructor", expect = "56 8B F1 E8 78 B0 FE FF")]
    pub fn constructor(self, time: u32, looped: u8, keep: u8, delta: u32) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.time().write(time as i32);
        self.vtable().write(0x86DD2C);
        self.timer().start_time().write(0);
        self.timer().interval().write(0);
        self.timer().started().write_raw(0);
        self.timer().stopped().write_raw(0);
        self.blend_data().write(f32::from_bits(delta));
        self.looped().write_raw(looped);
        self.use_anim_idle_stance().write_raw(keep);
        self.into()
    }
}

/// Ducking (ped +0x46C bit 0x4000000) with a duck task: `ControlDuckMove(0, 0)` on a second `GetTaskDuck(0)`;
/// returns false when the ped is not ducking or has no duck task.
fn stand_still_duck(ped: Ped) -> bool {
    if ped.ped_flags().read().bits() & 0x0400_0000 == 0 || intel_get_task_duck(ped_intel(ped), 0).is_null() {
        return false;
    }
    let d = intel_get_task_duck(ped_intel(ped), 0);
    duck_control_duck_move(d, 0.0, 0.0);
    true
}

#[hook]
impl TaskSimpleStandStill {
    /// `CTaskSimpleStandStill::ProcessPed(CPed*)` (0x62F370, `ret 4`; the timer start continues through the island
    /// 0x403793, which loads `CTimer::m_snTimeInMilliseconds` through `[0x42B7D3] ^ [0x156074C]` = 0xB7CB84). First
    /// call with time >= 0 (signed): timer = (now, time), started; unless ped +0x46C bit 0x100: `SetMoveState(1)`, ped
    /// +0x538 = 1, duck move or `BlendAnimation(clump, group, 3, delta)`, and +0x14 of ped +0x480 = 0. Every call:
    /// duck move or `SetMoveState(1)`; a kept anim (+0x19) whose association 3 has blend amount > [0x862CD0] returns
    /// AL = 1; an unlooped (+0x18) started timer returns EAX = 1 once expired (restart flag +0x15 resets the start).
    #[hook(addr = 0x62F370, conv = thiscall, name = "CTaskSimpleStandStill::ProcessPed", expect = "83 EC 08 56 8B 74 24 10")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.timer().started().read_raw() == 0 && self.time().read() >= 0 {
            let t = self.time().read() as u32;
            self.timer().start_time().write(time_ms());
            self.timer().interval().write(t as i32);
            self.timer().started().write_raw(1);
            if ped.ped_flags().read().bits() & 0x100 == 0 {
                ped_set_move_state(ped.into(), 1);
                let ducking = ped.ped_flags().read().bits() & 0x0400_0000 != 0;
                ped.swimming_move_state().write(1);
                let ducked = ducking && {
                    if intel_get_task_duck(ped_intel(ped), 0).is_null() {
                        false
                    } else {
                        let d = intel_get_task_duck(ped_intel(ped), 0);
                        duck_control_duck_move(d, 0.0, 0.0);
                        true
                    }
                };
                if !ducked {
                    anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, self.blend_data().read());
                }
                let pd = ped.player_data().read();
                if !pd.is_null() {
                    wr::<u32>(pd, 0x14, 0);
                }
            }
        }
        if !stand_still_duck(ped) {
            ped_set_move_state(ped.into(), 1);
        }
        if self.use_anim_idle_stance().read_raw() != 0 {
            let a = clump_get_association(ped.rw_object().read(), 3);
            if !a.is_null() && !x(rd::<f32>(a, 0x18)).fcom(X87::from_f32(ZERO_POINT_99.get())).test_any(0x41) {
                return 1;
            }
        }
        if self.looped().read_raw() == 0 && self.timer().started().read_raw() != 0 {
            if self.timer().stopped().read_raw() != 0 {
                self.timer().start_time().write(time_ms());
                self.timer().stopped().write_raw(0);
            }
            let end = (self.timer().interval().read() as u32).wrapping_add(self.timer().start_time().read());
            if time_ms() >= end {
                return 1;
            }
        }
        0
    }
}

// ---- CTaskSimpleGoTo / CTaskSimpleGoToPoint -------------------------------------------------------------

#[hook]
impl TaskSimpleGoTo {
    /// `CTaskSimpleGoTo::HasCircledTarget(CPed*)` (0x667A10, `ret 4`): copies the ped position; unless ped +0x478 bit
    /// 0x40 it requires |z - target z (+0x14)| < [0x858CA0]. Sets quadrant bits of +0x1C: 1 (x < tx) or 2 (x > tx),
    /// 4 (y < ty) or 8 (y > ty); true when all four were seen.
    #[hook(addr = 0x667A10, conv = thiscall, name = "CTaskSimpleGoTo::HasCircledTarget", expect = "8B 54 24 04 8B 42 14")]
    pub fn has_circled_target(self, ped: Ped) -> u8 {
        let p = ent_pos(ped.into());
        let (px, py, pz) = (rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8));
        if ped.ped_flags4().byte(0).read() & 0x40 == 0 {
            let dz = fabs(x(pz).fsub_m(self.target_point().z().read()));
            if dz.fcom(gf(0x858CA0)).test_parity(5) {
                return 0;
            }
        }
        let c = x(px).fcom(x(self.target_point().x().read()));
        if !c.test_parity(5) {
            self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() | 1));
        } else if !x(px).fcom(x(self.target_point().x().read())).test_any(0x41) {
            self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() | 2));
        }
        let c = x(py).fcom(x(self.target_point().y().read()));
        if !c.test_parity(5) {
            self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() | 4));
        } else if !x(py).fcom(x(self.target_point().y().read())).test_any(0x41) {
            self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() | 8));
        }
        (self.go_to_flags().read().bits() & 0xF == 0xF) as u8
    }
}

/// The parent-task test of the two walk look-ats: the task's parent (+4) is 0x395 or 0x3AB (two `GetTaskType` calls).
fn ik_parent_blocks(this: GPtr<u8>) -> bool {
    let parent = rd::<GPtr<u8>>(this, 4);
    !parent.is_null() && (v_get_task_type(parent) == 0x395 || v_get_task_type(rd::<GPtr<u8>>(this, 4)) == 0x3AB)
}

/// The look-at tail of 0x667AD0 and 0x66AB40: the direction `target - pos` must have squared length > [0x85EED4];
/// normalised, its dot with the matrix forward (+0x10, no null check) must be < [0xC18D48]. Look-at point: target +
/// 2·dir, z = (2·dir.z + pos.z) + [0x86FD40] (2·dir.z stored as f32 first); `LookAt(purpose, ped, null, 5000, -1,
/// point, 0, 0.25, 500, 3, 0)`. False when a test fails (nothing done).
fn look_at_walk_direction(ped: Ped, target: GPtr<u8>, purpose: usize) -> bool {
    let mut d = [0u32; 3];
    let dp = buf(&mut d);
    vector_sub(dp, target, ent_pos(ped.into()));
    let m2 = X87::from_f64_exact(vector_magnitude_sqr(dp.cast::<u8>()).to_f64());
    if m2.fcom(X87::from_f32(NINE_AT_85EED4.get())).test_any(0x41) {
        return false;
    }
    vector_normalise(dp.cast::<[f32;3]>());
    let (vx, vy, vz) = (rd::<f32>(dp, 0), rd::<f32>(dp, 4), rd::<f32>(dp, 8));
    let m = ped.matrix().get();
    let dot = x(vz)
        .fmul_m(m.forward().z().read())
        .fadd(x(vy).fmul_m(m.forward().y().read()))
        .fadd(x(vx).fmul_m(m.forward().x().read()));
    if dot.fcom(gf(0xC18D48)).test_parity(5) {
        return false;
    }
    let (tx, ty) = (rd::<f32>(target, 0), rd::<f32>(target, 4));
    let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    let pz = x(rd::<f32>(pos, 8));
    let vz2 = f32_of(x(vz).fadd(x(vz)));
    let nx = f32_of(x(vx).fadd(x(vx)).fadd_m(tx));
    let ny = f32_of(x(ty).fadd(x(vy).fadd(x(vy))));
    let nz = f32_of(x(vz2).fadd(pz).fadd_m(ZERO_POINT_61.get()));
    let mut posn = [nx.to_bits(), ny.to_bits(), nz.to_bits()];
    ik_look_at(ik(), GPtr::from_addr(purpose), ped.into(), GPtr::NULL, 0x1388, -1, buf(&mut posn), 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
    true
}

#[hook]
impl TaskSimpleGoTo {
    /// `CTaskSimpleGoTo::SetUpIK(CPed*)` (0x667AD0, `ret 4`): a look-at in the walking direction for an on-screen ped
    /// that has no IK yet (+0x1C bit 0x10), no look-at entity, no secondary task 5, is not the player with pad word
    /// +0x10E = 0 and whose parent task (+4) is neither 0x395 nor 0x3AB, then `look_at_walk_direction` to the target
    /// (+0xC, purpose 0x86FD44); +0x1C |= 0x10 when it looked.
    #[hook(addr = 0x667AD0, conv = thiscall, name = "CTaskSimpleGoTo::SetUpIK", expect = "83 EC 24 55 56 57 6A 00")]
    pub fn set_up_ik(self, ped: Ped) {
        let pad = pad_get_pad(0);
        if entity_get_is_on_screen(ped.into()) == 0 || self.go_to_flags().read().bits() & 0x10 != 0 {
            return;
        }
        if GPtr::<u8>::addr(ik_get_look_at_entity(ik(), ped.into())) as u32 != 0 {
            return;
        }
        if TaskManager::from(ped_intel(ped).byte_add(4)).get_task_secondary(5).is_some() {
            return;
        }
        if ped == find_player_ped(-1) && rd::<u16>(pad, 0x10E) == 0 {
            return;
        }
        if ik_parent_blocks(self.into()) || !look_at_walk_direction(ped, self.ptr().byte_add(0xC), 0x86FD44) {
            return;
        }
        self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() | 0x10));
    }
}

/// The avoid-entity task's look-at (0x66AB40, `ret 4`; vtable 0x86FF00 "TaskAvoidEntity", unnamed in the catalogue,
/// called by its ControlSubTask 0x66ADE0): the twin of `CTaskSimpleGoTo::SetUpIK` with its tests in this order: not the
/// player with pad word +0x10E = 0, on screen, no look-at yet (+0x50 bit 0), no look-at entity, no secondary task 5,
/// the parent (+4) neither 0x395 nor 0x3AB; then `look_at_walk_direction` to +0x20 (purpose 0x86FF2C) and +0x50 |= 1.
#[hook(addr = 0x66AB40, conv = thiscall, name = "FUN_0066ab40", expect = "83 EC 24 53 56 57 6A 00",
       route = "L2", hazards = "heap-writes")]
pub fn avoid_entity_set_up_ik(this: GPtr<u8>, ped: Ped) {
    let pad = pad_get_pad(0);
    if ped == find_player_ped(-1) && rd::<u16>(pad, 0x10E) == 0 {
        return;
    }
    if entity_get_is_on_screen(ped.into()) == 0 || rd::<u8>(this, 0x50) & 1 != 0 {
        return;
    }
    if GPtr::<u8>::addr(ik_get_look_at_entity(ik(), ped.into())) as u32 != 0 {
        return;
    }
    if TaskManager::from(ped_intel(ped).byte_add(4)).get_task_secondary(5).is_some() {
        return;
    }
    if ik_parent_blocks(this) || !look_at_walk_direction(ped, this.byte_add(0x20), 0x86FF2C) {
        return;
    }
    wr::<u8>(this, 0x50, rd::<u8>(this, 0x50) | 1);
}

#[hook]
impl TaskSimpleGoTo {
    /// `CTaskSimpleGoTo::QuitIK(CPed*)` (0x667CA0, `ret 4`; continues through the island 0x40586C, which loads ECX =
    /// `g_ikChainMan`): with +0x1C bit 0x10 and the ped looking, `AbortLookAt(ped, 250)`.
    #[hook(addr = 0x667CA0, conv = thiscall, name = "CTaskSimpleGoTo::QuitIK", expect = "F6 41 1C 10 74 25")]
    pub fn quit_ik(self, ped: Ped) {
        quit_ik_inline(self.into(), ped);
    }
}

#[hook]
impl TaskSimpleGoToPoint {
    /// `CTaskSimpleGoToPoint::UpdatePoint(const CVector& target, float radius, bool force)` (0x645700, `ret 0xC`):
    /// unless forced, keeps the task when the target compares equal (`FUN_00509760`) and the radius is the same
    /// (an unordered radius compare updates); otherwise copies target and radius and sets +0x1C = (+0x1C & 0xF0) |
    /// 0x20 (the quadrant bits and the IK bit cleared, "new target" set).
    #[hook(addr = 0x645700, conv = thiscall, name = "CTaskSimpleGoToPoint::UpdatePoint", expect = "8A 44 24 0C 84 C0")]
    pub fn update_point(self, target: GPtr<u8>, radius: f32, force: u8) {
        let vector = Vector::from(target);
        if force == 0
            && vector_ne(self.ptr().byte_add(0xC), target) == 0
            && !x(self.radius().read()).fcom(x(radius)).test_parity(0x44)
        {
            return;
        }
        self.target_point().x().write(f32::from_bits(vector.x().bits().read()));
        self.target_point().y().write(f32::from_bits(vector.y().bits().read()));
        self.target_point().z().write(f32::from_bits(vector.z().bits().read()));
        let b = self.go_to_flags().read().bits();
        self.radius().write(radius);
        self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain((b & 0xF0) | 0x20));
    }

    /// `CTaskSimpleGoToPoint::CTaskSimpleGoToPoint(int32 moveState, const CVector& target, float radius, bool
    /// mustOverShoot, bool stopExactly)` (0x667CD0, `ret 0x14`): `CTaskSimple` base, vtable 0x86FD1C (`CTaskSimpleGoTo`)
    /// then 0x86FD50; +8 = move state, +0xC = target, +0x18 = radius, +0x1C &= 0xC0, +0x20 = (+0x20 & 0xE0) |
    /// (stopExactly & 1) << 3 | (mustOverShoot & 1).
    #[hook(addr = 0x667CD0, conv = thiscall, name = "CTaskSimpleGoToPoint::Constructor", expect = "56 8B F1 E8 B8 26 FB FF")]
    pub fn constructor(self, state: u32, target: GPtr<u8>, radius: u32, over: u8, exact: u8) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.move_state().write(state as i32);
        self.vtable().write(0x86FD1C);
        self.target_point().x().write(f32::from_bits(rd::<u32>(target, 0)));
        self.target_point().y().write(f32::from_bits(rd::<u32>(target, 4)));
        self.target_point().z().write(f32::from_bits(rd::<u32>(target, 8)));
        let b1c = self.go_to_flags().read().bits();
        let b20 = self.go_to_point_flags().read().bits();
        self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(b1c & 0xC0));
        self.radius().write(f32::from_bits(radius));
        self.vtable().write(0x86FD50);
        self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(((exact & 1) << 3) | (b20 & 0xE0) | (over & 1)));
        self.into()
    }

    /// `CTaskSimpleGoToPoint::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x667D60, `ret 0xC`): quits the IK
    /// (inlined `QuitIK`); priority 1 (immediate) → true; priority 2 → a stack `CTaskSimpleStandStill(0, false, false,
    /// 8.0)` runs `ProcessPed` once and is destroyed, true; otherwise +0x20 |= 2 (quit at the next point), false.
    #[hook(addr = 0x667D60, conv = thiscall, name = "CTaskSimpleGoToPoint::MakeAbortable", expect = "64 A1 00 00 00 00")]
    pub fn make_abortable(self, ped: Ped, prio: i32, _ev: GPtr<u8>) -> u8 {
        quit_ik_inline(self.into(), ped);
        match prio {
            1 => 1,
            2 => {
                let mut s = [0u32; 8];
                let sp = buf(&mut s);
                stand_still_ctor(sp, 0, 0, 0, f32::from_bits(0x4100_0000));
                stand_still_process_ped(sp, ped.into());
                stand_still_dtor(sp);
                1
            }
            _ => {
                self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(self.go_to_point_flags().read().bits() | 2));
                0
            }
        }
    }

    /// The player's move control in `CTaskSimpleGoToPoint::ProcessPed` (0x66D885..0x66D9D6, the non-duck branch for a
    /// player ped): sprint (state 7) when the weapon (+0x718 slot) allows it, no held object, the ped data +0x84 byte
    /// is 0, the surface (+0xBA) allows sprinting, walk/run anims (1, 2) of the ped's group differ and
    /// `ControlButtonSprint(0)` >= [0x858624]; otherwise a sprinting ped (+0x534 == 7) goes back to run (6). Then the
    /// blend ratio from the target (+0x20 bit 1) or none, and `SetRealMoveAnim`.
    fn goto_point_player_move(self, ped: Ped) {
        let pad = pad_get_pad(0);
        if rd::<u16>(pad, 0x10E) != 0 {
            player_set_move_blend_ratio(ped.into(), GPtr::NULL);
            player_set_real_move_anim(ped.into());
            return;
        }
        let slot = ped.active_weapon_slot().read() as i32;
        let wt = rd::<u32>(ped.ptr(), (slot * 0x1C + 0x5A0) as isize);
        let wi = weapon_info_get(wt as i32, 1);
        let mut sprint = false;
        let mut check = (rd::<u32>(wi, 0x18) >> 9) & 1 == 0;
        if check && !intel_get_task_hold(ped_intel(ped), 0).is_null() {
            let h = intel_get_task_hold(ped_intel(ped), 0);
            if !GPtr::<u8>::from(TaskSimpleHoldEntity::from(h).anim_blend_association().read()).is_null() {
                check = false;
            }
        }
        if check {
            let grp = ANIM_ASSOC_GROUPS.get().byte_add((ped.anim_group().read().wrapping_mul(20)) as i32 as isize);
            let pd = ped.player_data().read();
            if rd::<u8>(pd, 0x84) == 0
                && surface_cant_sprint_on(GPtr::from_addr(0xB79538), ped.contact_surface().read() as u32) == 0
            {
                let a1 = rd::<u32>(assoc_group_get_animation(grp, 1), 0x10);
                let a2 = rd::<u32>(assoc_group_get_animation(grp, 2), 0x10);
                if a1 != a2 {
                    let s = X87::from_f64_exact(player_control_button_sprint(ped.into(), 0));
                    if !s.fcom(X87::from_f32(ONE.get())).test_any(1) {
                        ped_set_move_state(ped.into(), 7);
                        sprint = true;
                    }
                }
            }
        }
        if !sprint && (ped.move_state().read() as u32) == 7 {
            ped_set_move_state(ped.into(), 6);
        }
        if self.go_to_point_flags().read().bits() & 1 != 0 {
            player_set_move_blend_ratio(ped.into(), self.ptr().byte_add(0xC));
        } else {
            player_set_move_blend_ratio(ped.into(), GPtr::NULL);
        }
        player_set_real_move_anim(ped.into());
    }

    /// The common tail of `CTaskSimpleGoToPoint::ProcessPed` (0x66DB16): a pending new target (+0x1C bit 0x20) quits
    /// the IK and clears the bit; `SetUpIK`; +0x20 bit 0x10 cleared; false.
    fn goto_point_tail(self, ped: Ped) -> u8 {
        let b = self.go_to_flags().read().bits();
        if b & 0x20 != 0 {
            if b & 0x10 != 0 && ik_is_looking(ik(), ped.into()) != 0 {
                ik_abort_look_at(ik(), ped.into(), 0xFA);
            }
            self.go_to_flags().write(TaskSimpleGoToFlags::from_bits_retain(self.go_to_flags().read().bits() & 0xDF));
        }
        goto_set_up_ik(self.into(), ped.into());
        self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(self.go_to_point_flags().read().bits() & 0xEF));
        0
    }

    /// `CTaskSimpleGoToPoint::ProcessPed(CPed*)` (0x66D710, `ret 4`). Ped +0x528 |= 8. Circled the target (and +0x20
    /// bit 0x10 clear) → +0x20 |= 4, quit IK, true. Pending scans (ped +0x474 bit 8 / bit 7) run
    /// `ScanForEventsNow(ped, false/true)` and skip the movement. Otherwise: the 2D direction to the target (unrounded
    /// copy kept for the dot products), |dz|, squared 2D distance; move control (duck move with y = -[0x858F14] or
    /// -[0x858F34] for state 4; `SetMoveState(+8)` then the player's sprint / blend ratio, or the ped's `SetMoveAnim`);
    /// arrival when the squared distance < radius² (and |dz| < [0x858CA0] unless ped +0x478 bit 0x40, and for
    /// +0x20 bit 8 only after passing the point); a predicted overshoot at the next step (dot <= [0x858B50]) ends the
    /// task unless bit 8; +0x20 bit 2 (abort requested) quits without setting bit 4; else the heading +0x55C =
    /// `LimitRadianAngle(GetRadianAngleBetweenPoints(dir, 0, 0))`. The original keeps the position pointer and then a
    /// flag byte in its own argument slot (Rust locals here).
    #[hook(addr = 0x66D710, conv = thiscall, name = "CTaskSimpleGoToPoint::ProcessPed", expect = "83 EC 28 53 56 8B 74 24 34")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        ped.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
        if goto_has_circled_target(self.into(), ped.into()) != 0 {
            let f = self.go_to_point_flags().read().bits();
            if f & 0x10 == 0 {
                self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(f | 4));
                quit_ik_inline(self.into(), ped);
                return 1;
            }
        }
        let fl = ped.ped_flags3().read().bits();
        if fl & 8 != 0 {
            EventScanner::from(ped_intel(ped).byte_add(0x18C)).scan_for_events_now(ped, 0);
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() & 0xFFFF_FFF7));
            return self.goto_point_tail(ped);
        }
        if fl & 0x80 != 0 {
            EventScanner::from(ped_intel(ped).byte_add(0x18C)).scan_for_events_now(ped, 1);
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() & 0xFFFF_FF7F));
            return self.goto_point_tail(ped);
        }
        let pos = ent_pos(ped.into());
        let tgt = self.ptr().byte_add(0xC);
        let dx = f32_of(x(rd::<f32>(tgt, 0)).fsub_m(rd::<f32>(pos, 0)));
        let dy = f32_of(x(rd::<f32>(tgt, 4)).fsub_m(rd::<f32>(pos, 4)));
        let mut dir = [dx.to_bits(), dy.to_bits()];
        let dz = f32_of(fabs(x(rd::<f32>(pos, 8)).fsub_m(rd::<f32>(tgt, 8))));
        let d2 = f32_of(x(dy).fmul_m(dy).fadd(x(dx).fmul_m(dx)));
        let dirp = buf(&mut dir);
        vector2d_normalise(dirp);
        if !intel_get_task_duck(ped_intel(ped), 0).is_null() {
            let c = if (self.move_state().read() as u32) == 4 { X87::from_f32(THREE_QUARTERS.get()) } else { X87::from_f32(ONE_AND_ONE_TENTH.get()) };
            let my = f32_of(c.fchs());
            let d = intel_get_task_duck(ped_intel(ped), 0);
            duck_control_duck_move(d, 0.0, my);
        } else {
            ped_set_move_state(ped.into(), (self.move_state().read() as u32) as i32);
            if ped_is_player(ped.into()) != 0 {
                self.goto_point_player_move(ped);
            } else {
                v_ped_set_move_anim(ped.into());
            }
        }
        let r = x(self.radius().read());
        let inside = !x(d2).fcom(r.fmul(r)).test_parity(5);
        // dot of the step since the last position with the unrounded direction: < [0x858B50] = moving away
        let ldx = x(rd::<f32>(tgt, 0)).fsub_m(self.last_ped_pos().x().read());
        let ldy = x(rd::<f32>(tgt, 4)).fsub_m(self.last_ped_pos().y().read());
        let dot = x(dy).fmul(ldy).fadd(ldx.fmul_m(dx));
        let passed = !dot.fcom(X87::from_f32(ZERO.get())).test_parity(5);
        self.last_ped_pos().x().write(f32::from_bits(rd::<u32>(pos, 0)));
        self.last_ped_pos().y().write(f32::from_bits(rd::<u32>(pos, 4)));
        self.last_ped_pos().z().write(f32::from_bits(rd::<u32>(pos, 8)));
        if inside {
            let cl = self.go_to_point_flags().read().bits();
            if cl & 0x10 == 0
                && (ped.ped_flags4().byte(0).read() & 0x40 != 0 || !x(dz).fcom(gf(0x858CA0)).test_parity(5))
                && (cl & 8 == 0 || passed)
            {
                self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(cl | 4));
                goto_quit_ik(self.into(), ped.into());
                return 1;
            }
        }
        let cl = self.go_to_point_flags().read().bits();
        if cl & 8 == 0 {
            let ts = gf(TIME_STEP);
            let nx = f32_of(ts.fmul_m(ped.move_speed().x().read()).fadd_m(rd::<f32>(pos, 0)));
            let ny = gf(TIME_STEP).fmul_m(ped.move_speed().y().read()).fadd_m(rd::<f32>(pos, 4));
            let ex = x(rd::<f32>(tgt, 0)).fsub_m(nx);
            let ey = x(rd::<f32>(tgt, 4)).fsub(ny);
            let dot2 = x(dy).fmul(ey).fadd(ex.fmul_m(dx));
            if !dot2.fcom(X87::from_f32(ZERO.get())).test_parity(0x41) && cl & 0x10 == 0 {
                self.go_to_point_flags().write(TaskSimpleGoToPointFlags::from_bits_retain(cl | 4));
                goto_quit_ik(self.into(), ped.into());
                return 1;
            }
        }
        if cl & 2 != 0 {
            // abort requested: quit without setting bit 4
            goto_quit_ik(self.into(), ped.into());
            return 1;
        }
        let a = general_get_radian_angle_between_points(f32::from_bits(dir[0]), f32::from_bits(dir[1]), 0.0, 0.0).to_f64();
        let a = f32_of(X87::from_f64_exact(a));
        let h = general_limit_radian_angle(a);
        ped.aiming_rotation().write(f32_of(X87::from_f64_exact(h)));
        self.goto_point_tail(ped)
    }
}

// ---- CTaskSimpleAchieveHeading --------------------------------------------------------------------------

#[hook]
impl TaskSimpleAchieveHeading {
    /// `CTaskSimpleAchieveHeading::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x667EB0, `ret 0xC`): quits
    /// the look-at (+0x14 bit 0); priority 2: ped wanted heading +0x55C = current +0x558, `RestoreHeadingRate`, true;
    /// otherwise tolerance +0x10 = 2π (the task finishes next time), +0x55C = +0x558, false.
    #[hook(addr = 0x667EB0, conv = thiscall, name = "CTaskSimpleAchieveHeading::MakeAbortable", expect = "56 8B 74 24 08 57")]
    pub fn make_abortable(self, ped: Ped, prio: i32, _ev: GPtr<u8>) -> u8 {
        if self.flags_14().byte(0).read() & 1 != 0 && ik_is_looking(ik(), ped.into()) != 0 {
            ik_abort_look_at(ik(), ped.into(), 0xFA);
        }
        if prio == 2 {
            ped.aiming_rotation().write(f32_of(x(ped.current_rotation().read())));
            ped_restore_heading_rate(ped.into());
            return 1;
        }
        self.heading_tolerance_rad().write(f32::from_bits(0x40C9_0FDB));
        ped.aiming_rotation().write(f32_of(x(ped.current_rotation().read())));
        0
    }

    /// `CTaskSimpleAchieveHeading::SetUpIK(CPed*)` (0x667F20, `ret 4`): unless the ped is the player with pad word
    /// +0x10E = 0, off screen, already looking (+0x14 bit 0), has a look-at entity or secondary task 5, or the parent
    /// is 0x395/0x3AB: look at (pos.x + 2·fsin(h), pos.y + 2·fcos(h), pos.z + [0x86FD40]) for 5 s; +0x14 |= 1.
    #[hook(addr = 0x667F20, conv = thiscall, name = "CTaskSimpleAchieveHeading::SetUpIK", expect = "83 EC 18 53 56 57")]
    pub fn set_up_ik(self, ped: Ped) {
        let pad = pad_get_pad(0);
        if ped == find_player_ped(-1) && rd::<u16>(pad, 0x10E) == 0 {
            return;
        }
        if entity_get_is_on_screen(ped.into()) == 0 || self.flags_14().byte(0).read() & 1 != 0 {
            return;
        }
        if GPtr::<u8>::addr(ik_get_look_at_entity(ik(), ped.into())) as u32 != 0 || TaskManager::from(ped_intel(ped).byte_add(4)).get_task_secondary(5).is_some() {
            return;
        }
        let parent = self.parent().get();
        if !parent.is_null()
            && (v_get_task_type(parent.into()) == 0x395 || v_get_task_type(self.parent().read().into()) == 0x3AB)
        {
            return;
        }
        let pos = ent_pos(ped.into());
        let px = f32_of(x(self.desired_heading_rad().read()).fsin().fdouble().fadd_m(rd::<f32>(pos, 0)));
        let py = f32_of(x(self.desired_heading_rad().read()).fcos().fdouble().fadd_m(rd::<f32>(pos, 4)));
        let pz = f32_of(x(rd::<f32>(pos, 8)).fadd_m(ZERO_POINT_61.get()));
        let mut posn = [px.to_bits(), py.to_bits(), pz.to_bits()];
        ik_look_at(ik(), GPtr::from_addr(0x86FD98), ped.into(), GPtr::NULL, 0x1388, -1, buf(&mut posn), 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
        self.flags_14().byte_insert(TaskSimpleAchieveHeadingFlags::IS_DOING_IK);
    }

    /// `CTaskSimpleAchieveHeading::ProcessPed(CPed*)` (0x668060, `ret 4`): done at once for ped +0x46C bit 0x100.
    /// Otherwise `RestoreHeadingRate`, heading rate +0x560 *= +0xC, `SetMoveState(1)`, the ped's `SetMoveAnim`, wanted
    /// heading +0x55C = +8; when |LimitRadianAngle(|h - current|)| < tolerance +0x10: +0x55C = current, restore the
    /// rate, quit the look-at, true; else `SetUpIK`, false.
    #[hook(addr = 0x668060, conv = thiscall, name = "CTaskSimpleAchieveHeading::ProcessPed", expect = "56 8B 74 24 08")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            return 1;
        }
        ped_restore_heading_rate(ped.into());
        ped.heading_change_rate().write(f32_of(x(self.heading_change_rate().read()).fmul_m(ped.heading_change_rate().read())));
        ped_set_move_state(ped.into(), 1);
        v_ped_set_move_anim(ped.into());
        ped.aiming_rotation().write(self.desired_heading_rad().read());
        let d = f32_of(fabs(x(self.desired_heading_rad().read()).fsub_m(ped.current_rotation().read())));
        let a = fabs(X87::from_f64_exact(general_limit_radian_angle(d)));
        if a.fcom(x(self.heading_tolerance_rad().read())).test_parity(5) {
            self.set_up_ik(ped);
            return 0;
        }
        ped.aiming_rotation().write(ped.current_rotation().read());
        ped_restore_heading_rate(ped.into());
        if self.flags_14().byte(0).read() & 1 != 0 && ik_is_looking(ik(), ped.into()) != 0 {
            ik_abort_look_at(ik(), ped.into(), 0xFA);
        }
        1
    }
}

// ---- CTaskComplexGoToPointAndStandStill -----------------------------------------------------------------

#[hook]
impl TaskComplexGoToPointAndStandStill {
    /// `CTaskComplexGoToPointAndStandStill::GoToPoint(const CVector& target, float radius, float moveStateRadius, bool
    /// force)` (0x46FE60, `ret 0x10`): unless forced, keeps the task when target, radius and move-state radius are
    /// unchanged; the radius test compares +0x1C with itself (only a NaN differs), as the bytes do. Otherwise copies
    /// them and sets +0x24 bit 2 (new target).
    #[hook(addr = 0x46FE60, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::GoToPoint", expect = "8A 44 24 10 84 C0")]
    pub fn go_to_point(self, target: GPtr<u8>, radius: u32, ms_radius: u32, force: u8) {
        let vector = Vector::from(target);
        if force == 0 {
            let ne = |a: X87, b: X87| a.fcom(b).test_parity(0x44);
            let same = !ne(x(self.target_point().x().read()), x(vector.x().read()))
                && !ne(x(self.target_point().y().read()), x(vector.y().read()))
                && !ne(x(self.target_point().z().read()), x(vector.z().read()))
                && !ne(x(self.radius().read()), x(self.radius().read()))
                && !ne(x(self.move_state_radius().read()), x(f32::from_bits(ms_radius)));
            if same {
                return;
            }
        }
        self.target_point().x().write(f32::from_bits(vector.x().bits().read()));
        self.target_point().y().write(f32::from_bits(vector.y().bits().read()));
        self.target_point().z().write(f32::from_bits(vector.z().bits().read()));
        self.radius().write(f32::from_bits(radius));
        let b = self.flags_24().byte(0).read();
        self.move_state_radius().write(f32::from_bits(ms_radius));
        self.flags_24().byte(0).write(b | 4);
    }

    /// `CTaskComplexGoToPointAndStandStill::CTaskComplexGoToPointAndStandStill(int32 moveState, const CVector& target,
    /// float radius, float moveStateRadius, bool mustOverShoot, bool stopExactly)` (0x668120, `ret 0x18`): `CTaskComplex`
    /// base, vtable 0x86FDA8, +0xC = move state, +0x24 = (+0x24 & 0xE4) | bools; the target is compared with the
    /// uninitialised pool contents (radius against itself) before it is copied (+0x24 |= 4); with bit 1 (stop
    /// exactly) bit 0 is cleared and the radius raised to [0x858624] (move state > 4) or [0x858B8C] (fld/fstp), the
    /// move-state radius set to 0.
    #[hook(addr = 0x668120, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::Constructor", expect = "53 55 56 57 8B F1")]
    pub fn constructor(self, state: i32, target: GPtr<u8>, radius: u32, ms_radius: u32, over: u8, exact: u8) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        let b = self.flags_24().byte(0).read();
        let mut bl = ((exact & 1) << 1) | (b & 0xE4) | (over & 1);
        self.vtable().write(0x86FDA8);
        self.move_state().write(state);
        self.flags_24().byte(0).write(bl);
        let update = vector_ne(self.ptr().byte_add(0x10), target) != 0
            || x(self.radius().read()).fcom(x(self.radius().read())).test_parity(0x44)
            || x(self.move_state_radius().read()).fcom(x(f32::from_bits(ms_radius))).test_parity(0x44);
        if update {
            self.target_point().x().write(f32::from_bits(rd::<u32>(target, 0)));
            self.target_point().y().write(f32::from_bits(rd::<u32>(target, 4)));
            bl |= 4;
            self.target_point().z().write(f32::from_bits(rd::<u32>(target, 8)));
            self.radius().write(f32::from_bits(radius));
            self.move_state_radius().write(f32::from_bits(ms_radius));
            self.flags_24().byte(0).write(bl);
        }
        let al = self.flags_24().byte(0).read();
        if al & 2 != 0 {
            self.flags_24().byte(0).write(al & 0xFE);
            let c = if state > 4 { 0x858624 } else { 0x858B8C };
            if !gf(c).fcom(x(self.radius().read())).test_any(0x41) {
                self.radius().write(f32_of(gf(c)));
                self.move_state_radius().write(f32::from_bits(0));
            } else {
                let r = self.radius().read();
                self.move_state_radius().write(f32::from_bits(0));
                self.radius().write(f32_of(x(r)));
            }
        }
        self.into()
    }

    /// `CTaskComplexGoToPointAndStandStill::CreateSubTask(int32 type, CPed*)` (0x6682D0, `ret 8`; returns the task in
    /// EAX and EDX). 0xCA: `CTaskSimplePause(1)`; 0xCB: stand still — after an arrival with stop-exactly (+0x24 bit 1)
    /// from a go-to-point sub-task (0x384) a `CTaskSimpleStandStill(2000, false, true, delta)` whose blend delta is 8
    /// for a slow ped (+0x4DC < [0x858C58]), 16 when the target is not ahead (dot <= [0x858C58]) or the computed
    /// [0x858B40] / ((dot / (speed·[0x858B8C]) - [0x858624])·step) exceeds [0x8599D0]; else `CTaskSimpleStandStill(1,
    /// false, false, 8)`; 0x2C0: `CTaskComplexLeaveCar(ped +0x58C, 0, 0, true, false)`; 0x384: `CTaskSimpleGoToPoint(
    /// state, target, radius, false, +0x24 bit 0)`, +0x20 |= 0x10 for bit 3 (also through a null task, as the
    /// original), and `SelectMoveState` for states 6 (1e8) / 7 (10); anything else null. The matrix forward vector is
    /// used without a null check; the dot and the delta live in the original's ped argument slot (Rust locals).
    #[hook(addr = 0x6682D0, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::CreateSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> {
        match ty {
            0xCA => {
                let t = task_new(0x18);
                if t.is_null() { GPtr::NULL } else { pause_ctor(t, 1) }
            }
            0xCB => {
                let sub = self.sub_task().get();
                if self.flags_24().byte(0).read() & 2 != 0 && !sub.is_null() && v_get_task_type(sub.into()) == 0x384 {
                    let m = ped.matrix().get();
                    let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
                    let fwd = m.ptr().byte_add(0x10);
                    let mut d = [0u32; 3];
                    let dp = vector_sub(buf(&mut d), self.ptr().byte_add(0x10), pos);
                    let dot = f32_of(X87::from_f64_exact(vector_dot_product(dp, fwd).to_f64()));
                    let delta: f32 = if !x(ped.anim_moving_shift_local().y().read()).fcom(X87::from_f32(ONE_HUNDREDTH.get())).test_parity(5) {
                        8.0
                    } else if x(dot).fcom(X87::from_f32(ONE_HUNDREDTH.get())).test_any(0x41) {
                        16.0
                    } else {
                        let t = x(ped.anim_moving_shift_local().y().read())
                            .fmul_m(rdata::HALF.get())
                            .fdivr_m(dot)
                            .fsub_m(rdata::ONE.get())
                            .fmul_m(g::<f32>(TIME_STEP).read())
                            .fdivr_m(rdata::FIFTY.get());
                        if t.fcom(X87::from_f32(SIXTEEN.get())).test_any(0x41) { f32_of(t) } else { 16.0 }
                    };
                    let t = task_new(0x20);
                    if t.is_null() {
                        return GPtr::NULL;
                    }
                    stand_still_ctor(t, 0x7D0, 0, 1, f32::from_bits(delta.to_bits()))
                } else {
                    let t = task_new(0x20);
                    if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 1, 0, 0, f32::from_bits(0x4100_0000)) }
                }
            }
            0x2C0 => {
                let t = task_new(0x34);
                if t.is_null() { GPtr::NULL } else { leave_car_ctor(t, GPtr::<u8>::from(ped.vehicle().read()), 0, 0, 1, 0) }
            }
            0x384 => {
                let t = task_new(0x30);
                let t = if t.is_null() {
                    GPtr::NULL
                } else {
                    let r = self.radius().read().to_bits();
                    let b = (self.flags_24().byte(0).read() & 1) as u32;
                    goto_point_ctor_call(t, self.move_state().read() as u32, self.ptr().byte_add(0x10), r, 0, b as u8)
                };
                if self.flags_24().byte(0).read() & 8 != 0 {
                    wr::<u8>(t, 0x20, rd::<u8>(t, 0x20) | 0x10);
                }
                match self.move_state().read() as u32 {
                    6 => self.select_move_state(t, ped, self.move_state_radius().read(), f32::from_bits(0x4CBE_BC20)),
                    7 => self.select_move_state(t, ped, self.move_state_radius().read(), f32::from_bits(0x4120_0000)),
                    _ => {}
                }
                t
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexGoToPointAndStandStill::ControlSubTask(CPed*)` (0x668570, `ret 4`): a new target (+0x24 bit 2)
    /// asks the sub-task to abort (`MakeAbortable(ped, 1, null)`) and restarts with `CreateFirstSubTask`; a running
    /// go-to-point (0x384) in state 6/7 gets `SelectMoveState`; else the current sub-task.
    #[hook(addr = 0x668570, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::ControlSubTask", expect = "56 8B F1 8A 46 24")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get();
        if self.flags_24().byte(0).read() & 4 != 0 {
            if v_make_abortable(sub.into(), ped, 1, 0) != 0 {
                return v_create_first_sub_task(self.into(), ped);
            }
            return self.sub_task().read().into();
        }
        if v_get_task_type(sub.into()) == 0x384 {
            let st = self.move_state().read() as u32;
            let s = self.sub_task().get();
            match st {
                6 => self.select_move_state(s.into(), ped, self.move_state_radius().read(), f32::from_bits(0x4CBE_BC20)),
                7 => self.select_move_state(s.into(), ped, self.move_state_radius().read(), f32::from_bits(0x4120_0000)),
                _ => {}
            }
        }
        self.sub_task().read().into()
    }

    /// `CTaskComplexGoToPointAndStandStill::CreateNextSubTask(CPed*)` (0x66DBA0, `ret 4`): after a stand still (0xCB)
    /// → `CreateSubTask(0x516)` (finished: null); after leaving a car (0x2C0) → 0x516 when ped +0x46C bit 0x100, else
    /// go to the point (0x384); after the go-to-point → +0x24 bit 4 = its +0x20 bit 2 (arrived), then stand still
    /// (0xCB); anything else null.
    #[hook(addr = 0x66DBA0, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::CreateNextSubTask", expect = "56 8B F1 8B 4E 08")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        match v_get_task_type(self.sub_task().read().into()) {
            0xCB => self.create_sub_task(0x516, ped),
            0x2C0 => {
                if ped.ped_flags().read().bits() & 0x100 != 0 {
                    self.create_sub_task(0x516, ped)
                } else {
                    self.create_sub_task(0x384, ped)
                }
            }
            0x384 => {
                let dl = rd::<u8>(self.sub_task().get().ptr(), 0x20);
                let al = self.flags_24().byte(0).read();
                self.flags_24().byte(0).write(al ^ (((dl << 2) ^ al) & 0x10));
                self.create_sub_task(0xCB, ped)
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexGoToPointAndStandStill::CreateFirstSubTask(CPed*)` (0x66DC40, `ret 4`): clears the new-target bit
    /// (+0x24 bit 2); leave the car first (0x2C0) for a ped in a vehicle (+0x46C bit 0x100), else go to the point.
    #[hook(addr = 0x66DC40, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::CreateFirstSubTask", expect = "80 61 24 FB 8B 44 24 04")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        self.flags_24().byte_remove(TaskComplexGoToPointAndStandStillFlags::NEW_TARGET);
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            self.create_sub_task(0x2C0, ped)
        } else {
            self.create_sub_task(0x384, ped)
        }
    }
}

// ---- CTaskComplexTurnToFaceEntityOrCoord ----------------------------------------------------------------

#[hook]
impl TaskComplexTurnToFaceEntityOrCoord {
    /// `CTaskComplexTurnToFaceEntityOrCoord::Constructor-Coords` (0x66B890, `ret 0xC`; despite the catalogue name the
    /// entity constructor: `(CEntity*, float changeRate, float tolerance)`; the SEH handler push continues through
    /// the island 0x40823F): `CTaskComplex` base, vtable 0x86FF94, +0xC = entity (reference registered), +0x10 = 1,
    /// +0x20 = rate, +0x24 = tolerance.
    #[hook(addr = 0x66B890, conv = thiscall, name = "CTaskComplexTurnToFaceEntityOrCoord::Constructor-Coords", expect = "6A FF E9 A8 C9 D9 FF")]
    pub fn constructor_coords(self, e: GPtr<u8>, rate: u32, tol: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.vtable().write(0x86FF94);
        self.entity_to_face().write(e.into());
        self.face_entity().write_raw(1);
        if !e.is_null() {
            entity_register_reference(e.into(), self.ptr().byte_add(0xC));
        }
        self.max_heading().write(f32::from_bits(tol));
        self.change_rate_mult().write(f32::from_bits(rate));
        self.into()
    }

    /// `CTaskComplexTurnToFaceEntityOrCoord::ComputeTargetHeading(CPed*)` (0x66B9D0, `ret 4`, ST0): the target (the
    /// entity's position when +0x10, else +0x14) minus the ped position, each component stored as f32, normalised;
    /// `GetRadianAngleBetweenPoints(d.x, d.y, 0, 0)`.
    #[hook(addr = 0x66B9D0, conv = thiscall, name = "CTaskComplexTurnToFaceEntityOrCoord::ComputeTargetHeading", expect = "8A 41 10 83 EC 18")]
    pub fn compute_target_heading(self, ped: Ped) -> X87 {
        let t = if self.face_entity().read_raw() != 0 { ent_pos(self.entity_to_face().read().into()) } else { self.ptr().byte_add(0x14) };
        let tv = [rd::<f32>(t, 0), rd::<f32>(t, 4), rd::<f32>(t, 8)];
        let p = ent_pos(ped.into());
        let mut d = [
            f32_of(x(tv[0]).fsub_m(rd::<f32>(p, 0))).to_bits(),
            f32_of(x(tv[1]).fsub_m(rd::<f32>(p, 4))).to_bits(),
            f32_of(x(tv[2]).fsub_m(rd::<f32>(p, 8))).to_bits(),
        ];
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut d)));
        X87::from_f64_exact(general_get_radian_angle_between_points(f32::from_bits(d[0]), f32::from_bits(d[1]), 0.0, 0.0).to_f64())
    }

    /// `CTaskComplexTurnToFaceEntityOrCoord::Clone()` (0x66D250): a pool copy through the entity constructor (+0x10)
    /// or the coords constructor (0x66B910, `&+0x14`), with +0x20/+0x24; null when the pool is full.
    #[hook(addr = 0x66D250, conv = thiscall, name = "CTaskComplexTurnToFaceEntityOrCoord::Clone", expect = "6A FF 68 96 54 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let ent = self.face_entity().read_raw() != 0;
        let t = task_new(0x28);
        if t.is_null() {
            return GPtr::NULL;
        }
        if ent {
            turn_ctor_entity(t, GPtr::<u8>::from(self.entity_to_face().read()), self.change_rate_mult().read().to_bits(), self.max_heading().read().to_bits())
        } else {
            turn_ctor_coords(t, self.ptr().byte_add(0x14), self.change_rate_mult().read().to_bits(), self.max_heading().read().to_bits())
        }
    }

    /// `CTaskComplexTurnToFaceEntityOrCoord::CreateFirstSubTask(CPed*)` (0x670850, `ret 4`): null for an entity task
    /// whose entity is gone; else the inlined `CTaskSimpleAchieveHeading(f32(ComputeTargetHeading), rate +0x20,
    /// tolerance +0x24)` (pool slot 0x18: +0x14 bit 0 cleared, vtable 0x86FD74).
    #[hook(addr = 0x670850, conv = thiscall, name = "CTaskComplexTurnToFaceEntityOrCoord::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.face_entity().read_raw() != 0 && !self.entity_to_face().is_some() {
            return GPtr::NULL;
        }
        let h = f32_of(self.compute_target_heading(ped));
        let t = task_new(0x18);
        if t.is_null() {
            return GPtr::NULL;
        }
        let tol = self.max_heading().read().to_bits();
        let rate = self.change_rate_mult().read().to_bits();
        task_simple_ctor(t);
        wr::<u8>(t, 0x14, rd::<u8>(t, 0x14) & 0xFE);
        wr::<f32>(t, 8, h);
        wr::<u32>(t, 0, 0x86FD74);
        wr::<u32>(t, 0xC, rate);
        wr::<u32>(t, 0x10, tol);
        t
    }

    /// `CTaskComplexTurnToFaceEntityOrCoord::ControlSubTask(CPed*)` (0x670920, `ret 4`): for an entity task, the heading
    /// to the entity (or the ped's current heading +0x558 when the entity is gone) and the rate/tolerance are written
    /// into the achieve-heading sub-task when any of them changed (exact compares); the current sub-task either way.
    #[hook(addr = 0x670920, conv = thiscall, name = "CTaskComplexTurnToFaceEntityOrCoord::ControlSubTask", expect = "51 56 8B F1 8A 46 10")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.face_entity().read_raw() == 0 {
            return self.sub_task().read().into();
        }
        let h = if self.entity_to_face().is_some() {
            self.compute_target_heading(ped)
        } else {
            x(ped.current_rotation().read())
        };
        let tol = self.max_heading().read().to_bits();
        let rate = self.change_rate_mult().read().to_bits();
        let s = self.sub_task().get();
        let ne = |a: X87, b: f32| a.fcom(x(b)).test_parity(0x44);
        if ne(h, rd::<f32>(s.ptr(), 8))
            || ne(x(rd::<f32>(s.ptr(), 0xC)), f32::from_bits(rate))
            || ne(x(rd::<f32>(s.ptr(), 0x10)), f32::from_bits(tol))
        {
            wr::<f32>(s.ptr(), 8, f32_of(h));
            wr::<u32>(s.ptr(), 0xC, rate);
            wr::<u32>(s.ptr(), 0x10, tol);
        }
        self.sub_task().read().into()
    }
}

// ---- CTaskComplexGoToCarDoorAndStandStill ---------------------------------------------------------------

/// `CTaskComplexGoToCarDoorAndStandStill::CreateSubTask(int32 type, CPed*)` (0x64A5F0, `ret 8`; the entry is
/// `nop; jmp` into the island 0x40A1DB, which loads the SEH head and jumps back). 0xCA: `CTaskSimplePause(1)`;
/// 0xCB: `CTaskSimpleStandStill(1, false, false, 8)`; 0x32A: `CTaskSimpleCarWaitForDoorNotToBeInUse(vehicle +0xC,
/// door +0x34, 0)`; 0x33C: ped +0x474 |= 8, `CTaskSimpleCarGoToPointNearDoorUntilDoorNotInUse(+0xC, +0x34, &+0x38,
/// state +0x10)`; 0x384: ped +0x474 |= 8, `CTaskSimpleGoToPoint(+0x10, &+0x38, radius +0x18, true, false)`; 0x389:
/// `CTaskComplexFollowPointRoute(+0x10, route +0x4C, 0, [0x86FC98], [0x86FC9C], 0, 0, 0)`; anything else null.
/// Not hookable: the protection reads the patched entry bytes (`adc ebx, [0x64A5F2]` at 0x15630B8; sa-hook INF-20,
/// keycells and patch_refs tests).
#[sa_core::native(addr = 0x64A5F0, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::CreateSubTask")]
pub fn car_door_create_sub_task_port(this: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> {
    let task_complex_go_to_car_door_and_stand_still = TaskComplexGoToCarDoorAndStandStill::from(this);
    let alloc = |n: u32| task_new(n);
    match ty {
        0xCA => {
            let t = alloc(0x18);
            if t.is_null() { GPtr::NULL } else { pause_ctor(t, 1) }
        }
        0xCB => {
            let t = alloc(0x20);
            if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 1, 0, 0, f32::from_bits(0x4100_0000)) }
        }
        0x32A => {
            let t = alloc(0x14);
            if t.is_null() { GPtr::NULL } else { car_wait_for_door_ctor(t, GPtr::<u8>::from(task_complex_go_to_car_door_and_stand_still.vehicle().read()), task_complex_go_to_car_door_and_stand_still.target_door().read() as u32, 0) }
        }
        0x33C => {
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() | 8));
            let t = alloc(0x10);
            if t.is_null() {
                return GPtr::NULL;
            }
            let ms = task_complex_go_to_car_door_and_stand_still.move_state().read() as u32;
            car_go_near_door_ctor(t, task_complex_go_to_car_door_and_stand_still.vehicle().bits().read(), task_complex_go_to_car_door_and_stand_still.target_door().read() as u32, this.byte_add(0x38), ms)
        }
        0x384 => {
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() | 8));
            let t = alloc(0x30);
            if t.is_null() {
                return GPtr::NULL;
            }
            let r = task_complex_go_to_car_door_and_stand_still.target_radius().bits().read();
            goto_point_ctor_call(t, task_complex_go_to_car_door_and_stand_still.move_state().read() as u32, this.byte_add(0x38), r, 1, 0)
        }
        0x389 => {
            let t = alloc(0x3C);
            if t.is_null() {
                return GPtr::NULL;
            }
            let (k2, k1) = (K_ROUTE_SLOW.get(), K_ROUTE_RADIUS.get());
            let route = task_complex_go_to_car_door_and_stand_still.route_to_door().bits().read();
            follow_point_route_ctor(t, task_complex_go_to_car_door_and_stand_still.move_state().read() as u32, GPtr::from_addr(route as usize), 0, k1, k2, 0, 0, 0)
        }
        _ => GPtr::NULL,
    }
}

#[hook]
impl TaskComplexGoToCarDoorAndStandStill {
    /// `CTaskComplexGoToCarDoorAndStandStill::CreateNextSubTask(CPed*)` (0x64D2B0, `ret 4`): after waiting for the
    /// door (0x32A) restart (`CreateFirstSubTask`); after standing still (0xCB) finish (0x516 = null); after a pause
    /// (0xCA) finish, marking arrival (+0x49) when +0x48 and the 2D distance to the target (+0x38) < [0x858B8C];
    /// after going near the door (0x33C) wait for it (0x32A); after the go-to-point (0x384) finish, marking arrival
    /// when it arrived (+0x20 bit 2) within [0x858B3C] in z; after the point route (0x389) the target becomes
    /// `GetPositionToOpenCarDoor(vehicle, door)` and a go-to-point follows; anything else null.
    #[hook(addr = 0x64D2B0, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::CreateNextSubTask", expect = "83 EC 18 56 8B F1")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        match v_get_task_type(self.sub_task().read().into()) {
            0x32A => v_create_first_sub_task(self.into(), ped),
            0xCB => car_door_create_sub_task(self.into(), 0x516, ped.into()),
            0xCA => {
                if self.trying_to_enter_in_water().read_raw() != 0 {
                    let mut d = [0u32; 3];
                    let dp = vector_sub(buf(&mut d), self.ptr().byte_add(0x38), ent_pos(ped.into()));
                    let (dy, dx) = (x(rd::<f32>(dp, 4)), x(rd::<f32>(dp, 0)));
                    let dist = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
                    if !dist.fcom(X87::from_f32(HALF.get())).test_parity(5) {
                        self.achieved_target_door().write_raw(1);
                    }
                }
                car_door_create_sub_task(self.into(), 0x516, ped.into())
            }
            0x33C => car_door_create_sub_task(self.into(), 0x32A, ped.into()),
            0x384 => {
                let pos = ent_pos(ped.into());
                let s = self.sub_task().get();
                if rd::<u8>(s.ptr(), 0x20) & 4 != 0
                    && !fabs(x(rd::<f32>(s.ptr(), 0x14)).fsub_m(rd::<f32>(pos, 8))).fcom(X87::from_f32(THREE.get())).test_parity(5)
                {
                    self.achieved_target_door().write_raw(1);
                }
                car_door_create_sub_task(self.into(), 0x516, ped.into())
            }
            0x389 => {
                let mut o = [0u32; 3];
                let r = get_position_to_open_car_door(buf(&mut o), GPtr::<u8>::from(self.vehicle().read()), (self.target_door().read() as u32) as i32);
                self.target_pt().x().write(f32::from_bits(rd::<u32>(r, 0)));
                self.target_pt().y().write(f32::from_bits(rd::<u32>(r, 4)));
                self.target_pt().z().write(f32::from_bits(rd::<u32>(r, 8)));
                car_door_create_sub_task(self.into(), 0x384, ped.into())
            }
            _ => GPtr::NULL,
        }
    }

    /// Start timer of the door search (+0x28 = now, +0x2C = +0x24, started).
    fn car_door_start_timer(self) {
        let t = self.max_seek_time().read() as u32;
        self.seek_timer().start_time().write(g::<u32>(TIME_MS).read());
        self.seek_timer().interval().write(t as i32);
        self.seek_timer().started().write_raw(1);
    }

    /// The target (+0x38) = `GetPositionToOpenCarDoor(vehicle, door)`.
    fn car_door_set_target(self, veh: u32, door: u32) {
        let mut o = [0u32; 3];
        let r = get_position_to_open_car_door(buf(&mut o), GPtr::from_addr(veh as usize), door as i32);
        self.target_pt().x().write(f32::from_bits(rd::<u32>(r, 0)));
        self.target_pt().y().write(f32::from_bits(rd::<u32>(r, 4)));
        self.target_pt().z().write(f32::from_bits(rd::<u32>(r, 8)));
    }

    /// A blocked path to the target door computes a route (0x389), else `open` follows.
    fn car_door_route_or(self, ped: Ped, open: u32) -> GPtr<u8> {
        if path_to_door_blocked(ped.into(), GPtr::<u8>::from(self.vehicle().read()), self.ptr().byte_add(0x38)) != 0 {
            self.compute_route_to_door(ped.into());
            car_door_create_sub_task(self.into(), 0x389, ped.into())
        } else {
            car_door_create_sub_task(self.into(), open, ped.into())
        }
    }

    /// `CTaskComplexGoToCarDoorAndStandStill::CreateFirstSubTask(CPed*)` (0x64D440, `ret 4`): out of range → stand still
    /// (0xCB); +0x48 → pause (0xCA). A driver (+0x14) goes to the given door (+0x44, target from
    /// `GetPositionToOpenCarDoor`) or the nearest door (`GetNearestCarDoor`, none → 0xCB; starts the timer). A
    /// passenger: the nearest passenger door (flags 1,1,1: timer, go to the point) or else (1,0,1: wait near the door,
    /// 0x33C; none → 0xCB), or the given door unless its occupant has +0x46C bit 0x20000000 (→ 0xCB; else target,
    /// timer). A path blocked by the vehicle's collision model computes a route (0x389) instead of going straight
    /// (0x384). `IsVehicleInRange` keeps ECX (`preserve`), so the 0xCB call uses this task.
    #[hook(addr = 0x64D440, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::CreateFirstSubTask", expect = "83 EC 0C 55 56 57")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if car_door_is_vehicle_in_range(self.into(), ped.into()) == 0 {
            return car_door_create_sub_task(self.into(), 0xCB, ped.into());
        }
        if self.trying_to_enter_in_water().read_raw() != 0 {
            return car_door_create_sub_task(self.into(), 0xCA, ped.into());
        }
        let door = self.target_seat().read() as u32;
        if self.is_driver().read_raw() != 0 {
            if door != 0 {
                self.target_door().write(door as i32);
                self.car_door_set_target(self.vehicle().bits().read(), door);
            } else {
                if get_nearest_car_door(ped.into(), GPtr::<u8>::from(self.vehicle().read()), self.ptr().byte_add(0x38), self.ptr().byte_add(0x34)) == 0 {
                    return car_door_create_sub_task(self.into(), 0xCB, ped.into());
                }
                self.car_door_start_timer();
            }
            return self.car_door_route_or(ped, 0x384);
        }
        if door == 0 {
            let (pos, dp) = (self.ptr().byte_add(0x38), self.ptr().byte_add(0x34));
            if get_nearest_car_passenger_door(ped.into(), GPtr::<u8>::from(self.vehicle().read()), pos, dp, 1, 1, 1) != 0 {
                self.car_door_start_timer();
                return self.car_door_route_or(ped, 0x384);
            }
            if get_nearest_car_passenger_door(ped.into(), GPtr::<u8>::from(self.vehicle().read()), pos, dp, 1, 0, 1) == 0 {
                return car_door_create_sub_task(self.into(), 0xCB, ped.into());
            }
            return self.car_door_route_or(ped, 0x33C);
        }
        let idx = compute_passenger_index_from_car_door(GPtr::<u8>::from(self.vehicle().read()), door as i32);
        let veh = self.vehicle().get();
        let occ = rd::<GPtr<u8>>(veh.ptr(), (idx.wrapping_mul(4) + 0x464) as isize);
        if !occ.is_null() && rd::<u32>(occ, 0x46C) & 0x2000_0000 != 0 {
            return car_door_create_sub_task(self.into(), 0xCB, ped.into());
        }
        let d = self.target_seat().read() as u32;
        self.target_door().write(d as i32);
        self.car_door_set_target(veh.ptr().addr() as u32, d);
        self.car_door_start_timer();
        self.car_door_route_or(ped, 0x384)
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_STAND_STILL_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_STAND_STILL_PROCESS_PED,
    HOOK_TASK_SIMPLE_GO_TO_HAS_CIRCLED_TARGET,
    HOOK_TASK_SIMPLE_GO_TO_SET_UP_IK,
    HOOK_AVOID_ENTITY_SET_UP_IK,
    HOOK_TASK_SIMPLE_GO_TO_QUIT_IK,
    HOOK_TASK_SIMPLE_GO_TO_POINT_UPDATE_POINT,
    HOOK_TASK_SIMPLE_GO_TO_POINT_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_GO_TO_POINT_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_GO_TO_POINT_PROCESS_PED,
    HOOK_TASK_SIMPLE_ACHIEVE_HEADING_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_ACHIEVE_HEADING_SET_UP_IK,
    HOOK_TASK_SIMPLE_ACHIEVE_HEADING_PROCESS_PED,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_GO_TO_POINT,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_TURN_TO_FACE_ENTITY_OR_COORD_CONSTRUCTOR_COORDS,
    HOOK_TASK_COMPLEX_TURN_TO_FACE_ENTITY_OR_COORD_COMPUTE_TARGET_HEADING,
    HOOK_TASK_COMPLEX_TURN_TO_FACE_ENTITY_OR_COORD_CLONE_TASK,
    HOOK_TASK_COMPLEX_TURN_TO_FACE_ENTITY_OR_COORD_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_TURN_TO_FACE_ENTITY_OR_COORD_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_CAR_DOOR_AND_STAND_STILL_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_CAR_DOOR_AND_STAND_STILL_CREATE_FIRST_SUB_TASK,
];
