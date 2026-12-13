//! The `CEventPedToFlee` destructor (INTRO-2: peds flee the Ballas drive-by after the intro cutscene). Ported from
//! the 1.0 US bytes.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;


use sa_world::bindings::entity_clean_up_old_reference;
use crate::views::EventPedToFlee;

/// `CEventPedToFlee::~CEventPedToFlee()` (0x4AF2D0, thiscall; entry `push -1; jmp 0x402297`, the protection chunk
/// that pushes the SEH handler): vtable 0x85B178, `CleanUpOldReference(&+0xC)` when the ped (+0xC) is set, then
/// `CEvent`'s vtable 0x85AB38 (its inlined destructor). The SEH frame is not reproduced.
#[hook(addr = 0x4AF2D0, conv = thiscall, name = "CEventPedToFlee::~CEventPedToFlee", expect = "6A FF E9 C0 2F F5 FF",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "SEH frame (pushed by the protection chunk 0x402297) not reproduced")]
pub fn event_ped_to_flee_dtor(this: GPtr<u8>) {
    let event_ped_to_flee = EventPedToFlee::from(this);
    event_ped_to_flee.vtable().write(0x0085_B178);
    let p = GPtr::<u8>::from(event_ped_to_flee.ped().read());
    if !p.is_null() {
        entity_clean_up_old_reference(p.into(), this.byte_add(0xC));
    }
    event_ped_to_flee.vtable().write(0x0085_AB38);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_PED_TO_FLEE_DTOR];
