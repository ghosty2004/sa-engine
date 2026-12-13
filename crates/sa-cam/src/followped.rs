//! PORT-CAM-3 (helper A): `CCam::Process_FollowPed_SA` (0x522D40), the third-person camera behind the
//! player on foot. Ported from the 1.0 US bytes (gta-reversed has only a `NOTSA_UNREACHABLE()` stub;
//! `docs/re/specs/CAM/CCam.md` 0x522D40 as reading aid; where it differs, the bytes win).
//!
//! The port is a literal transcription: the locals live in a frame array addressed by the original's
//! `B`-relative offsets (B = ESP after the four register pushes), so slot reuse is kept (the zoom row
//! `B+0x48` becomes `1 - p`, the speed `B+0x38` becomes a clamp temporary, `B+0x44` holds the
//! stick values and the player pointer, `B+0x50` the cosine of the output pitch), and the x87 stack runs
//! on the [`Fpu`] machine instruction by instruction (which values are stored as f32 and which stay on
//! the stack, operand order, compare masks). FSIN / FCOS / FPATAN use sa-math's 64-bit models; `_CIasin`
//! and `_CIpow` run the original CRT code (`orig::x87_unary` / `x87_binary`), as in `CCam::Process`.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::camcol::{get_task_jet_pack, get_task_swim, get_using_parachute, vector_magnitude, vector_sub};
use crate::camproc::{aim_weapon_left_right, aim_weapon_up_down, find_player_ped, get_pad, get_task_climb, max_f, round_decimals_call, vec_add, vec_mul_s, vec_s_mul, vector_normalise};
use crate::common::{Fpu, g, k, rd, the_camera, wr};
use crate::views::{Cam, Camera};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::data::{CAMERA_DIRECTION, CAM_DIRECTLY_BEHIND, CAM_DIRECTLY_IN_FRONT, F32_0_34906587, F32_2_9670599, FORCE_BEHIND, FOV_LERP_PROCESSED, HALF_8CCE98, IDLE_TICKER, JUST_CAME_OUT_OF_GARAGE, LAST_ALPHA, LAST_BETA, ONE_8CCE84, ONE_HUNDREDTH, ONE_TEN_THOUSANDTH_8CCE70, ONE_TEN_THOUSANDTH_8CCE78, ONE_TEN_THOUSANDTH_8CCE7C, PED_ZOOM_BASE, PED_ZOOM_SMOOTHED, PED_ZOOM_TOTAL, PREV_Z, S_PED_POS, S_PED_VEL, TWO_8CCE94, VEC_MOVE_LINEAR_PROCESSED, VEC_TRACK_LINEAR_PROCESSED};
use sa_core::rdata::{FOUR, HALF_PI, ONE_OVER_10000, NINE_TENTHS};
use crate::followcar::CAR_STICK_SCALE;
use sa_core::timer::{TIME_MS, TIME_STEP};
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_core::views::Vector;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;
use sa_world::collision::misc::CAM_COLLIDE_WITH_PEDS;
use sa_core::shared_globals::G_IK_CHAIN_MAN;

/// CRT `_CIasin` (0x821E70) and `_CIpow` (0x822130): operands and result on the x87 stack.
pub(crate) const CI_ASIN: usize = 0x821E70;
pub(crate) const CI_POW: usize = 0x822130;
pub use sa_core::bindings::intel_get_task_use_gun as get_task_use_gun;
pub use sa_core::bindings::tm_get_active_task;
pub use sa_core::bindings::vector_dot_product as dot_product;
pub use sa_stream::bindings::ped_is_player;
pub use sa_world::bindings::is_coop_game_going_on;
pub use sa_world::bindings::pad_clear_mouse_history;
pub use sa_world::bindings::pad_get_force_camera_behind_player;
pub use sa_world::bindings::pad_get_ped_walk_left_right;
pub use sa_world::bindings::pad_get_ped_walk_up_down;
pub use sa_world::bindings::placeable_get_top_direction;
pub use sa_world::bindings::vector_magnitude_sqr as magnitude_sqr;
pub use sa_world::bindings::ik_look_at;
pub use sa_world::bindings::vector_add_assign;
orig! {
    /// `CTaskSimpleClimb::GetCameraStickModifier(CEntity*, float& alpha, float& beta, float& stickAlpha,
    /// float& stickBeta)` (0x67A5D0)
    pub fn climb_get_camera_stick_modifier(t: GPtr<u8>, ped: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, sa: GPtr<u8>, sb: GPtr<u8>) = thiscall 0x67A5D0 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `FUN_0063a380` (the enter-car stick modifier, `this` = CTaskComplexEnterCarAsDriver)
    pub fn enter_car_stick_modifier(t: GPtr<u8>, ped: GPtr<u8>, dist: f32, a: GPtr<f32>, b: GPtr<f32>, sa: GPtr<f32>, sb: GPtr<f32>) = thiscall 0x63A380 => crate::camproc::enter_car_camera_stick_modifier;
    /// `FUN_0050a120(CVector*, int32)` (0x50A120): each component rounded to n decimals
    pub fn round_vector_decimals(v: GPtr<u8>, n: i32) = cdecl 0x50A120 => crate::camproc::round_vector_decimals;
}

/// `CGame::currArea` (0xB72914).
const CURR_AREA: usize = 0xB72914;
/// `TheCamera` fields: `m_nPedZoom` (+0xC8), `m_fPedZoomBase` (+0xCC), `m_fPedZoomTotal` (+0xD0),
/// `m_fPedZoomSmoothed` (+0xD4), `m_bTransitionState` (+0x58), `m_bCamDirectlyBehind` (+0x1A),
/// `m_bCamDirectlyInFront` (+0x1B), `m_bJustCameOutOfGarage` (+0x28), `m_bFading` (+0x51),
/// `m_nWhoIsInControlOfTheCamera` (+0xB0), `m_bFOVLerpProcessed` (+0xCB5),
/// `m_bVecMoveLinearProcessed` (+0xCEC), `m_bVecTrackLinearProcessed` (+0xC8C).
const PED_ZOOM: usize = 0xB6F0F0;
const TRANSITION_STATE: usize = 0xB6F080;
const FADING: usize = 0xB6F079;
const WHO_IS_IN_CONTROL: usize = 0xB6F0D8;
/// `CDraw::FadeValue` (u8, 0xC3EFAB)
const FADE_VALUE: usize = 0xC3EFAB;
/// `CPad::NewMouseControllerState` x / y (0xB73424 / 0xB73428).
const MOUSE_X: usize = 0xB73424;
const MOUSE_Y: usize = 0xB73428;
/// `CCollision::bCamCollideWithVehicles` / `...Objects` / `...Peds` (0x8A5B14 / 0x8A5B15 / 0x8A5B17).
const CAM_COLLIDE_VEHICLES: usize = 0x8A5B14;
const CAM_COLLIDE_OBJECTS: usize = 0x8A5B15;
const IK_PURPOSE: u32 = 0x863238;
/// The ped camera table `0x8CC548 + interior * 0x3C` (15 f32 per row, `.data`).
const PED_CAM_TABLE: usize = 0x8CC548;

/// `.rdata` constants (bits; the address in the comment).
const K_1: u32 = 0x3F80_0000; // 1.0 [0x858624], [0x862F1C]
const K_0: u32 = 0; // 0.0 [0x858B50]
const K_M1: u32 = 0xBF80_0000; // -1.0 [0x858C1C]
const K_0_1: u32 = 0x3DCC_CCCD; // 0.1 [0x858B1C]
const K_0_3: u32 = 0x3E99_999A; // 0.3 [0x858C24]
const K_0_05: u32 = 0x3D4C_CCCD; // 0.05 [0x858C28]
const K_0_01: u32 = 0x3C23_D70A; // 0.01 [0x858C58]
const K_5: u32 = 0x40A0_0000; // 5.0 [0x858C80]
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MPI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_0_001: Global<f32> = sa_core::rdata::ONE_THOUSANDTH;
const K_70: Global<f32> = sa_core::rdata::SEVENTY;
const K_1_2: Global<f32> = sa_core::rdata::ONE_AND_ONE_FIFTH;
const K_0_002: Global<f32> = sa_core::rdata::ONE_OVER_500;
const K_2_5: Global<f32> = sa_core::rdata::TWO_AND_A_HALF;
const K_0_0001: Global<f32> = sa_core::rdata::ONE_OVER_10000;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_1_14: u32 = 0x3D92_4925; // 1/14 [0x859B50]
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_0_5: Global<f32> = crate::data::HALF_862F34;
const K_SWIM_PITCH: u32 = 0xBE86_0A92; // -0.2617994 [0x862F38]
const K_3: Global<f32> = crate::data::THREE_862F3C;
const K_JETPACK_PITCH: u32 = 0xBEB2_B8C3; // -0.34906587 [0x862F40]
const K_3_70: u32 = 0x3D2F_8AF9; // 3/70 [0x8631AC]
const K_M2_5: Global<f32> = crate::data::MINUS_TWO_AND_A_HALF;
pub(crate) use sa_core::field::gf as d;

/// `fsin` / `fcos` / `fpatan` on the machine (sa-math's f64 models).
pub(crate) fn fsin(f: &mut Fpu) {
    let v = f.pop().fsin();
    f.push(v);
}
pub(crate) fn fcos(f: &mut Fpu) {
    let v = f.pop().fcos();
    f.push(v);
}
pub use sa_world::physical::friction_attach::fpatan;
/// `call _CIasin` (operand and result in ST0).
pub(crate) fn ci_asin(f: &mut Fpu) {
    let v = f.pop();
    f.push(X87::from_f64_exact(sa_core::orig::x87_unary(CI_ASIN, v.to_f64())));
}
/// `call _CIpow` (`st1 ^ st0`, both popped, result pushed).
pub(crate) fn ci_pow(f: &mut Fpu) {
    let e = f.pop();
    let base = f.pop();
    f.push(X87::from_f64_exact(sa_core::orig::x87_binary(
        CI_POW,
        base.to_f64(),
        e.to_f64(),
    )));
}
/// An ST0 result of a call.
pub(crate) fn push_st0(f: &mut Fpu, v: f64) {
    f.push(X87::from_f64_exact(v));
}

/// `fld [v+0x8]; fld [v+4]; fld [v]; ...; fcomp m` of `(x*x + y*y) + z*z` against `m` (the inlined
/// squared magnitude of the ped's move speed), then the three pops; returns AH's compare.
fn speed_sq_cmp(f: &mut Fpu, v: GPtr<u8>, m: f32) {
    f.fld(rd(v, 8));
    f.fld(rd(v, 4));
    f.fld(rd(v, 0));
    f.fld_st(0);
    f.fmul_st(1);
    f.fld_st(2);
    f.fmul_st(3);
    f.faddp(1);
    f.fld_st(3);
    f.fmul_st(4);
    f.faddp(1);
    f.fcomp_m(m);
    f.fstp_st(0);
    f.fstp_st(0);
    f.fstp_st(0);
}

/// The clamp of `DotProduct(&ped->+0x578, &matrix->forward)` to [-1, 1] through the local `B+slot`,
/// then `_CIasin` (ST0 left on the stack; the caller negates it).
pub(crate) fn clamped_asin_of_dot(f: &mut Fpu, b: GPtr<u8>, slot: isize, ped: GPtr<u8>) {
    let fwd = rd::<GPtr<u8>>(ped, 0x14).byte_add(0x10);
    push_st0(f, dot_product(ped.byte_add(0x578), fwd).to_f64());
    f.fld(k(K_M1));
    f.fcomp_st(1);
    if !f.jne(0x41) {
        f.fstp_st(0);
        wr::<u32>(b, slot, K_M1);
    } else {
        f.fld(k(K_1));
        f.fcomp_st(1);
        if f.jp(0x5) {
            wr::<f32>(b, slot, f.fstp());
        } else {
            f.fstp_st(0);
            wr::<u32>(b, slot, K_1);
        }
    }
    f.fld(rd(b, slot));
    ci_asin(f);
}

/// `fcom m; test ah, 0x41; jne` / `fld lim; fchs; fstp tmp; fcom tmp; test ah, 5; jp` clamp of ST0 to
/// `[-lim, lim]` (the bytes' common form: `lim` at `B+lim_off`, the negated limit stored at `B+tmp_off`).
pub(crate) fn clamp_st0(f: &mut Fpu, b: GPtr<u8>, lim_off: isize, tmp_off: isize) {
    f.fcom_m(rd(b, lim_off));
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fld(rd(b, lim_off));
        return;
    }
    f.fld(rd(b, lim_off));
    f.fchs();
    wr::<f32>(b, tmp_off, f.fstp());
    f.fcom_m(rd(b, tmp_off));
    if !f.jp(0x5) {
        f.fstp_st(0);
        f.fld(rd(b, tmp_off));
    }
}

/// `fld [e+0x10]; fchs; fld [e+0x14]; fpatan` with the matrix, else `fld [e+0x10]` (the placement
/// heading): the inlined `CPlaceable::GetHeading`.
pub(crate) fn heading(f: &mut Fpu, e: GPtr<u8>) {
    let m = rd::<GPtr<u8>>(e, 0x14);
    if !m.is_null() {
        f.fld(rd(m, 0x10));
        f.fchs();
        f.fld(rd(m, 0x14));
        fpatan(f);
    } else {
        f.fld(rd(e, 0x10));
    }
}

pub(crate) use sa_world::world::common::entity_pos;

pub(crate) use sa_core::field::copy3;

/// `source.x/y/z = FUN_0050a0a0(source.x/y/z, 4)` (each pushed as a dword, stored with `fstp dword`).
fn round_source(src: GPtr<u8>) {
    for o in [0, 4, 8] {
        let r = round_decimals_call(rd::<u32>(src, o), 4);
        let mut f = Fpu::new();
        push_st0(&mut f, r);
        wr::<f32>(src, o, f.fstp());
    }
}

#[hook]
impl Cam {
    /// See `docs/re/specs/CAM/CCam.md` (0x522D40) for the block structure; the order of calls, re-reads and
    /// x87 operations follows the bytes. Details the bytes have and the spec simplifies:
    /// - the entry `jmp 0x406AFC` (`.text` protection chunk) loads `ecx = this->m_pCamTargetEntity`;
    /// - the IK look-at runs when the aim stick is **not** centred (`UD != 0 || LR != 0`) and both walk
    ///   axes are 0 (`test ah, 0x44; jp` on UD, then `jnp` on LR);
    /// - the turn rate's speed `w` slot (`B+0x38`) and the stick slot `B+0x44` are reused as temporaries,
    ///   the zoom row `B+0x48` becomes `1 - pow(C8, ts)` before the alpha update reads it;
    /// - `alphaSpeed = (1-p)*alphaSpeed + UD*p` (p / q swapped against beta);
    /// - the mouse pitch uses `m_fMouseAccelHorzntl`, and the auto-pitch target is `-pitchBase`;
    /// - the idle camera test is `(x*x + y*y) + z*z` of the move speed against 0.0001 with `test ah, 0x41;
    ///   jp` (NaN skips it).
    ///
    /// PORT-CAM-3 left it unhooked: with sa-math's former 53-bit FPATAN, car-ai diverged at frame 4981 on
    /// the beta at cam+0xBC / `0x8CCE6C` (orig 0xA6F72C00 = -1.7e-15, Rust 0xA6E00000): `atan2(-front.x,
    /// front.y) - pi/2` cancels, so bits of FPATAN's 64-bit result reach the f32. X87-2 replaced the model
    /// with the 64-bit FPATAN / FSIN / FCOS models (`sa_math::x87`).
    #[hook(addr = 0x522D40, conv = thiscall, name = "CCam::Process_FollowPed_SA", expect = "83 EC 7C 57 8B F9", this = "CCam")]
    pub fn process_follow_ped_sa(self, target: GPtr<u8>, _orientation: u32, _speed_var: u32, _speed_var_wanted: u32, reset_from_script: u32) {
        let mut fr = [0u32; 0x24];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        let mut f = Fpu::new();
        let ts = || TIME_STEP.get();
        let row = || rd::<u32>(b, 0x48) as usize;
        let tbl = |r: usize, i: usize| d(PED_CAM_TABLE + r + 4 * i);
        let arg5 = reset_from_script as u8;

        // 0x522D4C: target type and IsPlayer
        let t0 = self.cam_target_entity().get();
        if rd::<u8>(t0.ptr(), 0x36) & 7 != 3 || ped_is_player(t0.ptr()) == 0 {
            return;
        }
        let ped = self.cam_target_entity().get();
        let intel = || rd::<GPtr<u8>>(ped.ptr(), 0x47C);
        wr(b, 0x2C, get_pad(0));
        if rd::<i32>(ped.ptr(), 0x598) == 1 {
            wr(b, 0x2C, get_pad(1));
        }
        copy3(b.byte_add(0x5C), target);
        let interior = u32::from(g::<u32>(CURR_AREA).read() != 0);
        wr::<u32>(b, 0x54, interior);
        let r0 = (interior * 0x3C) as usize;
        wr::<u32>(b, 0x48, r0 as u32);
        wr::<f32>(b, 0x4C, tbl(r0, 1));
        if rd::<u8>(ped.ptr(), 0x46C) & 1 == 0 && g::<i32>(PED_ZOOM).read() == 3 && get_using_parachute(intel()) != 0 {
            f.fld(rd(b, 0x4C));
            f.fadd_st(0);
            wr::<f32>(b, 0x4C, f.fstp());
        }
        // 0x522E10: distance z = smoothed zoom + C1
        let zoom = g::<i32>(PED_ZOOM).read();
        f.fld(PED_ZOOM_SMOOTHED.get());
        f.fadd_m(rd(b, 0x4C));
        wr::<f32>(b, 0x34, tbl(r0, 3));
        f.fcom_m(PREV_Z.get());
        wr::<f32>(b, 0x4C, tbl(r0, 13));
        wr::<f32>(b, 0x3C, tbl(r0, 4));
        wr::<f32>(b, 0x1C, f.fst());
        wr::<f32>(b, 0x50, tbl(r0, 14));
        if !f.jne(0x41) {
            wr::<f32>(b, 0x34, f.fst());
        }
        PREV_Z.set(f.fstp());
        wr::<f32>(b, 0x28, tbl(r0, 2));
        let extra = match zoom {
            1 => Some(0xE8),
            2 => Some(if interior == 1 { 0xF0 } else { 0xEC }),
            3 => Some(0xF4),
            _ => None,
        };
        if let Some(o) = extra {
            f.fld(rd(b, 0x28));
            f.fadd_m(rd(self.ptr(), o));
            wr::<f32>(b, 0x28, f.fstp());
        }
        // 0x522EA9: swim / jetpack weights w (B+0x38) and w2 (B+0x44)
        wr::<u32>(b, 0x44, 0);
        wr::<u32>(b, 0x38, 0);
        if !get_task_swim(intel()).is_null() {
            wr::<u32>(b, 0x38, K_1);
            if rd::<u16>(get_task_swim(intel()), 0xA) != 4 {
                wr::<u32>(b, 0x44, K_0_5.get().to_bits());
            }
        } else if !get_task_jet_pack(intel()).is_null() {
            wr::<u32>(b, 0x38, 0x3F00_0000);
            if rd::<u8>(ped.ptr(), 0x46C) & 1 == 0 {
                wr::<u32>(b, 0x44, K_3.get().to_bits());
            }
        }
        // 0x522F12: FOV toward 70
        if g::<u8>(TRANSITION_STATE).read() == 0 {
            if self.reset_statics().read() {
                self.fov().write(K_70.get());
            } else {
                f.fld(ts());
                f.fmul_m(k(K_1));
                wr::<f32>(b, 0x40, f.fst());
                f.fadd_m(self.fov().read());
                f.fld(K_70.get());
                f.fcomp_st(1);
                if !f.jne(0x41) {
                    self.fov().write(f.fstp());
                } else {
                    f.fstp_st(0);
                    f.fld(self.fov().read());
                    f.fsub_m(rd(b, 0x40));
                    f.fld(K_70.get());
                    f.fcomp_st(1);
                    if !f.jp(0x5) {
                        self.fov().write(f.fstp());
                    } else {
                        f.fstp_st(0);
                        self.fov().write(K_70.get());
                    }
                }
            }
        }
        // 0x522F7E: T.z += C0; Lmin = max-ish(z, C4)
        f.fld(rd(b, 0x64));
        f.fadd_m(tbl(row(), 0));
        wr::<f32>(b, 0x64, f.fstp());
        f.fld(rd(b, 0x1C));
        f.fcomp_m(rd(b, 0x3C));
        if !f.jne(0x41) {
            wr::<u32>(b, 0x40, rd::<u32>(b, 0x1C));
        } else {
            wr::<u32>(b, 0x40, rd::<u32>(b, 0x3C));
        }
        let reset = self.reset_statics().read()
            || CAM_DIRECTLY_BEHIND.get() != 0
            || CAM_DIRECTLY_IN_FRONT.get() != 0
            || arg5 != 0;
        if !reset {
            train_follow(self.ptr(), b, Ped::from(ped.ptr()), &mut f);
        } else {
            reset_block(self.into(), b, ped.into(), arg5, &mut f);
        }
        main_block(self.into(), b, ped.into(), &mut f);
    }
}

/// 0x522FE1: a ped standing on a train (sub-type 6), or on something attached to one, drags the target
/// history along: `k = max(0, |mv| - 0.01) / max(0.01, |mv|)`, `hist[i] += ts * (k * mv)`.
fn train_follow(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, f: &mut Fpu) {
    let e = ped.standing_on_entity().get();
    if e.is_null() {
        return;
    }
    let is_train = |v: GPtr<u8>| rd::<u8>(v, 0x36) & 7 == 2 && rd::<i32>(v, 0x594) == 6;
    if !is_train(e.ptr()) {
        let a = rd::<GPtr<u8>>(e.ptr(), 0xFC);
        if a.is_null() || !is_train(a) {
            return;
        }
    }
    let mv = e.ptr().byte_add(0x44);
    push_st0(f, vector_magnitude(mv.cast::<u32>()));
    wr::<f32>(b, 0x3C, f.fst());
    f.fsub_m(ONE_HUNDREDTH.get());
    let a = f.fstp().to_bits();
    push_st0(f, max_f(f32::from_bits(0), f32::from_bits(a)).to_f64());
    wr::<f32>(b, 0x20, f.fstp());
    push_st0(f, max_f(f32::from_bits(ONE_HUNDREDTH.ptr().cast::<u32>().read()), f32::from_bits(rd::<u32>(b, 0x3C))).to_f64());
    f.fdivr_m(rd(b, 0x20));
    let tsb = TIME_STEP.ptr().cast::<u32>().read();
    wr::<f32>(b, 0x3C, f.fstp());
    let kk = rd::<u32>(b, 0x3C);
    let o = vec_s_mul(b.byte_add(0x74), f32::from_bits(kk), mv);
    let o = vec_mul_s(b.byte_add(0x68), o, f32::from_bits(tsb));
    vector_add_assign(this.byte_add(0x1D8), o);
    let tsb = TIME_STEP.ptr().cast::<u32>().read();
    let mv = ped.standing_on_entity().get().ptr().byte_add(0x44);
    let o = vec_s_mul(b.byte_add(0x74), f32::from_bits(kk), mv);
    let o = vec_mul_s(b.byte_add(0x80), o, f32::from_bits(tsb));
    vector_add_assign(this.byte_add(0x1E4), o);
}

/// 0x5230E4 .. 0x523421: the reset (statics reset, directly behind / in front, script reset).
fn reset_block(this: GPtr<u8>, b: GPtr<u8>, ped: GPtr<u8>, arg5: u8, f: &mut Fpu) {
    let cam = Cam::from(this);
    let intel = || rd::<GPtr<u8>>(ped, 0x47C);
    if arg5 != 0 {
        copy3(S_PED_POS.ptr(), entity_pos(ped));
        for o in [0x68, 0x6C, 0x70] {
            wr::<u32>(b, o, 0);
        }
        copy3(S_PED_VEL.ptr(), b.byte_add(0x68));
        copy3(b.byte_add(0x5C), entity_pos(ped));
        f.fld(rd(b, 0x64));
        f.fadd_m(d(PED_CAM_TABLE + rd::<u32>(b, 0x48) as usize));
        wr::<f32>(b, 0x64, f.fstp());
    }
    the_camera().reset_ducking_system(ped);
    cam.rotating().write_raw(0);
    FORCE_BEHIND.set(0);
    cam.collision_checks_on().write_raw(1);
    let keep_angles = || JUST_CAME_OUT_OF_GARAGE.get() != 0 || arg5 != 0;
    if !keep_angles() {
        heading(f, ped);
        f.fsub_m(K_HALF_PI.get());
        cam.horizontal_angle().write(f.fst());
        if CAM_DIRECTLY_IN_FRONT.get() != 0 {
            f.fadd_m(K_PI.get());
            cam.horizontal_angle().write(f.fstp());
        } else {
            f.fstp_st(0);
        }
    }
    // 0x5231ED
    f.fld(rd(b, 0x1C));
    cam.beta_speed().write(0.0);
    cam.alpha_speed().write(0.0);
    cam.distance().write(1000.0);
    f.fcomp_m(PED_ZOOM_BASE.get());
    if !f.jp(0x44) {
        let v = PED_ZOOM_TOTAL.get();
        PED_ZOOM_SMOOTHED.ptr().cast::<u32>().write(v);
        wr::<u32>(b, 0x1C, v);
    }
    if !keep_angles() {
        cam.vertical_angle().write(0.0);
        if rd::<u8>(ped, 0x46C) & 1 != 0 {
            clamped_asin_of_dot(f, b, 0x3C, ped);
            f.fchs();
            cam.vertical_angle().write(f.fstp());
        }
    }
    // 0x5232A3: front from alpha / beta, the two history points
    let front = this.byte_add(0x190);
    f.fld(rd(this, 0xAC));
    fcos(f);
    f.fld(rd(this, 0xBC));
    fcos(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x68, f.fstp());
    Vector::from(front).x().bits().write(rd::<u32>(b, 0x68));
    f.fld(rd(this, 0xBC));
    fsin(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x6C, f.fstp());
    Vector::from(front).y().bits().write(rd::<u32>(b, 0x6C));
    f.fstp_st(0);
    f.fld(rd(this, 0xAC));
    fsin(f);
    wr::<f32>(b, 0x70, f.fstp());
    f.fld(rd(b, 0x40));
    Vector::from(front).z().bits().write(rd::<u32>(b, 0x70));
    hist_point(this, b, front, 0x40, 0x1D8, f, true);
    cam.target_history_time().at(0).write(TIME_MS.get());
    hist_point(this, b, front, 0x1C, 0x1E4, f, false);
    cam.current_history_points().write(0);
    if !keep_angles() {
        f.fld(rd(b, 0x28));
        f.fchs();
        cam.vertical_angle().write(f.fstp());
    }
    let swim = !get_task_swim(intel()).is_null() && rd::<u16>(get_task_swim(intel()), 0xA) != 4;
    let add = if swim {
        Some(K_SWIM_PITCH)
    } else if !get_task_jet_pack(intel()).is_null() {
        Some(K_JETPACK_PITCH)
    } else {
        None
    };
    if let Some(c) = add {
        f.fld(k(c));
        f.fadd_m(rd(this, 0xAC));
        cam.vertical_angle().write(f.fstp());
    }
    pad_clear_mouse_history(get_pad(0));
}

/// The reset's history point `hist = T - front * L` (L at `B+l_off`; `first`: the `fld L` was already
/// issued by the caller). Products x / y stay on the stack, z goes through `B+0x7C`; the differences
/// through `B+0x68..0x70`.
fn hist_point(
    this: GPtr<u8>,
    b: GPtr<u8>,
    front: GPtr<u8>,
    l_off: isize,
    h_off: isize,
    f: &mut Fpu,
    first: bool,
) {
    if !first {
        f.fld(rd(b, l_off));
    }
    f.fmul_m(rd(front, 0));
    f.fld(rd(b, l_off));
    f.fmul_m(rd(front, 4));
    f.fld(rd(b, l_off));
    f.fmul_m(rd(front, 8));
    wr::<f32>(b, 0x7C, f.fstp());
    f.fld(rd(b, 0x5C));
    f.fsub_st(2);
    wr::<f32>(b, 0x68, f.fstp());
    f.fld(rd(b, 0x60));
    f.fsub_st(1);
    wr::<f32>(b, 0x6C, f.fstp());
    f.fstp_st(0);
    f.fstp_st(0);
    f.fld(rd(b, 0x64));
    f.fsub_m(rd(b, 0x7C));
    wr::<f32>(b, 0x70, f.fstp());
    copy3(this.byte_add(h_off), b.byte_add(0x68));
}

/// 0x523426 to the end.
fn main_block(this: GPtr<u8>, b: GPtr<u8>, ped: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let ts = || TIME_STEP.get();
    let intel = || rd::<GPtr<u8>>(ped, 0x47C);
    let pad = || rd::<GPtr<u8>>(b, 0x2C);
    let front = this.byte_add(0x190);
    let alpha = this.byte_add(0xAC);
    let beta = this.byte_add(0xBC);
    // front = normalised T - hist[0]
    for (i, o) in [0x68, 0x6C, 0x70].into_iter().enumerate() {
        f.fld(rd(b, 0x5C + 4 * i as isize));
        f.fsub_m(rd(this, 0x1D8 + 4 * i as isize));
        wr::<f32>(b, o, f.fstp());
    }
    copy3(front, b.byte_add(0x68));
    vector_normalise(front.cast::<[f32;3]>());
    // |T - hist[1]| with the bytes' register order: (dx*dx + dz*dz) + dy*dy
    let row0 = rd::<u32>(b, 0x48) as usize;
    f.fld(rd(b, 0x5C));
    f.fsub_m(rd(this, 0x1E4));
    f.fld(rd(b, 0x60));
    f.fsub_m(rd(this, 0x1E8));
    f.fld(rd(b, 0x64));
    f.fsub_m(rd(this, 0x1EC));
    f.fld_st(2);
    f.fmulp(3);
    f.fld_st(0);
    f.fmul_st(1);
    f.faddp(3);
    f.fld_st(1);
    f.fmul_st(2);
    f.faddp(3);
    f.fxch(2);
    f.fsqrt();
    f.fstp_st(2);
    f.fstp_st(0);
    wr::<f32>(b, 0x3C, f.fst());
    f.fcomp_m(rd(b, 0x1C));
    if !f.jp(0x5) {
        f.fld(rd(b, 0x1C));
        f.fcomp_m(d(PED_CAM_TABLE + row0 + 0xC));
        if !f.jne(0x41) {
            f.fld(rd(b, 0x34));
            f.fcomp_m(rd(b, 0x3C));
            let v = if !f.jne(0x41) {
                rd::<u32>(b, 0x34)
            } else {
                rd::<u32>(b, 0x3C)
            };
            wr::<u32>(b, 0x1C, v);
        }
    }
    // 0x5234EC: a = atan2(-front.x, front.y) - pi/2 (+2pi below -pi)
    f.fld(rd(front, 0));
    wr::<u32>(b, 0x3C, 0);
    f.fchs();
    wr::<u32>(b, 0x14, 0);
    f.fld(rd(this, 0x194));
    fpatan(f);
    wr::<u32>(b, 0x10, 0);
    f.fsub_m(K_HALF_PI.get());
    wr::<f32>(b, 0x20, f.fst());
    f.fcomp_m(K_MPI.get());
    if !f.jp(0x5) {
        f.fld(rd(b, 0x20));
        f.fadd_m(K_2PI.get());
        wr::<f32>(b, 0x20, f.fstp());
    }
    // H = heading(ped) - pi/2, wrapped around a
    heading(f, ped);
    f.fsub_m(K_HALF_PI.get());
    wr::<f32>(b, 0x34, f.fst());
    f.fsub_m(rd(b, 0x20));
    f.fcom_m(K_PI.get());
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fld(rd(b, 0x34));
        f.fsub_m(K_2PI.get());
        wr::<f32>(b, 0x34, f.fstp());
    } else {
        f.fcomp_m(K_MPI.get());
        if !f.jp(0x5) {
            f.fld(rd(b, 0x34));
            f.fadd_m(K_2PI.get());
            wr::<f32>(b, 0x34, f.fstp());
        }
    }
    // 0x52358F: force-behind latch
    let pad0 = pad();
    if pad_get_force_camera_behind_player(pad0) != 0 {
        FORCE_BEHIND.set(1);
    } else if FORCE_BEHIND.get() != 0 {
        speed_sq_cmp(f, ped.byte_add(0x44), K_0_001.get());
        let clear = if !f.jne(0x41) {
            true
        } else {
            f.fld(rd(b, 0x34));
            f.fsub_m(rd(b, 0x20));
            f.fabs();
            f.fcomp_m(k(K_0_01));
            !f.jp(0x5) || aim_weapon_left_right(pad0, ped) != 0 || aim_weapon_up_down(pad0, ped) != 0
        };
        if clear {
            FORCE_BEHIND.set(0);
        }
    }
    // 0x523614: the turn toward the ped's heading
    f.fld(rd(b, 0x34));
    f.fsub_m(rd(b, 0x20));
    wr::<f32>(b, 0x18, f.fst());
    f.fabs();
    f.fcomp_m(F32_2_9670599.get());
    let turn = !f.jp(0x5) || FORCE_BEHIND.get() != 0 || {
        f.fld(rd(b, 0x38));
        f.fcomp_m(k(K_0));
        !f.jnp_eq()
    };
    if turn {
        let r = rd::<u32>(b, 0x48) as usize;
        f.fld(ts());
        let force = FORCE_BEHIND.get();
        f.fmul_m(d(PED_CAM_TABLE + r + 0x28));
        wr::<f32>(b, 0x14, f.fstp());
        f.fld(ts());
        f.fmul_m(d(PED_CAM_TABLE + r + 0x2C));
        wr::<f32>(b, 0x10, f.fstp());
        let w_zero = force == 0 && {
            f.fld(rd(b, 0x38));
            f.fcomp_m(k(K_0));
            !f.jp(0x44)
        };
        if w_zero {
            let e = rd::<GPtr<u8>>(ped, 0x568);
            let mag = |out: isize| -> f64 {
                if e.is_null() {
                    vector_magnitude(GPtr::<u8>::cast::<u32>(ped.byte_add(0x44)))
                } else {
                    vector_magnitude(GPtr::<u8>::cast::<u32>(vector_sub(b.byte_add(out), ped.byte_add(0x44), e.byte_add(0x44))))
                }
            };
            push_st0(f, mag(0x80));
            f.fmul_m(rd(b, 0x14));
            f.fcomp_m(k(K_1));
            if !f.jne(0x41) {
                wr::<u32>(b, 0x14, K_1);
            } else {
                push_st0(f, mag(0x74));
                f.fmul_m(rd(b, 0x14));
                wr::<f32>(b, 0x14, f.fstp());
            }
        } else {
            f.fld(rd(b, 0x14));
            f.fmul_m(HALF_8CCE98.get());
            f.fld(k(K_1));
            f.fcomp_st(1);
            if f.jp(0x5) {
                wr::<f32>(b, 0x14, f.fstp());
            } else {
                f.fstp_st(0);
                wr::<u32>(b, 0x14, K_1);
            }
            f.fld(TWO_8CCE94.get());
            f.fmul_m(rd(b, 0x10));
            wr::<f32>(b, 0x10, f.fstp());
            f.fld(rd(b, 0x38));
            f.fcomp_m(k(K_0));
            if !f.jnp_eq() {
                f.fld(rd(b, 0x14));
                f.fmul_m(rd(b, 0x38));
                wr::<f32>(b, 0x14, f.fstp());
                f.fld(rd(b, 0x10));
                f.fmul_m(rd(b, 0x38));
                wr::<f32>(b, 0x10, f.fstp());
            }
        }
        // 0x52378F: turn = clamp(d * r, -lim, lim)
        f.fld(rd(b, 0x18));
        f.fmul_m(rd(b, 0x14));
        clamp_st0(f, b, 0x10, 0x38);
    } else {
        f.fld(rd(b, 0x3C));
    }
    // 0x5237CB: a += turn; wrap a around beta; betaRate = (a - beta) / max(1, ts)
    f.fld(rd(b, 0x20));
    f.fadd_st(1);
    wr::<f32>(b, 0x20, f.fstp());
    f.fstp_st(0);
    f.fld(rd(beta, 0));
    f.fadd_m(K_PI.get());
    f.fcomp_m(rd(b, 0x20));
    if !f.jp(0x5) {
        f.fld(rd(b, 0x20));
        f.fsub_m(K_2PI.get());
        wr::<f32>(b, 0x20, f.fstp());
    } else {
        f.fld(rd(beta, 0));
        f.fsub_m(K_PI.get());
        f.fcomp_m(rd(b, 0x20));
        if !f.jne(0x41) {
            f.fld(rd(b, 0x20));
            f.fadd_m(K_2PI.get());
            wr::<f32>(b, 0x20, f.fstp());
        }
    }
    f.fld(k(K_1));
    f.fcomp_m(ts());
    if !f.jne(0x41) {
        f.fld(k(K_1));
    } else {
        f.fld(ts());
    }
    f.fld(rd(b, 0x20));
    f.fsub_m(rd(beta, 0));
    f.fdiv_st(1);
    wr::<f32>(b, 0x58, f.fstp());
    f.fstp_st(0);
    // 0x52384C: Lasin = asin(clamp(front.z))
    f.fld(k(K_1));
    f.fcomp_m(rd(this, 0x198));
    let lo = f.jp(0x5) && {
        f.fld(rd(this, 0x198));
        f.fld(k(K_M1));
        f.fcomp_st(1);
        f.fstp_st(0);
        !f.jne(0x41)
    };
    if lo {
        wr::<u32>(b, 0x3C, K_M1);
    } else {
        f.fld(k(K_1));
        f.fcomp_m(rd(this, 0x198));
        let v = if f.jp(0x5) { cam.front().z().bits().read() } else { K_1 };
        wr::<u32>(b, 0x3C, v);
    }
    f.fld(rd(b, 0x3C));
    ci_asin(f);
    wr::<f32>(b, 0x18, f.fstp());
    // 0x5238B4: pitch limit when turning away at speed
    f.fld(rd(b, 0x34));
    f.fsub_m(rd(b, 0x20));
    f.fabs();
    wr::<f32>(b, 0x3C, f.fst());
    f.fcomp_m(HALF_PI.get());
    if !f.jne(0x41) && {
        speed_sq_cmp(f, ped.byte_add(0x44), K_0_002.get());
        !f.jne(0x41)
    } {
        f.fld(rd(b, 0x3C));
        f.fsub_m(HALF_PI.get());
        f.fmul_m(K_1_2.get());
        f.fld(K_PI.get());
        f.fsub_m(HALF_PI.get());
        f.fdivp(1);
        f.fld(k(K_1));
        f.fcomp_st(1);
        if !f.jp(0x5) {
            f.fstp_st(0);
            f.fld(k(K_1));
        }
        f.fld(K_HALF_PI.get());
        f.fsub_m(F32_0_34906587.get());
        f.fmul_st(1);
        f.fsubr_m(K_HALF_PI.get());
        wr::<f32>(b, 0x3C, f.fstp());
        f.fstp_st(0);
        f.fld(NINE_TENTHS.get());
        f.fld(ts());
        ci_pow(f);
        f.fld(rd(b, 0x18));
        f.fcomp_m(rd(b, 0x3C));
        if !f.jne(0x41) {
            f.fld(k(K_1));
            f.fsub_st(1);
            f.fmul_m(rd(b, 0x3C));
            f.fxch(1);
            f.fmul_m(rd(b, 0x18));
            f.faddp(1);
            wr::<f32>(b, 0x18, f.fstp());
        } else {
            f.fld(rd(b, 0x3C));
            f.fchs();
            f.fcomp_m(rd(b, 0x18));
            if !f.jne(0x41) {
                f.fld(rd(b, 0x18));
                f.fmul_st(1);
                f.fld(k(K_1));
                f.fsub_st(2);
                f.fmul_m(rd(b, 0x3C));
                f.fsubp(1);
                wr::<f32>(b, 0x18, f.fstp());
            }
            f.fstp_st(0);
        }
    }
    // 0x5239B7: the pitch turn toward the swim / jetpack / slope target
    f.fld(k(K_0));
    f.fld(rd(b, 0x44));
    f.fcomp_m(k(K_0));
    let pitch_turn = f.jp(0x44) || (FORCE_BEHIND.get() != 0 && rd::<u8>(ped, 0x46C) & 1 != 0);
    if pitch_turn {
        f.fstp_st(0);
        wr::<u32>(b, 0x3C, 0);
        if !get_task_jet_pack(intel()).is_null() {
            f.fld(k(K_JETPACK_PITCH));
        } else if !get_task_swim(intel()).is_null() {
            f.fld(k(K_SWIM_PITCH));
        } else if rd::<u8>(ped, 0x46C) & 1 != 0 {
            clamped_asin_of_dot(f, b, 0x3C, ped);
            f.fchs();
        } else {
            f.fld(rd(b, 0x3C));
        }
        f.fld(ONE_8CCE84.get());
        f.fmul_m(rd(b, 0x14));
        f.fld(k(K_1));
        f.fcomp_st(1);
        if !f.jp(0x5) {
            f.fstp_st(0);
            f.fld(k(K_1));
        }
        f.fld(FOUR.get());
        f.fmul_m(rd(b, 0x10));
        wr::<f32>(b, 0x10, f.fstp());
        f.fld(rd(b, 0x44));
        f.fcomp_m(k(K_0));
        if !f.jnp_eq() {
            f.fmul_m(rd(b, 0x44));
            f.fld(rd(b, 0x10));
            f.fmul_m(rd(b, 0x44));
            wr::<f32>(b, 0x10, f.fstp());
        }
        f.fxch(1);
        f.fsub_m(rd(b, 0x18));
        f.fmulp(1);
        clamp_st0(f, b, 0x10, 0x38);
    }
    // 0x523B2C: Lasin = (Lasin + turnA) - pitchBase, clamped to [-C14, C13]
    f.fld(rd(b, 0x18));
    f.fadd_st(1);
    f.fsub_m(rd(b, 0x28));
    wr::<f32>(b, 0x18, f.fstp());
    f.fstp_st(0);
    f.fld(rd(b, 0x18));
    f.fcomp_m(rd(b, 0x4C));
    if !f.jne(0x41) {
        wr::<u32>(b, 0x18, rd::<u32>(b, 0x4C));
    } else {
        f.fld(rd(b, 0x50));
        f.fchs();
        f.fld(rd(b, 0x18));
        f.fcomp_st(1);
        if !f.jp(0x5) {
            wr::<f32>(b, 0x18, f.fstp());
        } else {
            f.fstp_st(0);
        }
    }
    // 0x523B70: Lap = clamp((Lasin - alpha) * (1 - pow(C5, ts)), -ts*C6, ts*C6)
    let r = rd::<u32>(b, 0x48) as usize;
    f.fld(ts());
    f.fmul_m(d(PED_CAM_TABLE + r + 0x18));
    wr::<f32>(b, 0x10, f.fstp());
    f.fld(d(PED_CAM_TABLE + r + 0x14));
    f.fld(ts());
    ci_pow(f);
    f.fsubr_m(k(K_1));
    f.fld(rd(b, 0x18));
    f.fsub_m(rd(alpha, 0));
    f.fmulp(1);
    wr::<f32>(b, 0x3C, f.fst());
    f.fcomp_m(rd(b, 0x10));
    if !f.jne(0x41) {
        wr::<u32>(b, 0x3C, rd::<u32>(b, 0x10));
    } else {
        f.fld(rd(b, 0x10));
        f.fchs();
        f.fld(rd(b, 0x3C));
        f.fcomp_st(1);
        if !f.jp(0x5) {
            wr::<f32>(b, 0x3C, f.fstp());
        } else {
            f.fstp_st(0);
        }
    }
    // 0x523BDD: stick input
    let lr = i32::from(aim_weapon_left_right(pad(), ped)).wrapping_neg();
    wr::<i32>(b, 0x44, lr);
    f.fild(rd(b, 0x44));
    wr::<f32>(b, 0x30, f.fstp());
    let ud = i32::from(aim_weapon_up_down(pad(), ped));
    wr::<i32>(b, 0x44, ud);
    f.fild(rd(b, 0x44));
    wr::<f32>(b, 0x24, f.fstp());
    if !get_task_use_gun(intel()).is_null() {
        let st = rd::<u8>(get_task_use_gun(intel()), 0x10);
        if (st == 2 || st == 3)
            && !rd::<GPtr<u8>>(get_task_use_gun(intel()), 0x30).is_null()
            && (rd::<u32>(rd::<GPtr<u8>>(get_task_use_gun(intel()), 0x30), 0x18) >> 1) & 1 == 0
        {
            let w = i32::from(pad_get_ped_walk_left_right(pad()));
            wr::<i32>(b, 0x44, w);
            f.fild(rd(b, 0x44));
            f.fabs();
            f.fld(rd(b, 0x30));
            f.fabs();
            f.fxch(1);
            f.fxch(1);
            f.fcompp();
            if !f.jp(0x5) {
                let w = i32::from(pad_get_ped_walk_left_right(pad())).wrapping_neg();
                wr::<i32>(b, 0x44, w);
                f.fild(rd(b, 0x44));
                wr::<f32>(b, 0x30, f.fstp());
            }
        }
    }
    // 0x523CA6: look where the camera looks while the aim stick moves and the ped stands
    f.fld(rd(b, 0x24));
    f.fcomp_m(k(K_0));
    let stick = f.jp(0x44) || {
        f.fld(rd(b, 0x30));
        f.fcomp_m(k(K_0));
        !f.jnp_eq()
    };
    if stick && pad_get_ped_walk_left_right(pad()) == 0 && pad_get_ped_walk_up_down(pad()) == 0 {
        look_at_camera_top(b, f);
    }
    // 0x523DD9: stick scaling
    f.fld(rd(this, 0xB4));
    f.fmul_m(K_0_0125.get());
    f.fld(rd(b, 0x30));
    f.fabs();
    f.fld_st(1);
    f.fmul_m(k(K_1_14));
    f.fmulp(1);
    f.fmul_m(CAR_STICK_SCALE.get());
    f.fmul_m(CAR_STICK_SCALE.get());
    f.fmul_m(rd(b, 0x30));
    wr::<f32>(b, 0x30, f.fstp());
    f.fld(rd(b, 0x24));
    f.fabs();
    f.fxch(1);
    f.fmul_m(k(K_3_70));
    f.fmulp(1);
    f.fmul_m(CAR_STICK_SCALE.get());
    f.fmul_m(CAR_STICK_SCALE.get());
    f.fmul_m(rd(b, 0x24));
    wr::<f32>(b, 0x24, f.fstp());
    // 0x523E2D: climb / enter-car stick modifiers
    if !get_task_climb(intel()).is_null() {
        let t = get_task_climb(intel());
        climb_get_camera_stick_modifier(t, ped, alpha, beta, b.byte_add(0x24), b.byte_add(0x30));
    } else if v_get_task_type(tm_get_active_task(intel().byte_add(4))) == 0x2BD {
        let z = rd::<f32>(b, 0x1C);
        let t = tm_get_active_task(intel().byte_add(4));
        enter_car_stick_modifier(
            t,
            ped,
            z,
            alpha.cast(),
            beta.cast(),
            b.byte_add(0x24).cast(),
            b.byte_add(0x30).cast(),
        );
    }
    // 0x523EA0: beta speed
    let r = rd::<u32>(b, 0x48) as usize;
    f.fld(d(PED_CAM_TABLE + r + 0x20));
    f.fld(ts());
    ci_pow(f);
    let lim = g::<u32>(PED_CAM_TABLE + rd::<u32>(b, 0x48) as usize + 0x24).read();
    wr::<f32>(b, 0x14, f.fstp());
    f.fld(rd(b, 0x30));
    wr::<u32>(b, 0x10, lim);
    f.fadd_m(rd(b, 0x58));
    clamp_st0(f, b, 0x10, 0x38);
    f.fld(k(K_1));
    f.fsub_m(rd(b, 0x14));
    wr::<f32>(b, 0x48, f.fstp());
    f.fld(rd(b, 0x14));
    f.fmul_m(rd(this, 0xC0));
    f.fld(rd(b, 0x48));
    f.fmul_st(2);
    f.faddp(1);
    f.fstp_st(1);
    cam.beta_speed().write(f.fst());
    f.fabs();
    f.fcomp_m(ONE_TEN_THOUSANDTH_8CCE7C.get());
    if !f.jp(0x5) {
        cam.beta_speed().write(0.0);
    }
    let mouse = || USE_MOUSE_3RD_PERSON.get() != 0 && rd::<u16>(pad(), 0x10E) == 0;
    if mouse() {
        f.fld(d(MOUSE_X));
        f.fmul_m(K_M2_5.get());
        f.fld(rd(this, 0xB4));
        f.fmul_m(K_0_0125.get());
        f.fmulp(1);
        f.fmul_m(MOUSE_ACCEL_HORZNTL.get());
        cam.beta_speed().write(0.0);
        wr::<f32>(b, 0x30, f.fst());
    } else {
        f.fld(ts());
        f.fmul_m(rd(this, 0xC0));
    }
    f.fadd_m(rd(beta, 0));
    wr::<f32>(beta, 0, f.fstp());
    Cam::from(this).clip_beta();
    // 0x523F9C: alpha speed (p / q swapped against beta)
    f.fld(rd(b, 0x48));
    f.fmul_m(rd(this, 0xB0));
    f.fld(rd(b, 0x24));
    f.fmul_m(rd(b, 0x14));
    f.faddp(1);
    wr::<f32>(b, 0x58, f.fst());
    cam.alpha_speed().write(f.fst());
    f.fcomp_m(rd(b, 0x10));
    if !f.jne(0x41) {
        cam.alpha_speed().bits().write(rd::<u32>(b, 0x10));
    } else {
        f.fld(rd(b, 0x10));
        f.fchs();
        f.fld(rd(b, 0x58));
        f.fcomp_st(1);
        if !f.jp(0x5) {
            cam.alpha_speed().write(f.fstp());
        } else {
            f.fstp_st(0);
        }
    }
    f.fld(rd(this, 0xB0));
    f.fabs();
    f.fcomp_m(ONE_TEN_THOUSANDTH_8CCE78.get());
    if !f.jp(0x5) {
        cam.alpha_speed().write(0.0);
    }
    f.fld(ts());
    f.fmul_m(rd(this, 0xB0));
    f.fadd_m(rd(b, 0x18));
    wr::<f32>(b, 0x18, f.fstp());
    if mouse() {
        f.fld(d(MOUSE_Y));
        let fading = g::<u8>(FADING).read();
        f.fmul_m(K_2_5.get());
        f.fld(rd(this, 0xB4));
        let fade = g::<u8>(FADE_VALUE).read();
        f.fmul_m(K_0_0125.get());
        f.fmulp(1);
        f.fmul_m(MOUSE_ACCEL_HORZNTL.get());
        wr::<f32>(b, 0x24, f.fstp());
        let auto = (fading != 0 && the_camera().get_fading_direction() == 1 && fade > 0x2D) || fade > 0xC8;
        if auto {
            auto_pitch(this, b, f);
        } else {
            f.fld(rd(b, 0x24));
            cam.alpha_speed().write(0.0);
        }
    } else {
        f.fld(rd(b, 0x3C));
    }
    f.fadd_m(rd(alpha, 0));
    wr::<f32>(alpha, 0, f.fstp());
    // 0x524151: alpha clamp
    f.fld(rd(alpha, 0));
    f.fcomp_m(rd(b, 0x4C));
    if !f.jne(0x41) {
        wr::<u32>(alpha, 0, rd::<u32>(b, 0x4C));
        cam.alpha_speed().write(0.0);
    } else {
        f.fld(rd(b, 0x50));
        f.fchs();
        f.fcom_m(rd(alpha, 0));
        if !f.jne(0x41) {
            wr::<f32>(alpha, 0, f.fstp());
            cam.alpha_speed().write(0.0);
        } else {
            f.fstp_st(0);
        }
    }
    // 0x524187: jitter filter
    f.fld(d(LAST_ALPHA.addr() as usize));
    f.fsub_m(rd(alpha, 0));
    f.fabs();
    f.fcomp_m(ONE_TEN_THOUSANDTH_8CCE70.get());
    if !f.jp(0x5) {
        wr::<u32>(alpha, 0, LAST_ALPHA.get());
    }
    f.fld(d(LAST_BETA.addr() as usize));
    let a = rd::<u32>(alpha, 0);
    f.fsub_m(rd(beta, 0));
    LAST_ALPHA.set(a);
    f.fabs();
    f.fcomp_m(ONE_OVER_10000.get());
    if !f.jp(0x5) {
        wr::<u32>(beta, 0, LAST_BETA.get());
    }
    // 0x5241CC: front from alpha / beta
    f.fld(rd(alpha, 0));
    let bb = rd::<u32>(beta, 0);
    fcos(f);
    LAST_BETA.set(bb);
    f.fld(rd(beta, 0));
    fcos(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x74, f.fstp());
    wr::<u32>(front, 0, rd::<u32>(b, 0x74));
    f.fld(rd(beta, 0));
    fsin(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x78, f.fstp());
    wr::<u32>(front, 4, rd::<u32>(b, 0x78));
    f.fstp_st(0);
    f.fld(rd(alpha, 0));
    fsin(f);
    wr::<f32>(b, 0x7C, f.fstp());
    wr::<u32>(front, 8, rd::<u32>(b, 0x7C));
    Cam::from(this).get_vectors_ready_for_rw();
    // 0x52421A: source = T - front * z (esp = B-4 from the pushed 4 on)
    let src = this.byte_add(0x19C);
    f.fld(rd(b, 0x1C));
    CAM_DIRECTLY_BEHIND.set(0);
    CAM_DIRECTLY_IN_FRONT.set(0);
    f.fmul_m(rd(front, 0));
    f.fld(rd(b, 0x1C));
    f.fmul_m(rd(front, 4));
    f.fld(rd(b, 0x1C));
    f.fmul_m(rd(front, 8));
    wr::<f32>(b, 0x70, f.fstp());
    f.fld(rd(b, 0x5C));
    f.fsub_st(2);
    wr::<f32>(b, 0x74, f.fstp());
    Vector::from(src).x().bits().write(rd::<u32>(b, 0x74));
    f.fld(rd(b, 0x60));
    f.fsub_st(1);
    wr::<f32>(b, 0x78, f.fstp());
    f.fstp_st(0);
    Vector::from(src).y().bits().write(rd::<u32>(b, 0x78));
    f.fstp_st(0);
    f.fld(rd(b, 0x64));
    f.fsub_m(rd(b, 0x70));
    wr::<f32>(b, 0x7C, f.fstp());
    Vector::from(src).z().bits().write(rd::<u32>(b, 0x7C));
    round_source(src);
    // 0x5242BB: the history points from the unclamped pitch Lasin + pitchBase
    f.fld(rd(b, 0x18));
    f.fadd_m(rd(b, 0x28));
    wr::<f32>(b, 0x18, f.fst());
    fcos(f);
    wr::<f32>(b, 0x50, f.fstp());
    f.fld(rd(beta, 0));
    fcos(f);
    f.fmul_m(rd(b, 0x50));
    f.fchs();
    wr::<f32>(b, 0x74, f.fst());
    f.fld(rd(beta, 0));
    fsin(f);
    f.fmul_m(rd(b, 0x50));
    f.fchs();
    f.fld_st(0);
    f.fld(rd(b, 0x18));
    fsin(f);
    wr::<f32>(b, 0x58, f.fst());
    f.fld(rd(b, 0x74));
    f.fmul_m(rd(b, 0x40));
    wr::<f32>(b, 0x68, f.fstp());
    f.fxch(1);
    f.fmul_m(rd(b, 0x40));
    wr::<f32>(b, 0x6C, f.fstp());
    f.fmul_m(rd(b, 0x40));
    hist_from_stack(this, b, 0x1D8, f);
    f.fxch(1);
    wr::<f32>(b, 0x74, f.fstp());
    f.fld(rd(b, 0x58));
    f.fld(rd(b, 0x74));
    f.fmul_m(rd(b, 0x1C));
    wr::<f32>(b, 0x68, f.fstp());
    f.fxch(1);
    f.fmul_m(rd(b, 0x1C));
    wr::<f32>(b, 0x6C, f.fstp());
    f.fmul_m(rd(b, 0x1C));
    hist_from_stack(this, b, 0x1E4, f);
    // 0x5243B7: aim rotation follows the camera while forced behind and the left/right aim moves
    let pad0 = pad();
    if pad_get_force_camera_behind_player(pad0) != 0 && aim_weapon_left_right(pad(), GPtr::NULL) != 0 {
        f.fld(rd(ped, 0x558));
        f.fsub_m(K_HALF_PI.get());
        f.fsubr_m(rd(beta, 0));
        f.fcom_m(K_PI.get());
        if !f.jne(0x41) {
            f.fsub_m(K_2PI.get());
        } else {
            f.fcom_m(K_MPI.get());
            if !f.jp(0x5) {
                f.fadd_m(K_2PI.get());
            }
        }
        f.fabs();
        f.fld(ts());
        f.fmul_m(k(K_0_1));
        f.fcompp();
        if !f.jne(0x41) {
            f.fld(rd(beta, 0));
            f.fadd_m(K_HALF_PI.get());
            wr::<f32>(ped, 0x55C, f.fstp());
        }
    }
    // 0x52442B: ducking, fudge point, collision
    let tp = b.byte_add(0x5C);
    the_camera().handle_camera_motion_for_ducking(ped, src, tp, 0);
    copy3(this.byte_add(0x148), tp);
    round_source(src);
    let interior = rd::<i32>(b, 0x54);
    Camera::set_col_vars_ped(interior, g::<i32>(PED_ZOOM).read());
    if CAMERA_DIRECTION.get() == 3 {
        the_camera().camera_generic_mode_special_cases(ped);
        g::<u8>(CAM_COLLIDE_VEHICLES).write(1);
        g::<u8>(CAM_COLLIDE_OBJECTS).write(1);
        CAM_COLLIDE_WITH_PEDS.ptr().cast::<u8>().write(1);
        Camera::camera_col_det_and_react(src, tp);
        the_camera().improve_near_clip(GPtr::NULL, ped, src, tp);
        round_vector_decimals(src, 4);
    }
    CAM_DIRECTLY_BEHIND.set(0);
    CAM_DIRECTLY_IN_FRONT.set(0);
    round_source(src);
    Cam::from(this).get_vectors_ready_for_rw();
    // 0x52452D: the idle camera
    let idle = interior == 0
        && g::<i32>(WHO_IS_IN_CONTROL).read() != 1
        && rd::<u8>(ped, 0x46C) & 1 != 0
        && is_coop_game_going_on() == 0
        && FOV_LERP_PROCESSED.get() == 0
        && VEC_MOVE_LINEAR_PROCESSED.get() == 0
        && VEC_TRACK_LINEAR_PROCESSED.get() == 0
        && {
            push_st0(f, magnitude_sqr(ped.byte_add(0x44)).to_f64());
            f.fcomp_m(K_0_0001.get());
            !f.jp(0x41)
        };
    if idle {
        // samp mode NOPs only this call.
        if sa_core::options::enabled(sa_core::options::Feature::IdleCamera) {
            crate::idlecam::idle_cam().process();
        }
    } else {
        IDLE_TICKER.set(0);
    }
    cam.reset_statics().write_raw(0);
}

/// 0x524313 / 0x52437D: `hist = T - (B+0x68, B+0x6C, st0)` through `B+0x74..0x7C`; the stack keeps the
/// two values below st0.
fn hist_from_stack(this: GPtr<u8>, b: GPtr<u8>, h_off: isize, f: &mut Fpu) {
    f.fld(rd(b, 0x5C));
    f.fsub_m(rd(b, 0x68));
    wr::<f32>(b, 0x74, f.fstp());
    wr::<u32>(this, h_off, rd::<u32>(b, 0x74));
    f.fld(rd(b, 0x60));
    f.fsub_m(rd(b, 0x6C));
    wr::<f32>(b, 0x78, f.fstp());
    f.fld(rd(b, 0x64));
    wr::<u32>(this, h_off + 4, rd::<u32>(b, 0x78));
    f.fsub_st(1);
    wr::<f32>(b, 0x7C, f.fstp());
    f.fstp_st(0);
    wr::<u32>(this, h_off + 8, rd::<u32>(b, 0x7C));
}

/// 0x523CF0: `g_ikChainMan.LookAt("FollowPedSA", player, nullptr, 1500, -1, &(pos + top * 5), false,
/// 0.25f, 500, 3, false)` when the camera's top direction points along the player's forward
/// (`(t.x*f.x + t.z*f.z) + t.y*f.y > 0.3`). The player pointer is kept in `B+0x44`, forward in
/// `B+0x74..0x7C`, top in `B+0x68..0x70`.
fn look_at_camera_top(b: GPtr<u8>, f: &mut Fpu) {
    let p0 = find_player_ped(0);
    wr(b, 0x44, p0);
    copy3(b.byte_add(0x74), rd::<GPtr<u8>>(p0, 0x14).byte_add(0x10));
    placeable_get_top_direction((the_camera()).ptr(), GPtr::<u8>::cast::<f32>(b.byte_add(0x68)));
    f.fld(rd(b, 0x68));
    f.fmul_m(rd(b, 0x74));
    f.fld(rd(b, 0x70));
    f.fmul_m(rd(b, 0x7C));
    f.faddp(1);
    f.fld(rd(b, 0x6C));
    f.fmul_m(rd(b, 0x78));
    f.faddp(1);
    f.fcomp_m(k(K_0_3));
    if f.jne(0x41) {
        return;
    }
    let p = rd::<GPtr<u8>>(b, 0x44);
    for (i, o) in [0x74, 0x78, 0x7C].into_iter().enumerate() {
        f.fld(rd(b, 0x68 + 4 * i as isize));
        f.fmul_m(k(K_5));
        wr::<f32>(b, o, f.fstp());
    }
    vec_add(b.byte_add(0x68), entity_pos(p), b.byte_add(0x74));
    let p = rd::<GPtr<u8>>(b, 0x44);
    ik_look_at(
        G_IK_CHAIN_MAN.ptr().cast::<u8>(),
        GPtr::from_addr(IK_PURPOSE as usize),
        p,
        GPtr::NULL,
        0x5DC,
        (-1i32 as u32) as i32,
        b.byte_add(0x68),
        0,
        f32::from_bits(0x3E80_0000),
        0x1F4,
        3,
        0,
    );
}

/// 0x524090: the automatic pitch toward `P = -pitchBase` (stored in `B+0x48`) after a fade: steps of at
/// most 0.05, leaves the step in ST0 and `B+0x24`; `alphaSpeed = 0`.
fn auto_pitch(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let alpha = this.byte_add(0xAC);
    f.fld(rd(b, 0x28));
    f.fchs();
    wr::<f32>(b, 0x48, f.fst());
    f.fsub_m(k(K_0_05));
    f.fcomp_m(rd(alpha, 0));
    if !f.jne(0x41) {
        wr::<u32>(b, 0x24, K_0_05);
        f.fld(rd(b, 0x24));
        cam.alpha_speed().write(0.0);
        return;
    }
    f.fld(rd(alpha, 0));
    f.fcomp_m(rd(b, 0x48));
    f.fld(rd(b, 0x48));
    if !f.jp(0x5) {
        f.fsub_m(rd(alpha, 0));
        cam.alpha_speed().write(0.0);
        wr::<f32>(b, 0x24, f.fstp());
        f.fld(rd(b, 0x24));
        return;
    }
    f.fadd_m(k(K_0_05));
    f.fcomp_m(rd(alpha, 0));
    if !f.jp(0x5) {
        wr::<u32>(b, 0x24, 0xBD4C_CCCD);
        f.fld(rd(b, 0x24));
        cam.alpha_speed().write(0.0);
        return;
    }
    f.fld(rd(alpha, 0));
    f.fcomp_m(rd(b, 0x48));
    if !f.jne(0x41) {
        f.fld(rd(b, 0x48));
        f.fsub_m(rd(alpha, 0));
        cam.alpha_speed().write(0.0);
        wr::<f32>(b, 0x24, f.fstp());
        f.fld(rd(b, 0x24));
        return;
    }
    wr::<u32>(b, 0x24, 0);
    f.fld(rd(b, 0x24));
    cam.alpha_speed().write(0.0);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_FOLLOW_PED_SA];

/// Globals of this module (none: the statics are accessed by address).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

/// `test ah, 0x44; jnp` taken (the compare was "equal": C3 alone).
trait JnpEq {
    fn jnp_eq(&self) -> bool;
}
impl JnpEq for Fpu {
    fn jnp_eq(&self) -> bool {
        !self.jp(0x44)
    }
}
