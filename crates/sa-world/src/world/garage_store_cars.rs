//! WRITER-CLIMB (batch `climb-8`): `CGarage::StoreAndRemoveCarsForThisHideOut` (0x449900), reached when the hideout
//! garage door shuts behind CJ in the native Grove Street runs, and `CStoredCar::StoreCar`. Ported from the 1.0 US
//! bytes.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::view::{Array, Field, Place, View};
use sa_core::views::PhysicalFlags;
use sa_core::{hook, orig};

use super::common::{ftol32, rd, vehicle_pool, x};
use super::cworld::{player_info, PLAYER_IN_FOCUS};
use super::garages::MAX_CARS_IN_SAFE_HOUSE;
use crate::bindings::stored_car_store;
use crate::bindings::world_remove;
use crate::views::{Garage, HandlingFlags, StoredCar, Vehicle, VehicleKind};
orig! {
    /// `CPlayerInfo::CancelPlayerEnteringCars(CVehicle*)` (0x56E860)
    fn player_info_cancel_entering_cars(p: GPtr<u8>, v: GPtr<u8>) = thiscall 0x56E860 => unported;
    /// the vehicle's scalar deleting destructor (vtable +0x00)
    fn entity_scalar_deleting_destructor(e: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x00 => unported;
}

/// `eVehicleCreatedBy`: a mission vehicle stays out of the hideout.
const MISSION_VEHICLE: u8 = 2;

/// The bits of `CStoredCar`'s flag word.
const STORED_BULLET_PROOF: u8 = 1;
const STORED_FIRE_PROOF: u8 = 2;
const STORED_EXPLOSION_PROOF: u8 = 4;
const STORED_COLLISION_PROOF: u8 = 8;
const STORED_MELEE_PROOF: u16 = 0x10;
const STORED_UPGRADED_STEREO: u8 = 0x20;
const STORED_HYDRAULICS: u8 = 0x40;
const STORED_NITRO: u8 = 0x80;

/// The packed forward vector's scale.
const FORWARD_SCALE: Global<f32> = rdata::HUNDRED;

/// Clears the model of the stored cars `from..4`.
fn clear_from(stored: StoredCar, from: i32) {
    for k in from..MAX_CARS_IN_SAFE_HOUSE as i32 {
        stored.offset(k as isize).model_index().write(0);
    }
}

#[hook]
impl Garage {
    /// The four slots are cleared. Over the vehicle pool from the last slot down, every used vehicle whose position
    /// `IsPointInsideGarage` and that is not a mission vehicle is stored in the next slot while fewer than
    /// `min(maxSlot, 4)` are stored and no sphere is way outside (margin 1), then taken from the focused player's
    /// entering (`CancelPlayerEnteringCars`), removed from the world and deleted. The slots left are cleared again.
    #[hook(addr = 0x449900, conv = thiscall, name = "CGarage::StoreAndRemoveCarsForThisHideOut", this = "CGarage",
           expect = "83 EC 0C 8B 54 24 10 53",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn store_and_remove_cars_for_this_hide_out(self, stored: GPtr<u8>, max_slot: i32) {
        let stored = StoredCar::from(stored);
        clear_from(stored, 0);
        let pool = vehicle_pool();
        let mut n = 0i32;
        let mut i = pool.size().read();
        while i != 0 {
            i -= 1;
            if pool.is_free(i) {
                continue;
            }
            let vehicle = pool.slot(i);
            if vehicle.is_null() {
                continue;
            }
            let p = vehicle.position();
            if self.is_point_inside_garage(p.x().read(), p.y().read(), p.z().read()) == 0 {
                continue;
            }
            if vehicle.created_by().read() == MISSION_VEHICLE {
                continue;
            }
            if n < max_slot.min(4) && self.entity_has_a_sphere_way_outside_garage(vehicle.ptr(), 1.0) == 0 {
                stored_car_store(stored.offset(n as isize).into(), vehicle.ptr());
                n += 1;
            }
            let focus = PLAYER_IN_FOCUS.get();
            player_info_cancel_entering_cars(player_info(usize::from(focus)), vehicle.ptr());
            world_remove(vehicle.ptr());
            entity_scalar_deleting_destructor(vehicle.ptr(), 1);
        }
        if n < 4 {
            clear_from(stored, n);
        }
    }
}

/// The flag byte as the word the original also writes (it spans the padding byte after it).
fn flags_word(car: StoredCar) -> Field<u16> {
    Field::at(car.stored_car_flags().ptr())
}

/// The two extras, which the original copies byte by byte.
fn comps_to_use(car: StoredCar) -> Array<Field<u8>, 2> {
    <Array<Field<u8>, 2> as Place>::at(car.comps_to_use().ptr())
}

#[hook]
impl StoredCar {
    /// The model, position, packed forward vector (`ftol(forward * 100)`), colours, radio station, handling flags,
    /// extras, then the flag word from the vehicle's proofs, upgraded stereo and hydraulics / nitro handling flags;
    /// for an automobile or bike the bomb type; the 15 upgrades, the paint job (`GetRemapIndex()`) and the nitro
    /// boosts.
    #[hook(addr = 0x449760, conv = thiscall, name = "CStoredCar::StoreCar", expect = "53 56 8B 74 24 0C", this = "CStoredCar",
           route = "L2", hazards = "none")]
    pub fn store_car(self, v: GPtr<u8>) {
        let vehicle = Vehicle::from(v);
        self.model_index().write(vehicle.model_index().read());
        self.posn().x().write(vehicle.position().x().read());
        self.posn().y().write(vehicle.position().y().read());
        self.posn().z().write(vehicle.position().z().read());
        let packed = [self.packed_forward_x(), self.packed_forward_y(), self.packed_forward_z()];
        for (k, out) in packed.into_iter().enumerate() {
            let forward = vehicle.matrix().get().forward();
            let component = [forward.x(), forward.y(), forward.z()][k].read();
            out.write(ftol32(x(component).fmul_m(FORWARD_SCALE.get())) as u8);
        }
        self.primary_color().write(vehicle.primary_color().read());
        self.secondary_color().write(vehicle.secondary_color().read());
        self.tertiary_color().write(vehicle.tertiary_color().read());
        self.quaternary_color().write(vehicle.quaternary_color().read());
        // the radio station lives in the vehicle's audio entity (sa-audio's view)
        self.radio_station().write(rd::<u8>(v, 0x1D2));
        self.handling_flags().write(vehicle.handling_flags().read().bits());
        comps_to_use(self).at(0).write(vehicle.extras().at(0).read());
        comps_to_use(self).at(1).write(vehicle.extras().at(1).read());
        flags_word(self).write(0);
        let proof = |bit: PhysicalFlags| vehicle.physical_flags().read().contains(bit);
        if proof(PhysicalFlags::BULLET_PROOF) {
            flags_word(self).write(u16::from(STORED_BULLET_PROOF));
        }
        let or = |b: u8| self.stored_car_flags().update(|f| f | b);
        if proof(PhysicalFlags::FIRE_PROOF) {
            or(STORED_FIRE_PROOF);
        }
        if proof(PhysicalFlags::EXPLOSION_PROOF) {
            or(STORED_EXPLOSION_PROOF);
        }
        if proof(PhysicalFlags::COLLISION_PROOF) {
            or(STORED_COLLISION_PROOF);
        }
        if proof(PhysicalFlags::MELEE_PROOF) {
            flags_word(self).update(|f| f | STORED_MELEE_PROOF);
        }
        if vehicle.upgraded_stereo().get() != 0 {
            or(STORED_UPGRADED_STEREO);
        }
        if vehicle.handling_flags().read().contains(HandlingFlags::HYDRAULIC_INST) {
            or(STORED_HYDRAULICS);
        }
        if vehicle.handling_flags().read().contains(HandlingFlags::NOS_INST) {
            or(STORED_NITRO);
        }
        if matches!(vehicle.kind().read(), VehicleKind::Automobile | VehicleKind::Bike) {
            self.bomb_type().write(vehicle.bomb_on_board().get());
        }
        for k in 0..15 {
            self.car_mods().at(k).write(vehicle.upgrades().at(k).read());
        }
        let remap = crate::bindings::get_remap_index(v);
        self.paint_job().write(remap as u8);
        self.nitro_boosts().write(vehicle.nitro_boosts().read());
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_STORE_AND_REMOVE_CARS_FOR_THIS_HIDE_OUT, HOOK_STORED_CAR_STORE_CAR];
