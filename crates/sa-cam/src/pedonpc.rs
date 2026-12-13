//! PORT-CAM-3 (helper A): `CCam::Process_1rstPersonPedOnPC` (0x50EB70), the on-foot first-person
//! camera (also the photo camera, mode 0x27). Ported from the 1.0 US bytes (gta-reversed: not
//! reversed). Same technique as [`crate::followped`]: a frame array at the original's `B`-relative
//! offsets (B = ESP after the four register pushes; the orientation argument slot `B+0x68` is scratch)
//! and the [`Fpu`] machine. FPATAN / FSIN / FCOS use sa-math's f64 models; `CPlaceable::GetHeading`'s
//! ST0 (an FPATAN result) comes back through `orig!` as an f64.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::platform::SCENE_CAMERA;
use sa_core::{hook, orig};

use crate::camcol::{allocate_matrix, set_near_clip_raw, simple_transform_update_matrix};
use crate::cammodes::ped_get_bone_position;
use crate::camproc::{get_pad, vector_normalise};
use crate::common::{Fpu, g, rd, wr};
use crate::followped::{copy3, d, fcos, fpatan, fsin, ped_is_player, push_st0};
use crate::rocket::{matrix_update_rw_matrix, simple_transform_update_rw_matrix};
use crate::views::Cam;
use sa_core::view::View;
use crate::data::{BYTE_B6_FFDC, CAMERA_3E, CAMERA_3F, CAMERA_ALPHA_COPY, GUARD, UNKNOWN_B6FFD4, UNKNOWN_B6FFD8, UW_A, V3D_8_CCC54, V3D_B6_FFC4, V3D_B6_FFD0};

pub use crate::bindings::pad_540e80;
pub use sa_core::bindings::get_anim_hierarchy_from_skin_clump;
pub use sa_core::bindings::matrix_mul_vec;
pub use sa_core::bindings::matrix_set_rotate_z_only;
pub use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array;
pub use sa_core::bindings::rp_hanim_id_get_index;
pub use sa_core::bindings::rw_v3d_transform_points;
pub use sa_world::bindings::placeable_get_heading;
pub use crate::bindings::pad_540f80;
pub use crate::bindings::convert_ped_node_2_bone_tag as convert_ped_node_2_bone_tag_call;
pub use sa_core::bindings::rw_matrix_scale;
use sa_core::views::Vector;
use sa_pop::globals::MOUSE_ACCEL_HORZNTL;
use crate::data::MOUSE_ACCEL_VERTICAL;
use crate::data::UW_B;
use crate::data::UW_G;
use crate::data::UW_R;
use sa_core::mvpb_app::CAMERA_BLUR_TYPE;
orig! {
    /// `CPad::SniperZoomOut()` (0x540B80, AL) / `SniperZoomIn()` (0x540B30, AL)
    pub fn pad_sniper_zoom_out(pad: GPtr<u8>) -> u8 = thiscall 0x540B80 => unported;
    pub fn pad_sniper_zoom_in(pad: GPtr<u8>) -> u8 = thiscall 0x540B30 => unported;
}
const HEAD_LERP: usize = 0xB6FC48;
const S_HEAD: usize = 0xB6FFC4;
const CAMERA_TARGET: usize = 0xB6F980;
const MOUSE_X: usize = 0xB73424;
const MOUSE_Y: usize = 0xB73428;
const TIME_STEP: usize = 0xB7CB5C;

const K_1: Global<f32> = sa_core::rdata::ONE;
const K_0: Global<f32> = sa_core::rdata::ZERO;
const K_M1: Global<f32> = sa_core::rdata::MINUS_ONE;
const K_3: Global<f32> = sa_core::rdata::THREE;
const K_4: Global<f32> = sa_core::rdata::FOUR;
const K_15: Global<f32> = sa_core::rdata::FIFTEEN;
const K_70: Global<f32> = sa_core::rdata::SEVENTY;
const K_PI: Global<f32> = sa_core::rdata::PI;
const K_2PI: Global<f32> = sa_core::rdata::TWO_PI;
const K_MPI: Global<f32> = sa_core::rdata::MINUS_PI;
const K_0_4: Global<f32> = sa_core::rdata::TWO_FIFTHS;
const K_0_0001: Global<f32> = sa_core::rdata::ONE_OVER_10000;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_M3: Global<f32> = sa_core::rdata::MINUS_THREE;
const K_10000: Global<f32> = sa_core::rdata::TEN_THOUSAND;
const K_255: Global<f32> = sa_core::rdata::TWO_HUNDRED_FIFTY_FIVE;
const K_1_14: Global<f32> = sa_core::rdata::ONE_FOURTEENTH;
const K_0_0125: Global<f32> = sa_core::rdata::ONE_EIGHTIETH;
const K_ALPHA_MIN: Global<f32> = crate::data::F32_BFC7F1E7;
const K_ALPHA_MAX: Global<f32> = crate::data::THIRD_PI;
const K_UD_SCALE: Global<f32> = crate::data::ONE_TWENTY_TWO_THOUSAND_FIVE_HUNDREDTH;
const K_LR_SCALE: Global<f32> = crate::data::F32_3D6A0EA1;
const K_0_59: Global<f32> = crate::data::ZERO_POINT_FIVE_NINE;
const K_1_23: Global<f32> = crate::data::ONE_POINT_TWO_THREE;
#[hook]
impl Cam {
    /// thiscall, `ret 0x10`. Order of calls, re-reads and x87 operations as in the bytes:
    /// - FOV 70 unless mode 0x27; TheCamera +0x3E = 0; no RwObject: return; not a ped: near clip 0.05;
    /// - the head offset (0.06, 0.05, 0) [0x8CCC54] transformed by the head bone matrix, then that bone
    ///   matrix scaled by (0, 0, 0) (pre-concatenated: the head disappears);
    /// - reset: angles from the orientation (a ped: heading + pi/2), statics zeroed, the eye offset +0x184
    ///   and the remembered offset 0xB6FFC4 = head point;
    /// - +0x188 = head.y; with TheCamera +0x3F the eye offset lerps (x, z) and the source is `matrix *
    ///   offset`, else the source is `pos + flatForward * |head.xy - remembered.xy| * 1.23` (z +0.59);
    /// - mouse / pad look as in `Process_Rocket` (pad: `FUN_00540e80` / `FUN_00540f80`), alpha clamp;
    /// - an attached player (+0xFC) clamps beta around the attachment's heading (+0x778 quadrant, +0x77C
    ///   limit);
    /// - front = normalised `(source + dir*3) - source`, source += front * 0.4; TheCamera +0x14C = alpha;
    ///   the target's heading = `atan2(-front.x, front.y)` (matrix `SetRotateZOnly` or the placement), RW
    ///   matrix;
    /// - mode 0x27: sniper zoom in / out (`(ts * 255 + 10000) * 0.0001`), the camera's colour filter block,
    ///   FOV clamped to [15, 70]; then m_bResetStatics = 0 and near clip 0.05.
    #[hook(addr = 0x50EB70, conv = thiscall, name = "CCam::Process_1rstPersonPedOnPC", expect = "A0 E0 FF B6 00", this = "CCam")]
    pub fn process_1rst_person_ped_on_pc(self, _target: GPtr<u8>, orientation: u32, _sv: u32, _svw: u32) {
        let mut fr = [0u32; 0x1C];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        wr::<u32>(b, 0x68, orientation);
        let mut fpu = Fpu::new();
        let f = &mut fpu;
        let guard = GUARD.ptr();
        if guard.read() & 1 == 0 {
            guard.write(guard.read() | 1);
        }
        if (self.mode().read() as i16) != 0x27 {
            self.fov().write(K_70.get());
        }
        CAMERA_3E.set(0);
        let t = self.cam_target_entity().get();
        if rd::<u32>(t.ptr(), 0x18) == 0 {
            return;
        }
        if rd::<u8>(t.ptr(), 0x36) & 7 != 3 {
            finish(self.ptr());
            return;
        }
        copy3(b.byte_add(0x24), V3D_8_CCC54.ptr());
        let h = get_anim_hierarchy_from_skin_clump(t.rw_object().read());
        let tag = convert_ped_node_2_bone_tag_call(2);
        let idx = rp_hanim_id_get_index(h, tag as u32);
        let m = rp_hanim_hierarchy_get_matrix_array(h).byte_add((idx as isize) << 6);
        rw_v3d_transform_points(GPtr::<u8>::cast::<f32>(b.byte_add(0x24)), GPtr::<u8>::cast::<f32>(b.byte_add(0x24)), 1, m);
        wr::<u32>(b, 0x3C, 0);
        wr::<u32>(b, 0x40, 0);
        wr::<u32>(b, 0x44, 0);
        rw_matrix_scale(m, b.byte_add(0x3C), 1);
        if self.reset_statics().read() {
            let o = rd::<u32>(b, 0x68);
            let t = self.cam_target_entity().get();
            self.horizontal_angle().write(f32::from_bits(o));
            self.vertical_angle().write(0.0);
            self.initial_player_orientation().write(f32::from_bits(o));
            if rd::<u8>(t.ptr(), 0x36) & 7 == 3 {
                f.fld(rd(t.ptr(), 0x558));
                self.vertical_angle().write(0.0);
                f.fadd_m(K_HALF_PI.get());
                BYTE_B6_FFDC.set(0);
                UNKNOWN_B6FFD8.set(0);
                UNKNOWN_B6FFD4.set(0);
                self.horizontal_angle().write(f.fstp());
                f.fld(rd(t.ptr(), 0x558));
                self.collision_checks_on().write(true);
                f.fadd_m(K_HALF_PI.get());
                self.initial_player_orientation().write(f.fstp());
            }
            copy3(self.buffered_player_body_offset().ptr(), b.byte_add(0x24));
            V3D_B6_FFD0.set(0);
            copy3(V3D_B6_FFC4.ptr(), b.byte_add(0x24));
        }
        self.buffered_player_body_offset().y().write(f32::from_bits(rd::<u32>(b, 0x28)));
        let src = self.source();
        let (sx, sy);
        if CAMERA_3F.get() != 0 {
            let eye = self.buffered_player_body_offset();
            let lerp = |f: &mut Fpu, o_b: isize, o_e: isize| {
                f.fld(K_1.get());
                f.fsub_m(d(HEAD_LERP));
                f.fmul_m(rd(b, o_b));
                f.fld(d(HEAD_LERP));
                f.fmul_m(rd(eye.ptr(), o_e));
                f.faddp(1);
                wr::<f32>(eye.ptr(), o_e, f.fstp());
            };
            lerp(f, 0x24, 0);
            lerp(f, 0x2C, 8);
            let e = self.cam_target_entity().get();
            if e.matrix().get().is_null() {
                allocate_matrix(e.ptr().into());
                simple_transform_update_matrix(e.placement().into(), e.matrix().get().into());
            }
            let r = matrix_mul_vec(b.byte_add(0x48), e.matrix().get().into(), eye.into());
            sx = rd::<u32>(r, 0);
            wr::<u32>(b, 0x24, sx);
            sy = rd::<u32>(r, 4);
            wr::<u32>(b, 0x28, sy);
            wr::<u32>(b, 0x2C, rd::<u32>(r, 8));
        } else {
            f.fld(rd(b, 0x24));
            let e = self.cam_target_entity().get();
            f.fsub_m(d(S_HEAD));
            wr::<f32>(b, 0x30, f.fstp());
            f.fld(rd(b, 0x28));
            f.fsub_m(d(S_HEAD + 4));
            wr::<f32>(b, 0x34, f.fstp());
            if e.matrix().get().is_null() {
                allocate_matrix(e.ptr().into());
                simple_transform_update_matrix(e.placement().into(), e.matrix().get().into());
            }
            copy3(b.byte_add(0x18), e.matrix().get().forward().ptr());
            wr::<u32>(b, 0x20, 0);
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(b.byte_add(0x18)));
            f.fld(rd(b, 0x30));
            f.fmul_m(rd(b, 0x30));
            let t = self.cam_target_entity().get();
            f.fld(rd(b, 0x34));
            let m = t.matrix().get();
            f.fmul_m(rd(b, 0x34));
            f.faddp(1);
            f.fsqrt();
            f.fld(rd(b, 0x18));
            f.fmul_st(1);
            f.fld(rd(b, 0x1C));
            f.fmul_st(2);
            wr::<f32>(b, 0x34, f.fstp());
            f.fxch(1);
            f.fmul_m(rd(b, 0x20));
            wr::<f32>(b, 0x38, f.fstp());
            f.fmul_m(K_1_23.get());
            f.fld(rd(b, 0x34));
            f.fmul_m(K_1_23.get());
            f.fld(rd(b, 0x38));
            f.fmul_m(K_1_23.get());
            wr::<f32>(b, 0x50, f.fstp());
            let pos = if m.is_null() {
                t.placement().ptr()
            } else {
                m.pos().ptr()
            };
            f.fxch(1);
            f.fadd_m(rd(pos, 0));
            wr::<f32>(b, 0x30, f.fstp());
            sx = rd::<u32>(b, 0x30);
            f.fadd_m(rd(pos, 4));
            wr::<f32>(b, 0x34, f.fstp());
            f.fld(rd(b, 0x50));
            sy = rd::<u32>(b, 0x34);
            f.fadd_m(rd(pos, 8));
            wr::<u32>(b, 0x24, sx);
            wr::<u32>(b, 0x28, sy);
            wr::<f32>(b, 0x38, f.fstp());
            f.fld(rd(b, 0x38));
            wr::<u32>(b, 0x2C, rd::<u32>(b, 0x38));
            f.fadd_m(K_0_59.get());
            wr::<f32>(b, 0x2C, f.fstp());
        }
        // 0x50EE8E
        src.x().write(f32::from_bits(sx));
        src.y().write(f32::from_bits(sy));
        src.z().write(f32::from_bits(rd::<u32>(b, 0x2C)));
        ped_get_bone_position(self.cam_target_entity().get().ptr(), b.byte_add(0x54), 3, 1);
        look(self.ptr(), b, f);
        attached_clamp(self.ptr(), b, f);
        output(self.ptr(), b, f);
    }
}

/// 0x50EEB6: the mouse or the first-person look sticks (as `Process_Rocket`), `ClipBeta`, alpha clamp.
fn look(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let _ = get_pad(0);
    wr::<u32>(b, 0x18, g::<u32>(MOUSE_X).read());
    f.fld(rd(b, 0x18));
    f.fcomp_m(K_0.get());
    wr::<u32>(b, 0x1C, g::<u32>(MOUSE_Y).read());
    let mouse = f.jp(0x44) || {
        f.fld(rd(b, 0x1C));
        f.fcomp_m(K_0.get());
        f.jp(0x44)
    };
    if mouse {
        f.fld(rd(b, 0x18));
        f.fmul_m(K_M3.get());
        f.fld(rd(b, 0x1C));
        f.fmul_m(K_4.get());
        wr::<f32>(b, 0x68, f.fstp());
        f.fld(rd(this, 0xB4));
        f.fmul_m(K_0_0125.get());
        wr::<f32>(b, 0x10, f.fst());
        f.fmul_m(d(MOUSE_ACCEL_HORZNTL.ptr().addr()));
        f.fmulp(1);
        f.fld(rd(b, 0x10));
        f.fmul_m(d(MOUSE_ACCEL_VERTICAL.ptr().addr()));
        f.fmul_m(rd(b, 0x68));
    } else {
        let lr = i32::from(pad_540e80(get_pad(0))).wrapping_neg();
        wr::<i32>(b, 0x68, lr);
        f.fild(rd(b, 0x68));
        wr::<f32>(b, 0x14, f.fstp());
        let ud = i32::from(pad_540f80(get_pad(0)));
        wr::<i32>(b, 0x68, ud);
        wr::<u32>(b, 0x18, K_1.get().to_bits());
        f.fild(rd(b, 0x68));
        wr::<f32>(b, 0x68, f.fstp());
        f.fld(K_1.get());
        f.fld(rd(b, 0x14));
        f.fcomp_m(K_0.get());
        if !f.jp(0x5) {
            f.fstp_st(0);
            f.fld(K_M1.get());
        }
        f.fld(rd(b, 0x68));
        f.fcomp_m(K_0.get());
        if !f.jp(0x5) {
            wr::<u32>(b, 0x18, K_M1.get().to_bits());
        }
        f.fld(rd(this, 0xB4));
        f.fmul_m(K_0_0125.get());
        wr::<f32>(b, 0x10, f.fstp());
        f.fld(rd(b, 0x14));
        f.fmul_m(rd(b, 0x14));
        f.fmul_m(K_0_0001.get());
        f.fld(rd(b, 0x10));
        f.fmul_m(K_LR_SCALE.get());
        f.fmulp(1);
        f.fmulp(1);
        f.fmul_m(d(TIME_STEP));
        f.fld(rd(b, 0x68));
        f.fmul_m(rd(b, 0x68));
        f.fmul_m(K_UD_SCALE.get());
        f.fld(rd(b, 0x10));
        f.fmul_m(K_1_14.get());
        f.fmulp(1);
        f.fmul_m(rd(b, 0x18));
        f.fmul_m(d(TIME_STEP));
    }
    f.fxch(1);
    f.fadd_m(rd(this, 0xBC));
    cam.horizontal_angle().write(f.fstp());
    f.fadd_m(rd(this, 0xAC));
    cam.vertical_angle().write(f.fstp());
    Cam::from(this).clip_beta();
    f.fld(rd(this, 0xAC));
    f.fcomp_m(K_ALPHA_MAX.get());
    if !f.jne(0x41) {
        cam.vertical_angle().bits().write(K_ALPHA_MAX.get().to_bits());
    } else {
        f.fld(rd(this, 0xAC));
        f.fcomp_m(K_ALPHA_MIN.get());
        if !f.jp(0x5) {
            cam.vertical_angle().bits().write(K_ALPHA_MIN.get().to_bits());
        }
    }
}

/// 0x50F06F: a player attached to something (+0xFC) keeps beta within +0x77C of the attachment's
/// heading turned by the +0x778 quadrant (0: +pi/2, 1: +pi, 2: -pi/2, 3: +0; else `B+0x68`).
fn attached_clamp(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    if ped_is_player(GPtr::<u8>::from(cam.cam_target_entity().read())) == 0 {
        return;
    }
    let ped = GPtr::<u8>::from(cam.cam_target_entity().read());
    if rd::<GPtr<u8>>(ped, 0xFC).is_null() {
        return;
    }
    let q = rd::<u16>(ped, 0x778);
    if q <= 3 {
        push_st0(f, placeable_get_heading(rd::<GPtr<u8>>(ped, 0xFC)));
        match q {
            0 => f.fadd_m(K_HALF_PI.get()),
            1 => f.fadd_m(K_PI.get()),
            2 => f.fsub_m(K_HALF_PI.get()),
            _ => {}
        }
    } else {
        f.fld(rd(b, 0x68));
    }
    f.fld(rd(this, 0xBC));
    f.fsub_st(1);
    f.fcom_m(K_PI.get());
    if !f.jne(0x41) {
        f.fsub_m(K_2PI.get());
    } else {
        f.fcom_m(K_MPI.get());
        if !f.jp(0x5) {
            f.fadd_m(K_2PI.get());
        }
    }
    f.fcom_m(rd(ped, 0x77C));
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fld(rd(ped, 0x77C));
    } else {
        f.fld(rd(ped, 0x77C));
        f.fchs();
        wr::<f32>(b, 0x68, f.fstp());
        f.fcom_m(rd(b, 0x68));
        if !f.jp(0x5) {
            f.fstp_st(0);
            f.fld(rd(b, 0x68));
        }
    }
    f.fadd_st(1);
    cam.horizontal_angle().write(f.fstp());
    f.fstp_st(0);
}

/// 0x50F15F to the end.
fn output(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let src = this.byte_add(0x19C);
    let front = this.byte_add(0x190);
    f.fld(rd(this, 0xAC));
    fcos(f);
    f.fld(rd(this, 0xBC));
    fcos(f);
    f.fmul_st(1);
    f.fld(rd(this, 0xBC));
    fsin(f);
    f.fmul_st(2);
    wr::<f32>(b, 0x34, f.fstp());
    f.fld(rd(this, 0xAC));
    fsin(f);
    wr::<f32>(b, 0x38, f.fstp());
    f.fmul_m(K_3.get());
    f.fstp_st(1);
    f.fld(rd(b, 0x34));
    f.fmul_m(K_3.get());
    f.fld(rd(b, 0x38));
    f.fmul_m(K_3.get());
    wr::<f32>(b, 0x50, f.fstp());
    f.fxch(1);
    f.fadd_m(rd(src, 0));
    wr::<f32>(b, 0x30, f.fstp());
    f.fadd_m(rd(src, 4));
    f.fld(rd(b, 0x50));
    f.fadd_m(rd(src, 8));
    f.fld(rd(b, 0x30));
    f.fsub_m(rd(src, 0));
    wr::<f32>(b, 0x30, f.fstp());
    f.fxch(1);
    f.fsub_m(rd(src, 4));
    wr::<f32>(b, 0x34, f.fstp());
    f.fsub_m(rd(src, 8));
    Vector::from(front).x().bits().write(rd::<u32>(b, 0x30));
    Vector::from(front).y().bits().write(rd::<u32>(b, 0x34));
    wr::<f32>(b, 0x38, f.fstp());
    Vector::from(front).z().bits().write(rd::<u32>(b, 0x38));
    vector_normalise(front.cast::<[f32;3]>());
    f.fld(rd(front, 0));
    f.fmul_m(K_0_4.get());
    f.fld(rd(front, 4));
    f.fmul_m(K_0_4.get());
    f.fld(rd(front, 8));
    f.fmul_m(K_0_4.get());
    wr::<f32>(b, 0x50, f.fstp());
    f.fxch(1);
    f.fadd_m(rd(src, 0));
    Vector::from(src).x().write(f.fstp());
    f.fadd_m(rd(src, 4));
    Vector::from(src).y().write(f.fstp());
    f.fld(rd(b, 0x50));
    f.fadd_m(rd(src, 8));
    Vector::from(src).z().write(f.fstp());
    CAMERA_ALPHA_COPY.set(cam.vertical_angle().bits().read());
    Cam::from(this).get_vectors_ready_for_rw();
    f.fld(rd(front, 0));
    f.fchs();
    f.fld(rd(this, 0x194));
    fpatan(f);
    let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
    wr::<f32>(b, 0x68, f.fst());
    wr::<f32>(te, 0x558, f.fstp());
    let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
    f.fld(rd(b, 0x68));
    wr::<f32>(te, 0x55C, f.fstp());
    let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
    let m = rd::<GPtr<u8>>(te, 0x14);
    if !m.is_null() {
        matrix_set_rotate_z_only(m, f32::from_bits(rd::<u32>(b, 0x68)));
    } else {
        wr::<u32>(te, 0x10, rd::<u32>(b, 0x68));
    }
    let te = g::<GPtr<u8>>(CAMERA_TARGET).read();
    let rw = rd::<GPtr<u8>>(te, 0x18);
    if !rw.is_null() {
        let rwm = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let m = rd::<GPtr<u8>>(te, 0x14);
        if !m.is_null() {
            matrix_update_rw_matrix(m, rwm);
        } else {
            simple_transform_update_rw_matrix(te.byte_add(4), rwm);
        }
    }
    if cam.mode().read() as i16 == 0x27 {
        photo_zoom(this, f);
    }
    finish(this);
}

/// 0x50F2C2: the photo camera's zoom and colour filter, FOV clamped to [15, 70].
fn photo_zoom(this: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    if pad_sniper_zoom_out(get_pad(0)) != 0 || pad_sniper_zoom_in(get_pad(0)) != 0 {
        let step = |f: &mut Fpu| {
            f.fld(d(TIME_STEP));
            f.fmul_m(K_255.get());
            f.fadd_m(K_10000.get());
        };
        if pad_sniper_zoom_out(get_pad(0)) != 0 {
            step(f);
            f.fmul_m(rd(this, 0xB4));
            f.fmul_m(K_0_0001.get());
            cam.fov().write(f.fstp());
        } else if pad_sniper_zoom_in(get_pad(0)) != 0 {
            step(f);
            f.fmul_m(K_0_0001.get());
            f.fdivr_m(rd(this, 0xB4));
            cam.fov().write(f.fstp());
        }
    }
    UW_R.ptr().cast::<u32>().write(0xB4);
    UW_B.ptr().cast::<u32>().write(0xB4);
    UW_G.ptr().cast::<u32>().write(0xFF);
    CAMERA_BLUR_TYPE.set(1);
    UW_A.set(0x78);
    f.fld(rd(this, 0xB4));
    f.fcomp_m(K_70.get());
    if !f.jne(0x41) {
        cam.fov().bits().write(K_70.get().to_bits());
    }
    f.fld(rd(this, 0xB4));
    f.fcomp_m(K_15.get());
    if !f.jp(0x5) {
        cam.fov().bits().write(K_15.get().to_bits());
    }
}

/// 0x50F3BD: `m_bResetStatics = 0`, near clip 0.05.
fn finish(this: GPtr<u8>) {
    let cam = Cam::from(this);
    cam.reset_statics().write_raw(0);
    set_near_clip_raw(SCENE_CAMERA.get(), f32::from_bits(0x3D4C_CCCD));
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_1RST_PERSON_PED_ON_PC];

/// Globals of this module (none: the statics are accessed by address).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
