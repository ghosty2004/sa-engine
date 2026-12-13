//! `CVehicle::ReactToVehicleDamage(CPed*)` (0x6D5490): the driver and front passenger look at the
//! ped who damaged the car (or at each other). Ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::rdata::MINUS_THREE_THOUSAND;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::common::{ftol32, rand_at, rand_frac};

use sa_world::bindings::ik_look_at;
use sa_world::views::Vehicle;
use sa_core::shared_globals::G_IK_CHAIN_MAN;

const NAME: u32 = 0x871E68;

fn look(ped: GPtr<u8>, target: GPtr<u8>, time: i32) {
    ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(NAME as usize), ped, target, (time as u32) as i32, 5, GPtr::NULL, 0, f32::from_bits(0x3E80_0000), 500, 3, 0);
}

#[hook(addr = 0x6D5490, conv = thiscall, name = "CVehicle::ReactToVehicleDamage", expect = "51 53 56 57 8B F1 E8",
       route = "L2", hazards = "none", recs = "grove-walk",
       note = "rand() at 0x6D549B, 0x6D54DD, 0x6D553E, 0x6D5572")]
pub fn react_to_vehicle_damage(this: GPtr<u8>, causer: GPtr<u8>) {
    let vehicle = Vehicle::from(this);
    let m = MINUS_THREE_THOUSAND.get();
    let t = 2000i32.wrapping_sub(ftol32(rand_frac(rand_at(0x6D549B)).fmul_m(m)));
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if !driver.is_null() {
        if vehicle.passengers().at(0).is_some() {
            if rand_at(0x6D54DD) < 0x3FFF {
                look(GPtr::<u8>::from(vehicle.driver().read()), GPtr::<u8>::from(vehicle.passengers().at(0).read()), t);
            } else {
                look(GPtr::<u8>::from(vehicle.driver().read()), causer, t);
            }
        } else {
            look(driver, causer, t);
        }
    }
    let t = 2000i32.wrapping_sub(ftol32(rand_frac(rand_at(0x6D553E)).fmul_m(m)));
    if vehicle.passengers().at(0).is_some() {
        if rand_at(0x6D5572) < 0x3FFF {
            look(GPtr::<u8>::from(vehicle.passengers().at(0).read()), GPtr::<u8>::from(vehicle.driver().read()), t);
        } else {
            look(GPtr::<u8>::from(vehicle.passengers().at(0).read()), causer, t);
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_REACT_TO_VEHICLE_DAMAGE];
