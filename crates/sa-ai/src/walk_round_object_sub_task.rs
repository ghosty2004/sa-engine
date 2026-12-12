//! `CTaskComplexWalkRoundObject::CreateSubTask(int type, CPed*)` (0x655290, batch `std13-ai-1`; catalogue
//! `FUN_00655290`). Ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::create_route_task;
use sa_world::bindings::stand_still_ctor;
use sa_world::views::Ped;

/// `CTaskComplexWalkRoundObject::CreateSubTask(int type, CPed*)` (0x655290, thiscall, `ret 8`, SEH frame): type 0xCB
/// a `CTaskSimpleStandStill(500, 0, 0, 8.0)` (0x20 bytes), type 0x389 `CreateRouteTask(ped)`, any other type null.
#[hook(addr = 0x655290, conv = thiscall, name = "FUN_00655290", expect = "64 A1 00 00 00 00 8B 54",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn walk_round_object_create_sub_task(this: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> {
    match ty {
        0xCB => {
            let t = task_new(0x20);
            if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 500, 0, 0, f32::from_bits(0x4100_0000)) }
        }
        0x389 => create_route_task(this, ped.into()),
        _ => GPtr::NULL,
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_WALK_ROUND_OBJECT_CREATE_SUB_TASK];
