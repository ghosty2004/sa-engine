//! The `CTaskComplexLeaveCar` constructor (0x63B8C0), taken from PORT-AI-8's generated constructor (batch
//! `ai7-1`, `tools/gen/ai_patterns.py`, branch worktree-agent-a70c1c8af9cc7a9c7) without the rest of its
//! regenerated `gen_ctors.rs`. Reached by the road-rage task on the native walk.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_world::bindings::entity_register_reference;
use crate::bindings::task_complex_ctor;
use crate::views::TaskComplexLeaveCar;

/// `CTaskComplexLeaveCar::CTaskComplexLeaveCar(CVehicle*, int32 door, int32 delay, bool sensible, bool
/// forceGetOut)` (0x63B8C0, `ret 0x14`, SEH frame): `CTaskComplex` base, +0x10 = door, +0x14 = delay, +0x18 =
/// sensible, vtable 0x86E828, +0xC = vehicle, +0x19 = forceGetOut, +0x1A / +0x1C / +0x20 / +0x21 / +0x30 = 0,
/// +0x24 = 15, +0x28 = 4.0, +0x2C = 1.0; `RegisterReference(&+0xC)` with a vehicle. Returns `this`.
#[hook(addr = 0x63B8C0, conv = thiscall, name = "CTaskComplexLeaveCar", expect = "6A FF 68 18 16 84 00",
       route = "L2", hazards = "heap-writes")]
pub fn leave_car_ctor(this: GPtr<u8>, veh: GPtr<u8>, door: u32, delay: u32, sensible: u32, force: u32) -> GPtr<u8> {
    let task_complex_leave_car = TaskComplexLeaveCar::from(this);
    task_complex_ctor(this.addr() as u32);
    task_complex_leave_car.target_door().write(door as i32);
    task_complex_leave_car.delay_time().write(delay as i32);
    task_complex_leave_car.sensible_leave_car().write_raw(sensible as u8);
    task_complex_leave_car.vtable().write(0x86_E828);
    task_complex_leave_car.target_vehicle().set_raw(veh);
    task_complex_leave_car.force_get_out().write_raw(force as u8);
    task_complex_leave_car.die().write_raw(0);
    task_complex_leave_car.task_utility_line_up_ped_with_car().clear();
    task_complex_leave_car.door_flags_set().write(0);
    task_complex_leave_car.num_getting_in_set().write(0);
    task_complex_leave_car.die_anim_id().write(0xf);
    task_complex_leave_car.die_anim_blend_delta().write(4.0);
    task_complex_leave_car.die_anim_speed().write(1.0);
    task_complex_leave_car.is_in_air().write_raw(0);
    if !veh.is_null() {
        entity_register_reference(veh.into(), this.byte_add(0xC));
    }
    this
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_LEAVE_CAR_CTOR];
