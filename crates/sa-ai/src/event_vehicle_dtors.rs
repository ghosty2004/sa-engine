//! Destructors of the collision events a car (or the player on foot) hitting peds raises (PEDHIT):
//! `CEventGotKnockedOverByCar` and `CEventPedCollisionWithPlayer` (`CEventVehicleCollision`'s 0x4AC920 is
//! FRAMELIMIT's, in `mvpb_ai`). Ported from the 1.0 US bytes. The SEH frames are not reproduced.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;


use crate::bindings::dtor_4aca70 as ped_collision_with_ped_dtor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::views::Vehicle;
use crate::views::EventPedCollisionWithPlayer;

/// The shared body: vtable `vt`, `CleanUpOldReference(&+0x14)` when the vehicle (+0x14) is set, `CEvent`'s vtable.
fn vehicle_event_dtor(this: GPtr<u8>, vt: u32) {
    let vehicle = Vehicle::from(this);
    vehicle.vtable().write(vt);
    let v = GPtr::<u8>::from(vehicle.matrix().read());
    if !v.is_null() {
        entity_clean_up_old_reference(v.into(), this.byte_add(0x14));
    }
    vehicle.vtable().write(0x0085_AB38);
}

/// `CEventGotKnockedOverByCar::~CEventGotKnockedOverByCar()` (0x4B1C10, thiscall): vtable 0x85B618.
#[hook(addr = 0x4B1C10, conv = thiscall, name = "FUN_004b1c10",
       expect = "6A FF 68 98 A1 83 00",
       route = "L2", hazards = "heap-writes", recs = "driving",
       note = "SEH frame not reproduced")]
pub fn event_knocked_over_by_car_dtor(this: GPtr<u8>) {
    vehicle_event_dtor(this, 0x0085_B618);
}

/// `CEventPedCollisionWithPlayer::~CEventPedCollisionWithPlayer()` (0x5FED80, thiscall): vtable 0x86C970, then a
/// tail jump into the base destructor `CEventPedCollisionWithPed::~CEventPedCollisionWithPed` 0x4ACA70 (the player
/// running into a ped on foot).
#[hook(addr = 0x5FED80, conv = thiscall, name = "FUN_005fed80",
       expect = "C7 01 70 C9 86 00 E9",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_ped_collision_with_player_dtor(this: GPtr<u8>) {
    let event_ped_collision_with_player = EventPedCollisionWithPlayer::from(this);
    event_ped_collision_with_player.vtable().write(0x0086_C970);
    ped_collision_with_ped_dtor(this);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] =
    &[HOOK_EVENT_KNOCKED_OVER_BY_CAR_DTOR, HOOK_EVENT_PED_COLLISION_WITH_PLAYER_DTOR];
