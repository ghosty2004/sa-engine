//! `CWorld::Players` and the `FindPlayer*` family. They are `CWorld` functions, ported here because they read
//! `CPlayerInfo` and `CPlayerPed`, which this crate owns (sa-world calls them through their bindings). Several
//! bodies differ from gta-reversed's; these follow the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::{Array, OrNull, View};
use sa_core::views::{Entity, Vector};
use sa_pop::carctrl::CARS_GENERATED_AROUND_CAMERA;
use sa_world::bindings::eem_get_position_relative_to_outside_world;
use sa_world::views::{Vehicle, VehicleKind};
use sa_world::world::common::cam_pos;
use sa_world::world::cworld::{PLAYER_IN_FOCUS, PLAYER_SLOTS, in_vehicle};

use crate::views::{PlayerInfo, PlayerPed, Wanted};

sa_core::globals! {
    list GLOBALS;
    /// The zero vector `FindPlayerCentreOfWorld_NoSniperShift` answers without a ped
    static ORIGIN @ 0xB9B970: [f32; 3] = [0.0; 3];
}

pub fn players() -> Array<PlayerInfo, 2> {
    PLAYER_SLOTS.place()
}

/// Slot `id` as the original indexes it: no bounds test, so -1 is the slot before the array.
pub fn player(id: i32) -> PlayerInfo {
    players().at(id as usize)
}

/// The player in focus.
pub fn player_in_focus() -> PlayerInfo {
    players().at(usize::from(PLAYER_IN_FOCUS.get()))
}

/// A negative `id` means the player in focus.
fn resolve(id: i32) -> i32 {
    if id < 0 { i32::from(PLAYER_IN_FOCUS.get()) } else { id }
}

fn camera_position() -> Vector {
    cam_pos().into()
}

#[hook(addr = 0x563FA0, conv = cdecl, name = "CWorld::FindPlayerSlotWithPedPointer", expect = "8B 54 24 04 33 C0")]
pub fn find_player_slot_with_ped_pointer(ped: GPtr<u8>) -> i32 {
    for slot in 0..2 {
        if player(slot).ped().get() == ped {
            return slot;
        }
    }
    -1
}

#[hook(addr = 0x563FD0, conv = cdecl, name = "CWorld::FindPlayerSlotWithRemoteVehiclePointer", expect = "8B 54 24 04 33 C0")]
pub fn find_player_slot_with_remote_vehicle_pointer(vehicle: GPtr<u8>) -> i32 {
    for slot in 0..2 {
        if player(slot).remote_vehicle().get() == vehicle {
            return slot;
        }
    }
    -1
}

/// Looks at each slot's vehicle pointer whether or not the ped sits in it, and answers 0, not -1, when no
/// slot matches.
#[hook(addr = 0x564000, conv = cdecl, name = "CWorld::FindPlayerSlotWithVehiclePointer", expect = "56 8B 74 24 08")]
pub fn find_player_slot_with_vehicle_pointer(vehicle: GPtr<u8>) -> i32 {
    for slot in 0..2 {
        if let Some(ped) = player(slot).ped().read()
            && ped.vehicle().get() == vehicle
        {
            return slot;
        }
    }
    0
}

#[hook(addr = 0x56E010, conv = cdecl, name = "CWorld::FindPlayerCoors", expect = "8B 44 24 08 33 D2")]
pub fn find_player_coors(out: Vector, id: i32) -> Vector {
    let Some(ped) = player(resolve(id)).ped().read() else {
        out.clear();
        return out;
    };
    let vehicle = ped.vehicle().read();
    let source = if in_vehicle(ped)
        && let Some(vehicle) = vehicle
    {
        vehicle.position()
    } else {
        ped.position()
    };
    out.copy_from(source);
    out
}

#[hook(addr = 0x56E090, conv = cdecl, name = "CWorld::FindPlayerSpeed", expect = "8B 44 24 04 85 C0")]
pub fn find_player_speed(id: i32) -> Vector {
    let ped = player(resolve(id)).ped().get();
    let vehicle = ped.vehicle().read();
    if in_vehicle(ped)
        && let Some(vehicle) = vehicle
    {
        vehicle.move_speed()
    } else {
        ped.move_speed()
    }
}

#[hook(addr = 0x56E0D0, conv = cdecl, name = "CWorld::FindPlayerVehicle", expect = "8B 44 24 04 85 C0")]
pub fn find_player_vehicle(id: i32, include_remote: u8) -> Option<Vehicle> {
    let player = player(resolve(id));
    let ped = player.ped().read()?;
    if !in_vehicle(ped) {
        return None;
    }
    if include_remote != 0
        && let Some(remote) = player.remote_vehicle().read()
    {
        return Some(remote);
    }
    ped.vehicle().read()
}

#[hook(addr = 0x56E120, conv = cdecl, name = "CWorld::FindPlayerEntity", expect = "8B 44 24 04 85 C0")]
pub fn find_player_entity(id: i32) -> Entity {
    let ped = player(resolve(id)).ped().get();
    let vehicle = ped.vehicle().read();
    if in_vehicle(ped)
        && let Some(vehicle) = vehicle
    {
        vehicle.into()
    } else {
        ped.into()
    }
}

/// `FindPlayerVehicle(id, false)` as the original inlines it.
fn vehicle_if_in_one(id: i32) -> Option<Vehicle> {
    let ped = player(resolve(id)).ped().read()?;
    if in_vehicle(ped) { ped.vehicle().read() } else { None }
}

/// Each test reads the slot again: the original inlines `FindPlayerVehicle` three times.
#[hook(addr = 0x56E160, conv = cdecl, name = "CWorld::FindPlayerTrain", expect = "8B 44 24 04 85 C0")]
pub fn find_player_train(id: i32) -> Option<Vehicle> {
    vehicle_if_in_one(id)?;
    if vehicle_if_in_one(id).or_null().kind().read() != VehicleKind::Train {
        return None;
    }
    vehicle_if_in_one(id)
}

#[hook(addr = 0x56E210, conv = cdecl, name = "CWorld::FindPlayerPed", expect = "8B 44 24 04 85 C0")]
pub fn find_player_ped(id: i32) -> Option<PlayerPed> {
    player(resolve(id)).ped().read()
}

#[hook(addr = 0x56E230, conv = cdecl, name = "CWorld::FindPlayerWanted", preserve = "ecx", expect = "8B 44 24 04 85 C0")]
pub fn find_player_wanted(id: i32) -> Option<Wanted> {
    player(resolve(id)).player_data().wanted().read()
}

/// While cars are generated around the camera, the camera is the centre. Otherwise the vehicle the player
/// controls remotely, then the vehicle of the player in focus (not of `id`), then the ped of `id`.
#[hook(addr = 0x56E250, conv = cdecl, name = "CWorld::FindPlayerCentreOfWorld", expect = "8B 44 24 04 85 C0")]
pub fn find_player_centre_of_world(id: i32) -> Vector {
    let id = resolve(id);
    if CARS_GENERATED_AROUND_CAMERA.get() != 0 {
        return camera_position();
    }
    if let Some(remote) = player(id).remote_vehicle().read() {
        return remote.position();
    }
    let focus = i32::from(PLAYER_IN_FOCUS.get());
    if let Some(ped) = player(focus).ped().read()
        && in_vehicle(ped)
        && ped.vehicle().read().is_some()
    {
        return vehicle_if_in_one(focus).or_null().position();
    }
    player(id).ped().get().position()
}

/// As [`find_player_centre_of_world`], but the remote vehicle and the final ped come from the raw `id`
/// (the original indexes the slot before the array for -1), and without a ped the centre is the origin.
#[hook(addr = 0x56E320, conv = cdecl, name = "CWorld::FindPlayerCentreOfWorld_NoSniperShift", expect = "A0 C1 90 96 00")]
pub fn find_player_centre_of_world_no_sniper_shift(id: i32) -> Vector {
    if CARS_GENERATED_AROUND_CAMERA.get() != 0 {
        return camera_position();
    }
    if let Some(remote) = player(id).remote_vehicle().read() {
        return remote.position();
    }
    if let Some(ped) = player(resolve(id)).ped().read()
        && in_vehicle(ped)
        && ped.vehicle().read().is_some()
    {
        return vehicle_if_in_one(id).or_null().position();
    }
    match player(id).ped().read() {
        Some(ped) => ped.position(),
        None => ORIGIN.place(),
    }
}

#[hook(addr = 0x56E400, conv = cdecl, name = "CWorld::FindPlayerCentreOfWorldForMap", expect = "83 EC 0C 8B 44 24 14")]
pub fn find_player_centre_of_world_for_map(out: Vector, id: i32) -> Vector {
    let centre = crate::bindings::find_player_centre_of_world(id);
    let mut local = [0u32; 3];
    let local = Vector::from(GPtr::from_raw(local.as_mut_ptr()));
    local.copy_from(centre);
    eem_get_position_relative_to_outside_world(local.ptr());
    out.copy_from(local);
    out
}

pub const HOOKS: &[HookReg] = &[
    HOOK_FIND_PLAYER_SLOT_WITH_PED_POINTER,
    HOOK_FIND_PLAYER_SLOT_WITH_REMOTE_VEHICLE_POINTER,
    HOOK_FIND_PLAYER_SLOT_WITH_VEHICLE_POINTER,
    HOOK_FIND_PLAYER_COORS,
    HOOK_FIND_PLAYER_SPEED,
    HOOK_FIND_PLAYER_VEHICLE,
    HOOK_FIND_PLAYER_ENTITY,
    HOOK_FIND_PLAYER_TRAIN,
    HOOK_FIND_PLAYER_PED,
    HOOK_FIND_PLAYER_WANTED,
    HOOK_FIND_PLAYER_CENTRE_OF_WORLD,
    HOOK_FIND_PLAYER_CENTRE_OF_WORLD_NO_SNIPER_SHIFT,
    HOOK_FIND_PLAYER_CENTRE_OF_WORLD_FOR_MAP,
];
