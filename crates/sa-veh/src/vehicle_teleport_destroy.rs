//! `CBoat::Teleport`, `CBike::Teleport` and
//! `CVehicle::DestroyVehicleAndDriverAndPassengers`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use crate::views::{Bike, Boat};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{wr};

use sa_world::bindings::world_add;
use sa_world::bindings::world_remove;
use sa_world::bindings::darkel_register_kill_by_player;
use sa_world::bindings::is_coop_game_going_on;
use sa_world::bindings::set_orientation as placeable_set_orientation;
use sa_core::view::View;
use sa_world::views::Vehicle;
orig! {
    fn bike_reset_suspension(b: GPtr<u8>) = thiscall 0x6B6740 => unported;
    fn v_ped_slot_54(p: GPtr<u8>) = thiscall vslot 0x54 => unported;
    /// Virtual deleting destructor (vtable +0)
    fn v_delete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

/// The shared `Teleport` body: out of the world, the position set (matrix or placement), the
/// orientation reset when asked, move and turn speeds cleared, `extra` (the bike's suspension
/// reset), back into the world.
fn teleport(this: Vehicle, px: u32, py: u32, pz: u32, reset: u32, extra: impl FnOnce(GPtr<u8>)) {
    world_remove(this.into());
    let m = this.matrix().get();
    if m.is_null() {
        this.placement().posn().x().write(f32::from_bits(px));
        this.placement().posn().y().write(f32::from_bits(py));
        this.placement().posn().z().write(f32::from_bits(pz));
    } else {
        m.pos().x().write(f32::from_bits(px));
        this.matrix().get().pos().y().bits().write(py);
        this.matrix().get().pos().z().bits().write(pz);
    }
    if reset as u8 != 0 {
        placeable_set_orientation(this.into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0));
    }
    for o in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
        wr::<u32>(this.ptr(), o, 0);
    }
    extra(this.into());
    world_add(this.into());
}

#[hook]
impl Boat {
    #[hook(addr = 0x6F20E0, conv = thiscall, name = "CBoat::Teleport", this = "CBoat",
           expect = "56 8B F1 56 E8 97 11 E7 FF",
           route = "L2", hazards = "heap-writes",
           note = "re-adds the boat to the world (sector lists)")]
    pub fn teleport(self, px: u32, py: u32, pz: u32, reset: u32) {
        teleport(self.into(), px, py, pz, reset, |_| {});
    }
}

#[hook]
impl Bike {
    /// As the boat's, with the suspension reset.
    #[hook(addr = 0x6BCFC0, conv = thiscall, name = "CBike::Teleport", this = "CBike",
           expect = "56 8B F1 56 E8 B7 62 EA FF",
           route = "L2", hazards = "heap-writes",
           note = "re-adds the bike to the world (sector lists)")]
    pub fn teleport(self, px: u32, py: u32, pz: u32, reset: u32) {
        teleport(self.into(), px, py, pz, reset, bike_reset_suspension);
    }
}

fn remove_occupant(ped: GPtr<u8>) {
    if is_coop_game_going_on() == 0 {
        darkel_register_kill_by_player(ped, 0x37, 0, 0);
    }
    v_ped_slot_54(ped);
}

#[hook(addr = 0x6D2250, conv = cdecl, name = "CVehicle::DestroyVehicleAndDriverAndPassengers",
       expect = "53 57 8B 7C 24 0C",
       route = "L3-only", hazards = "heap-writes",
       note = "deletes the vehicle and its peds (pools)")]
pub fn vehicle_destroy_vehicle_and_driver_and_passengers(veh: Vehicle) {
    if !veh.driver().get().ptr().is_null() {
        remove_occupant(veh.driver().get().ptr());
    }
    let mut i = 0isize;
    while i < isize::from(veh.max_passengers().read()) {
        let p = GPtr::<u8>::from(veh.passengers().at(i as usize).read());
        if !p.is_null() {
            remove_occupant(p);
        }
        i += 1;
    }
    world_remove(veh.into());
    v_delete(veh.into(), 1);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_BOAT_TELEPORT,
    HOOK_BIKE_TELEPORT,
    HOOK_VEHICLE_DESTROY_VEHICLE_AND_DRIVER_AND_PASSENGERS,
];
