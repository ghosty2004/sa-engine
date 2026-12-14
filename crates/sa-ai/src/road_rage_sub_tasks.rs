//! WRITER-NATIVE (batch `native-10`): `CTaskComplexRoadRage::CreateFirstSubTask` (0x62E170) and
//! `CreateSubTask` (0x629080), reached when a driver gets out to fight after a car collision on the native
//! walk. Ported from the 1.0 US bytes; gta-reversed (`TaskComplexRoadRage.cpp`) as a reading aid.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_core::bindings::general_random_int_in_range;
use sa_world::bindings::destroy_car_ctor;
use sa_world::bindings::enter_car_as_driver_ctor;
use sa_world::bindings::give_delayed_weapon as ped_give_delayed_weapon;
use crate::bindings::interesting_events_add;
use sa_world::bindings::shake_fist_ctor;
use sa_world::bindings::turn_to_face_entity_ctor;
use crate::bindings::road_rage_create_sub_task as road_rage_create_sub_task_c;
use crate::bindings::task_new as task_new_c;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::ped_set_current_weapon;
use sa_world::bindings::kill_ped_on_foot_ctor;
use sa_world::bindings::seek_entity_standard_ctor;
use sa_world::views::Ped;
use crate::globals::SEEK_B;
use crate::globals::SEEK_C;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
use crate::views::TaskComplexRoadRage;

/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8)
const MODEL_INFO_PTRS: usize = 0xA9_B0C8;

/// `CTaskComplexRoadRage::CreateFirstSubTask(CPed*)` (0x62E170, `ret 4`).
///
/// Null without a target (+0xC). Null too unless the ped sits in a vehicle (+0x58C, in-vehicle flag +0x46C bit
/// 8) and the target is not a cop (+0x598 = 6). Gang peds (types 7..16) get a delayed weapon 0x16 with 2000
/// shots and hold it; others, with `rand(0, 100) < 50`, get weapon 5 (`rand <= 33`), 6 (`> 66`) or 2 with one
/// shot. `InterestingEvents.Add(0x12, ped)`, then `CreateSubTask(0x2C0)` (leave the car) when the target is in a
/// vehicle, else `CreateSubTask(0x3E8)`.
#[hook(addr = 0x62E170, conv = thiscall, name = "CTaskComplexRoadRage::CreateFirstSubTask",
       expect = "53 8B D9 8B 43 0C 85 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk,car-ai")]
pub fn road_rage_create_first_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_road_rage = TaskComplexRoadRage::from(this);
    let target = GPtr::<u8>::from(task_complex_road_rage.rage_with().read());
    if target.is_null() {
        return target;
    }
    if ped.vehicle().bits().read() == 0 || ped.ped_flags().read().bits() & 0x100 == 0 || Ped::from(target).ped_type().read() as u32 == 6 {
        return GPtr::NULL;
    }
    let ty = ped.ped_type().read();
    if (7..=0x10).contains(&ty) {
        ped_give_delayed_weapon(ped.into(), 0x16, 0x7D0);
        ped_set_current_weapon(ped.into(), 0x16);
    } else if general_random_int_in_range(0, 0x64) < 0x32 {
        let r = general_random_int_in_range(0, 0x64);
        let w = if r <= 0x21 {
            5
        } else if r > 0x42 {
            6
        } else {
            2
        };
        ped_give_delayed_weapon(ped.into(), w as i32, 1);
        ped_set_current_weapon(ped.into(), w as i32);
    }
    interesting_events_add(GPtr::from_addr(0xC0_B058), 0x12, ped.into());
    let t = task_complex_road_rage.rage_with().get();
    let sub = if t.ped_flags().read().bits() & 0x100 != 0 { 0x2C0 } else { 0x3E8 };
    road_rage_create_sub_task_c(this, sub, ped.into())
}

/// `CTaskComplexRoadRage::CreateSubTask(int32 taskType, CPed*)` (0x629080, `ret 8`, SEH frame).
///
/// Null without a target (+0xC). 0x2BD: `CTaskComplexEnterCarAsDriver(ped vehicle)`; 0x12E: `CTaskSimpleShakeFist`;
/// 0x2C0: `CTaskComplexLeaveCar(ped vehicle, 0, 0, true, false)`; 0x38B: with a target vehicle a
/// `CTaskComplexSeekEntityStandard(target vehicle, 20000, 1000, bound radius + 1, 2, 2, true, true)`, else as
/// 0x3E8; 0x398: `CTaskComplexTurnToFaceEntityOrCoord(target, [0x86FC7C], [0x86FC80])`; 0x3E8:
/// `CTaskComplexKillPedOnFoot(target, -1, 0, 0, 0, 1)`; 0x3EB: `CTaskComplexDestroyCar(target vehicle, 0, 0, 0)`
/// with a target vehicle, else as 0x3E8. Anything else null; null when the task pool is full.
#[hook(addr = 0x629080, conv = thiscall, name = "CTaskComplexRoadRage::CreateSubTask",
       expect = "64 A1 00 00 00 00 6A FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk,car-ai",
       note = "the 0x38B case keeps the bound radius in the ped argument slot")]
pub fn road_rage_create_sub_task(this: GPtr<u8>, ty: i32, ped: Ped) -> GPtr<u8> {
    let task_complex_road_rage = TaskComplexRoadRage::from(this);
    let target = GPtr::<u8>::from(task_complex_road_rage.rage_with().read());
    if target.is_null() {
        return GPtr::NULL;
    }
    let kill = |this: GPtr<u8>| {
        let t = task_new_c(0x38);
        if t.is_null() {
            return GPtr::NULL;
        }
        kill_ped_on_foot_ctor(t, rd::<GPtr<u8>>(this, 0xC), -1, 0, 0, 0, 1)
    };
    match ty {
        0x2BD => {
            let t = task_new_c(0x50);
            if t.is_null() {
                return GPtr::NULL;
            }
            enter_car_as_driver_ctor(t, ped.vehicle().read().into())
        }
        0x12E => {
            let t = task_new_c(0x10);
            if t.is_null() {
                return GPtr::NULL;
            }
            shake_fist_ctor(t)
        }
        0x2C0 => {
            let t = task_new_c(0x34);
            if t.is_null() {
                return GPtr::NULL;
            }
            leave_car_ctor(t, ped.vehicle().read().into(), 0, 0, 1, 0)
        }
        0x38B => {
            let v = GPtr::<u8>::from(Ped::from(target).vehicle().read());
            if v.is_null() {
                return kill(this);
            }
            let info = g::<GPtr<u8>>(MODEL_INFO_PTRS).wrapping_index(i32::from(rd::<i16>(v, 0x22))).read();
            let radius = rd::<f32>(rd::<GPtr<u8>>(info, 0x14), 0x24);
            let t = task_new_c(0x4C);
            if t.is_null() {
                return GPtr::NULL;
            }
            let r = x(radius).fadd_m(1.0).to_f32();
            let c30 = SEEK_B.get();
            let c34 = SEEK_C.get();
            seek_entity_standard_ctor(t, GPtr::<u8>::from(task_complex_road_rage.rage_with().get().vehicle().read()), 0x4E20, 0x3E8, r, c30, c34, 1, 1)
        }
        0x398 => {
            let t = task_new_c(0x28);
            if t.is_null() {
                return GPtr::NULL;
            }
            turn_to_face_entity_ctor(t, GPtr::<u8>::from(task_complex_road_rage.rage_with().read()), HEADING_A.get(), HEADING_B.get())
        }
        0x3E8 => kill(this),
        0x3EB => {
            if Ped::from(target).vehicle().bits().read() == 0 {
                return kill(this);
            }
            let t = task_new_c(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            destroy_car_ctor(t, GPtr::<u8>::from(task_complex_road_rage.rage_with().get().vehicle().read()), 0, 0, 0)
        }
        _ => GPtr::NULL,
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_ROAD_RAGE_CREATE_FIRST_SUB_TASK, HOOK_ROAD_RAGE_CREATE_SUB_TASK];
