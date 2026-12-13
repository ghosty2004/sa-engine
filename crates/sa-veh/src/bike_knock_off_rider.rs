//! `CBike::DamageKnockOffRider` (0x6B5A10), reached from bike collisions
//! (police bikes, ambient bikers) on the native walk, and the `CEventKnockOffBike` destructor (0x4AFE70) it
//! calls. Ported from the 1.0 US bytes; gta-reversed (`Bike.cpp`) as a reading aid. x87 arithmetic follows
//! the original's instruction order on the `sa_math::x87::X87` model.

use crate::rdata::{ONE_AND_A_HALF_8712B8, SEVEN_8712A8, TWO_8712D4};
use sa_core::rdata::{EIGHT_HUNDRED, HALF, MINUS_ONE, ONE, THREE_QUARTERS, ZERO};
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{rd, x};
use sa_core::mem::GPtr;

use crate::bindings::ped_get_bike_riding_skill;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
use sa_pop::bindings::cam_stairs_for_player as cull_zones_cam_stairs_for_player;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::event_group_add;
use sa_world::bindings::get_local_direction as ped_get_local_direction;
use sa_pop::bindings::cull_zones_find_zone_with_stairs_for_player;
use crate::bindings::kob_dtor as event_knock_off_bike_dtor;
use sa_world::bindings::kob_ctor as event_knock_off_bike_ctor;
orig! {
    fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

use sa_math::fpu::fbits as c;
use crate::views::Bike;
use sa_world::views::Vehicle;
use sa_core::views::Vector;
use sa_world::views::Ped;
use sa_core::views::MatrixLink;

fn knock_off_class(p: GPtr<u8>) -> u32 {
    rd::<u32>(p, 0x474) & 0x1800_0000
}

fn dot_row(m: GPtr<u8>, row: isize, v: GPtr<u8>) -> X87 {
    x(rd::<f32>(m, row + 4))
        .fmul_m(rd::<f32>(v, 4))
        .fadd(x(rd::<f32>(m, row + 8)).fmul_m(rd::<f32>(v, 8)))
        .fadd(x(rd::<f32>(m, row)).fmul_m(rd::<f32>(v, 0)))
}

/// ; the player's bike x 0.75 and x `(1 - skill * 0.5)`, other drivers (unless "always normal") x
/// `(1 - skill * 0.6)`. Weights from the matrix dots with the impact velocity: forward 0.6, or `7
/// t^2 + 0.6` above |0.85| (`t` = the impact z when >= 0.85 by the original's `((vy + vx) * 0 +
/// vz)`), 5 when upside down; Sanchez (468) / quads (+0x594 = 2) scale them; a forward impact x `(1
/// - skill * 0.6)`. `force *= |fwd| * fw + max(up, 0) * uw + |right| * 0.45 - min(up, 0) * bw`; 0
/// for the player on stairs. Knocked off above 75 (20 for "always hard"), never for "never" drivers
/// or passengers: a `CEventKnockOffBike` (type 0x31, height `force * 0.05`) to the driver's and the
/// passenger's event groups, the direction from the driver (`GetLocalDirection(-impact.xy)`).
#[hook(addr = 0x6B5A10, conv = cdecl, name = "CBike::DamageKnockOffRider",
       expect = "6A FF 68 D3 81 84 00",
       route = "L2", hazards = "heap-writes,ax-al-return",
       recs = "grove-walk,driving",
       note = "SEH frame; events go to the peds' event groups; the original reuses the back-weight slot for the 2D direction")]
pub fn damage_knock_off_rider(
    veh: GPtr<u8>,
    damage: f32,
    _piece: u32,
    _damager: GPtr<u8>,
    _pos: GPtr<u8>,
    impact: GPtr<u8>,
) -> u8 {
    let vehicle = Vehicle::from(veh);
    let impact_vector = Vector::from(impact);
    let mut force = x(damage).fdiv_m(vehicle.mass().read()).fmul_m(EIGHT_HUNDRED.get()).to_f32();
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if vehicle.info().status().get() == 0 {
        force = x(force).fmul_m(THREE_QUARTERS.get()).to_f32();
        if !driver.is_null() {
            let s = X87::from_f64_exact(ped_get_bike_riding_skill(driver));
            force = s.fmul_m(HALF.get()).fsubr_m(ONE.get()).fmul_m(force).to_f32();
        }
    } else if !driver.is_null() && knock_off_class(driver) != 0x1000_0000 {
        let s = X87::from_f64_exact(ped_get_bike_riding_skill(driver));
        force = s.fmul_m(c(0x3F19_999A)).fsubr_m(ONE.get()).fmul_m(force).to_f32();
    }
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if driver.is_null() || Ped::from(driver).ped_state().read() as u32 != 0x32 {
        return 0;
    }
    if x(force).fcom(x(10.0)).test_any(0x41) {
        return 0;
    }
    let intel = Ped::from(driver).intelligence().read();
    if !task_manager_get_active_task(intel.byte_add(4)).is_null() {
        let d = vehicle.driver().get();
        let t = task_manager_get_active_task(d.intelligence().read().byte_add(4));
        if task_get_type(t) == 0x3FE && vehicle.driver().get().ped_type().read() as u32 != 6 {
            return 0;
        }
    }
    let m = GPtr::<u8>::from(vehicle.matrix().read());
    let mut fw: f32;
    if !dot_row(m, 0x10, impact).fabs().fcom(x(c(0x3F59_999A))).test_any(0x41) {
        let mut t = x(impact_vector.y().read())
            .fadd_m(impact_vector.x().read())
            .fmul_m(ZERO.get())
            .fadd_m(impact_vector.z().read());
        if !x(ZERO.get()).fcom(t).test_any(0x41) || !t.fcom(x(c(0x3F59_999A))).test_parity(0x05) {
            t = x(ZERO.get());
        }
        fw = x(SEVEN_8712A8.get()).fmul(t).fmul(t).fadd_m(c(0x3F19_999A)).to_f32();
    } else {
        fw = c(0x3F19_999A);
    }
    let mut bw: f32 = 1.5;
    if !x(MatrixLink::from(m).up().z().read()).fcom(x(ZERO.get())).test_parity(0x05) {
        fw = 5.0;
    }
    let mut uw: f32 = c(0x3D4C_CCCD);
    if vehicle.model_index().read() == 0x1D4 {
        fw = x(c(0x3F26_6666)).fmul_m(fw).to_f32();
        uw = x(0.75).fmul_m(c(0x3D4C_CCCD)).to_f32();
    } else if vehicle.sub_kind().raw().read() as u32 == 2 {
        bw = x(TWO_8712D4.get()).fmul_m(ONE_AND_A_HALF_8712B8.get()).to_f32();
        fw = x(c(0x3F26_6666)).fmul_m(fw).to_f32();
        uw = x(0.75).fmul_m(c(0x3D4C_CCCD)).to_f32();
    }
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if !driver.is_null() && !dot_row(m, 0x10, impact).fcom(x(ZERO.get())).test_any(0x41) {
        let s = X87::from_f64_exact(ped_get_bike_riding_skill(driver));
        fw = s.fmul_m(c(0x3F19_999A)).fsubr_m(ONE.get()).fmul_m(fw).to_f32();
    }
    let m = GPtr::<u8>::from(vehicle.matrix().read());
    let u = dot_row(m, 0x20, impact);
    let max_u = if u.fcom(x(ZERO.get())).test_parity(0x05) { u } else { x(ZERO.get()) };
    // the second dot multiplies `v.x * up.x` (same product)
    let u2 = dot_row(m, 0x20, impact);
    let min_u = if u2.fcom(x(ZERO.get())).test_any(0x41) { u2 } else { x(ZERO.get()) };
    let fd = dot_row(m, 0x10, impact);
    let rdot = dot_row(m, 0, impact);
    let rabs = rdot.fabs().to_f32();
    let s1 = fd.fabs().fmul_m(fw).fadd(max_u.fmul_m(uw));
    let s2 = s1.fadd(x(rabs).fmul_m(c(0x3EE6_6666)));
    let s3 = s2.fsub(min_u.fmul_m(bw));
    force = s3.fmul_m(force).to_f32();
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if ped_is_player(driver) != 0 && cull_zones_cam_stairs_for_player() != 0 && GPtr::<u8>::addr(cull_zones_find_zone_with_stairs_for_player()) as u32 != 0 {
        force = 0.0;
    }
    if x(force).fcom(x(75.0)).test_any(0x41) {
        if knock_off_class(GPtr::<u8>::from(vehicle.driver().read())) != 0x1800_0000 {
            return 0;
        }
        if x(force).fcom(x(20.0)).test_any(0x41) {
            return 0;
        }
    }
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if !driver.is_null() && knock_off_class(driver) == 0x0800_0000 {
        return 0;
    }
    let passenger = GPtr::<u8>::from(vehicle.passengers().at(0).read());
    if !passenger.is_null() && knock_off_class(passenger) == 0x0800_0000 {
        return 0;
    }
    let mut dir2 = [
        x(impact_vector.x().read()).fmul_m(MINUS_ONE.get()).to_f32(),
        x(impact_vector.y().read()).fmul_m(MINUS_ONE.get()).to_f32(),
    ];
    let dir2p: GPtr<u8> = GPtr::from_raw(&mut dir2 as *mut [f32; 2]).cast();
    let height = |f: f32| x(c(0x3D4C_CCCD)).fmul_m(f).to_f32();
    let mut dir: i32 = -10;
    if !driver.is_null() {
        dir = ped_get_local_direction(driver, dir2p.cast::<f32>());
        let mut ev = [0u32; 16];
        let evp: GPtr<u8> = GPtr::from_raw(&mut ev as *mut [u32; 16]).cast();
        event_knock_off_bike_ctor(evp, veh, veh.byte_add(0x44), impact, damage.to_bits(), height(force), 0x31, dir as u32, 0, GPtr::NULL, 1, 0);
        let d = vehicle.driver().get();
        event_group_add(d.intelligence().read().byte_add(0x68), evp, 0);
        event_knock_off_bike_dtor(evp);
    }
    let passenger = GPtr::<u8>::from(vehicle.passengers().at(0).read());
    if !passenger.is_null() {
        if dir == -10 {
            dir = ped_get_local_direction(passenger, dir2p.cast::<f32>());
        }
        let mut ev = [0u32; 16];
        let evp: GPtr<u8> = GPtr::from_raw(&mut ev as *mut [u32; 16]).cast();
        event_knock_off_bike_ctor(evp, veh, veh.byte_add(0x44), impact, damage.to_bits(), height(force), 0x31, dir as u32, 0, GPtr::NULL, 0, 0);
        let p = vehicle.passengers().at(0).get();
        event_group_add(p.intelligence().read().byte_add(0x68), evp, 0);
        event_knock_off_bike_dtor(evp);
    }
    1
}

#[hook(addr = 0x4AFE70, conv = thiscall, name = "FUN_004afe70",
       expect = "6A FF 68 68 9F 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_knock_off_bike_destructor(this: GPtr<u8>) {
    let bike = Bike::from(this);
    bike.vtable().write(0x85_B2E0);
    let p = rd::<GPtr<u8>>(this, 0x38);
    if !p.is_null() {
        entity_clean_up_old_reference(p.into(), this.byte_add(0x38));
    }
    let v = rd::<GPtr<u8>>(this, 0x30);
    if !v.is_null() {
        entity_clean_up_old_reference(v.into(), this.byte_add(0x30));
    }
    bike.vtable().write(0x85_AB38);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_DAMAGE_KNOCK_OFF_RIDER, HOOK_EVENT_KNOCK_OFF_BIKE_DESTRUCTOR];
