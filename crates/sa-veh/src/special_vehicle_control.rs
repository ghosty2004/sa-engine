//! The monster truck and trailer `ProcessControl` wrappers and the
//! bike horn. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use sa_core::views::{EntityFlags};
use crate::rdata::{ONE_OVER_2000_871C1C};
use sa_core::rdata::{ZERO};
use sa_core::view::View;
use sa_world::views::{Ped};
use crate::views::{Bike, MonsterTruck, Trailer};
use sa_core::views::{Entity};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{g, rd, wr, x};

use crate::bindings::automobile_process_control;
use sa_world::bindings::ped_say;
use crate::bindings::call_extend_suspension as monster_truck_extend_suspension;
use sa_world::bindings::min_f;
use sa_core::timer::TIME_STEP;
use sa_world::views::AutoPilotCarCtrlFlags;

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C8250, conv = thiscall, name = "CMonsterTruck::ProcessControl", this = "CMonsterTruck",
           expect = "53 8A 1D B0 33 8D 00",
           route = "L2", hazards = "heap-writes",
           note = "CAutomobile::ProcessControl runs the whole car simulation")]
    pub fn process_control(self) {
        let clamp = g::<u8>(0x8D_33B0).read() != 0;
        for k in 0..4isize {
            let r = 0x7D4 + 4 * k;
            if x(rd::<f32>(self.ptr(), r)).fcom(x(1.0)).test_parity(0x05) {
                wr::<u32>(self.ptr(), r, 0x3F80_0000);
                continue;
            }
            let a = x(rd::<f32>(self.ptr(), r + 0xA4)).fsub_m(rd::<f32>(self.ptr(), r + 0x64));
            let d = x(rd::<f32>(self.ptr(), r + 0xA4)).fsub_m(rd::<f32>(self.ptr(), r + 0xB4));
            let v = a.fdiv(d);
            wr::<f32>(self.ptr(), r, v.to_f32());
            if !v.fcom(x(0.0)).test_parity(0x05) && clamp {
                wr::<u32>(self.ptr(), r, 0);
            }
        }
        automobile_process_control(self.into());
        if Entity::from(self).flags().read().contains(EntityFlags::WAS_POSTPONED) {
            return;
        }
        let moving = (0..6isize).any(|k| x(rd::<f32>(self.ptr(), 0x44 + 4 * k)).fcom(x(0.0)).test_parity(0x44));
        if moving {
            monster_truck_extend_suspension(self.into());
        }
    }
}

#[hook]
impl Trailer {
    #[hook(addr = 0x6CED20, conv = thiscall, name = "CTrailer::ProcessControl", this = "CTrailer",
           expect = "56 8B F1 E8 58 2B FE FF",
           route = "L2", hazards = "heap-writes",
           note = "CAutomobile::ProcessControl runs the whole car simulation")]
    pub fn process_control(self) {
        automobile_process_control(self.into());
        if Entity::from(self).flags().read().contains(EntityFlags::WAS_POSTPONED) || self.trailer_towed_ratio().read().to_bits() == 0xC47A_0000 {
            return;
        }
        let leg = self.trailer_towed_ratio().read();
        let ts = TIME_STEP.get();
        if !GPtr::<u8>::from(self.towing_vehicle().read()).is_null() {
            if !x(leg).fcom(x(ZERO.get())).test_any(0x41) {
                let mut v = x(ts).fmul_m(f32::from_bits(0x3B03_126F)).fsubr_m(leg);
                if !x(ZERO.get()).fcom(v).test_any(0x41) {
                    v = x(ZERO.get());
                }
                self.trailer_towed_ratio().write(v.to_f32());
            }
        } else if !x(leg).fcom(x(1.0)).test_parity(0x05) {
            let v = if !x(leg).fcom(x(f32::from_bits(0x3DCC_CCCD))).test_any(0x41) {
                let s = x(ts).fmul_m(f32::from_bits(0x3B03_126F)).fadd_m(leg).to_f32();
                X87::from_f64_exact(min_f(1.0f32.to_bits(), s.to_bits()).to_f64())
            } else {
                x(ts).fmul_m(ONE_OVER_2000_871C1C.get()).fadd_m(leg)
            };
            self.fake_physics().write(0);
            self.trailer_towed_ratio().write(v.to_f32());
        }
        let st = self.info().status().get();
        if st != 10 && st != 11 {
            self.trailer_towed_ratio2().write(f32::from_bits(self.trailer_towed_ratio().read().to_bits()));
        } else {
            let c = f32::from_bits(0x3F66_6666);
            let v = if x(c).fcom(x(self.trailer_towed_ratio().read())).test_any(0x41) { self.trailer_towed_ratio().read() } else { c };
            self.trailer_towed_ratio2().write(x(v).to_f32());
        }
        let s = self.trailer_towed_ratio2().read().to_bits();
        self.support_ratios().at(0).write(f32::from_bits(s));
        self.support_ratios().at(1).write(f32::from_bits(s));
    }
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B7080, conv = thiscall, name = "CBike::PlayCarHorn", this = "CBike",
           expect = "56 8B F1 66 8B 86 5C 04 00 00",
           route = "L2", hazards = "none",
           recs = "driving", note = "rand site 0x6B70C5")]
    pub fn play_car_horn(self) {
        let a = self.alarm_state().read();
        if a != 0 && a != 0xFFFF && self.info().status().get() != 5 {
            return;
        }
        if self.horn_counter().read() != 0 {
            return;
        }
        let d = self.car_horn_timer().read() as u8;
        if d > 0 {
            self.car_horn_timer().write((d - 1) as i8);
            return;
        }
        let r = sa_core::orig::at_site(0x6B_70C5, sa_core::crt::rand);
        let nd = ((r as u8) & 0x7F).wrapping_sub(0x6A);
        self.car_horn_timer().write((nd) as i8);
        let v = nd & 7;
        let driver: Ped = self.driver().get();
        if v < 2 {
            self.horn_counter().write(0x2D);
            return;
        }
        if v < 4 {
            if !driver.is_null() && self.auto_pilot().car_ctrl_flags().read().contains(AutoPilotCarCtrlFlags::HONK_AT_CAR) {
                ped_say(driver.into(), 0x16, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            }
            self.horn_counter().write(0x2D);
            return;
        }
        if !driver.is_null() {
            ped_say(driver.into(), 0x16, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_MONSTER_TRUCK_PROCESS_CONTROL, HOOK_TRAILER_PROCESS_CONTROL, HOOK_BIKE_PLAY_CAR_HORN];
