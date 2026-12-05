//! WRITER-NATIVE (batch `native-32`): `CGarage::SlideDoorOpen` (0x44A660) and `CGarage::FindDoorsWithGarage`
//! (0x449FF0), reached when CJ walks up to his garage door. Ported from the 1.0 US bytes; x87 arithmetic follows
//! the original's instruction order on the `sa_math::x87::X87` model.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata::{self, HALF, ONE};
use sa_core::timer::TIME_STEP;
use sa_core::view::{Field, View};

use super::common::{object_pool, x};
use super::garages::{
    DOOR_OPEN_SPEED, GARAGES, GARAGE_HANGAR_ABANDONED_AIRPORT, GARAGE_HANGAR_AT400, GARAGE_SIZE, HANGAR_DOOR_OPEN_SPEED,
};
use crate::bindings::door_audio_add_event;
use crate::bindings::find_doors_with_garage as find_doors_c;
use crate::views::{Garage, Object};

/// The audio events of a sliding door.
pub const DOOR_EVENT_OPENING: u32 = 0x9F;
pub const DOOR_EVENT_OPENED: u32 = 0xA0;
pub const DOOR_EVENT_CLOSING: u32 = 0xA1;
pub const DOOR_EVENT_CLOSED: u32 = 0xA2;

/// The distance a door starts out compared with (door 1's loaded from `.rdata`, door 2's an immediate).
const FAR_AWAY: Global<f32> = rdata::NINETY_NINE_THOUSAND_NINE_HUNDRED_NINETY_NINE_POINT_9;
const FAR_AWAY_IMMEDIATE: f32 = 99999.9;

#[hook]
impl Garage {
    /// Both outputs null, best distances 99999.9. The garage centre: `x = f32(f32(f32(front.x * len/2) + base.x) +
    /// f32(side.x * side_len/2))`, `y = f32((side.y * side_len/2) + ((front.y * len/2) + base.y))` (y kept on the
    /// x87 stack). Every used pool object (high to low index) whose garage index is this garage's: its 2D distance
    /// to the centre; the nearest becomes door 1 (the previous door 1 moves to door 2), otherwise it replaces a
    /// farther or missing door 2. The original keeps the distance in the door-1 argument slot.
    #[hook(addr = 0x449FF0, conv = thiscall, name = "FUN_00449ff0", this = "CGarage",
           expect = "83 EC 20 8B 44 24 28",
           route = "L2", hazards = "x87-transcendental,heap-writes,stack-residue",
           recs = "grove-walk", note = "fsqrt; the door-1 argument slot holds the last distance")]
    pub fn find_doors_with_garage(self, d1: GPtr<u8>, d2: GPtr<u8>) {
        let door1 = Field::<GPtr<u8>>::at(d1);
        let door2 = Field::<GPtr<u8>>::at(d2);
        door2.write(GPtr::NULL);
        door1.write(GPtr::NULL);
        let hw = x(self.front_length().read()).fmul_m(HALF.get());
        let t1 = x(self.front().x().read()).fmul(hw).to_f32();
        let cx = x(t1).fadd_m(self.base().x().read()).to_f32();
        let cy80 = x(self.front().y().read()).fmul(hw).fadd_m(self.base().y().read());
        let hh = x(self.side_length().read()).fmul_m(HALF.get());
        let t2 = x(self.side().x().read()).fmul(hh).to_f32();
        let cx = x(t2).fadd_m(cx).to_f32();
        let cy = x(self.side().y().read()).fmul(hh).fadd(cy80).to_f32();
        let idx = ((self.ptr().addr() as u32).wrapping_sub(GARAGES.ptr().addr() as u32) as i32 / GARAGE_SIZE as i32) as u8;
        let mut best1 = x(FAR_AWAY.get());
        let mut best2 = FAR_AWAY_IMMEDIATE;
        let pool = object_pool();
        let mut i = pool.size().read();
        while i != 0 {
            i -= 1;
            if pool.is_free(i) {
                continue;
            }
            let object = pool.slot(i);
            if object.is_null() || object.garage_door_garage_index().read() as u8 != idx {
                continue;
            }
            let p = object.position();
            let dx = x(cx).fsub_m(p.x().read());
            let dy = x(cy).fsub_m(p.y().read());
            let dist = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt().to_f32();
            let cur1 = door1.read();
            if cur1.is_null() {
                best1 = x(dist);
                door1.write(object.ptr());
            } else if !x(dist).fcom(best1).test_parity(0x05) {
                best2 = best1.to_f32();
                door2.write(cur1);
                best1 = x(dist);
                door1.write(object.ptr());
            } else if door2.read().is_null() || !x(dist).fcom(x(best2)).test_parity(0x05) {
                door2.write(object.ptr());
                best2 = dist;
            }
        }
    }

    /// The door position advances by `timestep * speed` (slower for the hangars). At 1 or more (ordered): clamped
    /// to 1, the door-open-finished sound at the first door of `FindDoorsWithGarage`, true. Otherwise the
    /// door-moving sound there, false.
    #[hook(addr = 0x44A660, conv = thiscall, name = "FUN_0044a660", this = "CGarage",
           expect = "D9 05 5C CB B7 00",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn slide_door_open(self) -> u8 {
        let ts = x(TIME_STEP.get());
        let kind = self.kind().read();
        let k = if kind == GARAGE_HANGAR_AT400 || kind == GARAGE_HANGAR_ABANDONED_AIRPORT {
            HANGAR_DOOR_OPEN_SPEED.get()
        } else {
            DOOR_OPEN_SPEED.get()
        };
        self.door_position().write(ts.fmul_m(k).fadd_m(self.door_position().read()).to_f32());
        let mut doors = [0u32; 2];
        let d1: GPtr<u8> = GPtr::from_raw(doors.as_mut_ptr()).cast();
        let d2 = d1.byte_add(4);
        let opened = !x(self.door_position().read()).fcom(x(ONE.get())).test_any(0x01);
        if opened {
            self.door_position().write(1.0);
        }
        find_doors_c(self.into(), d1, d2);
        if let Some(door) = Field::<Option<Object>>::at(d1).read() {
            let event = if opened { DOOR_EVENT_OPENED } else { DOOR_EVENT_OPENING };
            door_audio_add_event(self.door_audio().ptr(), event, door.position().ptr(), 0.0, 1.0);
        }
        u8::from(opened)
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_FIND_DOORS_WITH_GARAGE, HOOK_GARAGE_SLIDE_DOOR_OPEN];
