//! The element destructors of the inform-friends and inform-group event queues (`CInformFriendsEventQueue::
//! ms_informFriendsEvents`, `CInformGroupEventQueue::ms_informGroupEvents`), run by their exit-time destructors.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;
use crate::views::InformGroupEvent;

/// Drops the ped reference at +0, deletes the event at `event` and marks the entry free (time -1).
fn release(entry: GPtr<u8>, event: isize, time: isize) {
    let inform_group_event = InformGroupEvent::from(entry);
    let ped = GPtr::<u8>::from(inform_group_event.ped().read());
    if !ped.is_null() {
        entity_clean_up_old_reference(ped.into(), entry);
        inform_group_event.ped().clear();
    }
    let ev = rd::<GPtr<u8>>(entry, event);
    if !ev.is_null() {
        virtual_delete(ev, 1);
        wr::<u32>(entry, event, 0);
    }
    wr::<i32>(entry, time, -1);
}

/// `CInformFriendsEvent::~CInformFriendsEvent` (0x4B2950, thiscall): ped +0, event +4, time +8.
#[hook(addr = 0x4B2950, conv = thiscall, name = "FUN_004b2950", expect = "56 8B F1 8B 0E",
       unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
pub fn inform_friends_event_dtor(this: GPtr<u8>) {
    release(this, 4, 8);
}

#[hook]
impl InformGroupEvent {
    /// `CInformGroupEvent::~CInformGroupEvent` (0x4B29A0, thiscall): ped +0, event +8, time +0xC.
    #[hook(addr = 0x4B29A0, conv = thiscall, name = "CInformGroupEvent::Destructor", expect = "56 8B F1 8B 0E",
           unverified = "frontier2-data-2", route = "L3-only", hazards = "heap-writes")]
    pub fn destructor(self) {
        release(self.into(), 8, 0xC);
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_INFORM_FRIENDS_EVENT_DTOR, HOOK_INFORM_GROUP_EVENT_DESTRUCTOR];
