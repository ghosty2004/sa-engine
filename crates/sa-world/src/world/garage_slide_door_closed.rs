//! WRITER-CLIMB (batch `climb-6`): `CGarage::SlideDoorClosed` (0x44A750), reached when CJ walks away from his
//! garage (the counterpart of WRITER-NATIVE's `SlideDoorOpen`). Ported from the 1.0 US bytes; x87 arithmetic follows
//! the original's instruction order.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::rdata::F32_0;
use sa_core::timer::TIME_STEP;
use sa_core::view::{Field, View};

use super::common::x;
use super::garage_slide_door::{DOOR_EVENT_CLOSED, DOOR_EVENT_CLOSING};
use super::garages::{DOOR_CLOSE_SPEED, GARAGE_HANGAR_ABANDONED_AIRPORT, GARAGE_HANGAR_AT400, HANGAR_DOOR_CLOSE_SPEED};
use crate::bindings::door_audio_add_event;
use crate::bindings::find_doors_with_garage;
use crate::views::{Garage, Object};

#[hook]
impl Garage {
    /// The door position falls by `timestep * speed` (slower for the hangars, as `pos - step * k`). At 0 or below
    /// (ordered): set to 0, the door-close-finished sound at the first door of `FindDoorsWithGarage`, true.
    /// Otherwise the door-moving sound there, false.
    #[hook(addr = 0x44A750, conv = thiscall, name = "FUN_0044a750", this = "CGarage",
           expect = "D9 05 5C CB B7 00 83 EC 08",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn slide_door_closed(self) -> u8 {
        let ts = x(TIME_STEP.get());
        let kind = self.kind().read();
        let k = if kind == GARAGE_HANGAR_AT400 || kind == GARAGE_HANGAR_ABANDONED_AIRPORT {
            HANGAR_DOOR_CLOSE_SPEED.get()
        } else {
            DOOR_CLOSE_SPEED.get()
        };
        self.door_position().write(x(self.door_position().read()).fsub(ts.fmul_m(k)).to_f32());
        let mut doors = [0u32; 2];
        let d1: GPtr<u8> = GPtr::from_raw(doors.as_mut_ptr()).cast();
        let closed = !x(self.door_position().read()).fcom(x(F32_0.get())).test_parity(0x41);
        if closed {
            self.door_position().write(0.0);
        }
        find_doors_with_garage(self.into(), d1, d1.byte_add(4));
        if let Some(door) = Field::<Option<Object>>::at(d1).read() {
            let event = if closed { DOOR_EVENT_CLOSED } else { DOOR_EVENT_CLOSING };
            door_audio_add_event(self.door_audio().ptr(), event, door.position().ptr(), 0.0, 1.0);
        }
        u8::from(closed)
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_SLIDE_DOOR_CLOSED];
