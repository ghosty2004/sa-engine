//! `CAutomobile::ProcessControlInputs`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).

use crate::rdata::{MINUS_SEVEN_TWO_THOUSANDTHS_87105C, SEVEN_TWENTY_FIFTHS, ONE_FIFTH_871058, THIRTY_NINE_FORTIETHS};
use sa_core::rdata::{PI_OVER_180, MINUS_ONE, ONE, ONE_OVER_128, ONE_OVER_255, THREE_TENTHS};
use sa_core::view::View;
use sa_core::views::{MatrixLink};
use sa_world::views::{Ped};
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::{Cmp, X87};

use crate::common::{f32_of, g, jne_mask, jp5, rd, wr, x, xi};

use crate::bindings::keep_area_around_player_clear;
use crate::bindings::pad_get_hand_brake;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::tm_get_simplest_active_task as get_simplest_active_task;
use sa_world::bindings::game_logic_allowed_direction as is_player_allowed_direction;
use sa_world::bindings::pad_get_accelerate;
use sa_world::bindings::pad_get_brake;
use sa_world::bindings::pad_get_exit_vehicle;
use sa_world::bindings::pad_get_steering_left_right;
use sa_world::bindings::tm_find_active_task_by_type as find_active_task_by_type;
orig! {
    fn v_task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

use sa_pop::carctrl3::time_step as ts;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_world::world::gamelogic::SKIP_STATE;
#[hook]
impl Automobile {
    /// The pedal value is `(accel - brake) / 255` (in the aim-from-car task 0x3FE with camera mode
    /// 0x37 the pad's +0xE/+0xA words instead), and 0 with the +0x42B bit 6 set unless +0x428 bit
    /// 4. Moving backward: negative is gas; positive brakes unless the gas is already above 0.5 and
    /// the backward speed under 0.15.
    #[hook(addr = 0x6AD690, conv = thiscall, name = "CAutomobile::ProcessControlInputs", this = "CAutomobile",
           expect = "83 EC 18 53 8A 5C 24 20",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving",
           note = "pow(0.975, timeStep) through orig::x87_binary(0x822130), FSQRT of the speed; rand at_site 0x6ADD79 (wobble); the pad pointer is re-fetched per use, as the original")]
    pub fn process_control_inputs(self, ped_type: u32) {
        let id = i32::from(ped_type as u8);
        let m: MatrixLink = self.matrix().get();
        let fwd = f32_of(
            x(self.move_speed().z().read())
                .fmul_m(m.forward().z().read())
                .fadd(x(self.move_speed().y().read()).fmul_m(m.forward().y().read()))
                .fadd(x(self.move_speed().x().read()).fmul_m(m.forward().x().read())),
        );
        let tm = |d: GPtr<u8>| rd::<GPtr<u8>>(d, 0x47C).byte_add(4);
        let mut leaving = false;
        let driver: Ped = self.driver().get();
        if !driver.is_null() && find_active_task_by_type(tm(driver.into()), 0x32E).is_null() {
            let d = || GPtr::<u8>::from(self.driver().read());
            leaving = rd::<u32>(d(), 0x530) == 0x3F
                || !find_active_task_by_type(tm(d()), 0x337).is_null()
                || !find_active_task_by_type(tm(d()), 0x339).is_null()
                || !find_active_task_by_type(tm(d()), 0x329).is_null()
                || pad_get_exit_vehicle(pad_get_pad((id as u32) as i32)) != 0;
        }
        if leaving {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
        } else {
            let hb = pad_get_hand_brake(pad_get_pad((id as u32) as i32)) != 0;
            let f = rd::<u8>(self.ptr(), 0x428);
            wr::<u8>(self.ptr(), 0x428, (f & !0x20) | if hb { 0x20 } else { 0 });
        }
        steering(self.into(), id);
        let s = self.raw_steer_angle().read();
        let clamped = if !jp5(x(ONE.get()), x(s)) {
            1.0
        } else if !jne_mask(x(MINUS_ONE.get()), x(s), 0x41) {
            -1.0
        } else {
            s
        };
        self.raw_steer_angle().write(clamped);
        let acc = i32::from(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16);
        let brk = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
        let mut pedal = f32_of(xi(acc - brk).fmul_m(ONE_OVER_255.get()));
        if x(pedal).fcom(x(0.0)) == Cmp::Equal {
            let d: Ped = self.driver().get();
            if !d.is_null() && !get_simplest_active_task(tm(d.into())).is_null() {
                let t = get_simplest_active_task(tm(GPtr::<u8>::from(self.driver().read())));
                if v_task_get_type(t) == 0x3FE && g::<u16>(0xB6_F1A8).read() == 0x37 {
                    let a = rd::<i16>(pad_get_pad((id as u32) as i32), 0xE);
                    let b = rd::<i16>(pad_get_pad((id as u32) as i32), 0xA);
                    pedal = f32_of(xi(i32::from(a) - i32::from(b)).fmul_m(ONE_OVER_255.get()));
                }
            }
        }
        if (self.model_index().read() as i16) == -2 && x(pedal).fcom(x(0.0)) == Cmp::Less {
            pedal = f32_of(x(pedal).fmul_m(THREE_TENTHS.get()));
        }
        if !self.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON) && self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) {
            pedal = 0.0;
        }
        pedals(self.into(), id, fwd, pedal, leaving);
        let gas = || self.gas_pedal().read();
        if !jne_mask(x(gas()), x(0.0), 0x41) && !GPtr::<u8>::from(self.driver().read()).is_null() {
            let f = GPtr::<u8>::from(self.matrix().read()).byte_add(0x10);
            let d: Ped = self.driver().get();
            if is_player_allowed_direction(d.into(), f32::from_bits(rd::<u32>(f, 0)), f32::from_bits(rd::<u32>(f, 4)), f32::from_bits(rd::<u32>(f, 8)), f32::from_bits(0)) == 0 {
                self.gas_pedal().write(0.0);
            }
        }
        if x(gas()).fcom(x(0.0)) == Cmp::Less && !GPtr::<u8>::from(self.driver().read()).is_null() {
            let d: Ped = self.driver().get();
            let f = GPtr::<u8>::from(self.matrix().read()).byte_add(0x10);
            let n = |o: isize| f32_of(x(rd::<f32>(f, o)).fmul_m(MINUS_ONE.get())).to_bits();
            let (nx, ny, nz) = (n(0), n(4), n(8));
            if is_player_allowed_direction(d.into(), f32::from_bits(nx), f32::from_bits(ny), f32::from_bits(nz), f32::from_bits(0)) == 0 {
                self.gas_pedal().write(0.0);
            }
        }
        let s = x(self.raw_steer_angle().read());
        let mut sq = s.fmul(s);
        if s.fcom(x(0.0)).c0() {
            sq = sq.fchs();
        }
        g::<f32>(0xC1_C218).write(f32_of(sq));
        let h = Vehicle::from(self).handling_data().read();
        let angle = f32_of(
            x(rd::<f32>(h, 0xA0))
                .fmul_m(PI_OVER_180.get())
                .fmul_m(g::<f32>(0xC1_C218).read()),
        );
        self.steer_angle().write(angle);
        if rd::<u8>(h, 0xD0) & 0x40 != 0 {
            let v = if self.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
                let c = g::<f32>(0x8D_3208).read();
                x(c).fmul_m(self.f2nd_steer_angle().read()).fsub(x(ONE.get()).fsub_m(c).fmul_m(angle))
            } else {
                x(g::<f32>(0x8D_3204).read()).fmul_m(self.f2nd_steer_angle().read())
            };
            self.f2nd_steer_angle().write(f32_of(v));
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::COMEDY_CONTROLS) {
            let r = (sa_core::orig::at_site(0x6A_DD79, sa_core::crt::rand) % 10) as u16;
            let step = f32::from_bits(0x3D4C_CCCD);
            match self.comedy_control_state().read() {
                0 => {
                    if r < 2 {
                        self.comedy_control_state().write(1);
                    } else if r < 4 {
                        self.comedy_control_state().write(2);
                    }
                }
                1 | 2 => {
                    let a = x(self.steer_angle().read());
                    let a = if self.comedy_control_state().read() == 1 { a.fadd_m(step) } else { a.fsub_m(step) };
                    self.steer_angle().write(f32_of(a));
                    if r < 2 {
                        self.comedy_control_state().write(0);
                    }
                }
                _ => {}
            }
        }
        let disabled = if rd::<u16>(pad_get_pad(0), 0x10E) != 0 && SKIP_STATE.get() != 2 {
            true
        } else {
            rd::<u8>(pad_get_pad(0), 0x118) != 0
        };
        if disabled {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
            self.brake_pedal().write(1.0);
            self.gas_pedal().write(0.0);
            keep_area_around_player_clear(find_player_ped(-1));
            let (mx, my, mz) = (x(self.move_speed().x().read()), x(self.move_speed().y().read()), x(self.move_speed().z().read()));
            let speed = mx.fmul(mx).fadd(my.fmul(my)).fadd(mz.fmul(mz)).fsqrt();
            let cap = SEVEN_TWENTY_FIFTHS.get();
            if !jne_mask(speed, x(cap), 0x41) {
                let f = speed.fdivr_m(cap);
                let nx = f32_of(f.fmul_m(self.move_speed().x().read()));
                let ny = f32_of(f.fmul_m(self.move_speed().y().read()));
                let nz = f32_of(f.fmul_m(self.move_speed().z().read()));
                self.move_speed().x().write(nx);
                self.move_speed().y().write(ny);
                self.move_speed().z().write(nz);
            }
        }
        if self.vehicle_flags2().byte_intersects(VehicleFlags2::ENGINE_BROKEN) {
            self.brake_pedal().write(f32::from_bits(0x3D4C_CCCD));
            self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
            self.gas_pedal().write(0.0);
        }
    }
}

fn steering(this: GPtr<u8>, id: i32) {
    let automobile = Automobile::from(this);
    let state = g::<i32>(0xC1_CC04);
    let steer = || automobile.raw_steer_angle().read();
    let target = |lr: i16| xi(-i32::from(lr)).fmul_m(ONE_OVER_128.get());
    if USE_MOUSE_3RD_PERSON.get() == 0 || g::<u8>(0xC1_CC02).read() == 0 {
        let t = ts();
        let lr = pad_get_steering_left_right(pad_get_pad((id as u32) as i32));
        let v = target(lr).fsub_m(steer()).fmul_m(ONE_FIFTH_871058.get()).fmul_m(t).fadd_m(steer());
        automobile.raw_steer_angle().write(f32_of(v));
        state.write(0);
        return;
    }
    pad_get_pad((id as u32) as i32);
    let mut mouse = x(g::<f32>(0xB7_3424).read()).fcom(x(0.0)).test_parity(0x44);
    if !mouse
        && !jne_mask(x(steer()).fabs(), x(0.0), 0x41)
        && state.read() == 2
        && pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) == 0
    {
        mouse = true;
    }
    if mouse {
        if rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) == 0 {
            pad_get_pad((id as u32) as i32);
            let v = x(g::<f32>(0xB7_3424).read()).fmul_m(MINUS_SEVEN_TWO_THOUSANDTHS_87105C.get()).fadd_m(steer());
            automobile.raw_steer_angle().write(f32_of(v));
        }
        state.write(2);
        if x(steer()).fabs().fcom(x(f32::from_bits(0x3F33_3333))) == Cmp::Less
            || rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) != 0
        {
            let p = X87::from_f64_exact(sa_core::orig::x87_binary(
                0x822130,
                x(THIRTY_NINE_FORTIETHS.get()).to_f64(),
                x(ts()).to_f64(),
            ));
            automobile.raw_steer_angle().write(f32_of(p.fmul_m(steer())));
        }
        return;
    }
    if pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) == 0 && state.read() == 2 {
        return;
    }
    let t = ts();
    let lr = pad_get_steering_left_right(pad_get_pad((id as u32) as i32));
    let v = target(lr).fsub_m(steer()).fmul_m(t).fmul_m(ONE_FIFTH_871058.get()).fadd_m(steer());
    automobile.raw_steer_angle().write(f32_of(v));
    state.write(0);
}

fn pedals(this: GPtr<u8>, id: i32, fwd: f32, pedal: f32, leaving: bool) {
    let automobile = Automobile::from(this);
    if leaving {
        automobile.brake_pedal().write(1.0);
        automobile.gas_pedal().write(0.0);
        return;
    }
    let mut a = x(fwd);
    if a.fcom(x(0.0)) == Cmp::Less {
        a = a.fchs();
    }
    if a.fcom(x(f32::from_bits(0x3C23_D70A))) == Cmp::Less {
        let over = |v: i16| !jne_mask(xi(i32::from(v)), x(150.0), 0x41);
        if over(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16) && over(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16) {
            let g1 = i32::from(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16);
            automobile.gas_pedal().write(f32_of(xi(g1).fmul_m(ONE_OVER_255.get())));
            let b1 = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
            wr::<u16>(this, 0x86A, 1);
            automobile.brake_pedal().write(f32_of(xi(b1).fmul_m(ONE_OVER_255.get())));
            return;
        }
        automobile.gas_pedal().write(pedal);
        automobile.brake_pedal().write(0.0);
        return;
    }
    let fwd_neg = x(fwd).fcom(x(0.0)).c0();
    let ped_neg = x(pedal).fcom(x(0.0)).c0();
    if !fwd_neg {
        if !ped_neg {
            automobile.gas_pedal().write(pedal);
            automobile.brake_pedal().write(0.0);
        } else {
            automobile.gas_pedal().write(0.0);
            automobile.brake_pedal().write(f32_of(x(pedal).fchs()));
        }
        return;
    }
    if ped_neg {
        automobile.gas_pedal().write(pedal);
        automobile.brake_pedal().write(0.0);
        return;
    }
    if !jne_mask(x(automobile.gas_pedal().read()), x(0.5), 0x41)
        && !jne_mask(x(fwd), x(f32::from_bits(0xBE19_999A)), 0x41)
    {
        automobile.gas_pedal().write(pedal);
        automobile.brake_pedal().write(0.0);
    } else {
        automobile.gas_pedal().write(0.0);
        automobile.brake_pedal().write(pedal);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PROCESS_CONTROL_INPUTS];
