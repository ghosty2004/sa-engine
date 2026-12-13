//! `CEventHandlerHistory::StoreActiveEvent` (0x4B8BF0, batch `std12-ai-1`): reached when a ped's event handler keeps
//! its active event (ambient peds reacting near CJ). Ported from the 1.0 US bytes (gta-reversed as a reading aid).
//! Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::EventHandlerHistory;
use sa_core::view::View;
use sa_core::timer::TIME_MS;

orig! {
    /// virtual `CEvent::~CEvent()` deleting destructor (vtable slot 0, `push 1`)
    fn event_delete(e: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
}

#[hook]
impl EventHandlerHistory {
    /// `CEventHandlerHistory::StoreActiveEvent()` (0x4B8BF0, thiscall): the stored event (+0xC) deleted; the active
    /// event (+4) becomes the stored one and the store timer (+0x10 start = now, +0x14 = 2000 ms, +0x18 started) starts.
    #[hook(addr = 0x4B8BF0, conv = thiscall, name = "CEventHandlerHistory::StoreActiveEvent", expect = "56 8B F1 8B 4E 0C",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn store_active_event(self) {
        let stored = self.stored_event_active().get().ptr();
        if !stored.is_null() {
            event_delete(stored, 1);
        }
        self.stored_event_active().bits().write(self.current_non_temp_event().bits().read());
        self.store_timer().start_time().write(TIME_MS.get());
        self.store_timer().interval().write(0x7D0);
        self.store_timer().started().write(true);
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_HANDLER_HISTORY_STORE_ACTIVE_EVENT];
