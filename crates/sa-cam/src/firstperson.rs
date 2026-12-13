//! PORT-CAM-3 (helper A): `CCam::Process_1stPerson` (0x517EA0), the in-vehicle first-person ("bumper")
//! camera. Ported from the 1.0 US bytes (gta-reversed reverses it; its semantics are a reading aid, the
//! bytes win). Same technique as [`crate::followped`]: a frame array at the original's `B`-relative
//! offsets (B = ESP after `push ebx`; the orientation argument slot `B+0x70` holds the matrix pointer
//! later) and the [`Fpu`] machine.

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::camcol::{allocate_matrix, simple_transform_update_matrix, vector_sub};
use crate::cammodes::{get_water_level, multiply_3x3, ped_get_bone_position};
use crate::camproc::{cross_product, get_pad, vec_add, vec_mul_s, vector_normalise};
use crate::common::{Fpu, ftol32, g, rd, the_camera, wr};
use crate::followped::{copy3, d, entity_pos, vector_add_assign};
use crate::views::Cam;
use sa_core::view::View;
use crate::data::{GROUND_FAULT_PROTECTION, LAST_WHEELIE_TIME, UNKNOWN_8CCD0C, WHEEL_TIMER};
use sa_core::timer::TIME_MS;

pub use sa_world::bindings::bike_calculate_lean_matrix;
pub use sa_world::bindings::vehicle_is_upside_down;
pub use sa_core::bindings::world_get_is_line_of_sight_clear as get_is_line_of_sight_clear;
pub use sa_world::bindings::vec_mul_assign as vector_scale_assign;
use sa_core::views::Entity;
use sa_core::views::Vector;
use crate::data::UW_ALPHA;
use crate::data::UW_COLOUR_CAP;
use sa_world::globals::FIRST_PERSON_RUN;
use crate::data::WATER_G;
use crate::data::WATER_B;

const WHEEL_INTERVAL: usize = 0x8CCD10;
const TIME_STEP: usize = 0xB7CB5C;
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
/// `CTimeCycle::m_CurrentColours` water red / green / blue and the under-water blur tweaks (cap 10.0,
/// alpha 20).
const WATER_R: usize = 0xB7C508;

const K_0: Global<f32> = sa_core::rdata::ZERO;
const K_0_5: Global<f32> = sa_core::rdata::HALF;
const K_0_03: Global<f32> = sa_core::rdata::THREE_HUNDREDTHS;
const K_0_3: Global<f32> = sa_core::rdata::THREE_TENTHS;
const K_2P32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;
const K_0_08: Global<f32> = sa_core::rdata::TWO_TWENTY_FIFTHS;
const K_0_62: Global<f32> = crate::data::ZERO_POINT_SIX_TWO;
#[hook]
impl Cam {
    /// thiscall, `ret 0x10`. Order of calls, re-reads and x87 operations as in the bytes:
    /// - FOV 70, 0xB6EC20 = 1; no RwObject on the target: return at once (m_bResetStatics kept);
    /// - reset: beta = beta2 (+0xA8) = orientation, alpha 0 (a ped target: both betas = heading + pi/2),
    ///   0xB7004C = 0xB6F18C = 0; a ped target then returns (clearing m_bResetStatics);
    /// - the wheel camera every 3 s (`(float)(u32)now - last >= 3000`, or a bike with the 0x614 flag / a
    ///   running timer) when the pad's +0xA and +0xE are 0: `Process_WheelCam` true returns (timer 50 when
    ///   the flag is set, else `timer -= ts` and the flag set; m_bResetStatics kept), false resets both;
    /// - source = `Multiply3x3(matrix, (0, seat.y + 0.08, seat.z + 0.62)) + pos` (FOV 60; bikes use the
    ///   lean matrix +0x5CC, boats raise z by 0.5, a bike with a driver uses the driver's bone 4 + ts *
    ///   moveSpeed + 0.15 unless the line from there to `source + (front x up)` is blocked);
    /// - the upside-down rise (+-0.03 per frame, 0 .. 0.5) added to z; front / up from the matrix,
    ///   re-orthonormalised (`up = normalise(normalise(front x up) x front)`);
    /// - under water (level - 0.3 above the source): `SetMotionBlur` with the water colour scaled to at
    ///   most length 10 (`_ftol2` each), alpha [0x8CC7A4], type 2.
    #[hook(addr = 0x517EA0, conv = thiscall, name = "CCam::Process_1stPerson", expect = "83 EC 5C 55 56 8B F1", this = "CCam")]
    pub fn process_1st_person(self, target: GPtr<u8>, orientation: u32, speed_var: u32, speed_var_wanted: u32) {
        let mut fr = [0u32; 0x1F];
        let b = GPtr::<u32>::from_raw(fr.as_mut_ptr()).cast::<u8>();
        let mut fpu = Fpu::new();
        let f = &mut fpu;
        FIRST_PERSON_RUN.set(1);
        let t = self.cam_target_entity().get();
        self.fov().write(f32::from_bits(0x428C_0000));
        if rd::<u32>(t.ptr(), 0x18) == 0 {
            return;
        }
        if self.reset_statics().read() {
            self.horizontal_angle().write(f32::from_bits(orientation));
            self.vertical_angle().write(0.0);
            self.initial_player_orientation().write(f32::from_bits(orientation));
            if rd::<u8>(t.ptr(), 0x36) & 7 == 3 {
                f.fld(rd(t.ptr(), 0x558));
                self.vertical_angle().write(0.0);
                f.fadd_m(K_HALF_PI.get());
                self.horizontal_angle().write(f.fstp());
                f.fld(rd(t.ptr(), 0x558));
                f.fadd_m(K_HALF_PI.get());
                self.initial_player_orientation().write(f.fstp());
            }
            GROUND_FAULT_PROTECTION.set(0);
            WHEEL_TIMER.set(0);
        }
        let veh = self.cam_target_entity().get();
        if rd::<u8>(veh.ptr(), 0x36) & 7 == 3 {
            self.reset_statics().write(false);
            return;
        }
        // 0x517F49: the wheel camera
        let now = TIME_MS.get();
        f.fild(now as i32);
        if (now as i32) < 0 {
            f.fadd_m(K_2P32.get());
        }
        wr::<f32>(b, 0xC, f.fstp());
        f.fld(d(LAST_WHEELIE_TIME.ptr().addr()));
        f.fcomp_m(rd(b, 0xC));
        if !f.jne(0x41) {
            LAST_WHEELIE_TIME.set(0);
        }
        f.fld(rd(b, 0xC));
        f.fsub_m(d(LAST_WHEELIE_TIME.ptr().addr()));
        wr::<f32>(b, 0x10, f.fst());
        f.fcomp_m(d(WHEEL_INTERVAL));
        let try_wheel = !f.jp(0x5) || {
            rd::<i32>(veh.ptr(), 0x590) == 9
                && (rd::<u8>(veh.ptr(), 0x614) & 0x80 != 0 || {
                    f.fld(d(WHEEL_TIMER.addr() as usize));
                    f.fcomp_m(K_0.get());
                    !f.jne(0x41)
                })
                && {
                    f.fld(rd(b, 0x10));
                    f.fcomp_m(d(WHEEL_INTERVAL));
                    if !f.jne(0x1) {
                        LAST_WHEELIE_TIME.set(rd::<u32>(b, 0xC));
                    }
                    true
                }
        };
        if try_wheel && rd::<i16>(get_pad(0), 0xA) == 0 && rd::<i16>(get_pad(0), 0xE) == 0 {
            if self.process_wheel_cam(target, orientation, speed_var, speed_var_wanted) != 0 {
                let v = self.cam_target_entity().get();
                if rd::<u8>(v.ptr(), 0x614) & 0x80 != 0 {
                    WHEEL_TIMER.set(0x4248_0000);
                    return;
                }
                f.fld(d(WHEEL_TIMER.addr() as usize));
                f.fsub_m(d(TIME_STEP));
                WHEEL_TIMER.ptr().cast::<f32>().write(f.fstp());
                let v = self.cam_target_entity().get();
                wr::<u8>(v.ptr(), 0x614, rd::<u8>(v.ptr(), 0x614) | 0x80);
                return;
            }
            WHEEL_TIMER.set(0);
            let v = self.cam_target_entity().get();
            let fl = rd::<u8>(v.ptr(), 0x614) & 0x7F;
            LAST_WHEELIE_TIME.set(0);
            wr::<u8>(v.ptr(), 0x614, fl);
        }
        main_part(self.ptr(), b, f);
    }
}

/// 0x51809F (after `push edi`: `[esp+X]` = `B+X-4`): source, front / up, the under-water blur.
fn main_part(this: GPtr<u8>, b: GPtr<u8>, f: &mut Fpu) {
    let cam = Cam::from(this);
    let v = GPtr::<u8>::from(cam.cam_target_entity().read());
    if GPtr::<u8>::from(Entity::from(v).matrix().read()).is_null() {
        allocate_matrix(v.into());
        simple_transform_update_matrix(v.byte_add(4), GPtr::<u8>::from(Entity::from(v).matrix().read()));
    }
    let mut veh = GPtr::<u8>::from(cam.cam_target_entity().read());
    let mut m = GPtr::<u8>::from(Entity::from(v).matrix().read());
    wr(b, 0x70, m);
    if rd::<i32>(veh, 0x590) == 9 {
        bike_calculate_lean_matrix(veh);
        veh = GPtr::<u8>::from(cam.cam_target_entity().read());
        m = veh.byte_add(0x5CC);
        wr(b, 0x70, m);
    }
    let mi = g::<GPtr<u8>>(MODEL_INFO_PTRS + 4 * Entity::from(veh).model_index().read() as i16 as isize as usize).read();
    let seat = if rd::<i32>(mi, 0x3C) == 5 {
        rd::<GPtr<u8>>(mi, 0x5C)
    } else {
        rd::<GPtr<u8>>(mi, 0x5C).byte_add(0x30)
    };
    wr::<u32>(b, 0x14, rd::<u32>(seat, 0));
    wr::<u32>(b, 0x18, rd::<u32>(seat, 4));
    f.fld(rd(b, 0x18));
    let sz = rd::<u32>(seat, 8);
    f.fadd_m(K_0_08.get());
    wr::<u32>(b, 0x1C, sz);
    wr::<f32>(b, 0x18, f.fstp());
    f.fld(rd(b, 0x1C));
    f.fadd_m(K_0_62.get());
    wr::<u32>(b, 0x14, 0);
    wr::<f32>(b, 0x1C, f.fstp());
    cam.fov().write(60.0);
    let r = multiply_3x3(b.byte_add(0x50), m, b.byte_add(0x14));
    let src = this.byte_add(0x19C);
    copy3(src, r);
    let pos = entity_pos(GPtr::<u8>::from(cam.cam_target_entity().read()));
    f.fld(rd(src, 0));
    f.fadd_m(rd(pos, 0));
    Vector::from(src).x().write(f.fstp());
    f.fld(rd(pos, 4));
    f.fadd_m(rd(src, 4));
    Vector::from(src).y().write(f.fstp());
    f.fld(rd(pos, 8));
    f.fadd_m(rd(src, 8));
    Vector::from(src).z().write(f.fstp());
    let veh = GPtr::<u8>::from(cam.cam_target_entity().read());
    let kind = rd::<i32>(veh, 0x590);
    if kind == 5 {
        f.fld(rd(this, 0x1A4));
        f.fadd_m(K_0_5.get());
        cam.source().z().write(f.fstp());
    } else if kind == 9 && !rd::<GPtr<u8>>(veh, 0x460).is_null() {
        bike_driver_eye(Cam::from(this), b, veh, f);
    }
    // 0x5182E8: the upside-down rise
    let up_down = vehicle_is_upside_down(GPtr::<u8>::from(cam.cam_target_entity().read()));
    f.fld(d(GROUND_FAULT_PROTECTION.ptr().addr()));
    if up_down != 0 {
        f.fcomp_m(K_0_5.get());
        if !f.jp(0x5) {
            f.fld(d(GROUND_FAULT_PROTECTION.ptr().addr()));
            f.fadd_m(K_0_03.get());
            GROUND_FAULT_PROTECTION.ptr().cast::<f32>().write(f.fstp());
        } else {
            GROUND_FAULT_PROTECTION.set(0x3F00_0000);
        }
    } else {
        f.fcomp_m(K_0.get());
        if !f.jp(0x5) {
            f.fld(d(GROUND_FAULT_PROTECTION.ptr().addr()));
            f.fsub_m(K_0_03.get());
            GROUND_FAULT_PROTECTION.ptr().cast::<f32>().write(f.fstp());
        } else {
            GROUND_FAULT_PROTECTION.set(0);
        }
    }
    f.fld(d(GROUND_FAULT_PROTECTION.ptr().addr()));
    f.fadd_m(rd(this, 0x1A4));
    cam.source().z().write(f.fstp());
    let m = rd::<GPtr<u8>>(b, 0x70);
    let front = this.byte_add(0x190);
    let up = this.byte_add(0x1B4);
    copy3(front, m.byte_add(0x10));
    vector_normalise(front.cast::<[f32;3]>());
    copy3(up, rd::<GPtr<u8>>(b, 0x70).byte_add(0x20));
    vector_normalise(up.cast::<[f32;3]>());
    let r = cross_product(b.byte_add(0x5C), front, up);
    copy3(b.byte_add(0x2C), r);
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(b.byte_add(0x2C)));
    let r = cross_product(b.byte_add(0x5C), b.byte_add(0x2C), front);
    copy3(up, r);
    vector_normalise(up.cast::<[f32;3]>());
    // 0x518404: under water
    wr::<u32>(b, 0x10, 0);
    let wl = get_water_level(
        f32::from_bits(Vector::from(src).x().bits().read()),
        f32::from_bits(Vector::from(src).y().bits().read()),
        f32::from_bits(Vector::from(src).z().bits().read()),
        b.byte_add(0x10),
        1,
        GPtr::NULL,
    );
    if wl != 0 {
        f.fld(rd(b, 0x10));
        f.fsub_m(K_0_3.get());
        f.fcomp_m(rd(this, 0x1A4));
        if !f.jne(0x41) {
            under_water_blur(f);
        }
    }
    cam.reset_statics().write_raw(0);
}

/// 0x5181D5: a bike with a driver: the eye at the driver's bone 4 moved by `ts * moveSpeed`, + 0.15 in z;
/// when the line from `source + (front x up) * [0x8CCD0C]` back to `source - ...` is blocked, the source
/// becomes the vehicle position with that eye height + 0.62.
fn bike_driver_eye(this: Cam, b: GPtr<u8>, veh: GPtr<u8>, f: &mut Fpu) {
    let src = this.source();
    wr::<u32>(b, 0x20, 0);
    wr::<u32>(b, 0x24, 0);
    wr::<u32>(b, 0x28, 0);
    ped_get_bone_position(rd::<GPtr<u8>>(veh, 0x460), b.byte_add(0x20), 4, 1);
    let ts = g::<u32>(TIME_STEP).read();
    let mv = this.cam_target_entity().get().ptr().byte_add(0x44);
    let r = vec_mul_s(b.byte_add(0x58), mv, f32::from_bits(ts));
    vector_add_assign(b.byte_add(0x20), r);
    f.fld(rd(b, 0x28));
    f.fadd_m(d(0x8CC7B4));
    this.source().z().write(f.fstp());
    cross_product(b.byte_add(0x38), this.front().into(), this.up().into());
    vector_scale_assign(b.byte_add(0x38), f32::from_bits(UNKNOWN_8CCD0C.get()));
    vec_add(b.byte_add(0x50), src.ptr(), b.byte_add(0x38));
    vector_sub(b.byte_add(0x44), src.ptr(), b.byte_add(0x38));
    if get_is_line_of_sight_clear(b.byte_add(0x50), b.byte_add(0x44), 1, 0, 0, 0, 0, 0, 0) != 0 {
        return;
    }
    let pos = entity_pos(this.cam_target_entity().get().ptr());
    f.fld(rd(b, 0x28));
    copy3(src.ptr(), pos);
    f.fadd_m(d(0x8CC7B4));
    f.fadd_m(K_0_62.get());
    this.source().z().write(f.fstp());
}

/// 0x518452: `SetMotionBlur(r, g, b, alpha, 2)` from the water colour, scaled by `10 / |c|` when
/// `|c| > 10` (`fld b; fmul st, st(1)`, `fld g; fmul st, st(1)`, `fmul r` on the scale), each `_ftol2`.
fn under_water_blur(f: &mut Fpu) {
    f.fld(d(WATER_B.ptr().addr()));
    f.fmul_m(d(WATER_B.ptr().addr()));
    f.fld(d(WATER_G.ptr().addr()));
    f.fmul_m(d(WATER_G.ptr().addr()));
    f.faddp(1);
    f.fld(d(WATER_R));
    f.fmul_m(d(WATER_R));
    f.faddp(1);
    f.fsqrt();
    f.fcom_m(d(UW_COLOUR_CAP.ptr().addr()));
    let alpha = UW_ALPHA.ptr().cast::<i32>().read();
    let (bi, gi, ri);
    if !f.jne(0x41) {
        f.fdivr_m(d(UW_COLOUR_CAP.ptr().addr()));
        f.fld(d(WATER_B.ptr().addr()));
        f.fmul_st(1);
        bi = ftol32(f.pop());
        f.fld(d(WATER_G.ptr().addr()));
        f.fmul_st(1);
        gi = ftol32(f.pop());
        f.fmul_m(d(WATER_R));
        ri = ftol32(f.pop());
    } else {
        f.fstp_st(0);
        f.fld(d(WATER_B.ptr().addr()));
        bi = ftol32(f.pop());
        f.fld(d(WATER_G.ptr().addr()));
        gi = ftol32(f.pop());
        f.fld(d(WATER_R));
        ri = ftol32(f.pop());
    }
    the_camera().set_motion_blur((ri as u32) as i32, (gi as u32) as i32, (bi as u32) as i32, (alpha as u32) as i32, 2);
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CAM_PROCESS_1ST_PERSON];

/// Globals of this module (none: the statics are accessed by address).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
