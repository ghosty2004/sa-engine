//! `CPlane::ProcessControlInputs`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).
//!
//! The body's protection detour (`nop; jmp 0x406AF1` at 0x6CB4F3) is the relocated
//! `cmp word [esi + 0x22], 0x208` and jumps straight back to 0x6CB4F9.

use crate::rdata::{THOUSAND_871900, THREE_TWO_THOUSANDTHS_871908, ONE_FIFTIETH_871904, THREE_TWENTIETHS_87190C, SEVEN_TWENTY_FIFTHS, NINETY_NINE_HUNDREDTHS};
use sa_core::rdata::{PI_OVER_180, HALF, MINUS_ONE, ONE, ONE_OVER_128, ONE_OVER_255, ONE_AND_A_HALF, ONE_TENTH, ONE_FIFTH};
use sa_core::views::MatrixLink;
use crate::views::Plane;
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::{Cmp, X87};

use crate::common::{f32_of, ftol32, g, jne_mask, jp5, rd, wr, x, xi};

use crate::bindings::keep_area_around_player_clear;
use crate::bindings::pad_get_hand_brake;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_pop::bindings::pad_get_look_left;
use sa_pop::bindings::pad_get_look_right;
use sa_world::bindings::pad_get_accelerate;
use sa_world::bindings::pad_get_brake;
use sa_world::bindings::pad_get_steering_left_right;
use sa_world::bindings::pad_get_steering_up_down;
use crate::bindings::plane_set_gear_up;
use sa_pop::bindings::get_car_gun_up_down as pad_get_car_gun_up_down;

use sa_pop::carctrl3::time_step as ts;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::VehicleFlags;
use crate::globals::HARRIER_NOZZLE_ROTATE_LIMIT;
sa_core::globals! {
    list GLOBALS;
    /// `HARRIER_NOZZLE_ROTATERATE`
    pub(crate) static HARRIER_NOZZLE_ROTATERATE @ 0x8D33DC: f32 = 25.0;
}

fn decay() -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_binary(
        0x822130,
        x(NINETY_NINE_HUNDREDTHS.get()).to_f64(),
        x(ts()).to_f64(),
    ))
}

fn ease(this: GPtr<u8>, o: isize, target: X87, step: f32) {
    let v = rd::<f32>(this, o);
    wr::<f32>(this, o, f32_of(target.fsub_m(v).fmul_m(step).fmul_m(ONE_FIFTH.get()).fadd_m(v)));
}

/// The [-1, 1] clamp of the original (`v > -1 && v >= 1` gives 1, `v <= -1` or NaN gives -1).
fn clamp1(v: X87) -> f32 {
    if !jne_mask(v, x(MINUS_ONE.get()), 0x41) && jp5(v, x(ONE.get())) {
        1.0
    } else if jne_mask(v, x(MINUS_ONE.get()), 0x41) {
        -1.0
    } else {
        f32_of(v)
    }
}

fn speed(this: Plane) -> X87 {
    let (mx, my, mz) = (x(this.move_speed().x().read()), x(this.move_speed().y().read()), x(this.move_speed().z().read()));
    mx.fmul(mx).fadd(my.fmul(my)).fadd(mz.fmul(mz)).fsqrt()
}

#[hook]
impl Plane {
    /// The landing gear (+0x9CC) is toggled by a fresh left-shoulder press with all four
    /// suspensions extended (planes whose flying handling +0x30 is below 1, not the RC Baron) and
    /// otherwise animates (retracting from 0 to 1 at 0.02 per step: `SetGearUp` at 1; extending
    /// from -1 to 0, then the wheels back and the air resistance from the handling). Handbrake and
    /// gas are cleared; the brake comes from the brake button while moving forward (`/510` above
    /// 0.35 forward speed, else `/255`), else 0.5 when nearly stopped with both pedals under 10,
    /// else 0. While the player's controls are disabled: handbrake on, full brake, the area cleared
    /// and the speed capped at 0.28.
    #[hook(addr = 0x6CADD0, conv = thiscall, name = "CPlane::ProcessControlInputs", this = "CPlane",
           expect = "83 EC 14 53 55 56",
           route = "L2", hazards = "x87-transcendental,uninit-locals",
           note = "pow(0.99, timeStep) through orig::x87_binary(0x822130); FSQRT of the speed; in mouse flying the look-button roll multiplies by a local the original never wrote on that path (modelled as 0.0, the SPLIT_STACKFILL value)")]
    pub fn process_control_inputs(self, ped_type: u32) {
        let m: MatrixLink = self.matrix().get();
        let fwd = f32_of(
            x(self.move_speed().z().read())
                .fmul_m(m.forward().z().read())
                .fadd(x(self.move_speed().y().read()).fmul_m(m.forward().y().read()))
                .fadd(x(self.move_speed().x().read()).fmul_m(m.forward().x().read())),
        );
        let id = i32::from(ped_type as u8);
        let state = g::<i32>(0xC1_CC04);
        let mut step_local = 0.0f32;
        let stick = |step_local: &mut f32| {
            *step_local = ts();
            state.write(0);
            let lr = pad_get_steering_left_right(pad_get_pad((id as u32) as i32));
            ease(self.into(), 0x990, xi(i32::from(lr)).fmul_m(ONE_OVER_128.get()), *step_local);
            *step_local = ts();
            let ud = pad_get_steering_up_down(pad_get_pad((id as u32) as i32));
            ease(self.into(), 0x98C, xi(i32::from(ud)).fmul_m(ONE_OVER_128.get()), *step_local);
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
                    let k = THREE_TWO_THOUSANDTHS_871908.get();
                    self.steering_left_right().write(f32_of(x(g::<f32>(0xB7_3424).read()).fmul_m(k).fadd_m(self.steering_left_right().read())));
                    pad_get_pad((id as u32) as i32);
                    self.steering_up_down().write(f32_of(x(g::<f32>(0xB7_3428).read()).fmul_m(k).fadd_m(self.steering_up_down().read())));
                }
                let lim = x(THREE_TWENTIETHS_87190C.get());
                if !jp5(x(self.steering_left_right().read()).fabs(), lim) {
                    self.steering_left_right().write(f32_of(decay().fmul_m(self.steering_left_right().read())));
                }
                if !jp5(x(self.steering_up_down().read()).fabs(), lim) {
                    self.steering_up_down().write(f32_of(decay().fmul_m(self.steering_up_down().read())));
                }
            } else if pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) != 0
                || pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) != 0
                || state.read() != 2
            {
                stick(&mut step_local);
            }
        } else {
            stick(&mut step_local);
        }
        self.steering_left_right().write(clamp1(x(self.steering_left_right().read())));
        self.steering_up_down().write(clamp1(x(self.steering_up_down().read())));
        let vortex = (self.model_index().read() as i16) == 0x21B;
        let roll = self.left_right_skid().read();
        let eased = |target: X87, extra: f32, step_local: f32| {
            target
                .fsub_m(roll)
                .fmul_m(extra)
                .fmul_m(step_local)
                .fmul_m(ONE_FIFTH.get())
                .fadd_m(roll)
        };
        let r = if vortex {
            step_local = ts();
            let lr = pad_get_steering_left_right(pad_get_pad((id as u32) as i32));
            let v = xi(i32::from(lr)).fmul_m(ONE_OVER_128.get()).fsub_m(roll).fmul_m(step_local);
            let v = v.fmul_m(ONE_FIFTH.get()).fadd_m(roll);
            self.left_right_skid().write(f32_of(v));
            clamp1(v)
        } else {
            let right = f32_of(xi(i32::from(pad_get_look_right(pad_get_pad((id as u32) as i32)))));
            let v = if pad_get_look_left(pad_get_pad((id as u32) as i32)) != 0 { eased(x(MINUS_ONE.get()), ts(), step_local) } else { eased(x(right), ts(), step_local) };
            self.left_right_skid().write(f32_of(v));
            clamp1(v)
        };
        self.left_right_skid().write(r);
        let mut t = x(ONE.get()).fsub_m(fwd);
        if !jne_mask(x(ONE_TENTH.get()), t, 0x41) {
            t = x(ONE_TENTH.get());
        }
        let h = Vehicle::from(self).handling_data().read();
        let steer = x(rd::<f32>(h, 0xA0)).fmul_m(PI_OVER_180.get()).fmul_m(self.left_right_skid().read()).fmul(t).fchs();
        self.steer_angle().write(f32_of(steer));
        if vortex && pad_get_hand_brake(pad_get_pad((id as u32) as i32)) != 0 {
            self.steer_angle().write(f32_of(x(self.steer_angle().read()).fmul_m(ONE_AND_A_HALF.get())));
            self.left_right_skid().write(f32_of(x(self.left_right_skid().read()).fmul_m(ONE_AND_A_HALF.get())));
        }
        let acc = i32::from(pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16);
        let brk = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
        self.acceleration_break_status().write(f32_of(xi(acc - brk).fmul_m(ONE_OVER_255.get())));
        gear(self.into(), id);
        if (self.model_index().read() as i16) == 0x208 {
            thrust(self, id);
        }
        self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
        self.gas_pedal().write(0.0);
        let mut braked = false;
        if !jne_mask(x(fwd), x(0.0), 0x41) && pad_get_brake(pad_get_pad((id as u32) as i32)) as i16 != 0 {
            let b = i32::from(pad_get_brake(pad_get_pad((id as u32) as i32)) as i16);
            let k = if !jne_mask(x(fwd), x(f32::from_bits(0x3EB3_3333)), 0x41) { 0x3B00_8081 } else { 0x3B80_8081 };
            self.brake_pedal().write(f32_of(xi(b).fmul_m(f32::from_bits(k))));
            braked = true;
        }
        if !braked {
            let slow = speed(self).fcom(x(ONE_TENTH.get())) == Cmp::Less;
            let idle = slow && (pad_get_brake(pad_get_pad((id as u32) as i32)) as i16) < 10 && (pad_get_accelerate(pad_get_pad((id as u32) as i32)) as i16) < 10;
            self.brake_pedal().write(f32::from_bits(if idle { 0x3F00_0000 } else { 0 }));
        }
        if rd::<u16>(pad_get_pad((id as u32) as i32), 0x10E) != 0 {
            self.brake_pedal().write(1.0);
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
            self.gas_pedal().write(0.0);
            keep_area_around_player_clear(find_player_ped(-1));
            let s = speed(self);
            let cap = SEVEN_TWENTY_FIFTHS.get();
            if !jne_mask(s, x(cap), 0x41) {
                let f = s.fdivr_m(cap);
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

fn gear(this: GPtr<u8>, id: i32) {
    let plane = Plane::from(this);
    let pad = pad_get_pad((id as u32) as i32);
    let one = 0x3F80_0000u32;
    let rate = || x(ts()).fmul_m(ONE_FIFTIETH_871904.get());
    let set_wheels = |v: u8| {
        for o in 0x5A5isize..=0x5A8 {
            wr::<u8>(this, o, v);
        }
    };
    let toggle = rd::<u16>(pad, 0x26) != 0
        && rd::<u16>(pad, 0x56) == 0
        && [0x7D4isize, 0x7D8, 0x7DC, 0x7E0].iter().all(|&o| rd::<u32>(this, o) == one)
        && !jp5(x(plane.flying_handling_data().get().gear_up_r().read()), x(ONE.get()))
        && plane.model_index().read() as i16 != 0x1D0;
    let g9 = plane.landing_gear_angle().read();
    if toggle {
        if !x(g9).fcom(x(0.0)).test_parity(0x44) {
            set_wheels(2);
            plane.landing_gear_angle().write(f32_of(rate().fadd_m(plane.landing_gear_angle().read())));
        } else if plane.landing_gear_angle().bits().read() == one {
            plane.landing_gear_angle().write(f32_of(rate().fsub_m(ONE.get())));
        } else {
            plane.landing_gear_angle().write(f32_of(x(g9).fmul_m(MINUS_ONE.get())));
        }
        return;
    }
    if x(g9).fcom(x(0.0)) == Cmp::Less {
        let v = rate().fadd_m(plane.landing_gear_angle().read());
        plane.landing_gear_angle().write(f32_of(v));
        if !v.fcom(x(0.0)).c0() {
            let h = plane.handling_data().get();
            plane.landing_gear_angle().write(0.0);
            let air = x(h.drag_mult().read()).fdiv_m(THOUSAND_871900.get());
            set_wheels(0);
            plane.air_resistance().write(f32_of(air.fmul_m(HALF.get())));
        }
    } else if !jne_mask(x(g9), x(0.0), 0x41) && !jp5(x(plane.landing_gear_angle().read()), x(ONE.get())) {
        let v = rate().fadd_m(plane.landing_gear_angle().read());
        plane.landing_gear_angle().write(f32_of(v));
        if !v.fcom(x(ONE.get())).c0() {
            plane_set_gear_up(this.into());
        }
    }
}

fn thrust(this: Plane, id: i32) {
    if !jne_mask(xi(i32::from(pad_get_car_gun_up_down(pad_get_pad((id as u32) as i32)))).fabs(), x(10.0), 0x41) {
        this.misc_component_angle_prev().write(this.misc_component_angle().read());
        let delta = || {
            let ud = pad_get_car_gun_up_down(pad_get_pad((id as u32) as i32));
            let d = ftol32(xi(i32::from(ud)).fmul_m(ts()).fmul_m(HARRIER_NOZZLE_ROTATERATE.get()).fmul_m(ONE_OVER_128.get()));
            i32::from(d as i16) + i32::from(this.misc_component_angle().read())
        };
        let v = if delta() < 0 { 0 } else { delta() };
        this.misc_component_angle().write(v as u16);
        let cap = HARRIER_NOZZLE_ROTATE_LIMIT.get();
        if i32::from(v as u16) > i32::from(cap) {
            this.misc_component_angle().write(cap as u16);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PLANE_PROCESS_CONTROL_INPUTS];
