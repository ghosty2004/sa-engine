//! `CVehicle::GetPlaneGunsRateOfFire`, `CVehicle::GetPlaneOrdnanceRateOfFire`
//! and `CVehicle::GetUpgrade`. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes
//! win).

use sa_core::rdata::{ONE};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{ftol32, g, rd, x, xi};

use crate::bindings::get_atomic_id;
use sa_rwcore::bindings::rp_clump_for_all_atomics as clump_for_all_atomics;
use sa_world::views::VehicleFlags2;

fn level_factor(this: GPtr<u8>) -> X87 {
    let vehicle = Vehicle::from(this);
    let k = f32::from_bits(0x3D80_0000);
    match vehicle.sub_kind().raw().read() as u32 {
        4 => xi(i32::from(rd::<u8>(this, 0x9D8))).fmul_m(k),
        3 => xi(i32::from(rd::<u8>(this, 0xA10))).fmul_m(k),
        _ => x(ONE.get()),
    }
}

/// `ftol(rate / factor)` with the rate by model (447/464 40, 476 80, 520 17, 548 100, 576 45, else
/// 60) and the weapon-level factor.
#[hook(addr = 0x6D40E0, conv = thiscall, name = "CVehicle::GetPlaneGunsRateOfFire", this = "CVehicle",
       expect = "51 8B 81 94 05 00 00",
       route = "L2", hazards = "none")]
pub fn vehicle_get_plane_guns_rate_of_fire(this: Vehicle) -> i32 {
    let f = level_factor(this.into());
    let rate = match this.model_index().read() as i16 {
        447 | 464 => 40,
        476 => 80,
        520 => 17,
        548 => 100,
        576 => 45,
        _ => 60,
    };
    ftol32(xi(rate).fdiv(f))
}

/// `ftol(rate / factor)` with the rate by model (425 500, 447/476 1000, 520 500 for ordnance 1 else
/// 1000, else 350).
#[hook(addr = 0x6D4590, conv = thiscall, name = "CVehicle::GetPlaneOrdnanceRateOfFire", this = "CVehicle",
       expect = "51 8B 81 94 05 00 00",
       route = "L2", hazards = "none",
       note = "the original builds the rate in its argument slot")]
pub fn vehicle_get_plane_ordnance_rate_of_fire(this: Vehicle, ordnance: u32) -> i32 {
    let f = level_factor(this.into());
    let rate = match this.model_index().read() as i16 {
        425 => 500,
        447 | 476 => 1000,
        520 => {
            if ordnance == 1 {
                500
            } else {
                1000
            }
        }
        _ => 350,
    };
    ftol32(xi(rate).fdiv(f))
}

/// The model id of the clump atomic in that upgrade slot (`FindUpgradeCB` 0x6D3370), else the
/// special upgrades by flag: nitro (slot 15, +0x38C bit 19, model 0x8CD760), hydraulics (slot 16,
/// +0x38C bit 17, 0x8CD76C), stereo (slot 17, +0x42E bit 4, 0x8CD770); -1 otherwise.
#[hook(addr = 0x6D3650, conv = thiscall, name = "CVehicle::GetUpgrade", this = "CVehicle",
       expect = "83 EC 08 56 57",
       route = "L2", hazards = "none")]
pub fn vehicle_get_upgrade(this: Vehicle, slot: i32) -> i32 {
    let mut data = [slot as u32, 0];
    clump_for_all_atomics(this.rw_object().read(), 0x6D_3370, GPtr::<u8>::addr(GPtr::from_raw(&mut data as *mut [u32; 2]).cast()) as u32);
    if data[1] != 0 {
        return get_atomic_id(GPtr::from_addr(data[1] as usize));
    }
    let model = |a: usize| i32::from(g::<u16>(a).read());
    match slot {
        15 if (this.handling_flags_int_value().read() as u32) & 0x8_0000 != 0 => model(0x8C_D760),
        16 if (this.handling_flags_int_value().read() as u32) & 0x2_0000 != 0 => model(0x8C_D76C),
        17 if this.vehicle_flags2().byte_intersects(VehicleFlags2::UPGRADED_STEREO) => model(0x8C_D770),
        _ => -1,
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_VEHICLE_GET_PLANE_GUNS_RATE_OF_FIRE,
    HOOK_VEHICLE_GET_PLANE_ORDNANCE_RATE_OF_FIRE,
    HOOK_VEHICLE_GET_UPGRADE,
];
