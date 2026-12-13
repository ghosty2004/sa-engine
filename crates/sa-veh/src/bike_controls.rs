//! `CBike::ProcessControlInputs`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).

use crate::rdata::{MINUS_SEVEN_TWO_THOUSANDTHS_871304, SEVEN_TWENTY_FIFTHS, ONE_FIFTH_871300, SEVEN_TWENTIETHS_871308, FORTY_NINE_FIFTIETHS_87130C};
use sa_core::rdata::{PI_OVER_180, MINUS_ONE, ONE, ONE_OVER_128, ONE_OVER_255, THREE_HUNDREDTHS, TWO_TWENTY_FIFTHS};
use sa_core::views::{MatrixLink};
use crate::views::{Bike};
use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::{Cmp, X87};

use crate::common::{f32_of, g, jne_mask, rd, wr, x, xi};

use crate::bindings::keep_area_around_player_clear;
use crate::bindings::pad_get_hand_brake;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_world::bindings::pad_get_accelerate;
use sa_world::bindings::pad_get_brake;
use sa_world::bindings::pad_get_exit_vehicle;
use sa_world::bindings::pad_get_steering_left_right;
use sa_world::bindings::pad_get_steering_up_down;

use sa_pop::carctrl3::time_step as ts;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::VehicleFlags;
use sa_world::world::gamelogic::SKIP_STATE;
fn decay() -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_binary(
        0x822130,
        x(FORTY_NINE_FIFTIETHS_87130C.get()).to_f64(),
        x(ts()).to_f64(),
    ))
}

/// The [-1, 1] clamp of the original (`v <= -1` or NaN gives -1, `v >= 1` gives 1).
fn clamp1(v: f32) -> f32 {
    if jne_mask(x(v), x(MINUS_ONE.get()), 0x41) {
        -1.0
    } else if x(v).fcom(x(ONE.get())) == Cmp::Less {
        v
    } else {
        1.0
    }
}

fn ease(this: GPtr<u8>, o: isize, input: i16, step: f32, k: f32) {
    let v = rd::<f32>(this, o);
    let t = xi(-i32::from(input)).fmul_m(ONE_OVER_128.get());
    wr::<f32>(this, o, f32_of(t.fsub_m(v).fmul_m(step).fmul_m(k).fadd_m(v)));
}

#[hook]
impl Bike {
    /// Nearly stopped (`|forward speed| < 0.01`) with both pedals above 150, except on a BMX
    /// (+0x594 == 10): both applied (+0x7A8 = 1); otherwise forward motion turns a positive pedal
    /// into gas and a negative one into brake, backward motion the reverse.
    #[hook(addr = 0x6BE310, conv = thiscall, name = "CBike::ProcessControlInputs", this = "CBike",
           expect = "83 EC 14 53 55 56 8B F1",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving",
           note = "pow(0.98, timeStep) through orig::x87_binary(0x822130), FSQRT of the speed; the pad pointer is re-fetched per use, as the original")]
    pub fn process_control_inputs(self, ped_type: u32) {
        let id = i32::from(ped_type as u8);
        let m: MatrixLink = self.matrix().get();
        let fwd = f32_of(
            x(self.move_speed().z().read())
                .fmul_m(m.forward().z().read())
                .fadd(x(self.move_speed().y().read()).fmul_m(m.forward().y().read()))
                .fadd(x(self.move_speed().x().read()).fmul_m(m.forward().x().read())),
        );
        if pad_get_exit_vehicle(pad_get_pad((id as u32) as i32)) != 0 {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
        } else {
            let hb = pad_get_hand_brake(pad_get_pad((id as u32) as i32)) != 0;
            let f = rd::<u8>(self.ptr(), 0x428);
            wr::<u8>(self.ptr(), 0x428, (f & !0x20) | if hb { 0x20 } else { 0 });
        }
        let k02 = f32::from_bits(0x3E4C_CCCD);
        let stick = || {
            let t = ts();
            let lr = pad_get_steering_left_right(pad_get_pad((id as u32) as i32));
            ease(self.into(), 0x58C, lr, t, ONE_FIFTH_871300.get());
            let t = ts();
            let ud = pad_get_steering_up_down(pad_get_pad((id as u32) as i32));
            ease(self.into(), 0x650, ud, t, k02);
        };
        let state = g::<i32>(0xC1_CC04);
        if USE_MOUSE_3RD_PERSON.get() != 0 && g::<u8>(0xC1_CC02).read() != 0 {
            pad_get_pad((id as u32) as i32);
            let mut mouse = x(g::<f32>(0xB7_3424).read()).fcom(x(0.0)).test_parity(0x44);
            if !mouse {
                pad_get_pad((id as u32) as i32);
                mouse = x(g::<f32>(0xB7_3428).read()).fcom(x(0.0)).test_parity(0x44);
            }
            if !mouse
                && !jne_mask(x(self.raw_steer_angle().read()).fabs(), x(0.0), 0x41)
                && state.read() == 2
                && pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) == 0
                && pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) == 0
            {
                mouse = true;
            }
            if mouse {
                state.write(2);
                if rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) == 0 {
                    pad_get_pad((id as u32) as i32);
                    let k = MINUS_SEVEN_TWO_THOUSANDTHS_871304.get();
                    self.raw_steer_angle().write(f32_of(x(g::<f32>(0xB7_3424).read()).fmul_m(k).fadd_m(self.raw_steer_angle().read())));
                    pad_get_pad((id as u32) as i32);
                    self.ride_anim_data().lean_fwd().write(f32_of(x(g::<f32>(0xB7_3428).read()).fmul_m(k).fadd_m(self.ride_anim_data().lean_fwd().read())));
                }
                let lim = x(SEVEN_TWENTIETHS_871308.get());
                for o in [0x58Cisize, 0x650] {
                    if x(rd::<f32>(self.ptr(), o)).fabs().fcom(lim) == Cmp::Less || rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) != 0 {
                        wr::<f32>(self.ptr(), o, f32_of(decay().fmul_m(rd::<f32>(self.ptr(), o))));
                    }
                }
            } else if pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) != 0
                || pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) != 0
                || state.read() != 2
            {
                state.write(0);
                stick();
            }
        } else {
            stick();
        }
        self.raw_steer_angle().write(clamp1(self.raw_steer_angle().read()));
        self.ride_anim_data().lean_fwd().write(clamp1(self.ride_anim_data().lean_fwd().read()));
        let acc = i32::from(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16);
        let brk = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
        let pedal = xi(acc - brk).fmul_m(ONE_OVER_255.get());
        let pedal_f = f32_of(pedal);
        let mut a = x(fwd);
        if a.fcom(x(0.0)) == Cmp::Less {
            a = a.fchs();
        }
        if a.fcom(x(f32::from_bits(0x3C23_D70A))) == Cmp::Less {
            let over = |v: i16| !jne_mask(xi(i32::from(v)), x(150.0), 0x41);
            if over(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16)
                && over(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16)
                && (self.sub_kind().read().into_raw() as u32) != 10
            {
                let g1 = i32::from(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16);
                self.gas_pedal().write(f32_of(xi(g1).fmul_m(ONE_OVER_255.get())));
                let b1 = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
                self.brakes_on().write(1);
                self.brake_pedal().write(f32_of(xi(b1).fmul_m(ONE_OVER_255.get())));
            } else {
                self.gas_pedal().write(pedal_f);
                self.brake_pedal().write(0.0);
            }
        } else {
            let fwd_neg = x(fwd).fcom(x(0.0)).c0();
            let ped_neg = pedal.fcom(x(0.0)).c0();
            if !fwd_neg {
                if !ped_neg {
                    self.gas_pedal().write(f32_of(pedal));
                    self.brake_pedal().write(0.0);
                } else {
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(f32_of(pedal.fchs()));
                }
            } else if !ped_neg {
                self.brake_pedal().write(f32_of(pedal));
                self.gas_pedal().write(0.0);
            } else {
                self.gas_pedal().write(f32_of(pedal));
                self.brake_pedal().write(0.0);
            }
        }
        let s = x(self.raw_steer_angle().read());
        let mut sq = s.fmul(s);
        if s.fcom(x(0.0)).c0() {
            sq = sq.fchs();
        }
        g::<f32>(0xC1_C804).write(f32_of(sq));
        let pt = self.auto_pilot().vehicle_recording_id().read();
        if pt < 0 || g::<u8>((0x97_D6C0i64 + i64::from(pt)) as usize).read() != 0 {
            let h = Vehicle::from(self).handling_data().read();
            let a = x(rd::<f32>(h, 0xA0)).fmul_m(PI_OVER_180.get()).fmul_m(g::<f32>(0xC1_C804).read());
            self.steer_angle().write(f32_of(a));
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::COMEDY_CONTROLS) {
            let now = || TIME_MS.get();
            if now() & 0x3C00 < 0x3000 {
                self.gas_pedal().write(1.0);
            }
            if ((now() >> 10).wrapping_add(6) & 0xF) < 12 {
                self.brake_pedal().write(0.0);
            }
            let a = x(self.steer_angle().read());
            self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
            let a = if now() & 0x800 != 0 { a.fadd_m(TWO_TWENTY_FIFTHS.get()) } else { a.fsub_m(THREE_HUNDREDTHS.get()) };
            self.steer_angle().write(f32_of(a));
        }
        if rd::<u16>(pad_get_pad(0), 0x10E) != 0 && SKIP_STATE.get() != 2 {
            self.brake_pedal().write(1.0);
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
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
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_BIKE_PROCESS_CONTROL_INPUTS];
