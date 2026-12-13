//! `CQuadBike::ProcessControlInputs`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).

use crate::rdata::{HALF_871AC0, MINUS_SEVEN_TWO_THOUSANDTHS_871AD8, ONE_871AC4, ONE_871AC8, THREE_TWO_THOUSANDTHS_871ACC, ONE_HUNDREDTH_871AD4, FORTY_NINE_FIFTIETHS_871AE0, ZERO_POINT_995};
use sa_core::rdata::{PI_OVER_180, MINUS_ONE, ONE, ONE_OVER_128, QUARTER, ONE_TENTH, ONE_FIFTH, THREE_TENTHS, NINE_TENTHS};
use crate::views::BikeHandlingData;
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::QuadBike;
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, g, jne_mask, jp5, rd, wr, x, xi};

use sa_input::bindings::get_pad as pad_get_pad;
use sa_world::bindings::pad_get_steering_left_right;
use sa_world::bindings::pad_get_steering_up_down;
orig! {
    fn automobile_process_control_inputs(v: GPtr<u8>, ped_type: u32) = thiscall 0x6AD690 => unported;
    fn v_process_control_inputs(v: GPtr<u8>, player: u32) = thiscall vslot 0x60 => unported;
    fn v_slot_114(v: GPtr<u8>) = thiscall vslot 0x114 => unported;
}

use sa_pop::carctrl3::time_step;
use sa_core::timer::TIME_STEP;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::VehicleFlags;
use sa_world::views::AutoPilotCarCtrlFlags;
sa_core::globals! {
    list GLOBALS;
    /// `bDoQuadDamping`
    pub(crate) static DO_QUAD_DAMPING @ 0x8D3450: u8 = 1;
    /// `QUAD_HBSTEER_ANIM_MULT`
    pub(crate) static QUAD_HBSTEER_ANIM_MULT @ 0x8D3454: f32 = -0.4;
    /// `vecQuadResistance`
    pub(crate) static VEC_QUAD_RESISTANCE @ 0x8D3458: f32 = 0.995;
}

fn mouse_state() -> GPtr<i32> {
    g::<i32>(0xC1_CC04)
}

#[hook]
impl QuadBike {
    /// Otherwise (and without mouse steering) the stick's up/down (negated) moves it: `lean +=
    /// (-updown / 128 - lean) * timeStep * 0.2` (skipped when the stick is centred in mouse mode,
    /// which is then left). The result is clamped to [-1, 1] (NaN becomes -1) and zeroed while the
    /// player's controls are disabled (pad +0x10E).
    #[hook(addr = 0x6CE020, conv = thiscall, name = "CQuadBike::ProcessControlInputs", this = "CQuadBike",
           expect = "51 53 8B 5C 24 0C",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving",
           note = "pow(0.98, timeStep) through orig::x87_binary(0x822130); the pad pointer is re-fetched per use, as the original")]
    pub fn process_control_inputs(self, ped_type: u32) {
        automobile_process_control_inputs(self.into(), ped_type);
        let id = i32::from(ped_type as u8);
        let lean = |v: f32| self.ride_anim_data().lean_fwd().write(v);
        let cur = || self.ride_anim_data().lean_fwd().read();
        'clamp: {
            let stick = if USE_MOUSE_3RD_PERSON.get() != 0 && g::<u8>(0xC1_CC02).read() != 0 {
                pad_get_pad((id as u32) as i32);
                let mut mouse = x(g::<f32>(0xB7_3424).read()).fcom(x(0.0)).test_parity(0x44);
                if !mouse {
                    pad_get_pad((id as u32) as i32);
                    mouse = x(g::<f32>(0xB7_3428).read()).fcom(x(0.0)).test_parity(0x44);
                }
                if !mouse
                    && !jne_mask(x(self.raw_steer_angle().read()).fabs(), x(0.0), 0x41)
                    && mouse_state().read() == 2
                    && pad_get_steering_left_right(pad_get_pad((id as u32) as i32)) == 0
                    && pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) == 0
                {
                    mouse = true;
                }
                if mouse {
                    mouse_state().write(2);
                    if rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) == 0 {
                        pad_get_pad((id as u32) as i32);
                        lean(f32_of(x(g::<f32>(0xB7_3428).read()).fmul_m(MINUS_SEVEN_TWO_THOUSANDTHS_871AD8.get()).fadd_m(cur())));
                    }
                    if !jp5(x(cur()).fabs(), x(f32::from_bits(0x3EB3_3333))) || rd::<u16>(pad_get_pad((id as u32) as i32), 0x2C) != 0 {
                        let p = X87::from_f64_exact(sa_core::orig::x87_binary(
                            0x822130,
                            x(FORTY_NINE_FIFTIETHS_871AE0.get()).to_f64(),
                            x(time_step()).to_f64(),
                        ));
                        lean(f32_of(p.fmul_m(cur())));
                    }
                    break 'clamp;
                }
                if pad_get_steering_up_down(pad_get_pad((id as u32) as i32)) == 0 && mouse_state().read() == 2 {
                    break 'clamp;
                }
                let ts = time_step();
                mouse_state().write(0);
                (ts, pad_get_steering_up_down(pad_get_pad((id as u32) as i32)))
            } else {
                let ts = time_step();
                (ts, pad_get_steering_up_down(pad_get_pad((id as u32) as i32)))
            };
            let (ts, ud) = stick;
            let v = xi(-i32::from(ud))
                .fmul_m(ONE_OVER_128.get())
                .fsub_m(cur())
                .fmul_m(ts)
                .fmul_m(ONE_FIFTH.get())
                .fadd_m(cur());
            lean(f32_of(v));
        }
        let v = cur();
        let out = if !jne_mask(x(v), x(MINUS_ONE.get()), 0x41) && jp5(x(v), x(ONE.get())) {
            1.0
        } else if jne_mask(x(v), x(MINUS_ONE.get()), 0x41) {
            -1.0
        } else {
            v
        };
        lean(out);
        if rd::<u16>(pad_get_pad((id as u32) as i32), 0x10E) != 0 {
            self.ride_anim_data().lean_fwd().write(0.0);
        }
    }

    /// Ported from the bytes (gta-reversed calls the original). Only for a player-driven quad
    /// (status 0) while the damping flag 0x8D3450 is set; otherwise (and afterwards)
    /// `CAutomobile::ProcessControl`. The turn speed in the quad's frame `t` (`FUN_0059C810`); the
    /// resistance pair (a, b) and the y weight w (default (0.995 x, 0.5), w 1.0; vecQuadResistance
    /// 0x8D3458): - front wheel counts +0x7D4 and +0x7DC both exactly 1.0 (bit compares): b = 0.995
    /// (0x871ABC); when +0x7D8 or +0x7E0 is below 1.0 and the forward z is positive, a = res.x -
    /// min(|handling.+0x2C - fwd.z| * 0.25, 0.07); otherwise a = 0.995 and w = 1.0 (0x871AC8); -
    /// else rear counts +0x7F8 and +0x800 both 1.0: b = 0.995; forward z negative: a =
    /// (min(|handling.+0x30 - fwd.z| * 0.3, 0.1) + 0.9) * res.x, else a = res.x; - else a = res.x,
    /// b = 0.5.
    ///
    /// , `q2 = res.y / (t.y^2 * w + 1)`, both to the power of the time step (`_CIpow`); `d1 = t.x *
    /// q1' - t.x`, `d2 = t.y * q2' - t.y`. Turn force `-up * d2 * turnMass` at `right + M *
    /// centreOfMass`, then `up * d1 * turnMass` at `forward + M * centreOfMass` (the f32 stores
    /// between the products as the bytes do).
    #[hook(addr = 0x6CDCC0, conv = thiscall, name = "CQuadBike::ProcessControl", this = "CQuadBike", expect = "83 EC 38 53 56 8B F1",
           route = "L2", hazards = "x87-transcendental",
           note = "user-hit (SA:MP web build); two pow(x, timeStep) through orig::x87_binary(0x822130); then CAutomobile::ProcessControl")]
    pub fn process_control(self) {
        use sa_math::fpu::{ge_or_nan, le_or_nan};
        use sa_math::vector::CVector;
        use sa_world::bindings::{multiply3x3, multiply3x3_vm, physical_apply_turn_force};
        if self.info().status().get() == 0 && DO_QUAD_DAMPING.get() != 0 {
            let res_x = VEC_QUAD_RESISTANCE.get();
            let res_y = g::<f32>(0x8D_345C).read();
            let mut w = ONE_871AC4.get();
            let mut t = [0f32; 3];
            multiply3x3_vm(GPtr::from_raw(t.as_mut_ptr()).cast(), self.ptr().byte_add(0x50), GPtr::<u8>::from(self.matrix().read()));
            let one = 0x3F80_0000u32;
            let k995 = ZERO_POINT_995.get();
            let fwd_z = || x(self.matrix().get().forward().z().read());
            let (a, b) = if self.wheels_suspension_compression().at(0).read().to_bits() == one && self.wheels_suspension_compression().at(2).read().to_bits() == one {
                let lifted = !ge_or_nan(x(self.wheels_suspension_compression().at(1).read()), x(1.0)) || !ge_or_nan(x(self.wheels_suspension_compression().at(3).read()), x(1.0));
                if lifted && !le_or_nan(fwd_z(), x(0.0)) {
                    let hd: BikeHandlingData = self.handling().get();
                    let v = x(hd.wheelie_ang().read()).fsub(fwd_z()).fabs().fmul_m(QUARTER.get());
                    let k = f32::from_bits(0x3D8F_5C29);
                    let m = if ge_or_nan(x(k), v) { v } else { x(k) };
                    (m.fsubr_m(res_x), x(k995))
                } else {
                    w = ONE_871AC8.get();
                    (x(k995), x(k995))
                }
            } else if self.wheel_counts().at(1).read().to_bits() == one && self.wheel_counts().at(3).read().to_bits() == one {
                if ge_or_nan(fwd_z(), x(0.0)) {
                    (x(res_x), x(k995))
                } else {
                    let hd: BikeHandlingData = self.handling().get();
                    let v = x(hd.stoppie_ang().read()).fsub(fwd_z()).fabs().fmul_m(THREE_TENTHS.get());
                    let k = f32::from_bits(0x3DCC_CCCD);
                    let m = if ge_or_nan(x(k), v) { v } else { x(k) };
                    (m.fadd_m(NINE_TENTHS.get()).fmul_m(res_x), x(k995))
                }
            } else {
                (x(res_x), x(HALF_871AC0.get()))
            };
            let q1 = f32_of(x(t[0]).fmul_m(t[0]).fmul(b).fadd_m(ONE.get()).fdivr(a));
            let q2 = f32_of(x(t[1]).fmul_m(t[1]).fmul_m(w).fadd_m(ONE.get()).fdivr_m(res_y));
            let ts = time_step();
            let p1 = f32_of(X87::from_f64_exact(sa_core::orig::x87_binary(0x82_2130, f64::from(q1), f64::from(ts))));
            let p2 = X87::from_f64_exact(sa_core::orig::x87_binary(0x82_2130, f64::from(q2), f64::from(ts)));
            let d1 = f32_of(x(t[0]).fmul_m(p1).fsub_m(t[0]));
            let d2 = p2.fmul_m(t[1]).fsub_m(t[1]);
            let m: MatrixLink = self.matrix().get();
            let tm = self.turn_mass().read();
            let up = |k: isize| rd::<f32>(m.into(), 0x20 + 4 * k);
            let nz = f32_of(x(up(2)).fmul_m(MINUS_ONE.get()));
            let fx = f32_of(x(f32_of(x(up(0)).fmul_m(MINUS_ONE.get()).fmul(d2))).fmul_m(tm));
            let fy = f32_of(x(up(1)).fmul_m(MINUS_ONE.get()).fmul(d2).fmul_m(tm));
            let fz = f32_of(x(f32_of(x(nz).fmul(d2))).fmul_m(tm));
            let mut out = [0f32; 3];
            let com = self.ptr().byte_add(0xA4);
            multiply3x3(GPtr::from_raw(out.as_mut_ptr()).cast(), m.into(), com);
            let pt = CVector {
                x: f32_of(x(out[0]).fadd_m(m.right().x().read())),
                y: f32_of(x(out[1]).fadd_m(m.right().y().read())),
                z: f32_of(x(out[2]).fadd_m(m.right().z().read())),
            };
            physical_apply_turn_force(self.into(), CVector { x: fx, y: fy, z: fz }, pt);
            let m: MatrixLink = self.matrix().get();
            let tm = self.turn_mass().read();
            let gz = f32_of(x(d1).fmul_m(m.up().z().read()));
            let gx = f32_of(x(d1).fmul_m(m.up().x().read()).fmul_m(tm));
            let gy = f32_of(x(d1).fmul_m(m.up().y().read()).fmul_m(tm));
            let gz = f32_of(x(gz).fmul_m(tm));
            let mut out = [0f32; 3];
            multiply3x3(GPtr::from_raw(out.as_mut_ptr()).cast(), m.into(), com);
            let pt = CVector {
                x: f32_of(x(m.forward().x().read()).fadd_m(out[0])),
                y: f32_of(x(out[1]).fadd_m(m.forward().y().read())),
                z: f32_of(x(out[2]).fadd_m(m.forward().z().read())),
            };
            physical_apply_turn_force(self.into(), CVector { x: gx, y: gy, z: gz }, pt);
        }
        crate::bindings::automobile_process_control(self.into());
    }
}

fn quad_turn_force(this: GPtr<u8>, axis: GPtr<u8>, k: f32, at: GPtr<u8>) {
    use sa_math::vector::CVector;
    use sa_world::bindings::{physical_apply_turn_force, vector_add, vector_scale};
    let mut p = CVector { x: 0.0, y: 0.0, z: 0.0 };
    let mut f = CVector { x: 0.0, y: 0.0, z: 0.0 };
    vector_add(GPtr::from_raw(&mut p as *mut CVector).cast(), this.byte_add(0xA4), at);
    vector_scale(GPtr::from_raw(&mut f as *mut CVector).cast(), k, axis);
    physical_apply_turn_force(this, f, p);
}

/// As the bytes compute it: the magnitude, and when it is not above 0.1 (or NaN) the magnitude
/// again.
fn quad_speed_capped(this: GPtr<u8>) -> X87 {
    use sa_core::bindings::vector_magnitude;
    let ms = this.byte_add(0x44).cast::<u32>();
    if sa_math::fpu::le_or_nan(X87::from_f64_exact(vector_magnitude(ms)), x(ONE_TENTH.get())) {
        X87::from_f64_exact(vector_magnitude(ms))
    } else {
        x(ONE_TENTH.get())
    }
}

#[hook]
impl QuadBike {
    /// Otherwise the driver's inputs (vtable +0x60 with its ped type) and pad; the lean (+0x99C)
    /// against `dot(turnSpeed, right)`: - lean < 0 and dot < handling +0xC (lean back): F =
    /// turnMass * lean * 0.0015 in the air (+0x960 = 0), else, with no brake and no handbrake,
    /// handling +0x10 * turnMass * lean * min(|moveSpeed|, 0.1) (0 otherwise); - else lean > 0 and
    /// dot > -handling +4 (lean forward): as above with handling +8, the force only while braking;
    /// each applies `up * -(timeStep * F)` at `centreOfMass + forward`.
    #[hook(addr = 0x6CE460, conv = thiscall, name = "CQuadBike::ProcessAI", this = "CQuadBike", expect = "83 EC 1C 53 55 56 8B F1",
           route = "L2", hazards = "x87-transcendental,stack-residue",
           note = "pow(handling+0x1C, timeStep) through orig::x87_binary(0x822130); the original keeps the lean force and the steer value in its own flags-pointer argument slot (not modelled)")]
    pub fn process_ai(self, flags: GPtr<u8>) -> u8 {
        use crate::common::entity_get_col_model;
        use sa_core::bindings::{prune_references, vector_dot_product};
        use sa_math::fpu::{ge_or_nan, gt, le_or_nan};
        use sa_stream::bindings::ped_is_player;
        use sa_world::bindings::{get_pad_from_player, max_f, min_f, pad_get_accelerate, tm_find_active_task_by_type};
        if self.info().status().get() != 0 {
            return crate::trailer_ai::automobile_process_ai(self.into(), flags);
        }
        entity_get_col_model(self.into());
        self.auto_pilot().car_ctrl_flags().write(AutoPilotCarCtrlFlags::from_bits_retain(self.auto_pilot().car_ctrl_flags().read().bits() & 0xFC));
        let rec = self.auto_pilot().vehicle_recording_id().read();
        if rec >= 0 && g::<u8>(0x97_D6C0 + rec as usize).read() == 0 {
            return 0;
        }
        let hd = Vehicle::from(self).handling_data().read();
        for k in 0..3 {
            wr::<u32>(self.ptr(), 0xA4 + 4 * k, rd::<u32>(hd, 0x14 + 4 * k));
        }
        let driver: Ped = self.driver().get();
        if driver.is_null() || ped_is_player(driver.into()) == 0 {
            return 0;
        }
        prune_references(self.into());
        let has = |ty: i32| !tm_find_active_task_by_type(self.driver().get().intelligence().read().byte_add(4), ty).is_null();
        if has(0x329) || has(0x337) || has(0x339) || self.driver().get().ped_state().read() as u32 == 0x3F {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
            self.brake_pedal().write(1.0);
            self.gas_pedal().write(0.0);
            return 0;
        }
        let mut pad = GPtr::<u8>::NULL;
        let driver: Ped = self.driver().get();
        if !driver.is_null() && ped_is_player(driver.into()) != 0 {
            v_process_control_inputs(self.into(), u32::from(rd::<u8>(self.driver().get().into(), 0x598)));
            pad = get_pad_from_player(GPtr::<u8>::from(self.driver().read()));
        }
        let m: MatrixLink = self.matrix().get();
        let mut force = 0f32;
        let dot = vector_dot_product(self.ptr().byte_add(0x50), m.into());
        let lean = || x(self.ride_anim_data().lean_fwd().read());
        let tm = || self.turn_mass().read();
        let lean_force = |off: isize, active: bool| -> f32 {
            if self.num_contact_wheels().read() == 0 {
                f32_of(x(tm()).fmul_m(self.ride_anim_data().lean_fwd().read()).fmul_m(THREE_TWO_THOUSANDTHS_871ACC.get()))
            } else if active {
                let cap = quad_speed_capped(self.into());
                let hd: BikeHandlingData = self.handling().get();
                f32_of(x(rd::<f32>(hd.into(), off)).fmul_m(tm()).fmul_m(self.ride_anim_data().lean_fwd().read()).fmul(cap))
            } else {
                0.0
            }
        };
        let ts = || TIME_STEP.get();
        if !ge_or_nan(lean(), x(0.0)) && !ge_or_nan(dot, x(self.handling().get().lean_bak_com().read())) {
            let brake_free = !sa_math::fpu::fcom_parity(x(self.brake_pedal().read()), x(0.0), 0x44) && !self.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON);
            force = lean_force(0x10, brake_free);
            let k = f32_of(x(ts()).fmul_m(force).fchs());
            quad_turn_force(self.into(), m.ptr().byte_add(0x20), k, m.ptr().byte_add(0x10));
        } else if !le_or_nan(lean(), x(0.0))
            && !le_or_nan(dot, x(self.handling().get().lean_fwd_com().read()).fchs())
        {
            let braking = !le_or_nan(x(self.brake_pedal().read()), x(0.0));
            force = lean_force(8, braking);
            let k = f32_of(x(ts()).fmul_m(force).fchs());
            quad_turn_force(self.into(), m.ptr().byte_add(0x20), k, m.ptr().byte_add(0x10));
        }
        let _ = force;
        let one = 0x3F80_0000u32;
        if [0x7D4, 0x7D8, 0x7DC, 0x7E0].iter().all(|&o| rd::<u32>(self.ptr(), o) == one) && !pad.is_null() {
            let mut s = f32_of(xi(i32::from(sa_world::bindings::pad_get_steering_left_right(pad))).fmul_m(ONE_OVER_128.get()));
            if USE_MOUSE_3RD_PERSON.get() != 0 && !ge_or_nan(x(s).fabs(), x(f32::from_bits(0x3D4C_CCCD))) {
                let v = f32_of(x(g::<f32>(0xB7_3424).read()).fmul_m(ONE_HUNDREDTH_871AD4.get()));
                let r = f32_of(max_f(-1.5, v));
                s = f32_of(min_f(1.5f32.to_bits(), r.to_bits()));
            }
            let k03 = f32::from_bits(0x3CF5_C28F);
            let turns = |d: X87| {
                if !ge_or_nan(d, x(k03)) && !ge_or_nan(x(s), x(0.0)) {
                    true
                } else {
                    gt(d, x(k03).fchs()) && gt(x(s), x(0.0))
                }
            };
            let k = || f32_of(x(ts()).fmul_m(tm()).fmul_m(THREE_TWO_THOUSANDTHS_871ACC.get()).fmul_m(s));
            if self.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
                let m: MatrixLink = self.matrix().get();
                if turns(vector_dot_product(self.ptr().byte_add(0x50), m.ptr().byte_add(0x20))) {
                    quad_turn_force(self.into(), m.into(), k(), m.ptr().byte_add(0x10));
                }
            } else if pad_get_accelerate(pad) as u16 == 0 {
                let m: MatrixLink = self.matrix().get();
                if turns(vector_dot_product(self.ptr().byte_add(0x50), m.ptr().byte_add(0x10))) {
                    quad_turn_force(self.into(), m.into(), k(), m.ptr().byte_add(0x20));
                }
            }
        }
        let hd: BikeHandlingData = self.handling().get();
        let p = X87::from_f64_exact(sa_core::orig::x87_binary(0x82_2130, f64::from(hd.des_lean().read()), f64::from(ts())));
        let a = x(hd.full_anim_lean().read()).fmul_m(self.steer_angle().read());
        let lock = x(rd::<f32>(Vehicle::from(self).handling_data().read(), 0xA0)).fmul_m(PI_OVER_180.get());
        let q = a.fdiv(lock);
        let r = p.fmul_m(self.ride_anim_data().lean_angle().read()).fsub(x(ONE.get()).fsub(p).fmul(q));
        self.ride_anim_data().lean_angle().write(f32_of(r));
        crate::bindings::do_drive_by_shootings(self.into());
        if g::<u8>(0x96_9152).read() != 0 {
            v_slot_114(self.into());
        }
        0
    }

    /// `CAutomobile::PreRender`; the transmission (frame +0x688) from the suspension positions
    /// +0x83C / +0x844 and wheel 1's position (`SetTransmissionRotation(..., false)`); with wheel
    /// 0's position w the front axles through a stack `CMatrix`: frame +0x684 turned about y by
    /// `atan2(+0x838 - w.z, |w.x|)`, frame +0x680 by `-atan2(+0x840 - w.z, |w.x|)` (FPATAN), the
    /// handlebars (+0x68C) about z by `0x8D3454 * steer (+0x9A0)`.
    #[hook(addr = 0x6CEAD0, conv = thiscall, name = "CQuadBike::PreRender", this = "CQuadBike", expect = "6A FF 68 58 86 84 00",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "FPATAN through sa_math::x87; the CMatrix lives on the Rust stack; writes the frames' RwMatrix; the SEH frame is not reproduced")]
    pub fn pre_render(self) {
        use crate::automobile_render::set_transmission_rotation;
        use crate::heli_pre_render::spin;
        use sa_core::bindings::{matrix_set_rotate_y, matrix_set_rotate_z};
        use sa_stream::bindings::get_wheel_posn;
        use sa_world::bindings::matrix_dtor;
        crate::trailer_ai::automobile_pre_render(self.into());
        let mi = crate::common::model_info(i32::from(self.model_index().read() as i16));
        let mut mat = [0u32; 0x12];
        let m = sa_core::field::ptr_of(&mut mat);
        let mut w = [0f32; 3];
        let wp = GPtr::from_raw(w.as_mut_ptr()).cast::<u8>();
        get_wheel_posn(mi, 1, wp, 0);
        set_transmission_rotation(self.into(), self.car_nodes().at(16).read().into(), self.wheel_position().at(1).read(), self.wheel_position().at(3).read(), w[0], w[1], w[2], 0);
        get_wheel_posn(mi, 0, wp, 0);
        let axle = |susp: isize| x(rd::<f32>(self.ptr(), susp)).fsub_m(w[2]).fpatan(x(w[0]).fabs());
        let f = self.car_nodes().at(15).read();
        if !f.is_none() {
            spin(m, f.into(), f32_of(axle(0x838)), matrix_set_rotate_y);
        }
        let f = self.car_nodes().at(14).read();
        if !f.is_none() {
            spin(m, f.into(), f32_of(axle(0x840).fchs()), matrix_set_rotate_y);
        }
        let f = self.car_nodes().at(17).read();
        if !f.is_none() {
            spin(m, f.into(), f32_of(x(QUAD_HBSTEER_ANIM_MULT.get()).fmul_m(self.ride_anim_data().anim_lean_left().read())), matrix_set_rotate_z);
        }
        matrix_dtor(m);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_QUAD_BIKE_PROCESS_CONTROL_INPUTS, HOOK_QUAD_BIKE_PROCESS_CONTROL, HOOK_QUAD_BIKE_PROCESS_AI, HOOK_QUAD_BIKE_PRE_RENDER];
