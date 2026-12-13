//! `CEventStuckInAir::GetEventPriority` (0x4B1600, batch `std10-ai-1`): ported from the 1.0 US bytes (gta-reversed's
//! version as a reading aid). Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::event_handler_current_type as get_current_event_type;
use crate::views::EventStuckInAir;
use sa_core::view::View;
use sa_world::views::Ped;

#[hook]
impl EventStuckInAir {
    /// `CEventStuckInAir::GetEventPriority()` (0x4B1600, thiscall): 75 when the ped (+0xC) is set, its event handler
    /// (intelligence +0x47C, +0x34) is not responding to event type 0x5D and the intelligence's +0x70 is above 1 (signed);
    /// else 63.
    #[hook(addr = 0x4B1600, conv = thiscall, name = "CEventStuckInAir::GetEventPriority", expect = "56 8B F1 8B 46 0C 85 C0 74 27",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn event_priority(self) -> i32 {
        let ped = self.ped().get().ptr();
        if ped.is_null() {
            return 0x3F;
        }
        let intel = Ped::from(ped).intelligence().read();
        if get_current_event_type(intel.byte_add(0x34)) == 0x5D {
            return 0x3F;
        }
        let intel = self.ped().get().intelligence().read();
        if rd::<i32>(intel, 0x70) > 1 { 0x4B } else { 0x3F }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_STUCK_IN_AIR_EVENT_PRIORITY];
