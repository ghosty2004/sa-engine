//! `CBoat::Teleport`, `CBike::Teleport` and
//! `CVehicle::DestroyVehicleAndDriverAndPassengers`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use crate::views::{Bike, Boat};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{rd, wr};

use sa_world::bindings::world_add;
use sa_world::bindings::world_remove;
use sa_world::bindings::darkel_register_kill_by_player;
use sa_world::bindings::is_coop_game_going_on;
use sa_world::bindings::set_orientation as placeable_set_orientation;
orig! {
    fn bike_reset_suspension(b: GPtr<u8>) = thiscall 0x6B6740 => unported;
    fn v_ped_slot_54(p: GPtr<u8>) = thiscall vslot 0x54 => unported;
    /// Virtual deleting destructor (vtable +0)
    fn v_delete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

/// The shared `Teleport` body: out of the world, the position set (matrix or placement), the
/// orientation reset when asked, move and turn speeds cleared, `extra` (the bike's suspension
/// reset), back into the world.
fn teleport(this: GPtr<u8>, px: u32, py: u32, pz: u32, reset: u32, extra: impl FnOnce(GPtr<u8>)) {
    world_remove(this);
    let m = rd::<GPtr<u8>>(this, 0x14);
    if m.is_null() {
        wr::<u32>(this, 4, px);
        wr::<u32>(this, 8, py);
        wr::<u32>(this, 0xC, pz);
    } else {
        wr::<u32>(m, 0x30, px);
        wr::<u32>(rd::<GPtr<u8>>(this, 0x14), 0x34, py);
        wr::<u32>(rd::<GPtr<u8>>(this, 0x14), 0x38, pz);
    }
    if reset as u8 != 0 {
        placeable_set_orientation(this, f32::from_bits(0), f32::from_bits(0), f32::from_bits(0));
    }
    for o in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
        wr::<u32>(this, o, 0);
    }
    extra(this);
    world_add(this);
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
pub fn vehicle_destroy_vehicle_and_driver_and_passengers(veh: GPtr<u8>) {
    if !rd::<GPtr<u8>>(veh, 0x460).is_null() {
        remove_occupant(rd::<GPtr<u8>>(veh, 0x460));
    }
    let mut i = 0isize;
    while i < isize::from(rd::<u8>(veh, 0x488)) {
        let p = rd::<GPtr<u8>>(veh, 0x464 + 4 * i);
        if !p.is_null() {
            remove_occupant(p);
        }
        i += 1;
    }
    world_remove(veh);
    v_delete(veh, 1);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_BOAT_TELEPORT,
    HOOK_BIKE_TELEPORT,
    HOOK_VEHICLE_DESTROY_VEHICLE_AND_DRIVER_AND_PASSENGERS,
];
