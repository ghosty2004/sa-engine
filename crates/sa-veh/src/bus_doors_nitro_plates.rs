//! The bus door timer (`SetBusDoorTimer`, `ProcessAutoBusDoors`),
//! `StopNitroEffect`, the special plate handler list and `CBike::SetRemoveAnimFlags`. Ported from the
//! 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use sa_core::rdata::{ONE, TWO_TO_THE_32, ONE_OVER_500};
use crate::views::{Automobile, Bike};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{rd, wr, xi};

use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association;
use sa_world::bindings::fx_kill;
use sa_world::bindings::get_next_association;
orig! {
    fn v_is_door_missing(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x98 => unported;
    fn v_is_door_closed(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x90 => unported;
    fn v_open_door(v: GPtr<u8>, ped: u32, comp: u32, door: u32, ratio: f32, sound: u32) = thiscall vslot 0x6C => unported;
}

use sa_pop::carctrl3::time_ms as now;
use sa_core::view::View;
use sa_world::views::Ped;
#[hook]
impl Automobile {
    /// Start = now (500 ms earlier with `retain`), end = start + max(time, 1000).
    #[hook(addr = 0x6A3860, conv = thiscall, name = "CAutomobile::SetBusDoorTimer", this = "CAutomobile",
           expect = "8B 44 24 04 3D E8 03 00 00",
           route = "L2", hazards = "none")]
    pub fn set_bus_door_timer(self, time: u32, retain: u8) {
        let t = if time < 1000 { 1000 } else { time };
        let mut s = now();
        if retain != 0 {
            s = s.wrapping_sub(500);
        }
        self.bus_door_timer_start().write(s);
        self.bus_door_timer_end().write(s.wrapping_add(t));
    }
}

fn bus_door(this: GPtr<u8>, door: u32, comp: u32, lock: u8) {
    let automobile = Automobile::from(this);
    if v_is_door_missing(this, door) != 0 || automobile.getting_in_flags().read() & lock != 0 {
        return;
    }
    let ratio = if v_is_door_closed(this, door) == 0 {
        let d = now().wrapping_sub(automobile.bus_door_timer_end().read()).wrapping_add(500);
        let mut f = xi(d as i32);
        if (d as i32) < 0 {
            f = f.fadd_m(TWO_TO_THE_32.get());
        }
        f.fmul_m(ONE_OVER_500.get()).fsubr_m(ONE.get()).to_f32()
    } else {
        automobile.bus_door_timer_end().write(now());
        0.0
    };
    v_open_door(this, 0, comp, door, ratio, 1);
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A38A0, conv = thiscall, name = "CAutomobile::ProcessAutoBusDoors", this = "CAutomobile",
           expect = "51 56 8B F1 8B 86 70 08 00 00",
           route = "L2", hazards = "none")]
    pub fn process_auto_bus_doors(self) {
        let end = self.bus_door_timer_end().read();
        if end > now() {
            if end == 0 || now() <= end.wrapping_sub(500) {
                return;
            }
            bus_door(self.into(), 2, 0xA, 1);
            bus_door(self.into(), 3, 0x8, 4);
            return;
        }
        if self.bus_door_timer_start().read() == 0 {
            return;
        }
        if v_is_door_missing(self.into(), 2) == 0 && self.getting_in_flags().read() & 1 == 0 {
            v_open_door(self.into(), 0, 0xA, 2, 0.0, 1);
        }
        if v_is_door_missing(self.into(), 3) == 0 && self.getting_in_flags().read() & 4 == 0 {
            v_open_door(self.into(), 0, 0x8, 3, 0.0, 1);
        }
        self.bus_door_timer_start().write(0);
        self.bus_door_timer_end().write(0);
    }

    #[hook(addr = 0x6A3E60, conv = thiscall, name = "CAutomobile::StopNitroEffect", this = "CAutomobile",
           expect = "56 8B F1 8B 8E 78 09 00 00",
           route = "L2", hazards = "heap-writes")]
    pub fn stop_nitro_effect(self) {
        for o in [0x978, 0x97C] {
            let fx = rd::<GPtr<u8>>(self.ptr(), o);
            if !fx.is_null() {
                fx_kill(fx);
                wr::<u32>(self.ptr(), o, 0);
            }
        }
    }
}

#[hook(addr = 0x6F2D10, conv = thiscall, name = "CSpecialPlateHandler::Init", this = "CSpecialPlateHandler",
       expect = "8B C1 33 D2 89 90 F0 00 00 00",
       route = "L2", hazards = "none")]
pub fn special_plate_handler_init(this: Automobile) {
    this.last_collision_posn().y().write(0.0);
    for k in 0..15isize {
        wr::<u32>(this.ptr(), 0x10 * k, 0xFFFF_FFFF);
        wr::<u8>(this.ptr(), 0x10 * k + 4, 0);
    }
}

/// For a valid index with entries, the entry is cleared and, unless it is the last one, replaced by
/// the last entry; the count drops.
#[hook(addr = 0x6F2DD0, conv = thiscall, name = "CSpecialPlateHandler::Remove", this = "CSpecialPlateHandler",
       expect = "56 8B 74 24 08",
       route = "L2", hazards = "none")]
pub fn special_plate_handler_remove(this: GPtr<u8>, index: i32) {
    if index < 0 || rd::<u32>(this, 0xF0) == 0 {
        return;
    }
    let e = this.byte_add(index as isize * 0x10);
    wr::<u32>(e, 0, 0xFFFF_FFFF);
    wr::<u8>(e, 4, 0);
    let n = rd::<i32>(this, 0xF0);
    if index < n - 1 {
        let last = this.byte_add(n as isize * 0x10 - 0x10);
        for k in 0..4isize {
            wr::<u32>(e, 4 * k, rd::<u32>(last, 4 * k));
        }
    }
    wr::<i32>(this, 0xF0, rd::<i32>(this, 0xF0).wrapping_sub(1));
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B5F50, conv = thiscall, name = "CBike::SetRemoveAnimFlags", this = "CBike",
           expect = "8B 44 24 04 8A 48 36",
           route = "L2", hazards = "heap-writes",
           note = "writes the ped's blend associations (heap)")]
    pub fn set_remove_anim_flags(self, ped: GPtr<u8>) {
        let ped_view = Ped::from(ped);
        if ped_view.info().kind().get() != 3 {
            return;
        }
        let mut a = clump_get_first_association(ped_view.rw_object().read(), 0x1000);
        while !a.is_null() {
            wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 4);
            a = get_next_association(a, 0x1000);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_SET_BUS_DOOR_TIMER,
    HOOK_AUTOMOBILE_PROCESS_AUTO_BUS_DOORS,
    HOOK_AUTOMOBILE_STOP_NITRO_EFFECT,
    HOOK_SPECIAL_PLATE_HANDLER_INIT,
    HOOK_SPECIAL_PLATE_HANDLER_REMOVE,
    HOOK_BIKE_SET_REMOVE_ANIM_FLAGS,
];
