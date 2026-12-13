//! PORT-CAM-3 (helper A): `CCam::Process_AimWeapon` (0x521500), the over-the-shoulder aiming camera
//! (modes 53 / 55 / 65). Ported from the 1.0 US bytes (gta-reversed: `NOTSA_UNREACHABLE()` stub;
//! `docs/re/specs/CAM/CCam.md` 0x521500 as reading aid; the bytes win where they differ).
//!
//! Same technique as [`crate::followped`]: the locals live in a frame array at the original's
//! `B`-relative offsets (B = ESP after the four register pushes; the target argument slot `B+0x6C` is
//! scratch once the target is copied), and the x87 code runs on the [`Fpu`] machine. FPTAN uses
//! sa-math's 64-bit model; FPATAN / FSIN / FCOS the f64 models; `_CIasin`, `_CIacos`, `_CIpow` and
//! `_ftol2` run or model the CRT as the other CAM ports do. `CCamera::Find3rdPersonQuickAimPitch`'s ST0
//! comes back through `orig!` as an f64; it is exact (the FPATAN result is rounded to 24 bits by the
//! `fadd` before the return).
//!
//! Also here: `CCamera::Find3rdPersonQuickAimPitch` (0x50AD40) and `Find3rdPersonCamTargetVector`
//! (0x514970), both with FPTAN (sa-math's 64-bit model).

use sa_core::mem::Global;
use sa_core::rdata;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::camcol::{get_task_jet_pack, vector_magnitude, vector_sub};
use crate::cammodes::{get_weapon_info, ped_get_bone_position, placeable_set_heading, update_rw_matrix};
use crate::camproc::{cross_product, get_pad, get_task_fighting, max_f, vec_add, vec_s_mul};
use crate::common::{Fpu, ftol32, g, k, rd, the_camera, wr};
use crate::followped::{ci_asin, ci_pow, clamped_asin_of_dot, copy3, d, entity_pos, fcos, fpatan, fsin, get_task_use_gun, ped_is_player, push_st0};
use crate::views::{Cam, Camera};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::data::{CAMERA_DIRECTION, CAM_DIRECTLY_BEHIND, CAM_DIRECTLY_IN_FRONT, GUARD_B70110, IDLE_AUTO, IDLE_SOFT, SIDE_FROM_CAMERA, S_A, S_AUTO_AIM, S_B, S_C, S_HEADING, S_IDLE_MS, S_LOCK, S_LOS_TIMER, S_TARGET_MS, UNKNOWN_8CC4B0, UNKNOWN_8CC4B4, UNKNOWN_8CC4B8, UNKNOWN_8CCE58, UNKNOWN_8CCE5C};
use sa_core::timer::TIME_MS;
use sa_input::pad::USE_MOUSE_3RD_PERSON;

pub use sa_core::bindings::entity_update_rp_hanim as update_rp_h_anim;
pub use sa_world::bindings::pad_get_enter_targeting;
pub use sa_world::bindings::pad_get_weapon;
pub use sa_world::bindings::weapon_is_type_melee;
pub use sa_core::bindings::world_get_is_line_of_sight_clear as get_is_line_of_sight_clear;
pub use sa_world::bindings::clothes_has_visible_new_hair_cut as has_visible_new_hair_cut;
pub use sa_world::bindings::vec_mul_assign as vector_scale_assign;
use sa_pop::globals::CHAIR_MULT_Y;
use sa_pop::globals::CHAIR_MULT_X;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;

/// CRT `_CIacos` (0x822380): operand and result in ST0.
const CI_ACOS: usize = 0x822380;
/// The aim type table (7 f32 per row, `.data`): +0 baseDist, +4 distScale, +8 alphaDistMul,
/// +0xC alphaDefault, +0x10 zOffset, +0x14 alphaMax, +0x18 alphaMin.
const AT: usize = 0x8CC4C0;
/// The script heading step (0xA44498) and its target (0xA4449C).
const SCRIPT_STEP: usize = 0xA44498;
const SCRIPT_HEADING: usize = 0xA4449C;
/// `TheCamera` fields and other globals.
const TRANSITION_STATE: usize = 0xB6F080;
const CAMERA_TARGET: usize = 0xB6F980;
const MOUSE_ACCEL_VERTICAL: usize = 0xB6EC18;
const MOUSE_X: usize = 0xB73424;
const MOUSE_Y: usize = 0xB73428;
const ASPECT_RATIO: usize = 0xC3EFA4;
const TIME_STEP: usize = 0xB7CB5C;
/// `CWeapon::ms_fExtinguisherAimAngle` (0x8D610C)
const EXTINGUISHER_AIM_ANGLE: usize = 0x8D610C;

/// `.rdata` constants (bits; the address in the comment).
const K_1: u32 = 0x3F80_0000; // [0x858624], [0x862F1C]
const K_0: Global<f32> = sa_core::rdata::ZERO;
const K_M1: Global<f32> = sa_core::rdata::MINUS_ONE;
const K_0_1: Global<f32> = sa_core::rdata::ONE_TENTH;
const K_0_02: Global<f32> = sa_core::rdata::ONE_FIFTIETH;
const K_0_5: Global<f32> = sa_core::rdata::HALF;
const K_4: Global<f32> = sa_core::rdata::FOUR;
const K_1000: Global<f32> = sa_core::rdata::THOUSAND;
const K_2P32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
const K_2: Global<f32> = sa_core::rdata::TWO;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MPI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_0_2: Global<f32> = sa_core::rdata::ONE_FIFTH;
const K_70: u32 = 0x428C_0000; // [0x858CE0], [0x862F2C]
const K_30DEG: Global<f32> = sa_core::rdata::SIXTH_PI;
const K_2_PI: Global<f32> = crate::data::TWO_OVER_PI;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_M100: Global<f32> = sa_core::rdata::MINUS_HUNDRED;
const K_DEG2RAD: Global<f32> = sa_core::rdata::PI_OVER_180;
const K_M1000: Global<f32> = sa_core::rdata::MINUS_THOUSAND;
const K_1_14: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_M0_05: Global<f32> = sa_core::rdata::MINUS_ONE_TWENTIETH;
const K_3: Global<f32> = sa_core::rdata::THREE;
const K_20: Global<f32> = crate::data::TWENTY;
const K_0_96: Global<f32> = crate::data::ZERO_POINT_NINE_SIX;
const K_3_70: Global<f32> = crate::data::F32_3D2F8AF9;
const K_M2_5: Global<f32> = crate::data::MINUS_TWO_AND_A_HALF;
const K_M2PI: Global<f32> = crate::data::MINUS_TWO_PI;
const K_0_7: u32 = 0x3F33_3333; // the pushed 0.7f
const K_100: u32 = 0x42C8_0000;
const K_M100_TIMER: u32 = 0xC2C8_0000;

/// `ped->m_aWeapons[ped->m_nActiveWeaponSlot]` (`+0x5A0 + 0x1C * (int8)+0x718`).
fn active_weapon(ped: GPtr<u8>) -> GPtr<u8> {
    ped.byte_add(0x5A0 + 0x1C * isize::from(rd::<i8>(ped, 0x718)))
}

/// The clamp of the f32 at `v` to [-1, 1] into `B+slot` (`fld 1.0; fcomp m; test ah, 5; jnp` /
/// `fld m; fld -1.0; fcomp st(1); fstp st(0); test ah, 0x41; jne` / `fld 1.0; fcomp m; jp`), then
/// `fld B+slot; call _CIasin`.
fn clamped_asin_of_mem(f: &mut Fpu, b: GPtr<u8>, slot: isize, v: GPtr<u8>) {
    f.fld(k(K_1));
    f.fcomp_m(rd(v, 0));
    let lo = f.jp(0x5) && {
        f.fld(rd(v, 0));
        f.fld(K_M1.get());
        f.fcomp_st(1);
        f.fstp_st(0);
        !f.jne(0x41)
    };
    if lo {
        wr::<u32>(b, slot, K_M1.get().to_bits());
    } else {
        f.fld(k(K_1));
        f.fcomp_m(rd(v, 0));
        let r = if f.jp(0x5) { rd::<u32>(v, 0) } else { K_1 };
        wr::<u32>(b, slot, r);
    }
    f.fld(rd(b, slot));
    ci_asin(f);
}

/// The wrap of ST0 (a target angle `t`) around the angle at `a`: `fld st(0); fsub [a]; fcom pi;
/// test ah, 0x41; jne` -> `fstp st(0); fsub 2pi`, else `fcomp -pi; test ah, 5; jp` -> `fadd 2pi`.
fn wrap_around(f: &mut Fpu, a: f32) {
    f.fld_st(0);
    f.fsub_m(a);
    f.fcom_m(K_PI.get());
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fsub_m(K_2PI.get());
    } else {
        f.fcomp_m(K_MPI.get());
        if !f.jp(0x5) {
            f.fadd_m(K_2PI.get());
        }
    }
}

/// The step of ST0 (`d`) through the dead zone at `B+0x6C` (`dead`): `d > dead` -> `d - dead`,
/// `d < -dead` -> `d + dead`, else 0.0 (`fld -dead; fld st(1); fcompp; test ah, 5; jp`).
fn dead_zone(f: &mut Fpu, b: GPtr<u8>) {
    f.fcom_m(rd(b, 0x6C));
    if !f.jne(0x41) {
        f.fsub_m(rd(b, 0x6C));
        return;
    }
    f.fld(rd(b, 0x6C));
    f.fchs();
    f.fld_st(1);
    f.fcompp();
    if !f.jp(0x5) {
        f.fadd_m(rd(b, 0x6C));
    } else {
        f.fstp_st(0);
        f.fld(K_0.get());
    }
}

#[hook]
impl Cam {
    /// Thiscall, `ret 0x10`. See `docs/re/specs/CAM/CCam.md` (0x521500); the order of calls, re-reads and
    /// x87 operations follows the bytes. Details the bytes have and the spec simplifies:
    /// - the mouse step uses `m_fMouseAccelVertical` for alpha and `m_fMouseAccelHorzntl` for beta, and
    ///   calls `CPad::GetPad(0)` before each of its three tests;
    /// - the non-melee offsets compute `tan(FOV * 0.5 * 0.017453292)` with FPTAN and both angles with
    ///   `fld1; fpatan`;
    /// - the driver's auto-aim alpha step has no "dead > 0" test (its dead zone is always 10 degrees),
    ///   while the beta step tests it;
    /// - the ped heading step is skipped when the weapon flag bit 1 is set and the ped is not ducking
    ///   (`+0x46C & 0x4000000`).
    #[hook(addr = 0x521500, conv = thiscall, name = "CCam::Process_AimWeapon", expect = "A0 10 01 B7 00", this = "CCam")]
    pub fn process_aim_weapon(self, target: GPtr<u8>, _orientation: u32, _speed_var: u32, _speed_var_wanted: u32) {
        let mut fr = [0u32; 0x1C];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        let mut f = Fpu::new();
        let f = &mut f;
        let ts = || d(TIME_STEP);
        let guard = GUARD_B70110.ptr();
        if guard.read() & 1 == 0 {
            guard.write(guard.read() | 1);
            for o in [0, 4, 8] {
                g::<u32>((S_LOCK.addr() as usize) + o).write(0);
            }
        }
        let t0 = self.cam_target_entity().get();
        if rd::<u8>(t0.ptr(), 0x36) & 7 != 3 || ped_is_player(t0.ptr()) == 0 {
            return;
        }
        let ped = Ped::from(self.cam_target_entity().get().ptr());
        let intel = || ped.intelligence().read();
        // weapon info and aim type
        let wi = if !get_task_use_gun(intel()).is_null() {
            rd::<GPtr<u8>>(get_task_use_gun(intel()), 0x30)
        } else {
            get_weapon_info(rd::<u32>(active_weapon(ped.ptr()), 0) as i32, 1)
        };
        wr(b, 0x1C, wi);
        wr::<i32>(b, 0x18, 0);
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            let v = ped.vehicle().get();
            let ty = if !v.is_null() && (rd::<i32>(v.ptr(), 0x590) == 9 || rd::<i32>(v.ptr(), 0x594) == 2) {
                1
            } else {
                2
            };
            wr::<i32>(b, 0x18, ty);
        } else if !get_task_jet_pack(intel()).is_null() {
            wr::<i32>(b, 0x18, 1);
        } else if weapon_is_type_melee(active_weapon(ped.ptr())) != 0 {
            wr::<i32>(b, 0x18, 3);
        }
        let wtype = rd::<i32>(active_weapon(ped.ptr()), 0);
        wr::<u32>(b, 0x14, K_70);
        if wtype == 0x1E || wtype == 0x1F {
            wr::<u32>(b, 0x14, UNKNOWN_8CC4B4.get());
        } else if wtype == 0x21 {
            wr::<u32>(b, 0x14, UNKNOWN_8CC4B8.get());
        }
        // 0x521658: FOV toward the weapon's FOV
        if g::<u8>(TRANSITION_STATE).read() == 0 {
            if self.reset_statics().read() && wtype != 0x21 {
                self.fov().write(f32::from_bits(rd::<u32>(b, 0x14)));
            } else {
                f.fld(ts());
                f.fmul_m(k(K_1));
                wr::<f32>(b, 0x28, f.fst());
                f.fadd_m(self.fov().read());
                f.fld(rd(b, 0x14));
                f.fcomp_st(1);
                if !f.jne(0x41) {
                    self.fov().write(f.fstp());
                } else {
                    f.fstp_st(0);
                    f.fld(self.fov().read());
                    f.fsub_m(rd(b, 0x28));
                    f.fld(rd(b, 0x14));
                    f.fcomp_st(1);
                    if !f.jp(0x5) {
                        self.fov().write(f.fstp());
                    } else {
                        let v = rd::<u32>(b, 0x14);
                        f.fstp_st(0);
                        self.fov().write(f32::from_bits(v));
                    }
                }
            }
        }
        // 0x5216D2: yaw / pitch offsets (B+0x10 / B+0x20)
        if rd::<i32>(wi, 0) == 0 {
            melee_offsets(self.ptr(), b, ped, f);
        } else {
            f.fld(self.fov().read());
            S_C.set(0);
            f.fmul_m(K_0_5.get());
            f.fmul_m(K_DEG2RAD.get());
            f.fptan();
            f.fstp_st(0);
            f.fld(d(CHAIR_MULT_X.ptr().addr()));
            f.fsub_m(K_0_5.get());
            f.fadd_st(0);
            f.fmul_st(1);
            f.fld1();
            fpatan(f);
            wr::<f32>(b, 0x10, f.fstp());
            f.fld(K_0_5.get());
            f.fsub_m(d(CHAIR_MULT_Y.ptr().addr()));
            f.fadd_st(0);
            f.fld(k(K_1));
            f.fdiv_m(d(ASPECT_RATIO));
            f.fmulp(1);
            f.fmulp(1);
            f.fld1();
            fpatan(f);
        }
        let reset = self.reset_statics().read();
        wr::<f32>(b, 0x20, f.fstp());
        if reset {
            reset_block(self.ptr(), b, ped.ptr(), f);
        }
        script_heading_step(self.ptr(), b, f);
        // 0x521C65: target point
        copy3(b.byte_add(0x38), target);
        wr::<u32>(b, 0x24, rd::<u32>(b, 0x40));
        update_rp_h_anim(ped.ptr());
        let pos = entity_pos(ped.ptr());
        let at = AT + 0x1C * rd::<i32>(b, 0x18) as usize;
        f.fld(rd(pos, 8));
        f.fadd_m(K_0_5.get());
        f.fadd_m(d(at + 0x10));
        f.fld(self.fov().read());
        f.fcomp_m(rdata::SEVENTY.get());
        if !f.jp(0x5) {
            f.fld(rdata::SEVENTY.get());
            f.fsub_m(self.fov().read());
            f.fld(rdata::SEVENTY.get());
            f.fsub_m(d(0x8CC4B4));
            f.fdivp(1);
            f.fld(k(K_1));
            f.fcomp_st(1);
            if !f.jp(0x5) {
                f.fstp_st(0);
                f.fld(k(K_1));
            }
            f.fmul_m(K_0_1.get());
            f.faddp(1);
        }
        wr::<f32>(b, 0x40, f.fst());
        let wflags = rd::<u32>(wi, 0x18);
        f.fsub_m(rd(b, 0x24));
        wr::<f32>(b, 0x24, f.fstp());
        wr::<u32>(b, 0x6C, K_0_2.get().to_bits());
        let hair = (wflags >> 1) & 1 == 0
            && has_visible_new_hair_cut(rd::<GPtr<u8>>(ped.player_data().read(), 4), 1) != 0;
        if hair {
            wr::<u32>(b, 0x6C, 0x3E99_999A);
        } else {
            f.fld(self.fov().read());
            f.fcomp_m(rdata::SEVENTY.get());
            if !f.jp(0x5) {
                f.fld(rdata::SEVENTY.get());
                f.fsub_m(self.fov().read());
                f.fld(rdata::SEVENTY.get());
                f.fsub_m(d(0x8CC4B8));
                f.fdivp(1);
                f.fld(k(K_1));
                f.fcomp_st(1);
                if !f.jp(0x5) {
                    f.fstp_st(0);
                    f.fld(k(K_1));
                }
                f.fmul_m(K_0_1.get());
                f.fadd_m(K_0_2.get());
                wr::<f32>(b, 0x6C, f.fstp());
            }
        }
        side_offset(self.ptr(), b, ped, f);
        lock_on_point(self.ptr(), b, ped, wi, f);
        if !ped.targeted_object().get().is_null() {
            lock_on_orientation(self, b, wi, at, f);
        } else {
            free_orientation(self.ptr(), b, ped, wi, at, f);
        }
        clip_and_output(self.ptr(), b, ped, wi, at, f);
    }
}

/// 0x5216DB: the melee offsets (`a` B+0x20, `b` B+0x14, `c` B+0x28), the line-of-sight timer and the
/// smoothing of the statics; leaves `sA * deg2rad` in ST0 and stores `sB * deg2rad` in B+0x10.
fn melee_offsets(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, f: &mut Fpu) {
    let ts = || d(TIME_STEP);
    let guard = GUARD_B70110.ptr();
    let mut gv = guard.read();
    if gv & 2 == 0 {
        gv |= 2;
        guard.write(gv);
        S_A.set(K_3.get().to_bits());
    }
    if gv & 4 == 0 {
        gv |= 4;
        guard.write(gv);
        S_B.set(K_20.get().to_bits());
    }
    wr::<u32>(b, 0x20, K_3.get().to_bits());
    wr::<u32>(b, 0x14, K_20.get().to_bits());
    wr::<u32>(b, 0x28, 0);
    let set_abc = |b: GPtr<u8>| {
        wr::<u32>(b, 0x20, 0);
        wr::<u32>(b, 0x14, K_70);
        wr::<u32>(b, 0x28, K_1);
    };
    if !get_task_fighting(ped.intelligence().read()).is_null() && ped.move_state().read() < 4 && {
        let o = ped.targeted_object().get();
        !o.is_null()
    } {
        let o = ped.targeted_object().get();
        f.fld(d(S_LOS_TIMER.addr() as usize));
        f.fcomp_m(ts());
        let step = if !f.jne(0x41) {
            f.fld(d(S_LOS_TIMER.addr() as usize));
            f.fsub_m(ts());
            true
        } else {
            f.fld(ts());
            f.fchs();
            f.fcomp_m(d(S_LOS_TIMER.addr() as usize));
            if !f.jne(0x41) {
                f.fld(ts());
                f.fadd_m(d(S_LOS_TIMER.addr() as usize));
                true
            } else {
                false
            }
        };
        if step {
            S_LOS_TIMER.ptr().cast::<f32>().write(f.fst());
            f.fcomp_m(K_0.get());
            if !f.jne(0x1) {
                set_abc(b);
            }
        } else if los_test(b, ped.into(), o.into()) {
            S_LOS_TIMER.set(K_100);
            set_abc(b);
        } else {
            S_LOS_TIMER.set(K_M100_TIMER);
        }
    }
    if rd::<u8>(this, 0xA) != 0 {
        S_A.set(rd::<u32>(b, 0x20));
        S_B.set(rd::<u32>(b, 0x14));
        S_C.set(0);
    } else if g::<u8>(TRANSITION_STATE).read() == 0 {
        f.fld(K_0_96.get());
        f.fld(ts());
        ci_pow(f);
        f.fld(k(K_1));
        f.fsub_st(1);
        f.fld(rd(b, 0x20));
        f.fmul_st(1);
        f.fld(d(S_A.addr() as usize));
        f.fmul_st(3);
        f.faddp(1);
        S_A.ptr().cast::<f32>().write(f.fstp());
        f.fld(rd(b, 0x14));
        f.fmul_st(1);
        f.fld(d(S_B.addr() as usize));
        f.fmul_st(3);
        f.faddp(1);
        S_B.ptr().cast::<f32>().write(f.fstp());
        f.fmul_m(rd(b, 0x28));
        f.fld(d(S_C.addr() as usize));
        f.fmul_st(2);
        f.faddp(1);
        S_C.ptr().cast::<f32>().write(f.fstp());
        f.fstp_st(0);
    }
    f.fld(d(S_B.addr() as usize));
    f.fmul_m(K_DEG2RAD.get());
    wr::<f32>(b, 0x10, f.fstp());
    f.fld(d(S_A.addr() as usize));
    f.fmul_m(K_DEG2RAD.get());
}

/// 0x5217EF: `P0 = pos(ped) + (0, 0, 0.75)` (B+0x44), `R = cross(pos(o) - pos(ped), (0, 0, 1))`
/// (B+0x2C, scaled by `2 / max(0.7, |R|)`), `P1 = R + P0` (B+0x50); the line of sight P0 -> P1.
fn los_test(b: GPtr<u8>, ped: GPtr<u8>, o: GPtr<u8>) -> bool {
    let mut f = Fpu::new();
    let m = rd::<GPtr<u8>>(ped, 0x14);
    wr::<u32>(b, 0x2C, 0);
    wr::<u32>(b, 0x30, 0);
    wr::<u32>(b, 0x34, 0x3F40_0000);
    let pp = if m.is_null() {
        ped.byte_add(4)
    } else {
        m.byte_add(0x30)
    };
    vec_add(b.byte_add(0x44), pp, b.byte_add(0x2C));
    wr::<u32>(b, 0x50, 0);
    wr::<u32>(b, 0x54, 0);
    wr::<u32>(b, 0x58, K_1);
    let pped = if m.is_null() {
        ped.byte_add(4)
    } else {
        m.byte_add(0x30)
    };
    let po = entity_pos(o);
    let s = vector_sub(b.byte_add(0x5C), po, pped);
    cross_product(b.byte_add(0x2C), s, b.byte_add(0x50));
    push_st0(&mut f, vector_magnitude(GPtr::<u8>::cast::<u32>(b.byte_add(0x2C))));
    let mag = f.fstp().to_bits();
    push_st0(&mut f, max_f(f32::from_bits(K_0_7), f32::from_bits(mag)).to_f64());
    f.fdivr_m(K_2.get());
    vector_scale_assign(b.byte_add(0x2C), f32::from_bits(f.fstp().to_bits()));
    for i in 0..3 {
        f.fld(rd(b, 0x2C + 4 * i));
        f.fadd_m(rd(b, 0x44 + 4 * i));
        wr::<f32>(b, 0x50 + 4 * i, f.fstp());
    }
    get_is_line_of_sight_clear(b.byte_add(0x44), b.byte_add(0x50), 1, 1, 0, 1, 0, 1, 1) != 0
}

/// 0x5219F7: the statics reset (`m_bResetStatics`).
fn reset_block(this: GPtr<u8>, b: GPtr<u8>, ped: GPtr<u8>, f: &mut Fpu) {
    the_camera().reset_ducking_system(ped);
    wr::<u8>(this, 0xB, 0);
    wr::<u8>(this, 0x3, 1);
    wr::<u32>(this, 0xB0, 0);
    wr::<u32>(this, 0xC0, 0);
    let mouse = USE_MOUSE_3RD_PERSON.get();
    S_AUTO_AIM.set(1);
    S_IDLE_MS.set(60000);
    S_HEADING.set(0xC47A_4000);
    S_TARGET_MS.set(0);
    if mouse != 0 && rd::<GPtr<u8>>(ped, 0x71C).is_null() {
        return;
    }
    let at = AT + 0x1C * rd::<i32>(b, 0x18) as usize;
    wr::<u32>(this, 0xAC, g::<u32>(at + 0xC).read());
    if rd::<u32>(ped, 0x46C) & 0x100 != 0 && !rd::<GPtr<u8>>(ped, 0x58C).is_null() {
        f.fld(rd(ped, 0x558));
        f.fsub_m(K_HALF_PI.get());
        f.fsub_m(rd(b, 0x10));
        wr::<f32>(this, 0xBC, f.fstp());
        let vm = rd::<GPtr<u8>>(rd::<GPtr<u8>>(ped, 0x58C), 0x14);
        clamped_asin_of_mem(f, b, 0x14, vm.byte_add(0x18));
        f.fadd_m(rd(this, 0xAC));
        wr::<f32>(this, 0xAC, f.fstp());
    } else if rd::<GPtr<u8>>(ped, 0x71C).is_null() {
        f.fld(rd(ped, 0x558));
        f.fsub_m(K_HALF_PI.get());
        f.fadd_m(rd(b, 0x10));
        wr::<f32>(this, 0xBC, f.fstp());
        if rd::<u8>(ped, 0x46C) & 1 != 0 {
            clamped_asin_of_dot(f, b, 0x14, ped);
            f.fsubr_m(rd(this, 0xAC));
            wr::<f32>(this, 0xAC, f.fst());
            if rd::<i32>(active_weapon(ped), 0) == 0x2A {
                f.fadd_m(d(EXTINGUISHER_AIM_ANGLE));
                wr::<f32>(this, 0xAC, f.fstp());
            } else {
                f.fstp_st(0);
            }
        }
    }
}

/// 0x521BBB: the script's heading step (`[0xA44498]` per frame toward `[0xA4449C]`).
fn script_heading_step(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    f.fld(d(SCRIPT_STEP));
    f.fcomp_m(K_0.get());
    if f.jne(0x41) {
        return;
    }
    f.fld(rd(this, 0xBC));
    f.fsub_m(d(SCRIPT_HEADING));
    f.fcom_m(K_0.get());
    if !f.jp(0x5) {
        f.fadd_m(K_2PI.get());
    }
    f.fld(K_2PI.get());
    f.fsub_st(1);
    wr::<f32>(b, 0x28, f.fstp());
    f.fcom_m(d(SCRIPT_STEP));
    let snap = !f.jp(0x5) || {
        f.fld(rd(b, 0x28));
        f.fcomp_m(d(SCRIPT_STEP));
        !f.jp(0x5)
    };
    if snap {
        let h = g::<u32>(SCRIPT_HEADING).read();
        f.fstp_st(0);
        wr::<u32>(this, 0xBC, h);
        g::<u32>(SCRIPT_STEP).write(0);
        return;
    }
    f.fcomp_m(rd(b, 0x28));
    if !f.jne(0x41) {
        f.fld(d(SCRIPT_STEP));
        f.fadd_m(rd(this, 0xBC));
    } else {
        f.fld(rd(this, 0xBC));
        f.fsub_m(d(SCRIPT_STEP));
    }
    wr::<f32>(this, 0xBC, f.fstp());
}

/// 0x521D8F: the sideways shift of T (B+0x38..0x40) by `sideOff` (B+0x6C): along the camera's right
/// vector scaled by `1 - acos(clamp(R . pedRight, 0, 1)) * 2/pi` (switch 0x8CCE64 set), else along the
/// ped's right vector.
fn side_offset(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, f: &mut Fpu) {
    if SIDE_FROM_CAMERA.get() == 0 {
        let m = ped.matrix().get();
        f.fld(rd(b, 0x6C));
        f.fmul_m(m.right().x().read());
        f.fld(rd(b, 0x6C));
        f.fmul_m(m.right().y().read());
        f.fld(rd(b, 0x6C));
        f.fmul_m(m.right().z().read());
        wr::<f32>(b, 0x64, f.fstp());
        f.fxch(1);
        f.fadd_m(rd(b, 0x38));
        wr::<f32>(b, 0x38, f.fstp());
        f.fadd_m(rd(b, 0x3C));
        wr::<f32>(b, 0x3C, f.fstp());
        f.fld(rd(b, 0x64));
    } else {
        cross_product(b.byte_add(0x2C), this.byte_add(0x190), this.byte_add(0x1B4));
        f.fld(rd(b, 0x30));
        let m = ped.matrix().get();
        f.fmul_m(m.right().y().read());
        f.fld(rd(b, 0x34));
        f.fmul_m(m.right().z().read());
        f.faddp(1);
        f.fld(rd(b, 0x2C));
        f.fmul_m(m.right().x().read());
        f.faddp(1);
        wr::<f32>(b, 0x14, f.fstp());
        f.fld(k(K_1));
        f.fcomp_m(rd(b, 0x14));
        if !f.jp(0x5) {
            f.fld(k(K_1));
            wr::<f32>(b, 0x28, f.fstp());
        } else {
            f.fld(rd(b, 0x14));
            f.fld(K_0.get());
            f.fcomp_m(rd(b, 0x14));
            if f.jne(0x41) {
                wr::<f32>(b, 0x28, f.fstp());
            } else {
                f.fstp_st(0);
                wr::<u32>(b, 0x28, 0);
            }
        }
        f.fld(rd(b, 0x28));
        let v = f.pop();
        push_st0(f, sa_core::orig::x87_unary(CI_ACOS, v.to_f64()));
        f.fmul_m(K_2_PI.get());
        f.fsubr_m(k(K_1));
        f.fmul_m(rd(b, 0x6C));
        f.fld(rd(b, 0x2C));
        f.fmul_st(1);
        f.fld(rd(b, 0x30));
        f.fmul_st(2);
        wr::<f32>(b, 0x54, f.fstp());
        f.fld(rd(b, 0x34));
        f.fmul_st(2);
        wr::<f32>(b, 0x58, f.fstp());
        f.fadd_m(rd(b, 0x38));
        wr::<f32>(b, 0x38, f.fstp());
        f.fstp_st(0);
        f.fld(rd(b, 0x3C));
        f.fadd_m(rd(b, 0x54));
        wr::<f32>(b, 0x3C, f.fstp());
        f.fld(rd(b, 0x58));
    }
    f.fadd_m(rd(b, 0x40));
    wr::<f32>(b, 0x40, f.fstp());
}

/// 0x521E9A: the lock-on point L (B+0x2C..0x34) and its smoothed static `sLock`.
fn lock_on_point(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, wi: GPtr<u8>, f: &mut Fpu) {
    let o = ped.targeted_object().get();
    if o.is_null() {
        return;
    }
    wr::<u32>(b, 0x2C, 0);
    wr::<u32>(b, 0x30, 0);
    wr::<u32>(b, 0x34, 0);
    if rd::<u8>(o.ptr(), 0x36) & 7 == 3 && rd::<i32>(wi, 0) != 0 {
        ped_get_bone_position(o.ptr(), b.byte_add(0x2C), 3, 1);
    } else {
        copy3(b.byte_add(0x2C), entity_pos(o.ptr()));
    }
    if rd::<i32>(wi, 0) == 0 {
        f.fld(rd(b, 0x24));
        f.fmul_m(d(0x8CCE60));
        f.fadd_m(rd(b, 0x34));
        wr::<f32>(b, 0x34, f.fstp());
    }
    if rd::<u8>(this, 0xA) == 0 && !get_task_fighting(ped.intelligence().read()).is_null() {
        f.fld(d(0x8CC39C));
        f.fld(d(TIME_STEP));
        ci_pow(f);
        wr::<f32>(b, 0x6C, f.fstp());
        f.fld(k(K_1));
        f.fsub_m(rd(b, 0x6C));
        let q = f.fstp().to_bits();
        let r1 = vec_s_mul(b.byte_add(0x5C), f32::from_bits(q), b.byte_add(0x2C));
        let p = rd::<u32>(b, 0x6C);
        let r2 = vec_s_mul(b.byte_add(0x50), f32::from_bits(p), S_LOCK.ptr());
        let r = vec_add(b.byte_add(0x44), r2, r1);
        copy3(S_LOCK.ptr(), r);
    } else {
        copy3(S_LOCK.ptr(), b.byte_add(0x2C));
    }
}

/// 0x521FD4: orientation toward the lock-on point: yaw / pitch of `sLock - T`, the melee pitch
/// `cos(yawOff) * pitch` or the distance ratio on both offsets, then the clamped steps of alpha and beta.
fn lock_on_orientation(this: Cam, b: GPtr<u8>, wi: GPtr<u8>, at: usize, f: &mut Fpu) {
    let lock = |i: usize| d((S_LOCK.addr() as usize) + 4 * i);
    f.fld(lock(0));
    f.fsub_m(rd(b, 0x38));
    let fire = rd::<i32>(wi, 0);
    f.fld(lock(1));
    f.fsub_m(rd(b, 0x3C));
    f.fld(lock(2));
    f.fsub_m(rd(b, 0x40));
    wr::<f32>(b, 0x58, f.fstp());
    f.fld_st(1);
    f.fchs();
    f.fld_st(1);
    fpatan(f);
    f.fsub_m(K_HALF_PI.get());
    wr::<f32>(b, 0x2C, f.fstp());
    f.fld_st(1);
    f.fmul_st(2);
    f.fld_st(1);
    f.fmul_st(2);
    f.faddp(1);
    wr::<f32>(b, 0x28, f.fstp());
    f.fstp_st(0);
    f.fstp_st(0);
    f.fld(rd(b, 0x58));
    f.fld(rd(b, 0x28));
    f.fsqrt();
    f.fxch(1);
    f.fxch(1);
    fpatan(f);
    wr::<f32>(b, 0x6C, f.fstp());
    if fire == 0 {
        f.fld(rd(b, 0x10));
        fcos(f);
        f.fmul_m(rd(b, 0x6C));
        wr::<f32>(b, 0x6C, f.fstp());
    } else {
        let src = this.source();
        f.fld(rd(b, 0x38));
        f.fsub_m(src.x().read());
        f.fld(rd(b, 0x3C));
        f.fsub_m(src.y().read());
        f.fld(rd(b, 0x40));
        f.fsub_m(src.z().read());
        f.fld_st(0);
        f.fmul_st(1);
        f.fld_st(2);
        f.fmul_st(3);
        f.faddp(1);
        f.fld_st(3);
        f.fmul_st(4);
        f.faddp(1);
        f.fsqrt();
        f.fstp_st(3);
        f.fstp_st(0);
        f.fstp_st(0);
        f.fcomp_m(d(at));
        if !f.jp(0x5) {
            push_st0(
                f,
                vector_magnitude(GPtr::<u8>::cast::<u32>(vector_sub(b.byte_add(0x5C), b.byte_add(0x38), src.ptr()))),
            );
        } else {
            f.fld(d(at));
        }
        f.fld(rd(b, 0x58));
        f.fmul_m(rd(b, 0x58));
        f.fadd_m(rd(b, 0x28));
        f.fsqrt();
        f.fld_st(0);
        f.faddp(2);
        f.fdivp(1);
        f.fld(rd(b, 0x20));
        f.fmul_st(1);
        wr::<f32>(b, 0x20, f.fstp());
        f.fmul_m(rd(b, 0x10));
        wr::<f32>(b, 0x10, f.fstp());
    }
    // 0x5220D2: targets tB = yaw + yawOff, tA = pitch - pitchOff (wrapped by 2pi)
    f.fld(rd(b, 0x2C));
    f.fadd_m(rd(b, 0x10));
    f.fld(rd(b, 0x6C));
    f.fsub_m(rd(b, 0x20));
    f.fcom_m(K_MPI.get());
    if !f.jp(0x5) {
        f.fadd_m(K_2PI.get());
    } else {
        f.fcom_m(K_PI.get());
        if !f.jne(0x41) {
            f.fsub_m(K_2PI.get());
        }
    }
    f.fld(d(TIME_STEP));
    let reset = this.reset_statics().read();
    f.fmul_m(d(0x8CC4A4));
    wr::<f32>(b, 0x6C, f.fstp());
    if reset {
        wr::<u32>(b, 0x6C, K_1000.get().to_bits());
    }
    let alpha = this.vertical_angle().ptr();
    let beta = this.horizontal_angle().ptr();
    // alpha toward tA
    f.fld_st(0);
    f.fsub_m(rd(alpha, 0));
    wr::<f32>(b, 0x14, f.fst());
    f.fabs();
    f.fcomp_m(rd(b, 0x6C));
    if f.jp(0x5) {
        f.fstp_st(0);
        f.fld(rd(b, 0x14));
        f.fcomp_m(K_0.get());
        if f.jp(0x5) {
            f.fld(rd(b, 0x6C));
            f.fadd_m(rd(alpha, 0));
        } else {
            f.fld(rd(alpha, 0));
            f.fsub_m(rd(b, 0x6C));
        }
    }
    wr::<f32>(alpha, 0, f.fstp());
    // beta toward tB (wrapped around beta)
    wrap_around(f, rd(beta, 0));
    f.fld_st(0);
    f.fsub_m(rd(beta, 0));
    wr::<f32>(b, 0x14, f.fst());
    f.fabs();
    f.fcomp_m(rd(b, 0x6C));
    if f.jp(0x5) {
        f.fstp_st(0);
        f.fld(rd(b, 0x14));
        f.fcomp_m(K_0.get());
        if f.jp(0x5) {
            f.fld(rd(b, 0x6C));
            f.fadd_m(rd(beta, 0));
        } else {
            f.fld(rd(beta, 0));
            f.fsub_m(rd(b, 0x6C));
        }
    }
    wr::<f32>(beta, 0, f.fstp());
    this.alpha_speed().write(0.0);
    this.beta_speed().write(0.0);
}

/// 0x5221FC: no lock-on: the mouse step, or the pad step with the passenger / driver auto-aim.
fn free_orientation(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, wi: GPtr<u8>, at: usize, f: &mut Fpu) {
    let ts = || d(TIME_STEP);
    let alpha = this.byte_add(0xAC);
    let beta = this.byte_add(0xBC);
    if USE_MOUSE_3RD_PERSON.get() != 0 && rd::<u16>(get_pad(0), 0x10E) == 0 && {
        let _ = get_pad(0);
        f.fld(d(MOUSE_X));
        f.fcomp_m(K_0.get());
        f.jp(0x44) || {
            let _ = get_pad(0);
            f.fld(d(MOUSE_Y));
            f.fcomp_m(K_0.get());
            f.jp(0x44)
        }
    } {
        let _ = get_pad(0);
        f.fld(rd(this, 0xB4));
        f.fmul_m(K_0_0125.get());
        wr::<u32>(b, 0x30, g::<u32>(MOUSE_Y).read());
        f.fld(rd(b, 0x30));
        f.fmul_m(K_4.get());
        wr::<u32>(b, 0x2C, g::<u32>(MOUSE_X).read());
        f.fmul_st(1);
        f.fmul_m(d(MOUSE_ACCEL_VERTICAL));
        f.fld(rd(b, 0x2C));
        f.fmul_m(K_M2_5.get());
        f.fmul_st(2);
        f.fmul_m(d(MOUSE_ACCEL_HORZNTL.ptr().addr()));
        wr::<u32>(this, 0xC0, 0);
        wr::<u32>(this, 0xB0, 0);
        f.fadd_m(rd(beta, 0));
        wr::<f32>(beta, 0, f.fstp());
        f.fadd_m(rd(alpha, 0));
        wr::<f32>(alpha, 0, f.fstp());
        f.fstp_st(0);
        return;
    }
    // 0x5222CF: pad
    let h = i32::from(crate::camproc::aim_weapon_left_right(get_pad(0), ped.ptr())).wrapping_neg();
    wr::<i32>(b, 0x6C, h);
    f.fild(rd(b, 0x6C));
    wr::<f32>(b, 0x24, f.fstp());
    let v = i32::from(crate::camproc::aim_weapon_up_down(get_pad(0), ped.ptr()));
    wr::<i32>(b, 0x6C, v);
    f.fild(rd(b, 0x6C));
    wr::<u32>(b, 0x6C, UNKNOWN_8CCE5C.get());
    wr::<f32>(b, 0x28, f.fstp());
    f.fld(rd(b, 0x24));
    f.fabs();
    f.fld(rd(this, 0xB4));
    f.fmul_m(K_0_0125.get());
    f.fld(K_1_14.get());
    f.fmul_st(1);
    f.fmul_st(2);
    f.fmul_m(rd(b, 0x24));
    f.fmul_m(ts());
    f.fmul_m(d(0x8CC4A0));
    f.fmul_m(d(0x8CC4A0));
    wr::<f32>(b, 0x14, f.fstp());
    f.fld(rd(b, 0x28));
    f.fabs();
    wr::<f32>(b, 0x2C, f.fstp());
    f.fmul_m(K_3_70.get());
    f.fmul_m(rd(b, 0x2C));
    f.fmul_m(rd(b, 0x28));
    f.fmul_m(ts());
    f.fmul_m(d(0x8CC4A0));
    f.fmul_m(d(0x8CC4A0));
    wr::<f32>(b, 0x20, f.fstp());
    f.fcomp_m(K_2.get());
    if !f.jp(0x5) && {
        f.fld(rd(b, 0x2C));
        f.fcomp_m(K_2.get());
        !f.jp(0x5)
    } {
        wr::<u32>(b, 0x6C, UNKNOWN_8CCE58.get());
    }
    f.fld(rd(b, 0x6C));
    f.fld(ts());
    ci_pow(f);
    wr::<f32>(b, 0x6C, f.fstp());
    f.fld(k(K_1));
    f.fsub_m(rd(b, 0x6C));
    wr::<f32>(b, 0x2C, f.fstp());
    f.fld(rd(b, 0x6C));
    f.fmul_m(rd(this, 0xC0));
    f.fld(rd(b, 0x2C));
    f.fmul_m(rd(b, 0x14));
    f.faddp(1);
    wr::<f32>(this, 0xC0, f.fst());
    f.fld(rd(b, 0x2C));
    f.fmul_m(rd(b, 0x20));
    f.fld(rd(b, 0x6C));
    f.fmul_m(rd(this, 0xB0));
    f.faddp(1);
    wr::<f32>(this, 0xB0, f.fst());
    let in_veh = (ped.ped_flags().read().bits() >> 8) & 1;
    f.fxch(1);
    wr::<f32>(b, 0x14, f.fstp());
    wr::<f32>(b, 0x20, f.fstp());
    let v = ped.vehicle().get();
    let auto_path = if in_veh != 0 && !v.is_null() && v.driver().get() != ped {
        // passenger: a quick look back on "enter targeting"
        if pad_get_enter_targeting(get_pad(0)) != 0 {
            let now = TIME_MS.get();
            let dt = now.wrapping_sub(S_TARGET_MS.get());
            wr::<u32>(b, 0x6C, dt);
            f.fild(dt as i32);
            if (dt as i32) < 0 {
                f.fadd_m(K_2P32.get());
            }
            f.fcomp_m(d(0x8CCE54));
            if !f.jp(0x5) {
                wr::<u32>(b, 0x14, K_PI.get().to_bits());
                wr::<u32>(b, 0x20, 0);
            } else {
                S_TARGET_MS.set(now);
            }
        }
        S_AUTO_AIM.get() == 0
    } else if in_veh != 0 && {
        let v = ped.vehicle().get();
        !v.is_null() && v.driver().get() == ped
    } {
        driver_idle(this, b, ped.ptr(), f)
    } else {
        S_AUTO_AIM.get() == 0
    };
    if !auto_path {
        // 0x5225B9: apply the pad step
        f.fld(rd(b, 0x14));
        S_HEADING.set(0xC47A_4000);
        f.fadd_m(rd(beta, 0));
        wr::<f32>(beta, 0, f.fstp());
        f.fld(rd(b, 0x20));
        f.fadd_m(rd(alpha, 0));
        wr::<f32>(alpha, 0, f.fstp());
        return;
    }
    auto_aim(this, b, ped.ptr(), wi, at, f);
}

/// 0x5224AD: the driver's idle time; returns true for the automatic heading (0x522641), false for the
/// pad step (0x5225B9, which sets `sAutoAim = 1` itself).
fn driver_idle(this: GPtr<u8>, b: GPtr<u8>, ped: GPtr<u8>, f: &mut Fpu) -> bool {
    f.fld(rd(b, 0x24));
    f.fcomp_m(K_0.get());
    let moved = f.jp(0x44) || {
        f.fld(rd(b, 0x28));
        f.fcomp_m(K_0.get());
        f.jp(0x44)
    };
    if moved {
        S_IDLE_MS.set(0);
    } else if pad_get_weapon(get_pad(0), ped) == 0 {
        f.fld(d(TIME_STEP));
        f.fmul_m(K_0_02.get());
        f.fmul_m(K_1000.get());
        let n = ftol32(f.pop());
        let p = S_IDLE_MS.ptr().cast::<i32>();
        p.write(p.read().wrapping_add(n));
    }
    let lim = IDLE_AUTO.get();
    let idle = S_IDLE_MS.ptr().cast::<i32>().read();
    if idle > lim {
        f.fld(rd(ped, 0x558));
        S_AUTO_AIM.set(0);
        f.fsub_m(K_HALF_PI.get());
        f.fadd_m(rd(b, 0x10));
        S_HEADING.ptr().cast::<f32>().write(f.fstp());
        return true;
    }
    if idle > IDLE_SOFT.get() {
        f.fld(rd(ped, 0x558));
        f.fsub_m(K_HALF_PI.get());
        f.fld(rd(b, 0x10));
        f.fsubr_st(1);
        f.fsub_m(rd(this, 0xBC));
        f.fcom_m(K_2PI.get());
        if !f.jne(0x41) {
            f.fsub_m(K_2PI.get());
        } else {
            f.fcom_m(K_M2PI.get());
            if !f.jp(0x5) {
                f.fadd_m(K_2PI.get());
            }
        }
        f.fcomp_m(K_30DEG.get());
        if !f.jp(0x5) {
            f.fadd_m(rd(b, 0x10));
            S_AUTO_AIM.set(0);
            S_IDLE_MS.ptr().cast::<i32>().write(lim.wrapping_add(1));
            S_HEADING.ptr().cast::<f32>().write(f.fstp());
            return true;
        }
        f.fstp_st(0);
        S_AUTO_AIM.set(1);
        return false;
    }
    S_AUTO_AIM.set(1);
    if pad_get_weapon(get_pad(0), ped) != 0 {
        S_IDLE_MS.set(0);
    }
    S_AUTO_AIM.get() == 0
}

/// 0x522641: the automatic heading: the remembered heading (`sHeading`, set from the ped when below
/// -1000), the ped turned to it (non-melee weapons without flag bit 1), beta toward `hd - yawOff`
/// (driver: a quarter of the rate and a 10 degree dead zone), the driver's alpha toward the vehicle
/// pitch + alphaDefault; otherwise `alpha += pad step`.
fn auto_aim(this: GPtr<u8>, b: GPtr<u8>, ped: GPtr<u8>, wi: GPtr<u8>, at: usize, f: &mut Fpu) {
    let beta = this.byte_add(0xBC);
    f.fld(rd(ped, 0x558));
    f.fsub_m(K_HALF_PI.get());
    wr::<f32>(b, 0x6C, f.fstp());
    f.fld(d(S_HEADING.addr() as usize));
    f.fcomp_m(K_M1000.get());
    if !f.jp(0x5) {
        S_HEADING.set(rd::<u32>(b, 0x6C));
    } else {
        wr::<u32>(b, 0x6C, S_HEADING.get());
    }
    if (rd::<u32>(wi, 0x18) >> 1) & 1 == 0 && rd::<i32>(wi, 0) != 0 {
        f.fld(d(S_HEADING.addr() as usize));
        f.fadd_m(K_HALF_PI.get());
        wr::<f32>(b, 0x2C, f.fst());
        let hb = rd::<u32>(b, 0x2C);
        wr::<f32>(ped, 0x55C, f.fst());
        wr::<f32>(ped, 0x558, f.fstp());
        placeable_set_heading(ped, f32::from_bits(hb));
        update_rw_matrix(ped);
    }
    f.fld(rd(b, 0x6C));
    let flags = rd::<u32>(ped, 0x46C);
    f.fsub_m(rd(b, 0x10));
    f.fld(d(TIME_STEP));
    f.fmul_m(d(0x8CC4A8));
    wr::<u32>(b, 0x6C, 0);
    wr::<f32>(b, 0x14, f.fstp());
    let driver = |ped: GPtr<u8>| {
        let v = rd::<GPtr<u8>>(ped, 0x58C);
        !v.is_null() && rd::<GPtr<u8>>(v, 0x460) == ped
    };
    if flags & 0x100 != 0 && driver(ped) {
        f.fld(rd(b, 0x14));
        let dz = UNKNOWN_8CC4B0.get();
        f.fmul_m(d(0x8CC4AC));
        wr::<u32>(b, 0x6C, dz);
        wr::<f32>(b, 0x14, f.fstp());
    }
    wrap_around(f, rd(beta, 0));
    f.fsub_m(rd(beta, 0));
    f.fld(rd(b, 0x6C));
    f.fcomp_m(K_0.get());
    if !f.jne(0x41) {
        dead_zone(f, b);
    }
    f.fld_st(0);
    f.fabs();
    f.fcomp_m(rd(b, 0x14));
    if !f.jp(0x5) {
        S_AUTO_AIM.set(1);
    } else {
        f.fcomp_m(K_0.get());
        if f.jp(0x5) {
            f.fld(rd(b, 0x14));
        } else {
            f.fld(rd(beta, 0));
            f.fsub_m(rd(b, 0x14));
            wr::<f32>(beta, 0, f.fstp());
            return driver_alpha_or_step(this, b, Ped::from(ped), at, f);
        }
    }
    f.fadd_m(rd(beta, 0));
    wr::<f32>(beta, 0, f.fstp());
    driver_alpha_or_step(this, b, Ped::from(ped), at, f);
}

/// 0x5227CD: the driver's alpha toward `asin(clamp(vehicle forward.z)) + alphaDefault` (wrapped around
/// alpha, dead zone `B+0x6C`, rate `B+0x14`); anyone else adds the pad step `B+0x20`.
fn driver_alpha_or_step(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, at: usize, f: &mut Fpu) {
    let alpha = this.byte_add(0xAC);
    let v = ped.vehicle().get();
    if ped.ped_flags().read().bits() & 0x100 == 0 || v.is_null() || v.driver().get() != ped {
        f.fld(rd(b, 0x20));
        f.fadd_m(rd(alpha, 0));
        wr::<f32>(alpha, 0, f.fstp());
        return;
    }
    let vm = v.matrix().get();
    clamped_asin_of_mem(f, b, 0x28, vm.forward().z().ptr());
    f.fadd_m(d(at + 0xC));
    wrap_around(f, rd(alpha, 0));
    f.fsub_m(rd(alpha, 0));
    dead_zone(f, b);
    f.fld_st(0);
    f.fabs();
    f.fcomp_m(rd(b, 0x14));
    if f.jp(0x5) {
        f.fcomp_m(K_0.get());
        if !f.jp(0x5) {
            f.fld(rd(alpha, 0));
            f.fsub_m(rd(b, 0x14));
            wr::<f32>(alpha, 0, f.fstp());
            return;
        }
        f.fld(rd(b, 0x14));
    }
    f.fadd_m(rd(alpha, 0));
    wr::<f32>(alpha, 0, f.fstp());
}

/// 0x5225E3 to the end: `ClipBeta`, the alpha clamp, distance and front from alpha / beta, the source,
/// ducking, collision, the lock-on blend of front, the ped heading and the quick-aim pitch.
fn clip_and_output(this: GPtr<u8>, b: GPtr<u8>, ped: Ped, wi: GPtr<u8>, at: usize, f: &mut Fpu) {
    let alpha = this.byte_add(0xAC);
    let beta = this.byte_add(0xBC);
    Cam::from(this).clip_beta();
    f.fld(rd(alpha, 0));
    f.fcomp_m(d(at + 0x14));
    if !f.jne(0x41) {
        wr::<u32>(alpha, 0, g::<u32>(at + 0x14).read());
    } else {
        f.fld(d(at + 0x18));
        f.fchs();
        f.fcom_m(rd(alpha, 0));
        if !f.jne(0x41) {
            wr::<f32>(alpha, 0, f.fstp());
        } else {
            f.fstp_st(0);
        }
    }
    // 0x522915: dist = cos(...) * distScale + baseDist
    f.fld(d(at));
    f.fld(rd(alpha, 0));
    f.fcomp_m(K_0.get());
    if !f.jne(0x41) {
        f.fld(d(at + 8));
        f.fmul_m(rd(alpha, 0));
        f.fld(K_HALF_PI.get());
        f.fcomp_st(1);
        if !f.jp(0x5) {
            f.fstp_st(0);
            f.fld(K_HALF_PI.get());
        }
        fcos(f);
    } else {
        f.fld(rd(alpha, 0));
        fcos(f);
    }
    f.fmul_m(d(at + 4));
    let front = this.byte_add(0x190);
    f.faddp(1);
    let src = this.byte_add(0x19C);
    // front from alpha / beta (esp = B-4 from the pushed 0 on: B+0x2C..0x34 are the temporaries)
    f.fld(rd(alpha, 0));
    fcos(f);
    f.fld(rd(beta, 0));
    fcos(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x2C, f.fstp());
    wr::<u32>(front, 0, rd::<u32>(b, 0x2C));
    f.fld(rd(beta, 0));
    fsin(f);
    f.fmul_st(1);
    f.fchs();
    wr::<f32>(b, 0x30, f.fstp());
    wr::<u32>(front, 4, rd::<u32>(b, 0x30));
    f.fstp_st(0);
    f.fld(rd(alpha, 0));
    fsin(f);
    wr::<f32>(b, 0x34, f.fstp());
    f.fld_st(0);
    wr::<u32>(front, 8, rd::<u32>(b, 0x34));
    f.fmul_m(rd(front, 0));
    f.fld_st(1);
    f.fmul_m(rd(front, 4));
    wr::<f32>(b, 0x54, f.fstp());
    f.fxch(1);
    f.fmul_m(rd(front, 8));
    wr::<f32>(b, 0x58, f.fstp());
    f.fld(rd(b, 0x38));
    f.fsub_st(1);
    wr::<f32>(b, 0x2C, f.fstp());
    wr::<u32>(src, 0, rd::<u32>(b, 0x2C));
    f.fstp_st(0);
    f.fld(rd(b, 0x3C));
    f.fsub_m(rd(b, 0x54));
    wr::<f32>(b, 0x30, f.fstp());
    f.fld(rd(b, 0x40));
    wr::<u32>(src, 4, rd::<u32>(b, 0x30));
    f.fsub_m(rd(b, 0x58));
    wr::<f32>(b, 0x34, f.fstp());
    wr::<u32>(src, 8, rd::<u32>(b, 0x34));
    let tp = b.byte_add(0x38);
    the_camera().handle_camera_motion_for_ducking_during_aim(ped.ptr(), src, tp, 0);
    copy3(this.byte_add(0x148), tp);
    Camera::set_col_vars_aim_weapon(rd::<i32>(b, 0x18));
    if CAMERA_DIRECTION.get() == 3 {
        the_camera().camera_generic_mode_special_cases(ped.ptr());
        the_camera().camera_ped_aim_mode_special_cases(ped);
        Camera::camera_col_det_and_react(src, tp);
        the_camera().improve_near_clip(GPtr::NULL, ped.ptr(), src, tp);
    }
    // 0x522A8A: the lock-on blend of front
    f.fld(d(S_C.addr() as usize));
    CAM_DIRECTLY_BEHIND.set(0);
    f.fcomp_m(K_0.get());
    CAM_DIRECTLY_IN_FRONT.set(0);
    if !f.jne(0x41) && !ped.targeted_object().get().is_null() {
        f.fld(d(S_C.addr() as usize));
        f.fmul_m(K_0_5.get());
        f.fld_st(0);
        f.fld(d(S_LOCK.addr() as usize));
        f.fmul_st(1);
        wr::<f32>(b, 0x50, f.fstp());
        f.fld(d((S_LOCK.addr() as usize) + 4));
        f.fmul_st(1);
        wr::<f32>(b, 0x54, f.fstp());
        f.fmul_m(d((S_LOCK.addr() as usize) + 8));
        f.fld(k(K_1));
        f.fsub_st(2);
        f.fld(rd(b, 0x38));
        f.fmul_st(1);
        f.fld(rd(b, 0x3C));
        f.fmul_st(2);
        wr::<f32>(b, 0x48, f.fstp());
        f.fxch(1);
        f.fmul_m(rd(b, 0x40));
        wr::<f32>(b, 0x4C, f.fstp());
        f.fadd_m(rd(b, 0x50));
        wr::<f32>(b, 0x5C, f.fstp());
        f.fld(rd(b, 0x48));
        f.fadd_m(rd(b, 0x54));
        wr::<f32>(b, 0x60, f.fstp());
        f.fld(rd(b, 0x4C));
        f.fadd_st(1);
        f.fstp_st(2);
        f.fstp_st(0);
        f.fld(rd(b, 0x5C));
        f.fsub_m(rd(src, 0));
        wr::<f32>(b, 0x2C, f.fstp());
        f.fld(rd(b, 0x60));
        f.fsub_m(rd(src, 4));
        wr::<f32>(b, 0x30, f.fstp());
        f.fsub_m(rd(src, 8));
        wr::<u32>(front, 0, rd::<u32>(b, 0x2C));
        wr::<u32>(front, 4, rd::<u32>(b, 0x30));
        wr::<f32>(b, 0x34, f.fstp());
        wr::<u32>(front, 8, rd::<u32>(b, 0x34));
        crate::camproc::vector_normalise(front.cast::<[f32;3]>());
    }
    Cam::from(this).get_vectors_ready_for_rw();
    // 0x522B69: the ped heading and the quick-aim pitch
    let wflags = rd::<u32>(wi, 0x18);
    if (wflags >> 1) & 1 != 0 && ped.ped_flags().read().bits() & 0x0400_0000 == 0 {
        wr::<u8>(this, 0xA, 0);
        return;
    }
    if rd::<i32>(wi, 0) == 0 || ped.ped_flags().read().bits() & 0x100 != 0 {
        wr::<u8>(this, 0xA, 0);
        return;
    }
    let from_front = |f: &mut Fpu| {
        f.fld(rd(front, 0));
        f.fchs();
        f.fld(rd(this, 0x194));
        fpatan(f);
        f.fsub_m(rd(b, 0x10));
    };
    let have = if rd::<i32>(active_weapon(ped.ptr()), 0) == 0x29 {
        from_front(f);
        true
    } else {
        let o = ped.targeted_object().get();
        if !o.is_null() {
            let m = ped.matrix().get();
            let pp = if m.is_null() {
                ped.placement().ptr()
            } else {
                m.pos().ptr()
            };
            let r = vector_sub(b.byte_add(0x5C), entity_pos(o.ptr()), pp);
            f.fld(rd(r, 0));
            f.fchs();
            f.fld(rd(b, 0x60));
            fpatan(f);
            true
        } else if S_AUTO_AIM.get() != 0 {
            from_front(f);
            true
        } else {
            false
        }
    };
    if have {
        wr::<f32>(b, 0x6C, f.fstp());
        f.fld(rd(b, 0x6C));
        f.fcomp_m(K_M100.get());
        if !f.jne(0x41) {
            f.fld(rd(b, 0x6C));
            let hb = rd::<u32>(b, 0x6C);
            f.fadd_m(K_M0_05.get());
            ped.current_rotation().write(f.fst());
            ped.aiming_rotation().write(f.fstp());
            placeable_set_heading(ped.ptr(), f32::from_bits(hb));
            update_rw_matrix(ped.ptr());
        }
    }
    let pitch = the_camera().find_3rd_person_quick_aim_pitch();
    let mut f2 = Fpu::new();
    push_st0(&mut f2, pitch.to_f64());
    let pd = rd::<GPtr<u8>>(g::<GPtr<u8>>(CAMERA_TARGET).read(), 0x480);
    wr::<f32>(pd, 0x54, f2.fstp());
    wr::<u8>(this, 0xA, 0);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CAM_PROCESS_AIM_WEAPON,
    HOOK_CAMERA_FIND_3RD_PERSON_QUICK_AIM_PITCH,
    HOOK_CAMERA_FIND_3RD_PERSON_CAM_TARGET_VECTOR,
];

/// Globals of this module (none: the statics are accessed by address).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

pub use sa_world::bindings::cam_get_two_player_aim_vector;

/// The active cam's `tan(FOV * 0.5 * 0.017453292)` (FPTAN, the pushed 1.0 popped): `fld [cam+0xB4];
/// fmul 0.5; fmul deg2rad; fptan; fstp st(0)`.
fn tan_half_fov(f: &mut Fpu, cam: GPtr<u8>) {
    f.fld(rd(cam, 0xB4));
    f.fmul_m(K_0_5.get());
    f.fmul_m(K_DEG2RAD.get());
    f.fptan();
    f.fstp_st(0);
}

#[hook]
impl Camera {
    /// `-(atan(((0.5 - CHairMultY) * 2 * tan(FOV/2)) * (1 / aspect)) + alpha)` of the active cam. FPTAN
    /// (sa-math's 64-bit model) stays on the stack; the FPATAN result (f64 model) is rounded by the
    /// following `fadd`, so the returned ST0 holds 24 bits.
    #[hook(addr = 0x50AD40, conv = thiscall, name = "CCamera::Find3rdPersonQuickAimPitch", expect = "0F B6 41 59 69 C0 38 02 00 00", this = "CCamera")]
    pub fn find_3rd_person_quick_aim_pitch(self) -> sa_math::x87::X87 {
        let cam = crate::common::active_cam(self);
        let mut f = Fpu::new();
        tan_half_fov(&mut f, cam.ptr());
        f.fld(K_0_5.get());
        f.fsub_m(d(CHAIR_MULT_Y.ptr().addr()));
        f.fadd_st(0);
        f.fmulp(1);
        f.fld(rdata::ONE.get());
        f.fdiv_m(d(ASPECT_RATIO));
        f.fmulp(1);
        f.fld1();
        fpatan(&mut f);
        f.fadd_m(rd(cam.ptr(), 0xAC));
        f.fchs();
        f.pop()
    }

    /// `ret 0x18`, AL = 1. The entry `jmp 0x408345` (`.text` protection chunk) does the `imul eax, eax,
    /// 0x238` of the active cam index. outSource = cam source; outTarget = dir = cam front (mode 0x31:
    /// `Get_TwoPlayer_AimVector`), else `front + up * (t * ((0.5 - CHairMultY) * 2 * (1 / aspect))) +
    /// (front x up) * (((CHairMultX - 0.5) * 2) * t)` normalised (each sum stored per component; `t =
    /// tan(FOV/2)` by FPTAN); then `p = ((m - s).x*d.x + (m - s).z*d.z) + (m - s).y*d.y`, `outSource += d *
    /// p` (z through the stored f32 of the argument slot), `outTarget = outSource + d * range`. EAX keeps
    /// the upper bytes of the last dword moved (outTarget.x's bits).
    #[hook(addr = 0x514970, conv = thiscall, name = "CCamera::Find3rdPersonCamTargetVector", expect = "83 EC 10 0F B6 41 59 90", this = "CCamera")]
    pub fn find_3rd_person_cam_target_vector(self, range: u32, mx: u32, my: u32, mz: u32, out_source: GPtr<u8>, out_target: GPtr<u8>) -> u32 {
        // frame: B+0x0C x-scale, B+0x10..0x18 cross product, B+0x18 temp, B+0x20.. the arguments
        let mut fr = [0u32; 0xE];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        wr::<u32>(b, 0x20, range);
        wr::<u32>(b, 0x24, mx);
        wr::<u32>(b, 0x28, my);
        wr::<u32>(b, 0x2C, mz);
        let mut f = Fpu::new();
        let f = &mut f;
        let cam = crate::common::active_cam(self);
        tan_half_fov(f, cam.ptr());
        f.fld(d(CHAIR_MULT_X.ptr().addr()));
        f.fsub_m(K_0_5.get());
        f.fadd_st(0);
        f.fmul_st(1);
        wr::<f32>(b, 0xC, f.fstp());
        f.fld(K_0_5.get());
        f.fsub_m(d(CHAIR_MULT_Y.ptr().addr()));
        f.fadd_st(0);
        f.fld(k(K_1));
        f.fdiv_m(d(ASPECT_RATIO));
        let src = out_source;
        let dir = out_target;
        copy3(src, cam.ptr().byte_add(0x19C));
        let cam = crate::common::active_cam(self);
        copy3(dir, cam.ptr().byte_add(0x190));
        let cam = crate::common::active_cam(self);
        f.fmulp(1);
        f.fmulp(1);
        if rd::<i16>(cam.ptr(), 0xC) == 0x31 {
            f.fstp_st(0);
            cam_get_two_player_aim_vector(cam.ptr(), dir);
        } else {
            f.fld_st(0);
            f.fmul_m(rd(cam.ptr(), 0x1B4));
            f.fld_st(1);
            f.fmul_m(rd(cam.ptr(), 0x1B8));
            f.fxch(2);
            f.fmul_m(rd(cam.ptr(), 0x1BC));
            wr::<f32>(b, 0x18, f.fstp());
            f.fadd_m(rd(dir, 0));
            wr::<f32>(dir, 0, f.fstp());
            f.fadd_m(rd(dir, 4));
            wr::<f32>(dir, 4, f.fstp());
            f.fld(rd(b, 0x18));
            f.fadd_m(rd(dir, 8));
            wr::<f32>(dir, 8, f.fstp());
            let cam = crate::common::active_cam(self);
            let r = cross_product(b.byte_add(0x10), cam.ptr().byte_add(0x190), cam.ptr().byte_add(0x1B4));
            f.fld(rd(b, 0xC));
            f.fmul_m(rd(r, 0));
            f.fld(rd(b, 0xC));
            f.fmul_m(rd(r, 4));
            f.fld(rd(b, 0xC));
            f.fmul_m(rd(r, 8));
            wr::<f32>(b, 0x18, f.fstp());
            f.fxch(1);
            f.fadd_m(rd(dir, 0));
            wr::<f32>(dir, 0, f.fstp());
            f.fadd_m(rd(dir, 4));
            wr::<f32>(dir, 4, f.fstp());
            f.fld(rd(b, 0x18));
            f.fadd_m(rd(dir, 8));
            wr::<f32>(dir, 8, f.fstp());
            crate::camproc::vector_normalise(dir.cast::<[f32;3]>());
        }
        // 0x514AC3: project the muzzle onto the aim line
        f.fld(rd(b, 0x24));
        f.fsub_m(rd(src, 0));
        f.fld(rd(b, 0x28));
        f.fsub_m(rd(src, 4));
        f.fld(rd(b, 0x2C));
        f.fsub_m(rd(src, 8));
        f.fxch(2);
        f.fmul_m(rd(dir, 0));
        f.fld_st(2);
        f.fmul_m(rd(dir, 8));
        f.faddp(1);
        f.fxch(1);
        f.fmul_m(rd(dir, 4));
        f.faddp(1);
        f.fxch(1);
        f.fstp_st(0);
        f.fld_st(0);
        f.fmul_m(rd(dir, 0));
        f.fld_st(1);
        f.fmul_m(rd(dir, 4));
        wr::<f32>(b, 0x28, f.fstp());
        f.fxch(1);
        f.fmul_m(rd(dir, 8));
        wr::<f32>(b, 0x2C, f.fstp());
        f.fadd_m(rd(src, 0));
        wr::<f32>(src, 0, f.fst());
        f.fld(rd(b, 0x28));
        f.fadd_m(rd(src, 4));
        wr::<f32>(src, 4, f.fst());
        f.fld(rd(b, 0x2C));
        f.fadd_m(rd(src, 8));
        wr::<f32>(b, 0x30, f.fst());
        wr::<f32>(src, 8, f.fstp());
        // pop edi: [esp+X] = B+X+4 from here
        f.fld(rd(b, 0x20));
        f.fmul_m(rd(dir, 0));
        f.fld(rd(b, 0x20));
        f.fmul_m(rd(dir, 4));
        wr::<f32>(b, 0x14, f.fstp());
        f.fld(rd(b, 0x20));
        f.fmul_m(rd(dir, 8));
        wr::<f32>(b, 0x18, f.fstp());
        f.fxch(2);
        f.fadd_st(2);
        wr::<f32>(b, 0x24, f.fstp());
        let xb = rd::<u32>(b, 0x24);
        wr::<u32>(dir, 0, xb);
        f.fstp_st(1);
        f.fadd_m(rd(b, 0x14));
        wr::<f32>(b, 0x28, f.fstp());
        f.fld(rd(b, 0x30));
        f.fadd_m(rd(b, 0x18));
        wr::<u32>(dir, 4, rd::<u32>(b, 0x28));
        wr::<f32>(b, 0x2C, f.fstp());
        wr::<u32>(dir, 8, rd::<u32>(b, 0x2C));
        (xb & !0xFF) | 1
    }
}
