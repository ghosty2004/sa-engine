//! The heli/plane go-to-coordinates orders, the no-big-plane zone
//! test and the fixed machine gun trigger. Ported from the 1.0 US bytes; gta-reversed as a reading
//! aid (the bytes win).

use sa_core::rdata::{PI};
use sa_core::view::View;
use sa_core::views::{MatrixLink};
use sa_world::views::{Ped};
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{b, g, rd, wr, x};

use sa_core::bindings::get_atan_of_xy;
use sa_input::bindings::get_pad;
use sa_pop::bindings::fire_fixed_machine_guns;
use sa_world::bindings::pad_get_car_gun_fired;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::TIME_MS;
use sa_world::world::common::CAM_ENTITY;
use sa_world::views::VehicleFlags;
use crate::views::Plane;

fn set_target(this: GPtr<u8>, tx: u32, ty: u32, tz: u32, alt: u32) {
    let plane = Plane::from(this);
    plane.auto_pilot().destination_coors().x().bits().write(tx);
    plane.min_altitude().bits().write(alt);
    plane.auto_pilot().destination_coors().y().bits().write(ty);
    plane.auto_pilot().destination_coors().z().bits().write(tz);
    wr::<u8>(this, 0x36, (rd::<u8>(this, 0x36) & 7) | 0x18);
}

fn ne(a: f32, c: f32) -> bool {
    x(a).fcom(x(c)).test_parity(0x44)
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A2390, conv = thiscall, name = "CAutomobile::TellHeliToGoToCoors", this = "CAutomobile",
           expect = "8B 44 24 04 8B 54 24 0C",
           route = "L2", hazards = "x87-transcendental")]
    pub fn tell_heli_to_go_to_coors(self, tx: u32, ty: u32, tz: u32, alt_min: u32, alt_max: u32) {
        let heading_set = ne(self.aircraft_go_to_heading().read(), 0.0);
        set_target(self.into(), tx, ty, tz, alt_min);
        self.auto_pilot().car_mission().write(0x14);
        self.auto_pilot().cruise_speed().write(100);
        wr::<u32>(self.into(), 0x9A8, alt_max);
        if heading_set {
            return;
        }
        let m: MatrixLink = self.matrix().get();
        let a = X87::from_f64_exact(get_atan_of_xy(m.forward().x().read(), m.forward().y().read()))
            .fadd_m(PI.get());
        self.aircraft_go_to_heading().write(a.to_f32());
        let two_pi = f32::from_bits(0x40C9_0FDB);
        if a.fcom(x(two_pi)).test_any(0x41) {
            return;
        }
        let mut v = x(self.aircraft_go_to_heading().read());
        loop {
            v = v.fsub_m(two_pi);
            if v.fcom(x(two_pi)).test_any(0x41) {
                break;
            }
        }
        self.aircraft_go_to_heading().write(v.to_f32());
    }

    #[hook(addr = 0x6A2470, conv = thiscall, name = "CAutomobile::TellPlaneToGoToCoors", this = "CAutomobile",
           expect = "8B 44 24 04 D9 44 24 14",
           route = "L2", hazards = "x87-transcendental")]
    pub fn tell_plane_to_go_to_coors(self, tx: u32, ty: u32, tz: u32, alt: u32, height: u32) {
        let low = x(f32::from_bits(height)).fcom(x(f32::from_bits(tz))).test_any(0x41);
        set_target(self.into(), tx, ty, tz, alt);
        self.auto_pilot().car_mission().write(0x16);
        self.auto_pilot().cruise_speed().write(0);
        wr::<u32>(self.into(), 0x9A8, if low { tz } else { height });
        if !ne(self.aircraft_go_to_heading().read(), 0.0) {
            let m: MatrixLink = self.matrix().get();
            let a = X87::from_f64_exact(get_atan_of_xy(m.forward().x().read(), m.forward().y().read()));
            self.aircraft_go_to_heading().write(a.to_f32());
        }
        self.vehicle_flags().byte_insert(VehicleFlags::ENGINE_ON);
    }
}

fn within_800(p: GPtr<u8>, cx: f32, cy: f32) -> bool {
    let a = x(rd::<f32>(p, 0)).fsub_m(cx);
    let c = x(rd::<f32>(p, 4)).fsub_m(cy);
    let d = c.fmul(c).fadd(a.fmul(a)).fsqrt();
    !d.fcom(x(800.0)).test_parity(0x05)
}

/// The camera (TheCamera's matrix position, or its placeable position) is within 800 units (2D) of
/// (1522, -1237) or (-1836, 659), the airports.
#[hook(addr = 0x6CCBB0, conv = cdecl, name = "CPlane::AreWeInNoBigPlaneZone",
       expect = "A1 3C F0 B6 00",
       route = "L2", hazards = "x87-transcendental")]
pub fn are_we_in_no_big_plane_zone() -> u8 {
    let m = CAM_ENTITY.get();
    let p = if m.is_null() { GPtr::from_addr(0xB6_F02C) } else { m.byte_add(0x30) };
    b(within_800(p, 1522.0, -1237.0) || within_800(p, -1836.0, 659.0))
}

/// Only with the active camera's mode (+0x19C of `TheCamera.Cams[ActiveCam]`) 3; the pad is 0, or 1
/// when the driver's player slot (+0x598) is 1; firing (GetCarGunFired) with +0x42A bit 7 clear
/// fires the guns, otherwise 1400 ms after the last shot (+0x4D4) the ammo/heat byte +0x4AB is
/// reset to 20.
#[hook(addr = 0x73F400, conv = thiscall, name = "CVehicle::DoFixedMachineGuns", this = "CVehicle",
       expect = "0F B6 05 81 F0 B6 00",
       route = "L2", hazards = "heap-writes",
       note = "FireFixedMachineGuns fires bullets (projectiles, effects)")]
pub fn do_fixed_machine_guns(this: Vehicle) {
    let cam = usize::from(CAMERA_ACTIVE_CAM.get());
    if g::<u32>(0xB6_F1C4 + cam * 0x238).read() != 3 {
        return;
    }
    let mut pad = get_pad(0);
    let driver: Ped = this.driver().get();
    if !driver.is_null() && (driver.ped_type().read() as u32) == 1 {
        pad = get_pad(1);
    }
    if pad_get_car_gun_fired(pad) != 0 && (rd::<u8>(this.ptr(), 0x42A) as i8) >= 0 {
        fire_fixed_machine_guns(this.into());
        return;
    }
    if TIME_MS.get() > this.gun_firing_time().read().wrapping_add(0x578) {
        this.ammo_in_clip().write(0x14);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_TELL_HELI_TO_GO_TO_COORS,
    HOOK_AUTOMOBILE_TELL_PLANE_TO_GO_TO_COORS,
    HOOK_ARE_WE_IN_NO_BIG_PLANE_ZONE,
    HOOK_DO_FIXED_MACHINE_GUNS,
];
