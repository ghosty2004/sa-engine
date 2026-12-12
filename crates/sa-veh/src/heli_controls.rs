//! `CHeli::ProcessControlInputs`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).

use crate::rdata::{HALF_871678, ONE_OVER_400, SEVEN_TWENTY_FIFTHS, FORTY_NINE_FIFTIETHS_87167C};
use sa_core::rdata::{HALF, MINUS_ONE, MINUS_TWO, ONE, ONE_OVER_128, ONE_OVER_255, TWO};
use sa_core::views::{MatrixLink};
use crate::views::{Heli};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{f32_of, g, jne_mask, jp5, rd, x, xi};

use crate::bindings::keep_area_around_player_clear;
use sa_core::bindings::cross_product;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::vector_normalise;
use sa_pop::bindings::pad_get_look_left;
use sa_pop::bindings::pad_get_look_right;
use sa_world::bindings::pad_get_accelerate;
use sa_world::bindings::pad_get_brake;
use sa_world::bindings::pad_get_horn;
use sa_world::bindings::pad_get_steering_left_right;
use sa_world::bindings::pad_get_steering_up_down;

use sa_core::field::ptr_of as buf;
use sa_core::timer::TIME_STEP;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::VehicleFlags;
use sa_world::views::Vehicle;

fn decay() -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_binary(
        0x822130,
        x(FORTY_NINE_FIFTIETHS_87167C.get()).to_f64(),
        x(TIME_STEP.get()).to_f64(),
    ))
}

/// Clamps to [-1, 1] as the original compares (`1 < v` gives 1, `-1 > v` gives -1, NaN stays).
fn clamp1(v: f32) -> f32 {
    if !jp5(x(ONE.get()), x(v)) {
        1.0
    } else if !jne_mask(x(MINUS_ONE.get()), x(v), 0x41) {
        -1.0
    } else {
        v
    }
}

/// Scaled by a flying-handling factor, clamped to [-2, 2] (recomputed per comparison, as the
/// original does).
fn stabiliser(this: Heli, a: &[u32; 3], k: isize) -> f32 {
    let s = || {
        let f = |i: usize| f32::from_bits(a[i]);
        x(f(1))
            .fmul_m(this.move_speed().y().read())
            .fadd(x(f(2)).fmul_m(this.move_speed().z().read()))
            .fadd(x(f(0)).fmul_m(this.move_speed().x().read()))
            .fmul_m(rd::<f32>(Vehicle::from(this).flying_handling_data().read(), k))
    };
    if !s().fcom(x(TWO.get())).test_any(0x41) || jne_mask(x(MINUS_TWO.get()), s(), 0x41) {
        if !jne_mask(s(), x(TWO.get()), 0x41) {
            2.0
        } else {
            f32_of(s())
        }
    } else {
        -2.0
    }
}

#[hook]
impl Heli {
    /// While the player's controls are disabled the area around the player is cleared and the speed
    /// capped at 0.28. Below 250 health it sinks (throttle -0.1, roll +0.5).
    #[hook(addr = 0x6C4830, conv = thiscall, name = "CHeli::ProcessControlInputs", this = "CHeli",
           expect = "83 EC 24 53 55 56 57",
           route = "L2", hazards = "x87-transcendental",
           note = "pow(0.98, timeStep) through orig::x87_binary(0x822130), FSQRT of the speed; the pad pointer is re-fetched per use, as the original")]
    pub fn process_control_inputs(self, ped_type: u32) {
        let id = i32::from(ped_type as u8);
        let pad = pad_get_pad((id as u32) as i32);
        let acc = i32::from(pad_get_accelerate(pad) as i16);
        let brk = i32::from(pad_get_brake(pad) as i16);
        self.acceleration_break_status().write(f32_of(xi(acc - brk).fmul_m(ONE_OVER_255.get())));
        let state = g::<i32>(0xC1_CC04);
        let stick = || {
            state.write(0);
            let ud = pad_get_steering_up_down(pad);
            self.steering_up_down().write(f32_of(xi(i32::from(ud)).fmul_m(ONE_OVER_128.get())));
            let lr = pad_get_steering_left_right(pad);
            self.steering_left_right().write(f32_of(xi(-i32::from(lr)).fmul_m(ONE_OVER_128.get())));
        };
        if USE_MOUSE_3RD_PERSON.get() != 0 && g::<u8>(0xC1_CC03).read() != 0 {
            pad_get_pad((id as u32) as i32);
            let mut mouse = x(g::<f32>(0xB7_3424).read()).fcom(x(0.0)).test_parity(0x44);
            if !mouse {
                pad_get_pad((id as u32) as i32);
                mouse = x(g::<f32>(0xB7_3428).read()).fcom(x(0.0)).test_parity(0x44);
            }
            if !mouse {
                let moving = !jne_mask(x(self.steering_left_right().read()).fabs(), x(0.0), 0x41)
                    || !jne_mask(x(self.steering_up_down().read()).fabs(), x(0.0), 0x41);
                if moving
                    && state.read() == 2
                    && pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) == 0
                    && pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) == 0
                {
                    mouse = true;
                }
            }
            if mouse {
                state.write(2);
                if rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) == 0 {
                    pad_get_pad((id as u32) as i32);
                    let k = ONE_OVER_400.get();
                    self.steering_left_right().write(f32_of(x(g::<f32>(0xB7_3424).read()).fmul_m(k).fsubr_m(self.steering_left_right().read())));
                    pad_get_pad((id as u32) as i32);
                    self.steering_up_down().write(f32_of(x(g::<f32>(0xB7_3428).read()).fmul_m(k).fadd_m(self.steering_up_down().read())));
                }
                let lim = x(HALF_871678.get());
                if !jp5(x(self.steering_left_right().read()).fabs(), lim) {
                    self.steering_left_right().write(f32_of(decay().fmul_m(self.steering_left_right().read())));
                }
                if !jp5(x(self.steering_up_down().read()).fabs(), lim) {
                    self.steering_up_down().write(f32_of(decay().fmul_m(self.steering_up_down().read())));
                }
            } else if pad_get_steering_left_right(pad) != 0 || pad_get_steering_up_down(pad) != 0 || state.read() != 2 {
                stick();
            }
        } else {
            stick();
        }
        self.steering_up_down().write(clamp1(self.steering_up_down().read()));
        self.steering_left_right().write(clamp1(self.steering_left_right().read()));
        let r = pad_get_look_right(pad);
        self.left_right_skid().write(f32_of(xi(i32::from(r))));
        if pad_get_look_left(pad) != 0 {
            self.left_right_skid().write(f32::from_bits(0xBF80_0000));
        }
        if pad_get_horn(pad) != 0 && !jne_mask(x(rd::<f32>(self.matrix().get().into(), 0x28)), x(0.0), 0x41) {
            let m: MatrixLink = self.matrix().get();
            self.left_right_skid().write(0.0);
            let mut up = [0u32, 0, 0x3F80_0000];
            let mut a = [0u32; 3];
            cross_product(buf(&mut a), buf(&mut up), m.into());
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut a)));
            let pitch = stabiliser(self, &a, 0x24);
            self.steering_up_down().write(pitch);
            let mut up2 = [0u32, 0, 0x3F80_0000];
            let mut b = [0u32; 3];
            let rr = cross_product(buf(&mut b), GPtr::<u8>::from(self.matrix().read()).byte_add(0x10), buf(&mut up2));
            let mut a2 = [rd::<u32>(rr, 0), rd::<u32>(rr, 4), rd::<u32>(rr, 8)];
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut a2)));
            let yaw = stabiliser(self, &a2, 0x1C);
            self.steering_left_right().write(yaw);
        }
        self.steer_angle().write(0.0);
        self.brake_pedal().write(1.0);
        self.gas_pedal().write(0.0);
        self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
        if rd::<u16>(pad, 0x10E) != 0 {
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
        if x(self.health().read()).fcom(x(250.0)) == sa_math::x87::Cmp::Less {
            self.acceleration_break_status().write(f32::from_bits(0xBDCC_CCCD));
            self.left_right_skid().write(f32_of(x(self.left_right_skid().read()).fadd_m(HALF.get())));
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_HELI_PROCESS_CONTROL_INPUTS];
