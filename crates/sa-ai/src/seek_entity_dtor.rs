//! `CTaskComplexSeekEntity<CEntitySeekPosCalculatorStandard>` destructor (batch `mvpl-ai-3`). Ported from the 1.0 US
//! bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;


use crate::bindings::task_complex_dtor;
use sa_world::bindings::entity_clean_up_old_reference;
use crate::views::TaskComplexSeekEntityStandard;

/// `FUN_0046ad70` (0x46AD70, thiscall): `CTaskComplexSeekEntity<CEntitySeekPosCalculatorStandard>::~...`. Vtable
/// 0x859DF8; the seek target (+0xC), when set, has its reference to +0xC cleaned up (`CleanUpOldReference`); the
/// position calculator member (+0x40) gets its vtable 0x859DC4 back; then the `CTaskComplex` part (0x61A3D0). The SEH
/// frame of the original is not needed (nothing in between throws).
#[hook(addr = 0x46ad70, conv = thiscall, name = "FUN_0046ad70", expect = "6A FF 68 63 7E 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the task (task pool) and the target entity's reference list")]
pub fn seek_entity_standard_dtor(this: GPtr<u8>) {
    let task_complex_seek_entity_standard = TaskComplexSeekEntityStandard::from(this);
    task_complex_seek_entity_standard.vtable().write(0x859DF8);
    let target = GPtr::<u8>::from(task_complex_seek_entity_standard.entity_to_seek().read());
    if !target.is_null() {
        entity_clean_up_old_reference(target.into(), this.byte_add(0xC));
    }
    task_complex_seek_entity_standard.entity_seek_pos_calculator().vtable().write(0x859DC4);
    task_complex_dtor(this);
}

pub const HOOKS: &[HookReg] = &[HOOK_SEEK_ENTITY_STANDARD_DTOR];
