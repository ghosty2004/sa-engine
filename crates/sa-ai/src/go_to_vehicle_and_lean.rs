//! `CTaskGoToVehicleAndLean::CreateNextSubTask` (0x664590) and `CTaskLeanOnVehicle::ProcessPed` (0x6648C0): an
//! ambient ped walks to a parked car and leans on it (Grove Street; reached on the native walk after the
//! frame-limiter toggle shifted the timing). Ported from the 1.0 US bytes; gta-reversed has no bodies for them
//! (`gr-unreversed`).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::anim_set_delete_callback as assoc_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback;
use sa_core::bindings::clump_get_association;
use crate::bindings::go_to_vehicle_and_lean_do_tidy_up;
use sa_world::bindings::ped_set_move_state;
use crate::bindings::task_timer_is_out_of_time;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_world::bindings::achieve_heading_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::task_new;
use crate::views::TaskGoToVehicleAndLean;
use sa_core::view::View;
use crate::views::TaskLeanOnVehicle;
use sa_anim::views::AnimBlendAssociation;
use sa_world::views::Ped;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, eAbortPriority, const CEvent*)` (vtable slot 0x18)
    fn task_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskLeanOnVehicle(CEntity* vehicle, int32 leanAnimDuration, uint8)` (0x660F90)
    fn lean_on_vehicle_ctor(t: GPtr<u8>, veh: GPtr<u8>, duration: u32, a: u32) -> GPtr<u8> = thiscall 0x660F90 => unported;
}

/// `CDefaultAnimCallback::DefaultAnimCB` (0x4D1390)
const DEFAULT_ANIM_CB: u32 = 0x4D_1390;
/// `CTaskLeanOnVehicle::FinishAnimCB` (0x661160)
const LEAN_FINISH_ANIM_CB: u32 = 0x66_1160;
/// lean animations (group 0x34): start, loop, finish
const ANIM_LEAN_IN: i32 = 0x12F;
const ANIM_LEAN_LOOP: i32 = 0x130;
const ANIM_LEAN_OUT: i32 = 0x131;
/// 1000.0, 4.0, 3.0, -8.0
const F_1000: u32 = 0x447A_0000;
const F_4: u32 = 0x4080_0000;
const F_3: u32 = 0x4040_0000;
const F_MINUS_8: u32 = 0xC100_0000;

#[hook]
impl TaskGoToVehicleAndLean {
    /// `CTaskGoToVehicleAndLean::CreateNextSubTask(CPed* ped)` (0x664590, thiscall, `ret 4`, SEH frame). Fields: +8 the
    /// sub-task, +0xC the vehicle, +0x10 the lean duration, +0x14 "lean" flag, +0x15 "on the left side" flag.
    /// - no vehicle: the sub-task (if any) `MakeAbortable(ped, ABORT_PRIORITY_IMMEDIATE, NULL)`; NULL.
    /// - sub-task 0x387 (the go-to-car-door step): the vehicle matrix's right vector (+0x14 → +0, +4, +8), negated (x87
    ///   `fchs`, stored as floats) unless +0x15; `heading = GetRadianAngleBetweenPoints(x, y, 0, 0)` (stored as a float),
    ///   `LimitRadianAngle(heading)` with its result discarded, `new CTaskSimpleAchieveHeading(heading, [0x86FC7C],
    ///   [0x86FC80])` (0x18 bytes).
    /// - sub-task 0x386 or 0xCB: with +0x14 `new CTaskLeanOnVehicle(vehicle, +0x10, 0)` (0x2C), else
    ///   `new CTaskSimpleStandStill(500, false, false, 8.0)` (0x20).
    /// - anything else: `DoTidyUp(ped)`, NULL.
    ///
    /// A failed allocation returns NULL.
    #[hook(addr = 0x664590, conv = thiscall, name = "CTaskGoToVehicleAndLean::CreateNextSubTask", this = "CTaskGoToVehicleAndLean",
           expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes")]
    pub fn create_next_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let sub = self.sub_task().get().ptr();
        if !self.vehicle().is_some() {
            if !sub.is_null() {
                task_make_abortable(sub, ped, 2, 0);
            }
            return GPtr::NULL;
        }
        if task_get_type(sub) == 0x387 {
            let m = GPtr::<u8>::from(self.vehicle().get().matrix().read());
            let (mut vx, mut vy) = (rd::<f32>(m, 0), rd::<f32>(m, 4));
            if !self.field_15().read() {
                vx = x(vx).fchs().to_f32();
                vy = x(vy).fchs().to_f32();
            }
            let heading = general_get_radian_angle_between_points(f32::from_bits(vx.to_bits()), f32::from_bits(vy.to_bits()), f32::from_bits(0), f32::from_bits(0)).to_f64() as f32;
            general_limit_radian_angle(f32::from_bits(heading.to_bits()));
            let t = task_new(0x18);
            if t.is_null() {
                return GPtr::NULL;
            }
            return achieve_heading_ctor(t, f32::from_bits(heading.to_bits()), HEADING_A.get(), HEADING_B.get());
        }
        let ty = task_get_type(self.sub_task().get().ptr());
        if ty != 0x386 && task_get_type(self.sub_task().get().ptr()) != 0xCB {
            go_to_vehicle_and_lean_do_tidy_up(self.ptr(), ped);
            return GPtr::NULL;
        }
        if self.lean_on_vehicle().read() {
            let t = task_new(0x2C);
            if t.is_null() {
                return GPtr::NULL;
            }
            return lean_on_vehicle_ctor(t, self.vehicle().get().ptr(), self.lean_anim_duration_in_ms().read() as u32, 0);
        }
        let t = task_new(0x20);
        if t.is_null() {
            return GPtr::NULL;
        }
        stand_still_ctor(t, 500, 0, 0, f32::from_bits(0x4100_0000))
    }
}

/// `CTaskLeanOnVehicle::ProcessPed(CPed* ped)` (0x6648C0, thiscall, `ret 4`). Fields: +8 the vehicle, +0xC the lean
/// duration, +0x10 "skip the lean-in", +0x14 the animation, +0x18 the requested animation, +0x1C `CTaskTimer` (start,
/// interval, started +0x24), +0x28 "stop when the lean-out ends", +0x29 "leave now", +0x2A "finished".
/// No vehicle sets +0x2A. `ped->m_pEntityIgnoredCollision` (+0x128) = the vehicle (also when NULL). The current
/// animation id is its word +0x2C (-1 without one). Finished (+0x2A), or +0x28 with no lean-out (0x131) on the clump:
/// +0x128 cleared, returns 1. Otherwise `SetMoveState(PEDMOVE_STILL)`; with +0x29: lean-in gets blend delta -8.0, a
/// lean loop gets the default delete callback and the lean-out is blended (1000.0), a lean-out gets speed 3.0. Then:
/// no animation: requested -1 without +0x10 blends the lean-in (4.0); requested -1 with +0x10, or the lean-in
/// requested, starts the timer when the duration is >= 0 (now, duration) and blends the lean loop (1000.0); any other
/// request returns 0. With an animation: a started timer that ran out while it is not the lean-out gets the default
/// delete callback and the lean-out is blended (1000.0). Every blended animation is stored at +0x14 with
/// `FinishAnimCB(this)` as its finish callback. Returns 0.
#[hook(addr = 0x6648C0, conv = thiscall, name = "CTaskLeanOnVehicle::ProcessPed", this = "CTaskLeanOnVehicle",
       expect = "55 56 8B F1 8B 46 08",
       route = "L2", hazards = "heap-writes")]
pub fn lean_on_vehicle_process_ped(this: GPtr<u8>, ped: GPtr<u8>) -> u8 {
    let ped_view = Ped::from(ped);
    let task_lean_on_vehicle = TaskLeanOnVehicle::from(this);
    let veh = task_lean_on_vehicle.vehicle().bits().read();
    if veh == 0 {
        task_lean_on_vehicle.stop_leaning().write_raw(1);
    }
    ped_view.entity_ignored_collision().bits().write(veh);
    let anim = GPtr::<u8>::from(task_lean_on_vehicle.lean_anim().read());
    let id = if anim.is_null() { -1 } else { i32::from(AnimBlendAssociation::from(anim).anim_id().read()) };
    let finish = |ped: GPtr<u8>| {
        wr::<u32>(ped, 0x128, 0);
        1
    };
    if task_lean_on_vehicle.stop_leaning().read_raw() != 0 {
        return finish(ped);
    }
    ped_set_move_state(ped, 1);
    if task_lean_on_vehicle.finished().read_raw() != 0 && clump_get_association(ped_view.rw_object().read(), ANIM_LEAN_OUT as u32).is_null() {
        return finish(ped);
    }
    let blend = |this: GPtr<u8>, ped: GPtr<u8>, anim: i32, delta: u32| {
        let a = anim_blend_animation(GPtr::from_addr(rd::<u32>(ped, 0x18) as usize), 0x34, anim as u32, f32::from_bits(delta));
        wr::<GPtr<u8>>(this, 0x14, a);
        assoc_set_finish_callback(a, LEAN_FINISH_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
        0
    };
    if task_lean_on_vehicle.lean_anim_id().read() as u8 != 0 {
        if id == ANIM_LEAN_IN {
            task_lean_on_vehicle.lean_anim().get().blend_delta().bits().write(F_MINUS_8);
        } else if id == ANIM_LEAN_LOOP {
            assoc_set_delete_callback(GPtr::<u8>::from(task_lean_on_vehicle.lean_anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            return blend(this, ped, ANIM_LEAN_OUT, F_1000);
        } else if id == ANIM_LEAN_OUT {
            task_lean_on_vehicle.lean_anim().get().speed().bits().write(F_3);
        }
    }
    let anim = GPtr::<u8>::from(task_lean_on_vehicle.lean_anim().read());
    if anim.is_null() {
        let req = task_lean_on_vehicle.last_anim_id().read();
        if req == -1 && task_lean_on_vehicle.field_10().read() as u8 == 0 {
            return blend(this, ped, ANIM_LEAN_IN, F_4);
        }
        if req != -1 && req != ANIM_LEAN_IN {
            return 0;
        }
        let d = task_lean_on_vehicle.lean_anim_duration_in_ms().read();
        if d >= 0 {
            task_lean_on_vehicle.lean_timer().start_time().write(sa_core::timer::TIME_MS.get());
            task_lean_on_vehicle.lean_timer().interval().write(d);
            task_lean_on_vehicle.lean_timer().started().write_raw(1);
        }
        return blend(this, ped, ANIM_LEAN_LOOP, F_1000);
    }
    if task_lean_on_vehicle.lean_timer().started().read_raw() != 0
        && task_timer_is_out_of_time(this.byte_add(0x1C)) != 0
        && task_lean_on_vehicle.lean_anim().get().anim_id().read() != ANIM_LEAN_OUT as i16
    {
        assoc_set_delete_callback(GPtr::<u8>::from(task_lean_on_vehicle.lean_anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        return blend(this, ped, ANIM_LEAN_OUT, F_1000);
    }
    0
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_GO_TO_VEHICLE_AND_LEAN_CREATE_NEXT_SUB_TASK, HOOK_LEAN_ON_VEHICLE_PROCESS_PED];
