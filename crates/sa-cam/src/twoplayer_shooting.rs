//! `CCam::Process_Cam_TwoPlayer_InCarAndShooting` (0x519810): player 0's vehicle followed while the
//! other player (the one not driving) aims a screen cursor and fires drive-by shots.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use crate::data;
use sa_core::rdata;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::x87::X87;
use crate::common::{Fpu, g, k, rd, the_camera, wr};
use crate::followped::{ci_pow, fcos, fpatan, fsin};
use crate::twoplayer::{Frame, PLAYER0_PED, PLAYER1_PED, pos_of};
use crate::views::Cam;
use sa_core::views::Matrix;
use sa_core::view::View;
use crate::data::{FOV_DECAY, FOV_SPEED_THRESHOLD, RAISE_OFFSET, RAISE_PITCH, SHOT_SHAKE};
use sa_core::timer::TIME_STEP;
use crate::followcar::CAR_CAM_SETTINGS;
use sa_core::platform::ASPECT_RATIO;


/// `.data` tunables, read at run time: 0.6, 0.4, 0.98, 1.3, 0.4, 0.03, 0.3.
const HELI_RAISE: usize = 0x8CC53C;

const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MINUS_PI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_QUARTER_PI: Global<f32> = sa_core::rdata::QUARTER_PI;
const K_2_OVER_PI: Global<f32> = crate::data::TWO_OVER_PI;
const K_70: u32 = 0x428C_0000;
const K_100: u32 = 0x42C8_0000;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_X_SENSITIVITY: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_Y_SENSITIVITY: Global<f32> = crate::data::F32_3D2F8AF9;
const K_0_004: Global<f32> = crate::data::ONE_OVER_250;
const K_120: Global<f32> = crate::data::ONE_HUNDRED_TWENTY;
const K_0_85: Global<f32> = crate::data::SEVENTEEN_TWENTIETHS;
const K_0_01: u32 = 0x3C23_D70A;
const K_ONE: Global<f32> = sa_core::rdata::ONE;
const K_0_9: u32 = 0x3F66_6666;
const K_MINUS_0_9: u32 = 0xBF66_6666;
const K_HALF: u32 = 0x3F00_0000;
const K_MINUS_0_4: u32 = 0xBECC_CCCD;
const K_0_002: Global<f32> = sa_core::rdata::ONE_OVER_500;
const K_BASE_PITCH: u32 = 0xBEB2_B8C3;
const K_TWO: Global<f32> = crate::data::TWO_862F64;
const K_SPEED_SQ_MIN: Global<f32> = sa_core::rdata::ONE_OVER_10000;
const K_5: u32 = 0x40A0_0000;
const K_3: u32 = 0x4040_0000;
const K_0_96: Global<f32> = crate::data::TWENTY_FOUR_TWENTY_FIFTHS;
const K_PITCH_MIN: u32 = 0xBF86_0A92;
const K_PITCH_MAX: u32 = 0x3F06_0A92;
const K_HELI_PITCH_MAX: u32 = 0x3E32_B8C3;
const K_HALF_DEG2RAD: Global<f32> = crate::data::HALF_A_DEGREE;

/// Frame offsets (from ESP after the four register pushes).
const P: usize = 0x1C;
const ABS_UD: usize = 0x10;
const LEN: usize = 0x14;
const ABS_LR: usize = 0x18;
const EXCESS: usize = 0x28;
const PAD: usize = 0x2C;
const HEADING: usize = 0x30;
const BASE: usize = 0x34;
const WEAPON_INFO: usize = 0x38;
const L: usize = 0x3C;
const TARGET: usize = 0x48;
const OUT_X: usize = 0x4C;
const OUT_Y: usize = 0x50;
const TASK: usize = 0x90;

/// `v` moved towards `goal` by `(goal - v) * (1 - 0.85^ts)`, the step clamped to `ts * 0.01`.
fn pull_towards(this: GPtr<u8>, off: isize, goal: f32) {
    let ts = TIME_STEP.get();
    let mut f = Fpu::new();
    f.fld(K_0_85.get());
    f.fld(ts);
    ci_pow(&mut f);
    f.fsubr_m(K_ONE.get());
    f.fld(goal);
    f.fsub_m(rd::<f32>(this, off));
    f.fmulp(1);
    f.fld(ts);
    f.fmul_m(k(K_0_01));
    let mut m = f.fstp();
    f.fcom_m(m);
    if !f.jne(0x41) {
        f.pop();
        f.fld(m);
    } else {
        f.fld(m);
        f.fchs();
        m = f.fstp();
        f.fcom_m(m);
        if !f.jp(5) {
            f.pop();
            f.fld(m);
        }
    }
    f.fadd_m(rd::<f32>(this, off));
    wr(this, off, f.fstp());
}

/// `(x*x + y*y) + z*z` of the vehicle's move speed on the x87 stack.
fn push_speed_sq(f: &mut Fpu, v: GPtr<u8>) {
    f.fld(rd::<f32>(v, 0x4C));
    f.fld(rd::<f32>(v, 0x48));
    f.fld(rd::<f32>(v, 0x44));
    f.fld_st(0);
    f.fmul_st(1);
    f.fld_st(2);
    f.fmul_st(3);
    f.faddp(1);
    f.fld_st(3);
    f.fmul_st(4);
    f.faddp(1);
}

#[hook]
impl Cam {
    /// Thiscall, no arguments. Only for a vehicle target: V = player 0's vehicle, the shooter is the player
    /// not driving it (pad 1 / player 1 when player 0 drives). The follow-car FOV (speed bonus, decay to
    /// 70, clamp 70..100); the shooter's aim sticks move the screen cursor (+0x108, +0x10C), pulled to the
    /// nearest target within twice the weapon range; the cursor beyond +-0.9 turns the camera (x: the
    /// excess angle, y: alpha), and with idle sticks and no target it re-centres on (0, -0.4). The camera
    /// orbits the vehicle at `len * 0.9 .. len + 2` (`len = 0.5 + 2 |col min y|`, raised by the col model's
    /// height, a heli by its up vector), pitched by the travel slope (blended with `0.96^ts`, clamped),
    /// then avoids the geometry and is rotated by the excess. Firing (pad's car-gun button, a ranged weapon
    /// that is ready, the shooter unable to lean out) builds a stack `CTaskSimpleGangDriveBy` with the
    /// shot's quadrant relative to the vehicle heading, fires it through 0x627CC0 and shakes the camera.
    #[hook(addr = 0x519810, conv = thiscall, name = "CCam::Process_Cam_TwoPlayer_InCarAndShooting", this = "CCam",
           expect = "6A FF 64 A1 00 00 00 00 68 98 C7 83 00",
           route = "L2", hazards = "x87-transcendental",
           note = "FPATAN headings, FSIN / FCOS of the excess angle, FPTAN of the half FOV")]
    pub fn process_cam_two_player_in_car_and_shooting(self) {
        use sa_core::bindings::{cross_product, get_pad, get_weapon_info, vector_sub};
        use sa_world::bindings::{
            aim_weapon_left_right, aim_weapon_up_down, cam_shake_no_pos, entity_get_col_model, gang_drive_by_ctor,
            gang_drive_by_dtor, gang_drive_by_fire, get_vehicle_appearance, pad_get_car_gun_fired, ped_get_weapon_skill,
            placeable_get_heading, vec_mul_assign, vector_add, vector_add_assign, vector_mul_scalar,
            vehicle_can_ped_lean_out, weapon_find_nearest_target_entity_with_screen_coors, weapon_is_type_melee,
            weapon_update,
        };

        let target_entity = self.cam_target_entity().get();
        if rd::<u8>(target_entity.ptr(), 0x36) & 7 != 2 {
            return;
        }
        let ts = || TIME_STEP.get();
        let fov = || self.fov().read();
        let mut fr = Frame([0u32; 0x35]);
        let mut f = Fpu::new();

        let p0 = g::<GPtr<u8>>(PLAYER0_PED).read();
        let veh = rd::<GPtr<u8>>(p0, 0x58C);
        fr.copy_from(P, pos_of(veh));
        let m = Matrix::from(rd::<GPtr<u8>>(veh, 0x14));
        if !m.is_null() {
            f.fld(m.forward().y().read());
            f.fld(m.forward().x().read());
            f.fchs();
            f.fxch(1);
            fpatan(&mut f);
        } else {
            f.fld(rd::<f32>(veh, 0x10));
        }
        f.fsub_m(K_HALF_PI.get());
        let heading = f.fstp();
        fr.s(HEADING, heading);
        let (pad, shooter) = if rd::<GPtr<u8>>(veh, 0x460) == p0 {
            (get_pad(1), g::<GPtr<u8>>(PLAYER1_PED).read())
        } else {
            (get_pad(0), g::<GPtr<u8>>(PLAYER0_PED).read())
        };
        fr.u(PAD, pad.addr() as u32);

        // the follow-car FOV
        let sub_type = rd::<i32>(veh, 0x594);
        if sub_type == 0 || sub_type == 9 {
            let m = Matrix::from(rd::<GPtr<u8>>(veh, 0x14));
            let forward_speed = |f: &mut Fpu, x_first: bool| {
                f.fld(rd::<f32>(veh, 0x4C));
                f.fmul_m(m.forward().z().read());
                f.fld(rd::<f32>(veh, 0x48));
                f.fmul_m(m.forward().y().read());
                f.faddp(1);
                if x_first {
                    f.fld(rd::<f32>(veh, 0x44));
                    f.fmul_m(m.forward().x().read());
                } else {
                    f.fld(m.forward().x().read());
                    f.fmul_m(rd::<f32>(veh, 0x44));
                }
                f.faddp(1);
            };
            forward_speed(&mut f, true);
            f.fcomp_m(FOV_SPEED_THRESHOLD.get());
            if !f.jne(0x41) {
                forward_speed(&mut f, false);
                f.fsub_m(FOV_SPEED_THRESHOLD.get());
                f.fmul_m(ts());
                f.fadd_m(fov());
                self.fov().write(f.fstp());
            }
        }
        f.fld(fov());
        f.fcomp_m(rdata::SEVENTY.get());
        if !f.jne(0x41) {
            f.fld(FOV_DECAY.get());
            f.fld(ts());
            ci_pow(&mut f);
            f.fld(fov());
            f.fsub_m(rdata::SEVENTY.get());
            f.fmul_st(1);
            f.fadd_m(rdata::SEVENTY.get());
            self.fov().write(f.fstp());
            f.pop();
        }
        f.fld(fov());
        f.fcomp_m(rdata::HUNDRED.get());
        if !f.jne(0x41) {
            self.fov().write(f32::from_bits(K_100));
        } else {
            f.fld(fov());
            f.fcomp_m(rdata::SEVENTY.get());
            if !f.jp(5) {
                self.fov().write(f32::from_bits(K_70));
            }
        }

        // the screen cursor
        f.fild(i32::from(aim_weapon_left_right(pad, shooter)));
        let lr = f.fstp();
        f.fild(-i32::from(aim_weapon_up_down(pad, shooter)));
        f.fld(lr);
        f.fabs();
        fr.s(ABS_LR, f.fst());
        f.fld(fov());
        f.fmul_m(K_0_0125.get());
        let sens = f.fst();
        f.fmul_m(K_X_SENSITIVITY.get());
        f.fmul_st(1);
        f.fmul_m(ts());
        f.fmul_m(K_0_004.get());
        f.fmul_m(K_0_004.get());
        f.fmul_m(lr);
        f.fadd_m(self.x_targetting().read());
        self.x_targetting().write(f.fstp());
        f.pop();
        f.fld_st(0);
        f.fabs();
        fr.s(ABS_UD, f.fst());
        f.fld(sens);
        f.fmul_m(K_Y_SENSITIVITY.get());
        f.fmul_st(1);
        f.fmul_m(ts());
        f.fmul_m(K_0_004.get());
        f.fmul_m(K_0_004.get());
        f.fmul_st(2);
        f.fadd_m(self.y_targetting().read());
        self.y_targetting().write(f.fstp());
        f.pop();
        f.pop();

        let weapon = |ped: GPtr<u8>| ped.byte_add(0x5A0 + isize::from(rd::<i8>(ped, 0x718)) * 0x1C);
        let info = get_weapon_info(rd::<i32>(weapon(shooter), 0), ped_get_weapon_skill(shooter));
        fr.u(WEAPON_INFO, info.addr() as u32);
        let sp = pos_of(shooter);
        let range = X87::from_f32(rd::<f32>(info, 8));
        let target = weapon_find_nearest_target_entity_with_screen_coors(
            self.x_targetting().read(),
            self.y_targetting().read(),
            range.fadd(range).to_f32(),
            rd::<f32>(sp, 0),
            rd::<f32>(sp, 4),
            rd::<f32>(sp, 8),
            fr.p(OUT_X).cast(),
            fr.p(OUT_Y).cast(),
        );
        fr.u(TARGET, target.addr() as u32);
        if !target.is_null() {
            f.fld(fr.f(ABS_LR));
            f.fcomp_m(K_120.get());
            let lr_small = !f.jp(5);
            f.fld(fr.f(ABS_UD));
            f.fcomp_m(K_120.get());
            if lr_small && !f.jp(5) {
                pull_towards(self.ptr(), 0x108, fr.f(OUT_X));
                pull_towards(self.ptr(), 0x10C, fr.f(OUT_Y));
            }
        }

        // the cursor's excess beyond +-0.9
        fr.u(EXCESS, 0);
        f.fld(self.x_targetting().read());
        f.fcomp_m(rdata::NINE_TENTHS.get());
        if !f.jne(0x41) {
            f.fld(self.x_targetting().read());
            self.x_targetting().write(f32::from_bits(K_0_9));
            f.fsub_m(rdata::NINE_TENTHS.get());
            fr.s(EXCESS, f.fstp());
        }
        f.fld(self.x_targetting().read());
        f.fcomp_m(rdata::MINUS_NINE_TENTHS.get());
        if !f.jp(5) {
            f.fld(self.x_targetting().read());
            self.x_targetting().write(f32::from_bits(K_MINUS_0_9));
            f.fadd_m(rdata::NINE_TENTHS.get());
            fr.s(EXCESS, f.fstp());
        }
        let tilt = |f: &mut Fpu, add: bool, clamped: u32| {
            f.fld(self.y_targetting().read());
            if add {
                f.fadd_m(rdata::NINE_TENTHS.get());
            } else {
                f.fsub_m(rdata::NINE_TENTHS.get());
            }
            f.fmul_m(ts());
            self.y_targetting().write(f32::from_bits(clamped));
            f.fmul_m(k(K_HALF));
            f.fsubr_m(self.vertical_angle().read());
            self.vertical_angle().write(f.fstp());
        };
        f.fld(self.y_targetting().read());
        f.fcomp_m(rdata::NINE_TENTHS.get());
        if !f.jne(0x41) {
            tilt(&mut f, false, K_0_9);
        }
        f.fld(self.y_targetting().read());
        f.fcomp_m(rdata::MINUS_NINE_TENTHS.get());
        if !f.jp(5) {
            tilt(&mut f, true, K_MINUS_0_9);
        }

        // re-centre with idle sticks and no target
        f.fld(fr.f(ABS_LR));
        f.fcomp_m(K_ONE.get());
        let lr_idle = !f.jp(5);
        f.fld(fr.f(ABS_UD));
        f.fcomp_m(K_ONE.get());
        if lr_idle && !f.jp(5) && target.is_null() {
            f.fld(self.x_targetting().read());
            f.fld(self.y_targetting().read());
            f.fsub_m(data::MINUS_TWO_FIFTHS.get());
            f.fld_st(0);
            f.fmul_st(1);
            f.fld_st(2);
            f.fmul_st(3);
            f.faddp(1);
            f.fsqrt();
            f.fld(ts());
            f.fmul_m(K_0_002.get());
            let s = f.fstp();
            fr.s(ABS_LR, s);
            f.fcom_m(s);
            if !f.jp(5) {
                f.pop();
                self.x_targetting().write(0.0);
                self.y_targetting().write(f32::from_bits(K_MINUS_0_4));
            } else {
                f.fdivr_m(K_ONE.get());
                f.fld(s);
                f.fmul_st(1);
                f.fmul_st(3);
                f.fsubr_m(self.x_targetting().read());
                self.x_targetting().write(f.fstp());
                f.fmul_m(s);
                f.fmul_st(1);
                f.fsubr_m(self.y_targetting().read());
                self.y_targetting().write(f.fstp());
            }
            f.pop();
            f.pop();
        }

        // the orbit distances
        let max_z = rd::<f32>(entity_get_col_model(veh), 0x14);
        fr.s(ABS_LR, max_z);
        f.fld(rd::<f32>(entity_get_col_model(veh), 4));
        f.fabs();
        f.fadd_st(0);
        f.fld(k(K_HALF));
        fr.u(BASE, K_BASE_PITCH);
        f.fadd_st(1);
        fr.s(LEN, f.fstp());
        f.pop();
        if get_vehicle_appearance(veh) == 3 && rd::<u8>(veh, 0x36) & 0xF8 != 0x40 {
            let m = Matrix::from(rd::<GPtr<u8>>(veh, 0x14));
            let raise = || g::<f32>(HELI_RAISE).read();
            f.fld(raise());
            f.fmul_m(m.up().z().read());
            f.fld(raise());
            f.fmul_m(m.up().y().read());
            f.fld(raise());
            f.fmul_m(m.up().x().read());
            fr.s(L, f.fstp());
            f.fxch(1);
            f.fmul_m(max_z);
            let dz = f.fstp();
            f.fmul_m(max_z);
            f.fld(fr.f(L));
            f.fmul_m(max_z);
            f.fadd_m(fr.f(P));
            fr.s(P, f.fstp());
            f.fadd_m(fr.f(P + 4));
            fr.s(P + 4, f.fstp());
            f.fld(dz);
            f.fadd_m(fr.f(P + 8));
            fr.s(P + 8, f.fstp());
        } else {
            f.fld(CAR_CAM_SETTINGS.ptr().cast::<f32>().read());
            f.fmul_m(max_z);
            f.fsub_m(RAISE_OFFSET.get());
            f.fcom_m(0.0);
            if !f.jne(0x41) {
                f.fld(fr.f(P + 8));
                f.fadd_st(1);
                fr.s(P + 8, f.fstp());
                f.fld(fr.f(LEN));
                f.fadd_st(1);
                fr.s(LEN, f.fstp());
                f.fld(RAISE_PITCH.get());
                f.fdiv_m(fr.f(LEN));
                f.fmul_st(1);
                f.fadd_m(fr.f(BASE));
                fr.s(BASE, f.fstp());
            }
            f.pop();
        }
        f.fld(fr.f(LEN));
        f.fmul_m(rdata::NINE_TENTHS.get());
        let min_d = f.fstp();
        fr.s(ABS_UD, min_d);
        f.fld(K_TWO.get());
        self.ca_min_distance().write(min_d);
        f.fadd_m(fr.f(LEN));
        let max_d = f.fstp();
        fr.s(ABS_LR, max_d);
        self.ca_max_distance().write(max_d);

        let src = self.source();
        f.fld(src.y().read());
        f.fsub_m(fr.f(P + 4));
        f.fld(src.x().read());
        f.fsub_m(fr.f(P));
        let dx = f.fst();
        fr.s(L, dx);
        f.fmul_m(dx);
        f.fld_st(1);
        f.fmul_st(2);
        f.faddp(1);
        f.fsqrt();
        self.distance_before_changes().write(f.fst());
        if !f.st(0).fcom(X87::from_f64_exact(0.002)).test_parity(5) {
            f.pop();
            f.fld(K_0_002.get());
        }
        f.fld(fr.f(P + 4));
        f.fsub_m(src.y().read());
        f.fld(fr.f(P));
        f.fsub_m(src.x().read());
        f.fchs();
        f.fxch(1);
        fpatan(&mut f);
        f.fsub_m(K_HALF_PI.get());
        self.horizontal_angle().write(f.fstp());
        f.fcom_m(max_d);
        let scale = if !f.jne(0x41) {
            f.fdivr_m(max_d);
            true
        } else {
            f.fcom_m(min_d);
            if f.jp(5) {
                false
            } else {
                f.fdivr_m(min_d);
                true
            }
        };
        if scale {
            f.fld(fr.f(L));
            f.fmul_st(1);
            f.fadd_m(fr.f(P));
            src.x().write(f.fstp());
            f.fmul_st(1);
            f.fadd_m(fr.f(P + 4));
            src.y().write(f.fstp());
        } else {
            f.pop();
        }
        f.pop();

        // the pitch from the travel slope
        push_speed_sq(&mut f, veh);
        f.fcomp_m(K_SPEED_SQ_MIN.get());
        f.pop();
        f.pop();
        f.pop();
        if !f.jne(0x41) {
            f.fld(rd::<f32>(veh, 0x48));
            f.fld(rd::<f32>(veh, 0x44));
            f.fld_st(0);
            f.fmul_st(1);
            f.fld_st(2);
            f.fmul_st(3);
            f.faddp(1);
            f.fstp_st(2);
            f.pop();
            f.fsqrt();
            f.fld(rd::<f32>(veh, 0x4C));
            f.fxch(1);
            fpatan(&mut f);
            f.fld(k(if rd::<i32>(veh, 0x594) == 3 { K_3 } else { K_5 }));
            push_speed_sq(&mut f, veh);
            f.fstp_st(3);
            f.pop();
            f.pop();
            f.fsqrt();
            f.fsub_m(k(K_0_01));
            f.fmulp(1);
            f.fld(K_ONE.get());
            f.fcomp_st(1);
            if !f.jp(5) {
                f.pop();
                f.fld(K_ONE.get());
            }
            f.fmulp(1);
            f.fadd_m(fr.f(BASE));
            fr.s(BASE, f.fstp());
            f.fld(K_0_96.get());
            f.fld(ts());
            ci_pow(&mut f);
            f.fld(K_ONE.get());
            f.fsub_st(1);
            f.fmul_m(fr.f(BASE));
            f.fxch(1);
            f.fmul_m(self.vertical_angle().read());
            f.faddp(1);
            self.vertical_angle().write(f.fstp());
        }
        let heli = rd::<i32>(veh, 0x594) == 3;
        let hi = k(if heli { K_HELI_PITCH_MAX } else { K_PITCH_MAX });
        f.fld(k(K_PITCH_MIN));
        f.fcom_m(self.vertical_angle().read());
        if !f.jne(0x41) {
            self.vertical_angle().write(f.fstp());
        } else {
            f.pop();
            f.fld(self.vertical_angle().read());
            f.fcomp_m(hi);
            if !f.jne(0x41) {
                self.vertical_angle().write(hi);
            }
        }
        f.fld(self.vertical_angle().read());
        fsin(&mut f);
        f.fmul_m(max_d);
        f.fsubr_m(fr.f(P + 8));
        src.z().write(f.fstp());

        self.rot_cam_if_in_front_car(fr.p(P), heading.to_bits());
        let fudge = self.target_coors_for_fudge_inter();
        for j in 0..3 {
            wr::<u32>(fudge.ptr(), 4 * j, fr.0[P / 4 + j as usize]);
        }
        fr.copy_from(L, src.ptr());
        the_camera().avoid_the_geometry(fr.p(L), fudge.into(), src.into(), self.fov().read().to_bits());

        // rotate the source about the target by the cursor's excess
        f.fld(src.x().read());
        f.fsub_m(fr.f(P));
        f.fld(src.y().read());
        f.fsub_m(fr.f(P + 4));
        f.fld(fr.f(EXCESS));
        fsin(&mut f);
        f.fld_st(0);
        f.fld(fr.f(EXCESS));
        fcos(&mut f);
        let c = f.fstp();
        f.fmul_st(2);
        f.fld(c);
        f.fmul_st(4);
        f.faddp(1);
        let nx = f.fstp();
        f.fld(c);
        f.fmul_st(2);
        f.fxch(1);
        f.fmul_st(3);
        f.fsubp(1);
        f.fstp_st(2);
        f.pop();
        f.fld(nx);
        f.fadd_m(fr.f(P));
        src.x().write(f.fstp());
        f.fadd_m(fr.f(P + 4));
        src.y().write(f.fstp());

        let front = self.front();
        for j in (0..3).rev() {
            f.fld(fr.f(P + 4 * j));
            f.fsub_m(rd::<f32>(src.ptr(), 4 * j as isize));
        }
        self.reset_statics().write(false);
        for j in 0..3 {
            fr.s(P + 4 * j, f.fstp());
            wr::<u32>(front.ptr(), 4 * j as isize, fr.0[P / 4 + j]);
        }
        self.get_vectors_ready_for_rw();

        // the drive-by shot
        if vehicle_can_ped_lean_out(veh, shooter) == 0 {
            weapon_update(weapon(shooter), shooter);
        }
        if pad_get_car_gun_fired(GPtr::from_addr(fr.0[PAD / 4] as usize)) == 0
            || vehicle_can_ped_lean_out(veh, shooter) != 0
            || weapon_is_type_melee(weapon(shooter)) != 0
            || rd::<u32>(weapon(shooter), 4) != 0
        {
            return;
        }
        if !target.is_null() {
            fr.copy_from(P, pos_of(target));
        } else {
            let up = self.up();
            cross_product(fr.p(L), front.into(), up.into());
            f.fld(fov());
            f.fmul_m(K_HALF_DEG2RAD.get());
            let half = f.fst();
            fr.s(TARGET, half);
            let tan = |v: X87| v.fptan().map_or(X87::from_f64_exact(f64::NAN), |(t, _)| t);
            let tan_h = tan(f.pop()).to_f32();
            fr.s(HEADING, tan_h);
            let tan_v = tan(X87::from_f32(half))
                .fdiv(X87::from_f32(ASPECT_RATIO.get()))
                .fmul(X87::from_f32(self.y_targetting().read()))
                .to_f32();
            let t1 = vector_mul_scalar(fr.p(0x84), up.ptr(), tan_v);
            let t2 = vector_mul_scalar(fr.p(0x6C), fr.p(L), self.x_targetting().read());
            let t3 = vector_mul_scalar(fr.p(0x78), t2, tan_h);
            let t4 = vector_add(fr.p(0x60), front.ptr(), t3);
            let t5 = vector_sub(fr.p(0x54), t4, t1);
            for j in 0..3 {
                fr.u(P + 4 * j, rd::<u32>(t5, 4 * j as isize));
            }
            let info = GPtr::<u8>::from_addr(fr.0[WEAPON_INFO / 4] as usize);
            let reach = X87::from_f32(rd::<f32>(info, 8)).fmul(X87::constant(K_3)).to_f32();
            vec_mul_assign(fr.p(P), reach);
            vector_add_assign(fr.p(P), src.ptr());
        }
        fr.0[PAD / 4] = (fr.0[PAD / 4] & !0xFF) | u32::from(shooter != rd::<GPtr<u8>>(veh, 0x468));
        let dy = rd::<u32>(vector_sub(fr.p(0x54), fr.p(P), src.ptr()), 4);
        fr.u(WEAPON_INFO, dy);
        let d = vector_sub(fr.p(0x60), fr.p(P), src.ptr());
        f.fld(rd::<f32>(d, 0));
        f.fchs();
        f.fld(fr.f(WEAPON_INFO));
        fpatan(&mut f);
        fr.s(WEAPON_INFO, f.fstp());
        f.push(X87::from_f64_exact(placeable_get_heading(veh)));
        f.fsubr_m(fr.f(WEAPON_INFO));
        f.fcom_m(K_PI.get());
        if !f.jne(0x41) {
            f.fsub_m(K_2PI.get());
        } else {
            f.fcom_m(K_MINUS_PI.get());
            if !f.jp(5) {
                f.fadd_m(K_2PI.get());
            }
        }
        f.fadd_m(K_QUARTER_PI.get());
        f.fcom_m(0.0);
        if !f.jp(5) {
            f.fadd_m(K_2PI.get());
        }
        f.fmul_m(K_2_OVER_PI.get());
        let quadrant = sa_math::fpu::ftol32(f.pop());

        let task = fr.p(TASK);
        gang_drive_by_ctor(task, GPtr::NULL, GPtr::NULL, K_100, 100, 8, fr.0[PAD / 4]);
        let info = get_weapon_info(rd::<i32>(weapon(shooter), 0), ped_get_weapon_skill(shooter));
        wr(task, 0x30, info);
        wr::<u8>(task, 0x14, quadrant as u8);
        gang_drive_by_fire(task, shooter);
        cam_shake_no_pos((the_camera()).ptr(), SHOT_SHAKE.get());
        gang_drive_by_dtor(task);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_CAM_TWO_PLAYER_IN_CAR_AND_SHOOTING];
