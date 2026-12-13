//! WRITER-NATIVE (batch `native-19`): the `CEventPassObject` constructor (0x65DC70), reached on the native walk.
//! Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::event_ctor;
use sa_world::bindings::entity_register_reference;
use crate::views::EventPassObject;

/// `CEventPassObject::CEventPassObject(CEntity* giver, bool dontPassObject)` (0x65DC70, `ret 8`; the entry `push
/// -1; jmp 0x4011D8` pushes the SEH handler from a protection chunk): `CEvent` base, vtable 0x86F8B8, +0xC = giver
/// with `RegisterReference(&+0xC)` when set, +0x10 = the byte. Returns `this`.
#[hook(addr = 0x65DC70, conv = thiscall, name = "CEventPassObject::Constructor",
       expect = "6A FF E9 61 35 DA FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "entry jmp to the protection chunk 0x4011D8 (SEH handler push)")]
pub fn event_pass_object_ctor(this: GPtr<u8>, giver: GPtr<u8>, dont_pass: u32) -> GPtr<u8> {
    let event_pass_object = EventPassObject::from(this);
    event_ctor(this);
    event_pass_object.vtable().write(0x86_F8B8);
    event_pass_object.giver().set_raw(giver);
    if !giver.is_null() {
        entity_register_reference(giver.into(), this.byte_add(0xC));
    }
    event_pass_object.dont_pass_object().write_raw(dont_pass as u8);
    this
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_PASS_OBJECT_CTOR];
