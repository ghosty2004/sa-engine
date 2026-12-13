//! FRONTIER-2 (batch `frontier2-4`): `CCam::Process_M16_1stPerson` (0x5105C0), the first-person weapon aim camera
//! (modes 7 sniper, 0x2E camera, and the other first-person aim modes, on foot or in a drive-by from a vehicle).
//! Ported from the 1.0 US bytes (gta-reversed does not reverse it). Same technique as [`crate::rocket`]: a frame
//! array at the original's `B`-relative offsets (B = ESP after the four register pushes; the argument slots `B+0x60`
//! and up are reused as scratch) and the [`Fpu`] machine.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::platform::SCENE_CAMERA;
use sa_core::{hook, orig};

use crate::camcol::set_near_clip_raw;
use sa_world::collision::sphere_cast::ensure_matrix as inline_matrix;
use crate::cammodes::ped_get_bone_position;
use crate::camproc::get_pad;
use crate::common::{Fpu, g, k, rd, wr};
use crate::followped::{ci_asin, ci_pow, copy3, d, fcos, fpatan, fsin, ped_is_player, push_st0};
use crate::pedonpc::{pad_sniper_zoom_in, pad_sniper_zoom_out};
use crate::rocket::{entity_update_rp_h_anim, entity_update_rw_frame, get_is_line_of_sight_clear, matrix_update_rw_matrix, pad_look_around_left_right, pad_look_around_up_down, simple_transform_update_rw_matrix};
use crate::bindings::set_heli_orientation;
use sa_world::bindings::{placeable_get_heading, placeable_get_matrix, ped_position_attached_ped};
use crate::views::Cam;
use sa_core::view::View;
use crate::data::{ALPHA_LIMIT, MOUSE_WHEEL, SHAKE_DURATION, SHAKE_PERIOD, SMOOTH_FAST, SMOOTH_SLOW, S_FFEC, S_FFF0, S_NEAR_CLIP_SET, S_TARGET_FOV, UW_A};
use sa_core::timer::TIME_MS;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;
use crate::globals::DRIVEBY_TURN;
use crate::globals::DRIVEBY_HEADING;
use crate::data::MOUSE_ACCEL_VERTICAL;
use crate::data::UW_B;
use crate::data::UW_G;
use crate::data::UW_R;
use sa_core::mvpb_app::CAMERA_BLUR_TYPE;

orig! {
    /// `CControllerConfigManager::GetMouseButtonAssociatedWithAction(e_ControllerAction)` (0x52F580, `ret 4`)
    fn mouse_button_for_action(ccm: GPtr<u8>, action: i32) -> i32 = thiscall 0x52F580 => unported;
}

/// `ControlsManager` (0xB70198); the mouse wheel (0xB73420) and the mouse x / y deltas (0xB73424 / 0xB73428);
/// `CCamera::m_bUseMouse3rdPerson` (0xB6EC2E) and the mouse accelerations (0xB6EC18 vertical, 0xB6EC1C horizontal).
const CONTROLS_MANAGER: usize = 0xB70198;
const MOUSE_X: usize = 0xB73424;
const MOUSE_Y: usize = 0xB73428;
const TIME_STEP: usize = 0xB7CB5C;
const CAMERA_TARGET: usize = 0xB6F980;
const SHAKE_DECAY: usize = 0x8CC47C;
const SHAKE_SCALE: usize = 0x8CC480;
const DUCK_FWD: usize = 0x8CC7BC;
const DUCK_RIGHT: usize = 0x8CC7B8;

const K_0: Global<f32> = sa_core::rdata::ZERO;
const K_1: Global<f32> = sa_core::rdata::ONE;
const K_M1: Global<f32> = sa_core::rdata::MINUS_ONE;
const K_0_1: Global<f32> = sa_core::rdata::ONE_TENTH;
const K_0_3: Global<f32> = sa_core::rdata::THREE_TENTHS;
const K_0_4: Global<f32> = sa_core::rdata::TWO_FIFTHS;
const K_0_5: Global<f32> = sa_core::rdata::HALF;
const K_2: Global<f32> = sa_core::rdata::TWO;
const K_3: Global<f32> = sa_core::rdata::THREE;
const K_M3: Global<f32> = sa_core::rdata::MINUS_THREE;
const K_7: Global<f32> = crate::data::SEVEN;
const K_15: Global<f32> = sa_core::rdata::FIFTEEN;
const K_70: Global<f32> = sa_core::rdata::SEVENTY;
const K_255: Global<f32> = sa_core::rdata::TWO_HUNDRED_FIFTY_FIVE;
const K_10000: Global<f32> = sa_core::rdata::TEN_THOUSAND;
const K_0_0001: Global<f32> = sa_core::rdata::ONE_OVER_10000;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_0_04: Global<f32> = sa_core::rdata::ONE_OVER_25;
const K_1_128: Global<f32> = sa_core::rdata::ONE_OVER_128;
const K_DB_UD: Global<f32> = crate::data::ZERO_POINT_034285713;
const K_UD_SCALE: Global<f32> = crate::data::ONE_TWENTY_TWO_THOUSAND_FIVE_HUNDREDTH;
const K_1_14: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_LR_SCALE: Global<f32> = crate::data::F32_3D6A0EA1;
const K_2_32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_M_PI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_0_05: Global<f32> = crate::data::ONE_TWENTIETH_862F48;
const K_0_75: Global<f32> = crate::data::THREE_QUARTERS;
const K_HELI: u32 = 0x3DCC_CCCD; // 0.1 [0x862F4C]
const K_ALPHA_MAX: Global<f32> = crate::data::THIRD_PI;
const K_ALPHA_MIN: Global<f32> = crate::data::F32_BFBF0243;
const K_LOS_BETA: Global<f32> = crate::data::THIRTY_FIVE_DEGREES;
const K_LOS_ALPHA: Global<f32> = crate::data::ZERO_POINT_34906587;
const K_NEAR_FOV: Global<f32> = crate::data::THREE_TWENTIETHS;

/// `fld` of a frame / object dword.
fn fl(f: &mut Fpu, p: GPtr<u8>, off: isize) {
    f.fld(rd(p, off));
}

/// `fstp dword [p+off]`.
fn st(f: &mut Fpu, p: GPtr<u8>, off: isize) {
    wr::<f32>(p, off, f.fstp());
}

/// The ped's RW matrix (from its matrix or simple transform), frame and animation (0x511157 / 0x51159C).
fn update_ped_rw(t: GPtr<u8>) {
    let rw = rd::<GPtr<u8>>(t, 0x18);
    if !rw.is_null() {
        let rwm = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let m = rd::<GPtr<u8>>(t, 0x14);
        if !m.is_null() {
            matrix_update_rw_matrix(m, rwm);
        } else {
            simple_transform_update_rw_matrix(t.byte_add(4), rwm);
        }
    }
}

#[hook]
impl Cam {
    /// Thiscall, `ret 0x10`. A non-ped target does nothing. Order of calls, re-reads and x87 operations as
    /// in the bytes:
    /// - drive-by = the target is a player attached to an entity (+0xFC);
    /// - reset: beta from the drive-by heading (0xA4449C) or the ped's heading - pi/2 (unless the
    ///   3rd-person mouse is on, the ped has no target entity and it is no drive-by: then neither beta nor
    ///   alpha), alpha 0, beta2 = heading - pi/2, statics cleared, collision checks on, FOV speed / shake
    ///   angles 0, the target FOV = the FOV;
    /// - modes 7 / 0x2E: the zoom ([`zoom`]); other modes FOV 70;
    /// - a drive-by turns beta by the pending heading (0xA44498) ([`driveby_turn`]);
    /// - the look input ([`look_input`]): mouse (`dB = mx * -3 * FOV*0.0125 * accelH`, `dA = my * 3 *
    ///   FOV*0.0125 * accelV`; zero while the pad's +0x10E / +0x117 are set or the time step is not
    ///   positive) or pad (drive-by: `|LR/128| * (FOV*0.0125 * 0.04) * ts * LR/128` and the up/down
    ///   analogue; on foot the squared stick formulas), smoothed with `pow(0.8 or 0.5, ts)` into +0xC0 /
    ///   +0xB0; `ClipBeta`;
    /// - the shake (+0x120): `cos(2pi (now - start) / 800) * 0.1` times the amplitudes, which decay by
    ///   `0.95^ts`; over after 600 ms;
    /// - source and limits: drive-by ([`driveby_source`]) or on foot ([`on_foot_source`]); alpha within
    ///   +-1.2;
    /// - front from alpha / beta; the line-of-sight checks set the near clip ([`near_clip`]);
    ///   `GetVectorsReadyForRW`; the camera target's rotations = `atan2(-front.x, front.y)`.
    #[hook(addr = 0x5105C0, conv = thiscall, name = "CCam::Process_M16_1stPerson", expect = "83 EC 4C 56 8B F1", this = "CCam",
           route = "L3-only", hazards = "x87-transcendental",
           note = "fsin / fcos / fpatan / _CIasin / _CIpow on the sa-math models; the frame lives in a Rust array")]
    pub fn process_m16_1st_person(self, target: GPtr<u8>, _o: u32, _sv: u32, _svw: u32) {
        let mut fr = [0u32; 0x24];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        let mut fpu = Fpu::new();
        let f = &mut fpu;
        let t = self.cam_target_entity().get();
        if rd::<u8>(t.ptr(), 0x36) & 7 != 3 {
            return;
        }
        wr::<u32>(b, 0x24, K_ALPHA_MAX.get().to_bits());
        wr::<u32>(b, 0x28, 0x3FBF_0243);
        wr::<u32>(b, 0x14, K_0_1.get().to_bits());
        wr::<u32>(b, 0x18, 0x3E99_999A);
        wr::<u8>(b, 0x13, 0);
        let mut bl = 0u8;
        if ped_is_player(t.ptr()) != 0 && !rd::<GPtr<u8>>(self.cam_target_entity().get().ptr(), 0xFC).is_null() {
            wr::<u8>(b, 0x13, 1);
            bl = 1;
        }
        copy3(b.byte_add(0x38), target);
        if self.reset_statics().read() {
            let mouse_no_target =
                USE_MOUSE_3RD_PERSON.get() != 0 && rd::<GPtr<u8>>(self.cam_target_entity().get().ptr(), 0x71C).is_null();
            let set_alpha = if mouse_no_target {
                if bl != 0 {
                    self.horizontal_angle().write(f32::from_bits(DRIVEBY_HEADING.get()));
                    true
                } else {
                    false
                }
            } else {
                if bl != 0 {
                    self.horizontal_angle().write(f32::from_bits(DRIVEBY_HEADING.get()));
                } else {
                    fl(f, self.cam_target_entity().get().ptr(), 0x558);
                    f.fsub_m(K_HALF_PI.get());
                    st(f, self.ptr(), 0xBC);
                }
                true
            };
            if set_alpha {
                self.vertical_angle().write(0.0);
            }
            fl(f, self.cam_target_entity().get().ptr(), 0x558);
            let fov = self.fov().read().to_bits();
            f.fsub_m(K_HALF_PI.get());
            self.reset_statics().write(false);
            S_NEAR_CLIP_SET.set(0);
            S_FFF0.set(0);
            st(f, self.ptr(), 0xA8);
            S_FFEC.set(0);
            self.collision_checks_on().write(true);
            self.fov_speed().write(0.0);
            S_TARGET_FOV.set(fov);
            self.alpha_speed().write(0.0);
            self.beta_speed().write(0.0);
        }
        let mode = self.mode().read() as i16;
        if mode == 7 || mode == 0x2E {
            zoom(self.ptr(), f);
            bl = rd::<u8>(b, 0x13);
        } else {
            self.fov().write(K_70.get());
        }
        if bl != 0 {
            driveby_turn(self.ptr(), f);
        }
        look_input(self.ptr(), b, f, bl);
        shake(self.ptr(), f);
        let t = self.cam_target_entity().get();
        if rd::<u32>(t.ptr(), 0x46C) & 0x400_0000 != 0 {
            wr::<u32>(b, 0x18, 0x3F4C_CCCD);
        }
        if rd::<u8>(b, 0x13) != 0 {
            driveby_source(self, b, f, t.ptr());
        } else {
            on_foot_source(self, b, f, t.ptr());
        }
        // 0x51176E: alpha within +-1.2
        f.fld(d(ALPHA_LIMIT.addr() as usize));
        f.fchs();
        f.fcom_m(self.vertical_angle().read());
        if !f.jne(0x41) {
            st(f, self.ptr(), 0xAC);
        } else {
            f.fstp_st(0);
            fl(f, self.ptr(), 0xAC);
            f.fcomp_m(d(ALPHA_LIMIT.addr() as usize));
            if !f.jne(0x41) {
                self.vertical_angle().write(f32::from_bits(ALPHA_LIMIT.get()));
            }
        }
        // 0x5117AB: front from alpha / beta, the aim point 3 ahead (B+0x38), the source 0.4 ahead
        let front = self.front();
        let src = self.source();
        fl(f, self.ptr(), 0xAC);
        fcos(f);
        fl(f, self.ptr(), 0xBC);
        fcos(f);
        f.fmul_st(1);
        f.fchs();
        st(f, b, 0x2C);
        front.x().write(f32::from_bits(rd::<u32>(b, 0x2C)));
        fl(f, self.ptr(), 0xBC);
        fsin(f);
        f.fmul_st(1);
        f.fchs();
        st(f, b, 0x30);
        front.y().write(f32::from_bits(rd::<u32>(b, 0x30)));
        f.fstp_st(0);
        fl(f, self.ptr(), 0xAC);
        fsin(f);
        st(f, b, 0x34);
        front.z().write(f32::from_bits(rd::<u32>(b, 0x34)));
        scaled_front(f, front.ptr(), K_3.get().to_bits(), b);
        f.fxch(1);
        f.fadd_m(src.x().read());
        st(f, b, 0x2C);
        wr::<u32>(b, 0x38, rd::<u32>(b, 0x2C));
        f.fadd_m(src.y().read());
        st(f, b, 0x30);
        fl(f, b, 0x58);
        wr::<u32>(b, 0x3C, rd::<u32>(b, 0x30));
        f.fadd_m(src.z().read());
        st(f, b, 0x34);
        wr::<u32>(b, 0x40, rd::<u32>(b, 0x34));
        add_scaled_front(f, front.into(), src.into(), b, K_0_4.get().to_bits());
        near_clip(self.ptr(), b, f);
        // 0x511AC1: the source back by 0.4 of the front
        scaled_front(f, front.ptr(), K_0_4.get().to_bits(), b);
        fl(f, src.ptr(), 0);
        f.fsub_st(2);
        st(f, src.ptr(), 0);
        fl(f, src.ptr(), 4);
        f.fsub_st(1);
        st(f, src.ptr(), 4);
        f.fstp_st(0);
        f.fstp_st(0);
        fl(f, src.ptr(), 8);
        f.fsub_m(rd(b, 0x58));
        st(f, src.ptr(), 8);
        self.get_vectors_ready_for_rw();
        fl(f, front.ptr(), 0);
        f.fchs();
        fl(f, self.ptr(), 0x194);
        fpatan(f);
        f.fld_st(0);
        st(f, g::<GPtr<u8>>(CAMERA_TARGET).read(), 0x558);
        st(f, g::<GPtr<u8>>(CAMERA_TARGET).read(), 0x55C);
    }
}

/// `fld front[i]; fmul k` for x, y, z, then `fstp [B+0x58]` of z: the stack holds `y*k` on top of `x*k`.
fn scaled_front(f: &mut Fpu, front: GPtr<u8>, kk: u32, b: GPtr<u8>) {
    fl(f, front, 0);
    f.fmul_m(k(kk));
    fl(f, front, 4);
    f.fmul_m(k(kk));
    fl(f, front, 8);
    f.fmul_m(k(kk));
    st(f, b, 0x58);
}

/// `src += front * kk` (each component through the stack, z via B+0x58).
fn add_scaled_front(f: &mut Fpu, front: GPtr<u8>, src: GPtr<u8>, b: GPtr<u8>, kk: u32) {
    scaled_front(f, front, kk, b);
    f.fxch(1);
    f.fadd_m(rd(src, 0));
    st(f, src, 0);
    f.fadd_m(rd(src, 4));
    st(f, src, 4);
    fl(f, b, 0x58);
    f.fadd_m(rd(src, 8));
    st(f, src, 8);
}

/// Modes 7 / 0x2E (0x51071C): the mouse wheel zooms when it is bound to zoom in / out (actions 8 / 9 with buttons 4
/// / 5): the target FOV (0xB6FFE8) times / divided by `(|wheel| * 7 + 10000) * 0.0001`; otherwise the pad's sniper
/// zoom out / in scales the FOV by `(ts * 255 + 10000) * 0.0001` (target = FOV), else the FOV follows the target
/// (`WellBufferMe(target, &FOV, &speed, 0.5, 0.25, false)` when more than 0.5 apart). FOV and target within [15 (3
/// for the camera, 0x2E), 70]; the cross-hair colour statics.
fn zoom(this: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let zoom_in_button = mouse_button_for_action(GPtr::from_addr(CONTROLS_MANAGER), 8);
    let zoom_out_button = mouse_button_for_action(GPtr::from_addr(CONTROLS_MANAGER), 9);
    let wheel = |f: &mut Fpu| {
        let w = MOUSE_WHEEL.get();
        let _ = get_pad(0);
        f.fld(f32::from_bits(w));
    };
    let wheel_pos = |f: &mut Fpu| {
        wheel(f);
        f.fcomp_m(K_0.get());
        !f.jne(0x41)
    };
    let wheel_neg = |f: &mut Fpu| {
        wheel(f);
        f.fcomp_m(K_0.get());
        !f.jp(0x5)
    };
    let wheel_step = |f: &mut Fpu| {
        wheel(f);
        f.fabs();
        f.fmul_m(K_7.get());
        f.fadd_m(K_10000.get());
    };
    let mut used_wheel = false;
    if (wheel_pos(f) && zoom_out_button == 4) || (wheel_neg(f) && zoom_out_button == 5) {
        wheel_step(f);
        f.fmul_m(d(S_TARGET_FOV.addr() as usize));
        f.fmul_m(K_0_0001.get());
        wr::<f32>(GPtr::from_addr(S_TARGET_FOV.addr() as usize), 0, f.fstp());
        used_wheel = true;
    } else if (wheel_pos(f) && zoom_in_button == 4) || (wheel_neg(f) && zoom_in_button == 5) {
        wheel_step(f);
        f.fmul_m(K_0_0001.get());
        f.fdivr_m(d(S_TARGET_FOV.addr() as usize));
        wr::<f32>(GPtr::from_addr(S_TARGET_FOV.addr() as usize), 0, f.fstp());
        used_wheel = true;
    }
    let fov = this.byte_add(0xB4);
    let step = |f: &mut Fpu| {
        f.fld(d(TIME_STEP));
        f.fmul_m(K_255.get());
        f.fadd_m(K_10000.get());
    };
    let mut reset_speed = true;
    if pad_sniper_zoom_out(get_pad(0)) != 0 && !used_wheel {
        step(f);
        f.fmul_m(rd(fov, 0));
        f.fmul_m(K_0_0001.get());
        st(f, fov, 0);
        S_TARGET_FOV.set(rd::<u32>(fov, 0));
    } else if pad_sniper_zoom_in(get_pad(0)) != 0 && !used_wheel {
        step(f);
        f.fmul_m(K_0_0001.get());
        f.fdivr_m(rd(fov, 0));
        st(f, fov, 0);
        S_TARGET_FOV.set(rd::<u32>(fov, 0));
    } else {
        f.fld(d(S_TARGET_FOV.addr() as usize));
        f.fsub_m(rd(fov, 0));
        f.fabs();
        f.fcomp_m(K_0_5.get());
        if !f.jne(0x41) {
            Cam::well_buffer_me(d(S_TARGET_FOV.addr() as usize), fov.cast(), this.byte_add(0xB8).cast(), f32::from_bits(0x3F00_0000), f32::from_bits(0x3E80_0000), 0);
            reset_speed = false;
        }
    }
    if reset_speed {
        cam.fov_speed().write(0.0);
    }
    // 0x51089B: the upper limit 70 for the FOV and the target
    f.fld(rd(fov, 0));
    f.fcomp_m(K_70.get());
    if !f.jne(0x41) {
        wr::<u32>(fov, 0, K_70.get().to_bits());
    }
    f.fld(d(S_TARGET_FOV.addr() as usize));
    f.fcomp_m(K_70.get());
    if !f.jne(0x41) {
        S_TARGET_FOV.set(K_70.get().to_bits());
    } else {
        let low = if cam.mode().read() as i16 == 0x2E { K_3 } else { K_15 };
        f.fld(rd(fov, 0));
        f.fcomp_m(low.get());
        if !f.jp(0x5) {
            wr::<u32>(fov, 0, low.get().to_bits());
        }
        f.fld(d(S_TARGET_FOV.addr() as usize));
        f.fcomp_m(low.get());
        if !f.jp(0x5) {
            S_TARGET_FOV.set(low.get().to_bits());
        }
    }
    UW_R.ptr().cast::<u32>().write(0xB4);
    UW_G.ptr().cast::<u32>().write(0xFF);
    UW_B.ptr().cast::<u32>().write(0xB4);
    CAMERA_BLUR_TYPE.set(1);
    UW_A.set(0x78);
}

/// 0x510A0C: with a pending drive-by turn (0xA44498 > 0.0), `D = beta - heading` (+2pi when negative) and `2pi - D`;
/// when either is below the turn, beta = the heading and the turn ends; otherwise beta moves by the turn towards the
/// heading (down when `D <= 2pi - D`).
fn driveby_turn(this: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    // fcomp qword 0.0; test ah, 0x41; jne: only a positive turn
    f.fld(d(DRIVEBY_TURN.ptr().addr()));
    f.fcomp_m(0.0);
    if f.jne(0x41) {
        return;
    }
    fl(f, this, 0xBC);
    f.fsub_m(d(DRIVEBY_HEADING.ptr().addr()));
    f.fcom_m(K_0.get());
    if !f.jp(0x5) {
        f.fadd_m(K_2PI.get());
    }
    f.fld(K_2PI.get());
    f.fsub_st(1);
    let rest = f.fstp();
    f.fcom_m(d(DRIVEBY_TURN.ptr().addr()));
    let done = !f.jp(0x5) || {
        f.fld(rest);
        f.fcomp_m(d(DRIVEBY_TURN.ptr().addr()));
        !f.jp(0x5)
    };
    if done {
        cam.horizontal_angle().bits().write(DRIVEBY_HEADING.get());
        f.fstp_st(0);
        DRIVEBY_TURN.set(0);
        return;
    }
    f.fcomp_m(rest);
    if !f.jne(0x41) {
        f.fld(d(DRIVEBY_TURN.ptr().addr()));
        f.fadd_m(rd(this, 0xBC));
    } else {
        fl(f, this, 0xBC);
        f.fsub_m(d(DRIVEBY_TURN.ptr().addr()));
    }
    st(f, this, 0xBC);
}

/// 0x510AB6: the look input, leaving `[dA, dB]` applied to alpha (+0xAC) and beta (+0xBC), then `ClipBeta`.
fn look_input(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu, bl: u8) {
    let cam = Cam::from(this);
    let _ = get_pad(0);
    wr::<u32>(b, 0x2C, g::<u32>(MOUSE_X).read());
    f.fld(rd(b, 0x2C));
    f.fcomp_m(K_0.get());
    wr::<u32>(b, 0x30, g::<u32>(MOUSE_Y).read());
    let mouse = f.jp(0x44) || {
        f.fld(rd(b, 0x30));
        f.fcomp_m(K_0.get());
        f.jp(0x44)
    };
    let fov = this.byte_add(0xB4);
    if mouse {
        fl(f, b, 0x2C);
        f.fmul_m(K_M3.get());
        st(f, b, 0x60);
        fl(f, b, 0x30);
        f.fmul_m(K_3.get());
        st(f, b, 0x20);
        let still = rd::<i16>(get_pad(0), 0x10E) != 0
            || rd::<u8>(get_pad(0), 0x117) != 0
            || {
                f.fld(d(TIME_STEP));
                f.fcomp_m(K_0.get());
                !f.jp(0x41)
            };
        if still {
            f.fld(K_0.get());
            wr::<u32>(b, 0x20, 0);
        } else {
            fl(f, b, 0x60);
        }
        fl(f, fov, 0);
        f.fmul_m(K_0_0125.get());
        wr::<f32>(b, 0x60, f.fst());
        f.fmul_m(d(MOUSE_ACCEL_HORZNTL.ptr().addr()));
        f.fmulp(1);
        fl(f, b, 0x60);
        f.fmul_m(d(MOUSE_ACCEL_VERTICAL.ptr().addr()));
        cam.alpha_speed().write(0.0);
        cam.beta_speed().write(0.0);
        f.fmul_m(rd(b, 0x20));
    } else {
        let t = GPtr::<u8>::from(cam.cam_target_entity().read());
        let lr = i32::from(pad_look_around_left_right(get_pad(0), t)).wrapping_neg();
        let t = GPtr::<u8>::from(cam.cam_target_entity().read());
        f.fild(lr);
        st(f, b, 0x60);
        let ud = i32::from(pad_look_around_up_down(get_pad(0), t));
        wr::<i32>(b, 0x2C, ud);
        f.fild(ud);
        if bl != 0 {
            // 0x510B4F: [ud]
            fl(f, b, 0x60);
            f.fmul_m(K_1_128.get());
            fl(f, fov, 0);
            f.fmul_m(K_0_0125.get());
            f.fld_st(1);
            f.fabs();
            f.fld_st(1);
            f.fmul_m(K_0_04.get());
            f.fmulp(1);
            f.fmul_m(d(TIME_STEP));
            f.fmul_st(2);
            st(f, b, 0x20);
            f.fld_st(2);
            f.fmul_m(K_1_128.get());
            f.fld_st(0);
            f.fabs();
            f.fxch(2);
            f.fmul_m(K_DB_UD.get());
            f.fmulp(2);
            f.fxch(1);
            f.fmul_m(d(TIME_STEP));
            f.fmul_st(1);
            st(f, b, 0x2C);
            f.fstp_st(0);
        } else {
            // 0x510C41: [ud]
            f.fld(K_1.get());
            wr::<u32>(b, 0x20, K_1.get().to_bits());
            fl(f, b, 0x60);
            f.fcomp_m(K_0.get());
            if !f.jp(0x5) {
                wr::<u32>(b, 0x20, K_M1.get().to_bits());
            }
            f.fld_st(1);
            f.fcomp_m(K_0.get());
            if !f.jp(0x5) {
                f.fstp_st(0);
                f.fld(K_M1.get());
            }
            fl(f, fov, 0);
            f.fmul_m(K_0_0125.get());
            fl(f, b, 0x60);
            f.fmul_m(rd(b, 0x60));
            f.fmul_m(K_0_0001.get());
            f.fld_st(1);
            f.fmul_m(K_LR_SCALE.get());
            f.fmulp(1);
            f.fmul_m(d(TIME_STEP));
            f.fmul_m(rd(b, 0x20));
            st(f, b, 0x20);
            f.fld_st(2);
            f.fmul_st(3);
            f.fmul_m(K_UD_SCALE.get());
            f.fxch(1);
            f.fmul_m(K_1_14.get());
            f.fmulp(1);
            f.fmul_m(d(TIME_STEP));
            f.fmul_st(1);
            st(f, b, 0x2C);
        }
        // 0x510CCD: [x, ud]
        wr::<u32>(b, 0x1C, SMOOTH_SLOW.get());
        f.fstp_st(0);
        fl(f, b, 0x60);
        f.fabs();
        f.fcomp_m(K_2.get());
        if !f.jp(0x5) {
            f.fabs();
            f.fcomp_m(K_2.get());
            if !f.jp(0x5) {
                wr::<u32>(b, 0x1C, SMOOTH_FAST.get());
            }
        } else {
            f.fstp_st(0);
        }
        fl(f, b, 0x1C);
        f.fld(d(TIME_STEP));
        ci_pow(f);
        st(f, b, 0x1C);
        f.fld(K_1.get());
        f.fsub_m(rd(b, 0x1C));
        wr::<f32>(b, 0x60, f.fst());
        f.fmul_m(rd(b, 0x20));
        fl(f, b, 0x1C);
        f.fmul_m(rd(this, 0xC0));
        f.faddp(1);
        cam.beta_speed().write(f.fst());
        fl(f, b, 0x1C);
        f.fmul_m(rd(this, 0xB0));
        fl(f, b, 0x60);
        f.fmul_m(rd(b, 0x2C));
        f.faddp(1);
        wr::<f32>(b, 0x60, f.fst());
        st(f, this, 0xB0);
        fl(f, b, 0x60);
    }
    // 0x510D62: [dA, dB]
    f.fxch(1);
    f.fadd_m(rd(this, 0xBC));
    st(f, this, 0xBC);
    f.fadd_m(rd(this, 0xAC));
    st(f, this, 0xAC);
    Cam::from(this).clip_beta();
}

/// 0x510D83: the camera shake while +0x120 (start time) is positive.
fn shake(this: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let start = cam.cam_bumped_time().read() as i32;
    if start <= 0 {
        return;
    }
    let dt = TIME_MS.ptr().cast::<i32>().read().wrapping_sub(start);
    f.fild(dt);
    if dt < 0 {
        f.fadd_m(K_2_32.get());
    }
    let v = f.pop().fdiv(sa_math::x87::X87::from_i32(SHAKE_PERIOD.get()));
    f.push(v);
    f.fmul_m(K_2PI.get());
    fcos(f);
    f.fld(d(SHAKE_SCALE));
    f.fmul_st(1);
    f.fmul_m(rd(this, 0x118));
    f.fadd_m(rd(this, 0xBC));
    st(f, this, 0xBC);
    f.fmul_m(rd(this, 0x11C));
    f.fmul_m(d(SHAKE_SCALE));
    f.fadd_m(rd(this, 0xAC));
    st(f, this, 0xAC);
    for off in [0x118, 0x11C] {
        f.fld(d(SHAKE_DECAY));
        f.fld(d(TIME_STEP));
        ci_pow(f);
        f.fmul_m(rd(this, off));
        st(f, this, off);
    }
    let end = (start as u32).wrapping_add(SHAKE_DURATION.get());
    if TIME_MS.get() > end {
        cam.cam_bumped_time().write(0);
    }
}

/// 0x510E64: the drive-by pitch and heading from the attached vehicle (+0xFC) by the seat / attach type (+0x778):
/// 1 → `asin(clamp(-right.z, -1, 1))`, heading; 2 → `asin(clamp(-forward.z))`, heading + pi/2; 3 → `asin(clamp(right.z))`,
/// heading - pi; others → `asin(clamp(forward.z))`, `atan2(-forward.x, forward.y)` (or the simple heading) - pi/2.
/// Then the ped is positioned on the vehicle and the source is bone 5 (on a bike with the head offsets cleared and
/// the attach limits +0x780 for both alpha bounds) moved along the ped's up / back; beta follows the heading beyond
/// the seat's limit (+0x77C, 0.75 of it free, 0.05 * ts catch-up, a heli turns with it), alpha stays within the
/// limits (B+0x24 / B+0x28).
fn driveby_source(this: Cam, b: GPtr<u8>, f: &mut Fpu, t: GPtr<u8>) {
    let ty = rd::<u16>(t, 0x778);
    let veh = || rd::<GPtr<u8>>(t, 0xFC);
    match ty {
        1..=3 => {
            let (off, neg) = match ty {
                1 => (8, true),
                2 => (0x18, true),
                _ => (8, false),
            };
            // the bytes test `> 1` first, then `-1 > v`, each with a fresh GetMatrix
            clamped_ordered(f, b, off, neg, veh);
            fl(f, b, 0x60);
            ci_asin(f);
            st(f, b, 0x1C);
            push_st0(f, placeable_get_heading(veh()));
            match ty {
                2 => f.fadd_m(K_HALF_PI.get()),
                3 => f.fsub_m(K_PI.get()),
                _ => {}
            }
        }
        _ => {
            let m = |_: ()| inline_matrix(veh());
            fl(f, m(()), 0x18);
            f.fcomp_m(K_1.get());
            let v = if !f.jne(0x41) {
                K_1.get().to_bits()
            } else {
                fl(f, m(()), 0x18);
                f.fld(K_M1.get());
                f.fcomp_st(1);
                f.fstp_st(0);
                if !f.jne(0x41) {
                    K_M1.get().to_bits()
                } else {
                    let _ = m(());
                    fl(f, placeable_get_matrix(veh()), 0x18);
                    f.fstp().to_bits()
                }
            };
            wr::<u32>(b, 0x60, v);
            fl(f, b, 0x60);
            ci_asin(f);
            let v = veh();
            let mm = rd::<GPtr<u8>>(v, 0x14);
            st(f, b, 0x1C);
            if !mm.is_null() {
                fl(f, mm, 0x10);
                f.fchs();
                fl(f, mm, 0x14);
                fpatan(f);
            } else {
                fl(f, v, 0x10);
            }
            f.fsub_m(K_HALF_PI.get());
        }
    }
    st(f, b, 0x20);
    ped_position_attached_ped(t);
    update_ped_rw(t);
    entity_update_rw_frame(t.into());
    entity_update_rp_h_anim(t);
    wr::<u32>(b, 0x2C, 0);
    wr::<u32>(b, 0x30, 0);
    wr::<u32>(b, 0x34, 0);
    let v = rd::<GPtr<u8>>(t, 0xFC);
    if rd::<u8>(v, 0x36) & 7 == 2 && rd::<i32>(v, 0x590) == 9 {
        wr::<u32>(b, 0x14, 0);
        wr::<u32>(b, 0x18, 0);
        ped_get_bone_position(this.cam_target_entity().get().ptr(), b.byte_add(0x2C), 5, 1);
        let lim = rd::<u32>(t, 0x780);
        wr::<u32>(b, 0x24, lim);
        wr::<u32>(b, 0x28, lim);
    } else {
        ped_get_bone_position(this.cam_target_entity().get().ptr(), b.byte_add(0x2C), 5, 1);
    }
    let src = this.source();
    copy3(src.ptr(), b.byte_add(0x2C));
    // src += B14 * up; src -= B18 * forward
    let m = inline_matrix(this.cam_target_entity().get().ptr());
    fl(f, b, 0x14);
    f.fmul_m(rd(m, 0x20));
    fl(f, b, 0x14);
    f.fmul_m(rd(m, 0x24));
    fl(f, b, 0x14);
    f.fmul_m(rd(m, 0x28));
    st(f, b, 0x58);
    f.fxch(1);
    f.fadd_m(src.x().read());
    st(f, src.ptr(), 0);
    f.fadd_m(src.y().read());
    st(f, src.ptr(), 4);
    fl(f, b, 0x58);
    f.fadd_m(src.z().read());
    st(f, src.ptr(), 8);
    let m = inline_matrix(this.cam_target_entity().get().ptr());
    fl(f, b, 0x18);
    f.fmul_m(rd(m, 0x10));
    fl(f, b, 0x18);
    f.fmul_m(rd(m, 0x14));
    fl(f, b, 0x18);
    f.fmul_m(rd(m, 0x18));
    st(f, b, 0x58);
    fl(f, src.ptr(), 0);
    f.fsub_st(2);
    st(f, src.ptr(), 0);
    fl(f, src.ptr(), 4);
    f.fsub_st(1);
    st(f, src.ptr(), 4);
    f.fstp_st(0);
    f.fstp_st(0);
    fl(f, src.ptr(), 8);
    f.fsub_m(rd(b, 0x58));
    st(f, src.ptr(), 8);
    driveby_beta(this.ptr(), b, f, t);
    driveby_alpha(this.ptr(), b, f);
}

/// The three-way clamp of the drive-by cases 1..3 (`> 1` → 1, `-1 > v` → -1, else v), each test with a fresh
/// `GetMatrix` of the vehicle, into B+0x60.
fn clamped_ordered(f: &mut Fpu, b: GPtr<u8>, off: isize, neg: bool, veh: impl Fn() -> GPtr<u8>) {
    let load = |f: &mut Fpu| {
        fl(f, placeable_get_matrix(veh()), off);
        if neg {
            f.fchs();
        }
    };
    load(f);
    f.fcomp_m(K_1.get());
    if !f.jne(0x41) {
        // greater than 1: the bytes go on to the `<= 1` test, which fails, and take 1.0
        load(f);
        f.fcomp_m(K_1.get());
        let v = if !f.jne(0x41) {
            K_1.get().to_bits()
        } else {
            load(f);
            f.fstp().to_bits()
        };
        wr::<u32>(b, 0x60, v);
        return;
    }
    load(f);
    f.fld(K_M1.get());
    f.fcomp_st(1);
    f.fstp_st(0);
    if !f.jne(0x41) {
        wr::<u32>(b, 0x60, K_M1.get().to_bits());
        return;
    }
    load(f);
    f.fcomp_m(K_1.get());
    let v = if !f.jne(0x41) {
        K_1.get().to_bits()
    } else {
        load(f);
        f.fstp().to_bits()
    };
    wr::<u32>(b, 0x60, v);
}

/// 0x5112D6: beta towards the vehicle's heading (B+0x20) beyond 0.75 of the seat limit (+0x77C).
fn driveby_beta(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu, t: GPtr<u8>) {
    f.fld(d(TIME_STEP));
    f.fmul_m(K_0_05.get());
    st(f, b, 0x60);
    f.fld(K_0_75.get());
    f.fmul_m(rd(t, 0x77C));
    f.fld(K_1.get());
    f.fsub_m(K_0_75.get());
    f.fmul_m(rd(t, 0x77C));
    st(f, b, 0x14);
    // [lim]
    fl(f, b, 0x20);
    f.fld_st(0);
    f.fsub_m(rd(this, 0xBC));
    f.fcom_m(K_PI.get());
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fsub_m(K_2PI.get());
    } else {
        f.fcomp_m(K_M_PI.get());
        if !f.jp(0x5) {
            f.fadd_m(K_2PI.get());
        }
    }
    let v = rd::<GPtr<u8>>(t, 0xFC);
    let heli = if rd::<u8>(v, 0x36) & 7 == 2 && rd::<u32>(v, 0x594) == 3 { v } else { GPtr::NULL };
    f.fsub_m(rd(this, 0xBC));
    // [D, lim]
    f.fcom_st(1);
    let excess = if !f.jne(0x41) {
        f.fsub_st(1);
        true
    } else {
        f.fld_st(1);
        f.fchs();
        f.fld_st(1);
        f.fcompp();
        if !f.jp(0x5) {
            f.fadd_st(1);
            true
        } else {
            f.fstp_st(0);
            f.fstp_st(0);
            false
        }
    };
    if !excess {
        return;
    }
    st(f, b, 0x18);
    f.fstp_st(0);
    fl(f, b, 0x18);
    f.fabs();
    fl(f, b, 0x60);
    f.fmul_st(1);
    st(f, b, 0x60);
    fl(f, b, 0x14);
    f.fadd_m(rd(b, 0x60));
    f.fld_st(1);
    f.fcompp();
    if !f.jne(0x41) {
        f.fsub_m(rd(b, 0x14));
        st(f, b, 0x60);
    } else {
        f.fstp_st(0);
    }
    if !heli.is_null() {
        f.fld(rd(heli, 0x954));
        f.fcomp_m(K_0.get());
        if !f.jne(0x41) {
            f.fld(d(TIME_STEP));
            f.fmul_m(rd(b, 0x18));
            f.fmul_m(k(K_HELI));
            f.fsubr_m(rd(heli, 0x954));
            let o = f.fstp();
            set_heli_orientation(heli, o.to_bits());
        }
    }
    fl(f, b, 0x18);
    f.fcomp_m(K_0.get());
    if !f.jp(0x44) {
        return;
    }
    fl(f, b, 0x18);
    f.fcomp_m(K_0.get());
    if !f.jp(0x5) {
        fl(f, this, 0xBC);
        f.fsub_m(rd(b, 0x60));
    } else {
        fl(f, b, 0x60);
        f.fadd_m(rd(this, 0xBC));
    }
    st(f, this, 0xBC);
}

/// 0x511439: alpha towards the vehicle pitch (B+0x1C) beyond 0.75 of the limits B+0x24 (above) / B+0x28 (below),
/// catching up by `ts * 0.05` of the excess beyond the free 0.25.
fn driveby_alpha(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    f.fld(K_0_75.get());
    f.fmul_m(rd(b, 0x24));
    st(f, b, 0x60);
    f.fld(K_1.get());
    f.fsub_m(K_0_75.get());
    fl(f, b, 0x24);
    f.fmul_st(1);
    st(f, b, 0x14);
    // [1 - 0.75]
    fl(f, b, 0x60);
    f.fadd_m(rd(b, 0x1C));
    f.fcomp_m(rd(this, 0xAC));
    if !f.jp(0x5) {
        fl(f, b, 0x1C);
        f.fsub_m(rd(this, 0xAC));
        fl(f, b, 0x60);
        f.fchs();
        f.fld_st(1);
        f.fcompp();
        if !f.jp(0x5) {
            f.fadd_m(rd(b, 0x60));
            f.fabs();
            st(f, b, 0x60);
            f.fld(d(TIME_STEP));
            f.fmul_m(K_0_05.get());
            f.fmul_m(rd(b, 0x60));
            fl(f, b, 0x14);
            f.fadd_st(1);
            f.fcomp_m(rd(b, 0x60));
            if !f.jp(0x5) {
                f.fstp_st(0);
                fl(f, b, 0x60);
                f.fsub_m(rd(b, 0x14));
            }
            fl(f, this, 0xAC);
            f.fsub_st(1);
            st(f, this, 0xAC);
        }
        f.fstp_st(0);
    }
    // 0x5114D2: [1 - 0.75]
    f.fld(K_0_75.get());
    f.fmul_m(rd(b, 0x28));
    st(f, b, 0x60);
    f.fmul_m(rd(b, 0x28));
    st(f, b, 0x14);
    fl(f, b, 0x1C);
    f.fsub_m(rd(b, 0x60));
    f.fcomp_m(rd(this, 0xAC));
    if f.jne(0x41) {
        return;
    }
    fl(f, b, 0x1C);
    f.fsub_m(rd(this, 0xAC));
    f.fcom_m(rd(b, 0x60));
    if f.jne(0x41) {
        f.fstp_st(0);
        return;
    }
    f.fsub_m(rd(b, 0x60));
    f.fabs();
    st(f, b, 0x60);
    f.fld(d(TIME_STEP));
    f.fmul_m(K_0_05.get());
    f.fmul_m(rd(b, 0x60));
    fl(f, b, 0x14);
    f.fadd_st(1);
    f.fcomp_m(rd(b, 0x60));
    if !f.jp(0x5) {
        f.fstp_st(0);
        fl(f, b, 0x60);
        f.fsub_m(rd(b, 0x14));
    }
    f.fadd_m(rd(this, 0xAC));
    st(f, this, 0xAC);
}

/// 0x511560: on foot: alpha clamped to [-1.4922565, 1.0471976]; the ped's RW matrix / frame / animation; the
/// source = bone 5 + 0.1 up, then back along the forward (and right, ducking: 0.5 / 0.18) vector.
fn on_foot_source(this: Cam, b: GPtr<u8>, f: &mut Fpu, t: GPtr<u8>) {
    fl(f, this.ptr(), 0xAC);
    f.fcomp_m(K_ALPHA_MAX.get());
    if !f.jne(0x41) {
        this.vertical_angle().write(f32::from_bits(0x3F86_0A92));
    } else {
        fl(f, this.ptr(), 0xAC);
        f.fcomp_m(K_ALPHA_MIN.get());
        if !f.jp(0x5) {
            this.vertical_angle().write(f32::from_bits(0xBFBF_0243));
        }
    }
    update_ped_rw(t);
    entity_update_rw_frame(this.cam_target_entity().get().ptr().into());
    entity_update_rp_h_anim(this.cam_target_entity().get().ptr());
    wr::<u32>(b, 0x2C, 0);
    wr::<u32>(b, 0x30, 0);
    wr::<u32>(b, 0x34, 0);
    ped_get_bone_position(this.cam_target_entity().get().ptr(), b.byte_add(0x2C), 5, 1);
    let src = this.source();
    copy3(src.ptr(), b.byte_add(0x2C));
    fl(f, this.ptr(), 0x1A4);
    f.fadd_m(K_0_1.get());
    st(f, this.ptr(), 0x1A4);
    let ped = this.cam_target_entity().get();
    let back = |f: &mut Fpu, kv: f32, moff: isize, soff: isize| {
        let m = inline_matrix(this.cam_target_entity().get().ptr());
        f.fld(kv);
        f.fmul_m(rd(m, moff));
        f.fsubr_m(rd(src.ptr(), soff));
        st(f, src.ptr(), soff);
    };
    if rd::<u32>(ped.ptr(), 0x46C) & 0x400_0000 != 0 {
        back(f, d(DUCK_FWD), 0x10, 0);
        back(f, d(DUCK_FWD), 0x14, 4);
        back(f, d(DUCK_RIGHT), 0, 0);
        back(f, d(DUCK_RIGHT), 4, 4);
    } else {
        back(f, rd(b, 0x18), 0x10, 0);
        back(f, rd(b, 0x18), 0x14, 4);
    }
}

/// 0x511883: with collision checks on (+3 == 1), the aim point (B+0x38) and two side points (beta +- 0.61086524,
/// alpha - 0.34906587, 3 out) must see the source, else the near clip is 0.3 and the flag (0xB6FFF4) set; all clear
/// clears the flag. Without the checks a set flag keeps the clip. Then the camera mode 0x2E sets the near clip to
/// `((15 - min(FOV, 15)) * 0.15 + 1) * 0.3`.
fn near_clip(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let src = this.byte_add(0x19C);
    let blocked = || {
        set_near_clip_raw(SCENE_CAMERA.get(), K_0_3.get());
        S_NEAR_CLIP_SET.set(1);
    };
    if cam.collision_checks_on().read_raw() == 1 {
        if get_is_line_of_sight_clear(b.byte_add(0x38), src, 1, 1, 0, 1, 0, 1, 1) == 0 {
            blocked();
            return;
        }
        for sign in [true, false] {
            fl(f, this, 0xBC);
            if sign {
                f.fadd_m(K_LOS_BETA.get());
            } else {
                f.fsub_m(K_LOS_BETA.get());
            }
            fl(f, this, 0xAC);
            f.fsub_m(K_LOS_ALPHA.get());
            f.fld_st(0);
            fcos(f);
            f.fld_st(2);
            fcos(f);
            f.fmul_st(1);
            st(f, b, 0x44);
            f.fxch(2);
            fsin(f);
            f.fmul_st(2);
            st(f, b, 0x48);
            f.fstp_st(1);
            fsin(f);
            fl(f, b, 0x44);
            f.fmul_m(K_3.get());
            fl(f, b, 0x48);
            f.fmul_m(K_3.get());
            st(f, b, 0x30);
            f.fxch(1);
            f.fmul_m(K_3.get());
            st(f, b, 0x34);
            f.fadd_m(rd(src, 0));
            st(f, b, 0x44);
            wr::<u32>(b, 0x2C, rd::<u32>(b, 0x44));
            fl(f, b, 0x30);
            f.fadd_m(rd(src, 4));
            st(f, b, 0x48);
            fl(f, b, 0x34);
            wr::<u32>(b, 0x30, rd::<u32>(b, 0x48));
            f.fadd_m(rd(src, 8));
            st(f, b, 0x4C);
            wr::<u32>(b, 0x34, rd::<u32>(b, 0x4C));
            if get_is_line_of_sight_clear(b.byte_add(0x2C), src, 1, 1, 0, 1, 0, 1, 1) == 0 {
                blocked();
                return;
            }
        }
        S_NEAR_CLIP_SET.set(0);
    } else if S_NEAR_CLIP_SET.get() != 0 {
        return;
    }
    if cam.mode().read() as i16 != 0x2E {
        return;
    }
    f.fld(K_15.get());
    f.fcomp_m(rd(this, 0xB4));
    if !f.jp(0x5) {
        f.fld(K_15.get());
    } else {
        fl(f, this, 0xB4);
    }
    f.fld(K_15.get());
    f.fsub_st(1);
    f.fmul_m(K_NEAR_FOV.get());
    f.fadd_m(K_1.get());
    f.fmul_m(K_0_3.get());
    let near = f.fstp();
    f.fstp_st(0);
    set_near_clip_raw(SCENE_CAMERA.get(), near);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_M16_1ST_PERSON];
