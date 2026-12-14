//! WRITER-NATIVE (batch `native-22`): `CTaskComplexStareAtPed::Clone` (0x660390), reached in fist fights on the
//! native build. Ported from the 1.0 US bytes.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::stare_at_ped_ctor;
use crate::bindings::task_new as task_new_c;
use crate::views::TaskComplexStareAtPed;

/// `CTaskComplexStareAtPed::Clone()` (0x660390, SEH frame): the remaining time (timer +0x18 / +0x1C running, flag
/// +0x20: `start + duration - now`, else the stored time +0x14), `operator new(0x28)` and the constructor with
/// +0xC, +0x10 and that time. Null when the pool is full.
#[hook(addr = 0x660390, conv = thiscall, name = "CTaskComplexStareAtPed::Clone",
       expect = "6A FF 68 0B 46 84 00",
       route = "L2", hazards = "heap-writes", recs = "weapon-combat,grove-walk")]
pub fn stare_at_ped_clone(this: GPtr<u8>) -> GPtr<u8> {
    let task_complex_stare_at_ped = TaskComplexStareAtPed::from(this);
    let time = if task_complex_stare_at_ped.timer().started().read_raw() != 0 {
        (task_complex_stare_at_ped.timer().interval().read() as u32)
            .wrapping_sub(g::<u32>(0xB7_CB84).read())
            .wrapping_add(task_complex_stare_at_ped.timer().start_time().read())
    } else {
        task_complex_stare_at_ped.timeout().read() as u32
    };
    let t = task_new_c(0x28);
    if t.is_null() {
        return t;
    }
    stare_at_ped_ctor(t, GPtr::<u8>::from(task_complex_stare_at_ped.ped_group().read()), GPtr::<u8>::from(task_complex_stare_at_ped.ped().read()), time)
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_STARE_AT_PED_CLONE];
