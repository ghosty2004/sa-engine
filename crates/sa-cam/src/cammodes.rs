//! PORT-CAM-2: `CCam` mode processors (`this` = CCam 0x238 bytes): `ProcessPedsDeadBaby`,
//! `Process_SpecialFixedForSyphon`, `Process_AttachedCam`. Ported from the 1.0 US bytes; `docs/re/specs/CAM/CCam.md` as reading
//! aid (gta-reversed has only `NOTSA_UNREACHABLE()` stubs for them).

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use crate::data;
use sa_core::rdata;
use sa_core::mem::GPtr;
use sa_core::timer::{TIME_MS, TIME_STEP};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use sa_world::world::cworld::{IGNORE_ENTITY, PLAYER_IN_FOCUS};

use crate::common::{ftol32, g, jp, k, rd, the_camera, wr, x};
use sa_core::views::Matrix;
use sa_stream::views::ColModel;

sa_core::globals! {
    list GLOBALS;
    /// `ProcessPedsDeadBaby`'s start time `(float)(uint32)TimeInMilliseconds`, written on reset only
    pub static DEAD_BABY_START_TIME @ 0xB70054: f32 = 0.0;
    /// a u32 `ProcessPedsDeadBaby` zeroes on reset (never read there)
    pub static DEAD_BABY_B70050 @ 0xB70050: u32 = 0;
    /// `.data` tweak values of `ProcessPedsDeadBaby`: start height above the target (2.0)
    pub static DEAD_BABY_HEIGHT @ 0x8CC804: f32 = 2.0;
    /// rise per time step when the sphere test is clear (0.04)
    pub static DEAD_BABY_RISE @ 0x8CC808: f32 = 0.04;
    /// sideways swing scale (2.0)
    pub static DEAD_BABY_SWING @ 0x8CC80C: f32 = 2.0;
    /// swing period divisor in ms (600.0)
    pub static DEAD_BABY_PERIOD @ 0x8CC810: f32 = 600.0;
    /// look tilt along the right vector (-0.35)
    pub static DEAD_BABY_TILT @ 0x8CC814: f32 = -0.35;
}

/// `TheCamera.m_pTargetEntity` (+0x958), `m_nTimeLastChange` (+0x6C), `m_bMoveCamToAvoidGeom` (+0x2D).
const CAMERA_TARGET_ENTITY: usize = 0xB6F980;

/// 1.5 (0x858CE8), 0.2 (0x858CC4), 1000.0 (0x858C4C), 0.001 (0x858CDC), 2000.0 (0x8631F0), 0.0005
/// (0x859978), 2^32 (0x858C54); 0.3 (the pushed sphere radius).
const K_1_5: Global<f32> = sa_core::rdata::ONE_AND_A_HALF;
const K_0_2: Global<f32> = sa_core::rdata::ONE_FIFTH;
const K_1000: Global<f32> = sa_core::rdata::THOUSAND;
const K_0_001: Global<f32> = sa_core::rdata::ONE_THOUSANDTH;
const K_2000: Global<f32> = crate::data::TWO_THOUSAND;
const K_0_0005: Global<f32> = sa_core::rdata::ONE_OVER_2000;
const K_2P32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
const SPHERE_RADIUS: u32 = 0x3E99_999A;
pub use sa_core::bindings::cross_product;
pub use sa_core::bindings::get_weapon_info;
pub use sa_core::bindings::vector_normalise;
pub use sa_world::bindings::placeable_allocate_matrix as allocate_matrix;
pub use sa_stream::bindings::simple_transform_update_matrix;
pub use sa_world::bindings::entity_get_col_model as get_col_model;
pub use sa_world::bindings::multiply3x3 as multiply_3x3;
pub use sa_core::bindings::ped_get_bone_position;
pub use sa_world::bindings::ped_get_weapon_skill;
pub use sa_world::bindings::placeable_set_heading;
pub use sa_world::bindings::update_rw_matrix;
pub use sa_world::bindings::vector_sub;
pub use sa_world::bindings::world_test_sphere_against_world as test_sphere_against_world;
pub use sa_world::bindings::get_water_level;
pub use sa_world::bindings::get_water_level_no_waves;

/// A local 3-dword vector and its game pointer.
struct V3([u32; 3]);

impl V3 {
    fn p(&mut self) -> GPtr<u8> {
        GPtr::<u32>::from_raw(self.0.as_mut_ptr()).cast::<u8>()
    }
    fn f(&self, i: usize) -> f32 {
        f32::from_bits(self.0[i])
    }
}

use sa_core::field::copy3;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::{get_vehicle_appearance, placeable_get_matrix, process_line_of_sight, vector_mul_scalar, vector_scale};
use sa_world::collision::sphere_cast::ensure_matrix;
use sa_world::world::common::f32_of;

/// The inlined "right vector of the target": `R = cross(M(t)->forward, (0,0,1))` (the matrix allocated and
/// updated from the placement first when missing), `R.z = 0`, `R.Normalise()`.
fn target_right(r: &mut V3) {
    let t = g::<GPtr<u8>>(CAMERA_TARGET_ENTITY).read();
    let mut z_up = V3([0, 0, 0x3F80_0000]);
    let mut tmp = V3([0; 3]);
    if rd::<GPtr<u8>>(t, 0x14).is_null() {
        allocate_matrix(t.into());
        simple_transform_update_matrix(t.byte_add(4), rd::<GPtr<u8>>(t, 0x14));
    }
    let fwd = rd::<GPtr<u8>>(t, 0x14).byte_add(0x10);
    let o = cross_product(tmp.p(), fwd, z_up.p());
    copy3(r.p(), o);
    r.0[2] = 0;
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(r.p()));
}

/// `up = cross(R, front)` (into a stack temporary), then `up.Normalise()`.
fn up_from(this: GPtr<u8>, r: &mut V3) {
    let mut tmp = V3([0; 3]);
    let o = cross_product(tmp.p(), r.p(), this.byte_add(0x190));
    copy3(this.byte_add(0x1B4), o);
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(this.byte_add(0x1B4)));
}

/// `(float)(uint32)v` (`fild` + 2^32 when negative), stored as f32.
fn u32_to_f32(v: u32) -> f32 {
    let mut f = X87::from_i32(v as i32);
    if (v as i32) < 0 {
        f = f.fadd_m(K_2P32.get());
    }
    f.to_f32()
}

#[hook]
impl Cam {
    /// The camera over a dead player.
    /// - Target point TP: a ped target's bone 3 (`GetBonePosition(&TP, 3, true)`), a vehicle's position
    ///   with `z + colModel->bbox.max.z`; other types return at once.
    /// - Reset (+0xA): start time static = `(float)(u32)TimeMs`, `TheCamera.m_nTimeLastChange = TimeMs`,
    ///   the 0xB70050 static = 0; S = (TP.x, TP.y, 2.0 + TP.z); the water level (no waves) + 1.5 raises S.z
    ///   when greater; R = right of the target; front = normalised TP - S; up = normalised R x front; +0xA
    ///   = 0.
    /// - Otherwise S = source; S.z += TimeStep * 0.04 when a 0.3 sphere at S + (0,0,0.2) touches nothing;
    ///   with `dt = (float)(u32)(TimeMs - m_nTimeLastChange)` the swing point Q = TP + R*2 * sin(dt/600) *
    ///   min(1000, dt) * 0.001 (x on the stack, y through an f32) replaces S.xy when a 0.3 sphere 0.2 along
    ///   the normalised flat S->Q direction is clear; front = (0,0,-1) + R*-0.35 * (f32)(min(2000, dt) *
    ///   0.0005) * (f32)cos(dt/600), normalised; up = normalised R x front.
    /// - source = S; `TheCamera.AvoidTheGeometry(&S copy, &TP, &source, FOV)`; `m_bMoveCamToAvoidGeom` = 0.
    #[hook(addr = 0x519250, conv = thiscall, name = "CCam::ProcessPedsDeadBaby", expect = "83 EC 5C 53 55 56 57", this = "CCam")]
    pub fn process_peds_dead_baby(self) {
        let t = g::<GPtr<u8>>(CAMERA_TARGET_ENTITY).read();
        let mut tp = V3([0; 3]);
        match rd::<u8>(t, 0x36) & 7 {
            3 => ped_get_bone_position(t, tp.p(), 3, 1),
            2 => {
                let m = rd::<GPtr<u8>>(t, 0x14);
                let pos = if m.is_null() {
                    t.byte_add(4)
                } else {
                    m.byte_add(0x30)
                };
                copy3(tp.p(), pos);
                let cm = get_col_model(t);
                tp.0[2] = x(tp.f(2)).fadd_m(ColModel::from(cm).bound_box().max().z().read()).to_f32().to_bits();
            }
            _ => return,
        }
        let mut r = V3([0; 3]);
        // S = (sx, sy, sz): EBP, EBX and the local B+0x20
        let (mut sx, mut sy, mut sz);
        if self.reset_statics().read() {
            let now = TIME_MS.get();
            DEAD_BABY_START_TIME.set(u32_to_f32(now));
            sz = x(DEAD_BABY_HEIGHT.get()).fadd_m(tp.f(2)).to_f32().to_bits();
            sy = tp.0[1];
            sx = tp.0[0];
            CAMERA_TIME_LAST_CHANGE.set(now);
            DEAD_BABY_B70050.set(0);
            let mut wl: u32 = 0;
            let wlp = GPtr::<u32>::from_raw(&mut wl).cast::<u8>();
            if get_water_level_no_waves(f32::from_bits(sx).to_bits(), f32::from_bits(sy).to_bits(), f32::from_bits(sz).to_bits(), wlp.cast::<f32>(), GPtr::<u8>::cast::<f32>(GPtr::NULL), GPtr::<u8>::cast::<f32>(GPtr::NULL)) != 0 {
                let w = x(f32::from_bits(wlp.cast::<u32>().read())).fadd_m(K_1_5.get());
                if !w.fcom(x(f32::from_bits(sz))).test_any(0x41) {
                    sz = w.to_f32().to_bits();
                }
            }
            target_right(&mut r);
            let front = self.front();
            let d = [0, 1, 2].map(|i| x(tp.f(i)).fsub_m(f32::from_bits([sx, sy, sz][i])).to_f32());
            for (i, v) in d.iter().enumerate() {
                wr::<f32>(front.ptr(), i as isize * 4, *v);
            }
            vector_normalise(front.ptr().cast::<[f32;3]>());
            up_from(self.ptr(), &mut r);
            self.reset_statics().write(false);
        } else {
            let src = self.source();
            sx = src.x().read().to_bits();
            sy = src.y().read().to_bits();
            sz = src.z().read().to_bits();
            let target = g::<GPtr<u8>>(CAMERA_TARGET_ENTITY).read();
            // centre: x raw, y through fld/fstp, z + 0.2 stored as f32
            let cy = x(f32::from_bits(sy)).to_f32().to_bits();
            let cz = x(f32::from_bits(sz)).fadd_m(K_0_2.get()).to_f32().to_bits();
            if test_sphere_against_world(sa_math::vector::CVector::new(f32::from_bits(sx), f32::from_bits(cy), f32::from_bits(cz)), f32::from_bits(SPHERE_RADIUS), target.addr() as u32, 1, 1, 0, 1, 0, 1).is_null() {
                sz = x(TIME_STEP.get())
                    .fmul_m(DEAD_BABY_RISE.get())
                    .fadd_m(f32::from_bits(sz))
                    .to_f32()
                    .to_bits();
            }
            target_right(&mut r);
            let dt_i = TIME_MS
                .get()
                .wrapping_sub(CAMERA_TIME_LAST_CHANGE.get());
            let dt = u32_to_f32(dt_i);
            let m = if jp(x(K_1000.get()), x(dt), 0x05) {
                x(dt)
            } else {
                x(K_1000.get())
            };
            let s = x(dt).fdiv_m(DEAD_BABY_PERIOD.get()).fsin();
            let kk = s.fmul(m.fmul_m(K_0_001.get()));
            let rx2 = x(r.f(0)).fmul_m(DEAD_BABY_SWING.get());
            let ry2 = x(r.f(1)).fmul_m(DEAD_BABY_SWING.get()).to_f32();
            let rx2k = rx2.fmul(kk);
            let ry2k = x(ry2).fmul(kk).to_f32();
            let qx = rx2k.fadd_m(tp.f(0)).to_f32();
            let qy = x(ry2k).fadd_m(tp.f(1)).to_f32();
            let sz_copy = sz;
            let mut d = V3([
                x(qx).fsub_m(f32::from_bits(sx)).to_f32().to_bits(),
                x(qy).fsub_m(f32::from_bits(sy)).to_f32().to_bits(),
                0,
            ]);
            vector_normalise(GPtr::<u8>::cast::<[f32;3]>(d.p()));
            let dx2 = x(d.f(0)).fmul_m(K_0_2.get());
            let dy2 = x(d.f(1)).fmul_m(K_0_2.get());
            let dz2 = x(d.f(2)).fmul_m(K_0_2.get()).to_f32();
            let target = g::<GPtr<u8>>(CAMERA_TARGET_ENTITY).read();
            let cx = dx2.fadd_m(f32::from_bits(sx)).to_f32().to_bits();
            let cy = dy2.fadd_m(f32::from_bits(sy)).to_f32().to_bits();
            let cz = x(dz2).fadd_m(f32::from_bits(sz)).to_f32().to_bits();
            if test_sphere_against_world(sa_math::vector::CVector::new(f32::from_bits(cx), f32::from_bits(cy), f32::from_bits(cz)), f32::from_bits(SPHERE_RADIUS), target.addr() as u32, 1, 1, 0, 1, 0, 1).is_null() {
                sx = qx.to_bits();
                sy = qy.to_bits();
                sz = sz_copy;
            }
            let front = self.front();
            front.x().write(0.0);
            front.y().write(0.0);
            front.z().write(f32::from_bits(0xBF80_0000));
            let m2 = if jp(x(K_2000.get()), x(dt), 0x05) {
                x(dt)
            } else {
                x(K_2000.get())
            };
            let tilt = DEAD_BABY_TILT.get();
            let rx = x(r.f(0)).fmul_m(tilt);
            let ry = x(r.f(1)).fmul_m(tilt).to_f32();
            let rz = x(tilt).fmul_m(r.f(2)).to_f32();
            let w = m2.fmul_m(K_0_0005.get()).to_f32();
            let rxw = rx.fmul_m(w);
            let ryw = x(ry).fmul_m(w);
            let rzw = x(rz).fmul_m(w).to_f32();
            let c = x(dt).fdiv_m(DEAD_BABY_PERIOD.get()).fcos().to_f32();
            let fx = rxw.fmul_m(c).to_f32();
            let rywc = ryw.fmul_m(c);
            let rzwc = x(rzw).fmul_m(c);
            front.x().write(x(fx).fadd_m(front.x().read()).to_f32());
            front.y().write(rywc.fadd_m(front.y().read()).to_f32());
            front.z().write(rzwc.fadd_m(front.z().read()).to_f32());
            vector_normalise(front.ptr().cast::<[f32;3]>());
            up_from(self.ptr(), &mut r);
        }
        let src = self.source();
        src.x().write(f32::from_bits(sx));
        src.y().write(f32::from_bits(sy));
        src.z().write(f32::from_bits(sz));
        let mut l = V3([sx, sy, sz]);
        the_camera().avoid_the_geometry(l.p(), tp.p(), src.ptr(), self.fov().read().to_bits());
        CAMERA_MOVE_CAM_TO_AVOID_GEOM.set(0);
    }
}

use sa_world::world::common::entity_pos as pos_of;
use crate::views::Cam;
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{CAMERA_ATTACHED_ANGLE, CAMERA_LOOKING_AT_VECTOR, CAMERA_MOVE_CAM_TO_AVOID_GEOM, CAMERA_TIME_LAST_CHANGE, DO_RENDER_SHADOWS, LOOK_AT_ANGLE, MINUS_HALF, MINUS_ONE_FIFTH, MINUS_ZERO_POINT_EIGHT, MINUS_ZERO_POINT_THREE, ONE_FIFTH_8CC7E0, ONE_FIFTH_8CCC6C, UW_A, UW_ALPHA, UW_B, UW_COLOUR_CAP, UW_G, UW_R, WATER_B, WATER_G, ZERO_POINT_THREE_THREE};
use sa_core::rdata::{MINUS_ONE, ONE, THREE_TENTHS};

#[hook]
impl Cam {
    /// thiscall, `ret 0x10`; only `target` is read. - source = fixed-mode source (+0x160); +0x148 =
    /// `*target` with `z = zo + z` (`zo` = +0x38 loaded first, kept on the stack); front = `*target -
    /// source` (f32 per axis).
    /// - `TheCamera.AvoidTheGeometry(&copy of +0x160, &+0x148, &source, FOV)`.
    /// - `front.z = front.z + zo` (re-read); `GetVectorsReadyForRW()`; up += fixed-mode up offset (+0x16C;
    ///   x as `up + off`, y / z as `off + up`), normalised; `R = up x front`, normalised; `front = R x up`,
    ///   normalised; FOV = 70.0.
    /// - When the cam's target (+0x21C) is a ped aiming at an entity (+0x71C) with its current weapon's
    ///   info (`GetWeaponInfo(type, GetWeaponSkill())`, the skill's whole EAX passed on) not requiring a
    ///   duck it lacks (`flags >> 1 & 1` with ped flag 0x4000000 clear returns) and a fire type (+0) not 0:
    ///   with `d = pos(aimed) - pos(ped)` (`VectorSub`), `h = (f32)atan2(-d.x, d.y)` (FPATAN, sa-math's f64
    ///   model) becomes the ped's +0x55C and +0x558, `SetHeading(h)`, `UpdateRwMatrix()`. The original
    ///   stores `h` in its own `target` argument slot first (the caller does not read it back).
    #[hook(addr = 0x517500, conv = thiscall, name = "CCam::Process_SpecialFixedForSyphon", expect = "83 EC 18 53 55 56", this = "CCam")]
    pub fn process_special_fixed_for_syphon(self, target: GPtr<u8>, _a: f32, _b: f32, _c: f32) {
        let zo = x(self.syphon_mode_target_z_off_set().read());
        let fixed = self.cam_fixed_mode_source();
        let src = self.source();
        copy3(src.into(), fixed.into());
        let fudge = self.target_coors_for_fudge_inter();
        copy3(fudge.ptr(), target);
        fudge.z().write(zo.fadd_m(fudge.z().read()).to_f32());
        let front = self.front();
        let d = [0, 4, 8].map(|o| x(rd::<f32>(target, o)).fsub_m(rd::<f32>(src.ptr(), o)).to_f32());
        for (i, v) in d.iter().enumerate() {
            wr::<f32>(front.ptr(), i as isize * 4, *v);
        }
        let mut l = V3([fixed.x().read().to_bits(), fixed.y().read().to_bits(), fixed.z().read().to_bits()]);
        the_camera().avoid_the_geometry(l.p(), fudge.into(), src.into(), self.fov().read().to_bits());
        front.z().write(x(front.z().read()).fadd_m(self.syphon_mode_target_z_off_set().read()).to_f32());
        self.get_vectors_ready_for_rw();
        let up = self.up();
        up.x().write(x(up.x().read()).fadd_m(self.cam_fixed_mode_up_off_set().x().read()).to_f32());
        up.y().write(x(self.cam_fixed_mode_up_off_set().y().read()).fadd_m(up.y().read()).to_f32());
        up.z().write(x(self.cam_fixed_mode_up_off_set().z().read()).fadd_m(up.z().read()).to_f32());
        vector_normalise(up.ptr().cast::<[f32;3]>());
        let mut r = V3([0; 3]);
        cross_product(r.p(), up.into(), front.into());
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(r.p()));
        let o = cross_product(l.p(), r.p(), up.ptr());
        copy3(front.ptr(), o);
        vector_normalise(front.ptr().cast::<[f32;3]>());
        self.fov().write(f32::from_bits(0x428C_0000));

        let p = self.cam_target_entity().get();
        if p.is_null() || rd::<u8>(p.ptr(), 0x36) & 7 != 3 || rd::<GPtr<u8>>(p.ptr(), 0x71C).is_null() {
            return;
        }
        let slot = isize::from(rd::<i8>(p.ptr(), 0x718));
        let ty = rd::<u32>(p.ptr(), slot * 0x1C + 0x5A0);
        let wi = get_weapon_info(ty as i32, ((ped_get_weapon_skill(p.ptr()) as u32) as i32) as u8);
        if wi.is_null() {
            return;
        }
        if (rd::<u32>(wi, 0x18) >> 1) & 1 != 0 && rd::<u32>(p.ptr(), 0x46C) & 0x0400_0000 == 0 {
            return;
        }
        if rd::<u32>(wi, 0) == 0 {
            return;
        }
        let ped_pos = pos_of(p.ptr());
        let aim_pos = pos_of(rd::<GPtr<u8>>(p.ptr(), 0x71C));
        let mut d = V3([0; 3]);
        vector_sub(d.p(), aim_pos, ped_pos);
        let h = x(d.f(0)).fchs().fpatan(x(d.f(1))).to_f32();
        wr::<f32>(p.ptr(), 0x55C, h);
        wr::<f32>(p.ptr(), 0x558, h);
        placeable_set_heading(p.ptr(), f32::from_bits(h.to_bits()));
        update_rw_matrix(p.ptr());
    }
}

/// `TheCamera.m_vecAttachedCamOffset` / `m_vecAttachedCamLookAt` / `m_fAttachedCamAngle` /
/// `m_pAttachedEntity` / `m_bLookingAtVector`.
const CAMERA_ATTACHED_OFFSET: usize = 0xB6F960;
const CAMERA_ATTACHED_LOOK_AT: usize = 0xB6F96C;
const CAMERA_ATTACHED_ENTITY: usize = 0xB6F984;
const CAMERA_BLUR_TYPE: usize = 0xB6F0B8;
/// `CTimeCycle::m_CurrentColours` water red / green / blue (owner: timecycle).
const WATER_R: usize = 0xB7C508;
/// 0.017453292 (0x8595EC), 0.3 (0x858C24)
const K_DEG2RAD: Global<f32> = sa_core::rdata::PI_OVER_180;
const K_0_3: u32 = 0x3E99_999A;

/// The attached entity's matrix, allocated and updated from the placement first when missing.
fn attached_matrix() -> GPtr<u8> {
    let e = g::<GPtr<u8>>(CAMERA_ATTACHED_ENTITY).read();
    if rd::<GPtr<u8>>(e, 0x14).is_null() {
        allocate_matrix(e.into());
        simple_transform_update_matrix(e.byte_add(4), rd::<GPtr<u8>>(e, 0x14));
    }
    rd::<GPtr<u8>>(e, 0x14)
}

/// `v = Multiply3x3(M(attached), off) + pos(attached)` (x as `v + p`, y / z as `p + v`).
fn attached_point(v: Vector, off: usize) {
    let mut tmp = V3([0; 3]);
    let o = multiply_3x3(tmp.p(), attached_matrix(), GPtr::from_addr(off));
    copy3(v.ptr(), o);
    let p = Vector::from(pos_of(g::<GPtr<u8>>(CAMERA_ATTACHED_ENTITY).read()));
    v.x().write(x(v.x().read()).fadd_m(p.x().read()).to_f32());
    v.y().write(x(p.y().read()).fadd_m(v.y().read()).to_f32());
    v.z().write(x(p.z().read()).fadd_m(v.z().read()).to_f32());
}

/// The underwater blur of the attached / wheel cameras: `wl = 0`; when `GetWaterLevel(source, &wl, true, null)` finds
/// a level and `wl - 0.3 > source.z`, the blur colour is the timecycle water colour (`_ftol2` each), scaled by
/// `10 / |c|` when `|c| = sqrt((b*b + g*g) + r*r) > 10`, alpha 20 (0x8CC7A4), type 2.
fn underwater_blur(src: GPtr<u8>) {
    let mut wl: u32 = 0;
    let wlp = GPtr::<u32>::from_raw(&mut wl).cast::<u8>();
    let (sx, sy, sz) = (rd::<u32>(src, 0), rd::<u32>(src, 4), rd::<u32>(src, 8));
    if get_water_level(f32::from_bits(sx), f32::from_bits(sy), f32::from_bits(sz), wlp, 1, GPtr::NULL) != 0
        && !x(f32::from_bits(wlp.cast::<u32>().read()))
            .fsub_m(k(K_0_3))
            .fcom(x(rd::<f32>(src, 8)))
            .test_any(0x41)
    {
        let (cr, cg, cb) = (
            g::<f32>(WATER_R).read(),
            WATER_G.get(),
            WATER_B.get(),
        );
        let m = x(cb)
            .fmul_m(cb)
            .fadd(x(cg).fmul_m(cg))
            .fadd(x(cr).fmul_m(cr))
            .fsqrt();
        let cap = UW_COLOUR_CAP.get();
        let blue = if !m.fcom(x(cap)).test_any(0x41) {
            let s = m.fdivr_m(cap);
            UW_R.set(ftol32(x(g::<f32>(WATER_R).read()).fmul(s)));
            UW_G.set(ftol32(x(WATER_G.get()).fmul(s)));
            ftol32(x(WATER_B.get()).fmul(s))
        } else {
            UW_R.set(ftol32(x(g::<f32>(WATER_R).read())));
            UW_G.set(ftol32(x(WATER_G.get())));
            ftol32(x(WATER_B.get()))
        };
        UW_A.set(UW_ALPHA.get());
        UW_B.set(blue);
        g::<u32>(CAMERA_BLUR_TYPE).write(2);
    }
}

#[hook]
impl Cam {
    /// FOV = 70.0; `ang = (f32)(angle * 0.017453292)`; source = attached point of the offset; front =
    /// attached point of the look-at minus source (looking at a vector) or `pos(TheCamera target) -
    /// source`, normalised; `R = front x (0,0,1)`, normalised; `U = R x front`, normalised;
    /// [`underwater_blur`]. Then `up = U*(f32)cos(ang) + R*sin(ang)` (x: the R term unrounded on the stack;
    /// y / z through f32) and `CWorld::pIgnoreEntity = NULL`.
    #[hook(addr = 0x512B10, conv = thiscall, name = "CCam::Process_AttachedCam", expect = "83 EC 38 53 8B D9", this = "CCam")]
    pub fn process_attached_cam(self) {
        self.fov().write(f32::from_bits(0x428C_0000));
        let ang = x(CAMERA_ATTACHED_ANGLE.get())
            .fmul_m(K_DEG2RAD.get())
            .to_f32();
        let src = self.source();
        attached_point(src, CAMERA_ATTACHED_OFFSET);
        let front = self.front();
        if CAMERA_LOOKING_AT_VECTOR.get() != 0 {
            attached_point(front, CAMERA_ATTACHED_LOOK_AT);
            for o in [0, 4, 8] {
                wr::<f32>(
                    front.ptr(),
                    o,
                    x(rd::<f32>(front.ptr(), o)).fsub_m(rd::<f32>(src.ptr(), o)).to_f32(),
                );
            }
        } else {
            let p = pos_of(g::<GPtr<u8>>(CAMERA_TARGET_ENTITY).read());
            let d = [0, 4, 8].map(|o| x(rd::<f32>(p, o)).fsub_m(rd::<f32>(src.ptr(), o)).to_f32());
            for (i, v) in d.iter().enumerate() {
                wr::<f32>(front.ptr(), i as isize * 4, *v);
            }
        }
        vector_normalise(front.ptr().cast::<[f32;3]>());
        let mut u = V3([0, 0, 0x3F80_0000]);
        let mut r = V3([0; 3]);
        let mut tmp = V3([0; 3]);
        let o = cross_product(tmp.p(), front.ptr(), u.p());
        copy3(r.p(), o);
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(r.p()));
        let o = cross_product(tmp.p(), r.p(), front.ptr());
        copy3(u.p(), o);
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(u.p()));

        underwater_blur(src.ptr());

        let sa = x(ang).fsin();
        let rxs = x(r.f(0)).fmul(sa);
        let rys = x(r.f(1)).fmul(sa).to_f32();
        let rzs = x(r.f(2)).fmul(sa).to_f32();
        let ca = x(ang).fcos();
        let uxc = x(u.f(0)).fmul(ca).to_f32();
        let uyc = x(u.f(1)).fmul(ca).to_f32();
        let uzc = x(u.f(2)).fmul(ca).to_f32();
        let up = self.up();
        up.x().write(x(uxc).fadd(rxs).to_f32());
        up.y().write(x(uyc).fadd_m(rys).to_f32());
        up.z().write(x(uzc).fadd_m(rzs).to_f32());
        IGNORE_ENTITY.set(GPtr::NULL);
    }
}

/// `R = normalise(front x (0,0,1))`, `U = normalise(R x front)` (both through the stack temporary).
fn right_up_of(front: GPtr<u8>, r: &mut V3, u: &mut V3) {
    let mut tmp = V3([0; 3]);
    let mut z_up = V3([0, 0, 0x3F80_0000]);
    copy3(r.p(), cross_product(tmp.p(), front, z_up.p()));
    vector_normalise(GPtr::<u8>::cast::<[f32; 3]>(r.p()));
    copy3(u.p(), cross_product(tmp.p(), r.p(), front));
    vector_normalise(GPtr::<u8>::cast::<[f32; 3]>(u.p()));
}

/// `v.c = f32(f32(k * a.c) + v.c)` for z, `f32(k * a.c + v.c)` for x / y (the products loaded together, z stored
/// first): the `fld; fmul` x3, `fstp` z, `fxch` pattern of the wheel camera.
fn add_scaled(v: Vector, a: GPtr<u8>, k_: f32) {
    let px = x(k_).fmul_m(rd::<f32>(a, 0));
    let py = x(k_).fmul_m(rd::<f32>(a, 4));
    let pz = f32_of(x(k_).fmul_m(rd::<f32>(a, 8)));
    v.x().write(f32_of(px.fadd_m(v.x().read())));
    v.y().write(f32_of(py.fadd_m(v.y().read())));
    v.z().write(f32_of(x(pz).fadd_m(v.z().read())));
}

#[hook]
impl Cam {
    /// Thiscall, `ret 0x10`, AL; no argument is read. `e` = m_pCamTargetEntity (+0x21C, re-read at each
    /// use); FOV 70.
    /// - A ped: `source = Multiply3x3(M(e), (-0.3, -0.5, 0.1)) + pos(e)`, `front = (1, 0, 0)`. Otherwise
    ///   `off = (colModel.min.x - 0.33, -2.3, 0.3)`, `source = M(e) * off`, `front = M(e).forward`.
    /// - A heli / plane appearance (3 / 5): R / U = the matrix's right / up, `source = M(e) * (-1.55, -2.3,
    ///   0.3)`.
    /// - A boat (+0x590 5): R / U from front; with a driver, `P` = its bone 5 + this frame's travel (x
    ///   through the unrounded product, y / z kept on the x87 stack) + R * -0.5 + forward * -0.8 (z + 0.3);
    ///   model 0x1AE adds R * 0.2 and `-0.2 * (forward * -1.0)` (z + 1.0 * -0.3); `source = P`. Without a
    ///   driver `source.z += 0.3 + 0.3`.
    /// - A bike (+0x590 9): `front = normalise(m_vecUp x M.right)`, `off.x += 0.33 - 0.2`, `source = pos(e)
    ///   + right * off.x + front * off.y + m_vecUp * off.z` (U stays (0, 0, 1)).
    /// - Otherwise (a train, +0x590 6, turns front round when `front . moveSpeed < 0`): R / U from front.
    /// - [`underwater_blur`]; the roll `a = cos((TimeMs & 0x1FFFF) * 4.7936901e-05) * 0.4`, `up = U *
    ///   cos(a) + R * sin(a)` (x and y through f32 stores, z's R term unrounded), up and front normalised;
    ///   `pIgnoreEntity = e` around `ProcessLineOfSight(source, pos(e), .., buildings, objects,
    ///   camera-ignore)`; 1 when clear.
    #[hook(addr = 0x512110, conv = thiscall, name = "CCam::Process_WheelCam", expect = "81 EC 80 00 00 00 53", this = "CCam",
           route = "L2", hazards = "none")]
    pub fn process_wheel_cam(self, _target: GPtr<u8>, _orientation: u32, _speed: u32, _speed_wanted: u32) -> u8 {
        let ent = || self.cam_target_entity().get();
        let src = self.source();
        let front = self.front();
        let up = self.up();
        self.fov().write(f32::from_bits(0x428C_0000));
        let mut tmp = V3([0; 3]);
        let mut off = V3([0; 3]);
        let mut r = V3([0; 3]);
        let mut u = V3([0; 3]);
        let ty = |e: GPtr<u8>| rd::<u8>(e, 0x36) & 7;
        if ty((ent()).ptr()) == 3 {
            let mut o = V3([0xBE99_999A, 0xBF00_0000, 0x3DCC_CCCD]);
            let m = ensure_matrix((ent()).ptr());
            copy3(src.ptr(), multiply_3x3(tmp.p(), m, o.p()));
            let p = Vector::from(pos_of((ent()).ptr()));
            src.x().write(f32_of(x(src.x().read()).fadd_m(p.x().read())));
            src.y().write(f32_of(x(p.y().read()).fadd_m(src.y().read())));
            src.z().write(f32_of(x(p.z().read()).fadd_m(src.z().read())));
            front.x().write(f32::from_bits(0x3F80_0000));
            front.y().write(0.0);
            front.z().write(0.0);
        } else {
            let cm = get_col_model((ent()).ptr());
            off.0 = [f32_of(x(ColModel::from(cm).bound_box().min().x().read()).fsub_m(ZERO_POINT_THREE_THREE.get())).to_bits(), 0xC013_3333, 0x3E99_999A];
            let m = ensure_matrix((ent()).ptr());
            copy3(src.ptr(), matrix_mul_vec(tmp.p(), m, off.p()));
            copy3(front.ptr(), ensure_matrix((ent()).ptr()).byte_add(0x10));
        }
        let e = ent();
        let air = ty(e.ptr()) == 2 && {
            let a = get_vehicle_appearance(e.ptr());
            a == 3 || get_vehicle_appearance((ent()).ptr()) == 5
        };
        if air {
            copy3(r.p(), ensure_matrix((ent()).ptr()));
            copy3(u.p(), ensure_matrix((ent()).ptr()).byte_add(0x20));
            off.0[0] = 0xBFC6_6666;
            let m = ensure_matrix((ent()).ptr());
            copy3(src.ptr(), matrix_mul_vec(tmp.p(), m, off.p()));
        } else if ty((ent()).ptr()) == 2 && rd::<u32>((ent()).ptr(), 0x590) == 5 {
            right_up_of(front.ptr(), &mut r, &mut u);
            let mut pp = V3([0; 3]);
            let driver = rd::<GPtr<u8>>((ent()).ptr(), 0x460);
            if driver.is_null() {
                let z = x(THREE_TENTHS.get()).fadd(x(THREE_TENTHS.get())).fadd_m(src.z().read());
                src.z().write(f32_of(z));
            } else {
                ped_get_bone_position(driver, pp.p(), 5, 1);
                let b = ent();
                let ts = TIME_STEP.get();
                let tx = x(ts).fmul_m(rd::<f32>(b.ptr(), 0x44));
                let ty_ = x(ts).fmul_m(rd::<f32>(b.ptr(), 0x48));
                let tz = f32_of(x(ts).fmul_m(rd::<f32>(b.ptr(), 0x4C)));
                let px = f32_of(tx.fadd_m(pp.f(0)));
                let py = ty_.fadd_m(pp.f(1));
                let pz = x(tz).fadd_m(pp.f(2));
                let half = MINUS_HALF.get();
                let rz = f32_of(x(r.f(2)).fmul_m(half));
                let px = f32_of(x(r.f(0)).fmul_m(half).fadd_m(px));
                let py = f32_of(x(r.f(1)).fmul_m(half).fadd(py));
                let pz = f32_of(x(rz).fadd(pz));
                pp.0 = [px.to_bits(), py.to_bits(), pz.to_bits()];
                let fwd = placeable_get_matrix(b.ptr()).byte_add(0x10);
                let k8 = MINUS_ZERO_POINT_EIGHT.get();
                let fz = f32_of(x(k8).fmul_m(Matrix::from(fwd).right().z().read()));
                let px = f32_of(x(k8).fmul_m(Matrix::from(fwd).right().x().read()).fadd_m(pp.f(0)));
                let py = f32_of(x(k8).fmul_m(Matrix::from(fwd).right().y().read()).fadd_m(pp.f(1)));
                let pz = f32_of(x(fz).fadd_m(pp.f(2)).fadd_m(THREE_TENTHS.get()));
                pp.0 = [px.to_bits(), py.to_bits(), pz.to_bits()];
                if rd::<i16>(b.ptr(), 0x22) == 0x1AE {
                    let k2 = ONE_FIFTH_8CCC6C.get();
                    let rz = f32_of(x(r.f(2)).fmul_m(k2));
                    let px = f32_of(x(r.f(0)).fmul_m(k2).fadd_m(pp.f(0)));
                    let py = f32_of(x(r.f(1)).fmul_m(k2).fadd_m(pp.f(1)));
                    let pz = f32_of(x(rz).fadd_m(pp.f(2)));
                    let fwd = placeable_get_matrix(b.ptr()).byte_add(0x10);
                    let mut t1 = V3([0; 3]);
                    let mut t2 = V3([0; 3]);
                    let t = vector_mul_scalar(t1.p(), fwd, MINUS_ONE.get());
                    let t = vector_scale(t2.p(), MINUS_ONE_FIFTH.get(), t);
                    let px = f32_of(x(px).fadd_m(rd::<f32>(t, 0)));
                    let py = f32_of(x(py).fadd_m(rd::<f32>(t, 4)));
                    let pz = f32_of(x(pz).fadd_m(rd::<f32>(t, 8)).fadd(x(ONE.get()).fmul_m(MINUS_ZERO_POINT_THREE.get())));
                    pp.0 = [px.to_bits(), py.to_bits(), pz.to_bits()];
                }
                copy3(src.ptr(), pp.p());
            }
        } else if ty((ent()).ptr()) == 2 && rd::<u32>((ent()).ptr(), 0x590) == 9 {
            let b = ent();
            copy3(r.p(), ensure_matrix(b.ptr()));
            u.0 = [0, 0, 0x3F80_0000];
            copy3(front.ptr(), cross_product(tmp.p(), up.ptr(), r.p()));
            vector_normalise(front.ptr().cast::<[f32; 3]>());
            let ox = f32_of(x(ZERO_POINT_THREE_THREE.get()).fsub_m(ONE_FIFTH_8CC7E0.get()).fadd_m(off.f(0)));
            off.0[0] = ox.to_bits();
            let b = ent();
            copy3(src.ptr(), pos_of(b.ptr()));
            let m = ensure_matrix(b.ptr());
            add_scaled(src, m, off.f(0));
            add_scaled(src, front.ptr(), off.f(1));
            add_scaled(src, up.ptr(), off.f(2));
        } else {
            let b = ent();
            if ty(b.ptr()) == 2 && rd::<u32>(b.ptr(), 0x590) == 6 {
                let d = x(front.z().read())
                    .fmul_m(rd::<f32>(b.ptr(), 0x4C))
                    .fadd(x(front.y().read()).fmul_m(rd::<f32>(b.ptr(), 0x48)))
                    .fadd(x(rd::<f32>(b.ptr(), 0x44)).fmul_m(front.x().read()));
                if !d.fcom(x(rdata::ZERO.get())).test_parity(5) {
                    for o in [0, 4, 8] {
                        wr::<f32>(front.ptr(), o, f32_of(x(rd::<f32>(front.ptr(), o)).fchs()));
                    }
                }
            }
            right_up_of(front.ptr(), &mut r, &mut u);
        }
        underwater_blur(src.ptr());
        let t = TIME_MS.get() & 0x1_FFFF;
        let a = X87::from_i32(t as i32).fmul_m(k(0x3849_0FDB)).fcos().fmul_m(k(0x3ECC_CCCD));
        let s_ = a.fsin();
        let rxs = f32_of(x(r.f(0)).fmul(s_));
        let rys = f32_of(x(r.f(1)).fmul(s_));
        let rzs = s_.fmul_m(r.f(2));
        let c = a.fcos();
        let uxc = x(u.f(0)).fmul(c);
        let uyc = f32_of(x(u.f(1)).fmul(c));
        let uzc = f32_of(x(u.f(2)).fmul(c));
        up.x().write(f32_of(uxc.fadd_m(rxs)));
        up.y().write(f32_of(x(uyc).fadd_m(rys)));
        up.z().write(f32_of(x(uzc).fadd(rzs)));
        vector_normalise(up.ptr().cast::<[f32; 3]>());
        vector_normalise(front.ptr().cast::<[f32; 3]>());
        IGNORE_ENTITY.set((ent()).ptr());
        let mut hit_ent: u32 = 0;
        let mut cp = [0u32; 11];
        let hit = process_line_of_sight(
            src.ptr(),
            pos_of((ent()).ptr()),
            GPtr::<u32>::from_raw(cp.as_mut_ptr()).cast(),
            GPtr::<u32>::from_raw(&mut hit_ent).cast(),
            1, 0, 0, 1, 0, 0, 1, 0,
        );
        IGNORE_ENTITY.set(GPtr::NULL);
        u8::from(hit == 0)
    }
}

orig! {
    /// CRT `sprintf(buf, fmt, double, double, double)` (0x821BB5; the doubles as dword pairs)
    fn sprintf_3d(buf: GPtr<u8>, fmt: GPtr<u8>, a0: u32, a1: u32, b0: u32, b1: u32, c0: u32, c1: u32) -> i32 = cdecl 0x821BB5 => unported;
    /// `CEntity::Teleport(CVector, bool)` (vslot 14)
    fn v_teleport(e: GPtr<u8>, x: u32, y: u32, z: u32, reset: u32) = thiscall vslot 0x38 => unported;
}
const EDITOR_DEBUG_TEXT: usize = 0xBA_A45D;
const SHADOW_EXPLOSION_TEX: usize = 0xC4_03F4;
const PLAYERS: usize = 0xB7_CD98;

/// The editor's wrap of a source coordinate: while `v * 0.02 + 60 > 115` it drops by 1 (kept on the x87 stack), then
/// while `v * 0.02 + 60 < 5` (from the stored f32) it rises by 1.
fn editor_wrap(p: Vector) {
    let a = rdata::ONE_FIFTIETH.get();
    let b = rdata::SIXTY.get();
    let (hi, lo) = (data::ONE_HUNDRED_FIFTEEN.get(), rdata::FIVE.get());
    let over = |v: X87| !v.fmul_m(a).fadd_m(b).fcom(x(hi)).test_any(0x41);
    if over(x(p.x().read())) {
        let mut v = x(p.x().read());
        loop {
            v = v.fsub_m(k(0x3F80_0000));
            if !over(v) {
                break;
            }
        }
        p.x().write(f32_of(v));
    }
    let under = |v: X87| !v.fmul_m(a).fadd_m(b).fcom(x(lo)).test_parity(5);
    if under(x(p.x().read())) {
        let mut v = x(p.x().read());
        loop {
            v = v.fadd_m(k(0x3F80_0000));
            if !under(v) {
                break;
            }
        }
        p.x().write(f32_of(v));
    }
}

#[hook]
impl Cam {
    /// Thiscall `ret 0x10`, no argument read; gta-reversed's clamps and wrap bounds differ from the bytes.
    /// On m_bResetStatics (+0xA): source = (796, -937, 40), the target entity (+0x21C) released. Near clip
    /// 0.3, FOV 70. Pad 1's left stick: `alpha += y * (pi/180) * 0.02`, `beta += x * 0.02618 * (1/19)`. The
    /// target = the target entity's position, else the source. alpha above 1.5620698 snaps to it; below
    /// -1.5620698 it snaps to that and the look-at step is only clamped; otherwise square / cross (+0x1C /
    /// +0x20) add / subtract 0.1 to the step (clamped to +-70) or it resets to 0. front = normalise(target
    /// - source), `source += step * front` (y unrounded), `source.z` below -450 snaps to -450.
    /// RightShoulder2 just pressed (+0xE set, +0x3E clear): the player's vehicle `Teleport(source, false)`,
    /// else the focus player's ped moved to the source. x and y wrap ([`editor_wrap`]),
    /// GetVectorsReadyForRW, the explosion shadow unless LeftShock was just pressed (when 0xB7295A is set),
    /// and the three debug lines `sprintf`'d to a stack buffer when 0xBAA45D is set.
    #[hook(addr = 0x50F3F0, conv = thiscall, name = "CCam::Process_Editor", this = "CCam",
           expect = "55 8B EC 83 E4 F8 81 EC 20 01 00 00",
           route = "L2", hazards = "none")]
    pub fn process_editor(self, _target: GPtr<u8>, _orientation: u32, _speed: u32, _speed_wanted: u32) {
        use sa_core::bindings::{entity_clean_up_old_reference, get_pad, rw_camera_set_near_clip_plane};
        use sa_world::bindings::{store_shadow_to_be_rendered};
        use sa_core::bindings::find_player_vehicle;
        use sa_math::fpu::xi;
        let src = self.source();
        let front = self.front();
        let look = LOOK_AT_ANGLE.ptr();
        if self.reset_statics().read() {
            src.x().write(f32::from_bits(0x4447_0000));
            src.y().write(f32::from_bits(0xC46A_4000));
            src.z().write(f32::from_bits(0x4220_0000));
            let slot = self.cam_target_entity().ptr();
            let e = rd::<GPtr<u8>>(slot, 0);
            if !e.is_null() {
                entity_clean_up_old_reference(e, slot);
            }
            wr::<u32>(slot, 0, 0);
        }
        self.reset_statics().write(false);
        rw_camera_set_near_clip_plane(sa_core::platform::SCENE_CAMERA.get(), f32::from_bits(0x3E99_999A));
        self.fov().write(f32::from_bits(0x428C_0000));
        let sx = rd::<i16>(get_pad(1), 0);
        let sy = rd::<i16>(get_pad(1), 2);
        let alpha = xi(i32::from(sy)).fmul_m(rdata::PI_OVER_180.get()).fmul_m(rdata::ONE_FIFTIETH.get()).fadd_m(self.vertical_angle().read());
        self.vertical_angle().write(f32_of(alpha));
        let beta = xi(i32::from(sx)).fmul_m(rdata::ONE_AND_A_HALF_DEGREES.get()).fmul_m(data::ONE_OVER_NINETEEN.get()).fadd_m(self.horizontal_angle().read());
        self.horizontal_angle().write(f32_of(beta));
        let e = self.cam_target_entity().get();
        let tp = if e.is_null() { src } else { Vector::from(pos_of(e.ptr())) };
        let t = [rd::<f32>(tp.ptr(), 0), rd::<f32>(tp.ptr(), 4), rd::<f32>(tp.ptr(), 8)];
        if !x(self.vertical_angle().read()).fcom(x(data::ONE_POINT_5620698.get())).test_any(0x41) {
            self.vertical_angle().write(f32::from_bits(0x3FC7_F1E7));
        }
        let clamp = if !x(self.vertical_angle().read()).fcom(x(data::F32_BFC7F1E7.get())).test_parity(5) {
            self.vertical_angle().write(f32::from_bits(0xBFC7_F1E7));
            true
        } else if rd::<u16>(get_pad(1), 0x1C) != 0 {
            look.write(f32_of(x(look.read()).fadd_m(rdata::ONE_TENTH.get())));
            true
        } else if rd::<u16>(get_pad(1), 0x20) != 0 {
            look.write(f32_of(x(look.read()).fsub_m(rdata::ONE_TENTH.get())));
            true
        } else {
            look.write(0.0);
            false
        };
        if clamp {
            if !x(look.read()).fcom(x(rdata::SEVENTY.get())).test_any(0x41) {
                look.write(f32::from_bits(0x428C_0000));
            } else if !x(look.read()).fcom(x(data::MINUS_SEVENTY.get())).test_parity(5) {
                look.write(f32::from_bits(0xC28C_0000));
            }
        }
        for (i, c) in t.iter().enumerate() {
            let o = 4 * i as isize;
            wr::<f32>(front.ptr(), o, f32_of(x(*c).fsub_m(rd::<f32>(src.ptr(), o))));
        }
        vector_normalise(front.ptr().cast::<[f32; 3]>());
        let l = look.read();
        let px = x(l).fmul_m(front.x().read());
        let py = x(l).fmul_m(front.y().read());
        let pz = f32_of(x(l).fmul_m(front.z().read()));
        src.x().write(f32_of(px.fadd_m(src.x().read())));
        src.y().write(f32_of(py.fadd_m(src.y().read())));
        src.z().write(f32_of(x(pz).fadd_m(src.z().read())));
        if !x(src.z().read()).fcom(x(data::MINUS_FOUR_HUNDRED_FIFTY.get())).test_parity(5) {
            src.z().write(f32::from_bits(0xC3E1_0000));
        }
        let pad = get_pad(1);
        if rd::<u16>(pad, 0xE) != 0 && rd::<u16>(pad, 0x3E) == 0 {
            if !find_player_vehicle(-1, 0).is_null() {
                let v = find_player_vehicle(-1, 0);
                v_teleport(v, src.x().read().to_bits(), src.y().read().to_bits(), src.z().read().to_bits(), 0);
            } else {
                let slot = usize::from(PLAYER_IN_FOCUS.get());
                let ped = g::<GPtr<u8>>(PLAYERS + slot * 0x190).read();
                let m = rd::<GPtr<u8>>(ped, 0x14);
                let dst = if m.is_null() { ped.byte_add(4) } else { m.byte_add(0x30) };
                for o in [0, 4, 8] {
                    wr::<u32>(dst, o, rd::<u32>(src.ptr(), o));
                }
            }
        }
        editor_wrap(src);
        editor_wrap(Vector::from(src.y().ptr()));
        self.get_vectors_ready_for_rw();
        let pad = get_pad(1);
        let just_pressed = rd::<u16>(pad, 0x24) != 0 && rd::<u16>(pad, 0x54) == 0;
        if !just_pressed && DO_RENDER_SHADOWS.get() != 0 {
            store_shadow_to_be_rendered(
                2, g::<GPtr<u8>>(SHADOW_EXPLOSION_TEX).read(), src.ptr(),
                0x4140_0000, 0, 0, 0xC140_0000, 0x80, 0x80, 0x80, 0x80, 0x447A_0000, 0, 0x3F80_0000, GPtr::NULL, 0,
            );
        }
        if g::<u8>(EDITOR_DEBUG_TEXT).read() != 0 {
            let mut buf = [0u8; 0xD8];
            let b = GPtr::from_raw(buf.as_mut_ptr());
            let d = |v: X87| {
                let bits = v.to_f64().to_bits();
                (bits as u32, (bits >> 32) as u32)
            };
            let lines = [
                (0x86_316C, x(src.x().read()), x(src.y().read()), x(src.z().read())),
                (0x86_313C, x(front.x().read()), x(front.y().read()), x(front.z().read())),
                (
                    0x86_310C,
                    x(front.x().read()).fadd_m(src.x().read()),
                    x(src.y().read()).fadd_m(front.y().read()),
                    x(src.z().read()).fadd_m(front.z().read()),
                ),
            ];
            for (fmt, a, bb, c) in lines {
                let (a0, a1) = d(a);
                let (b0, b1) = d(bb);
                let (c0, c1) = d(c);
                sprintf_3d(b, GPtr::from_addr(fmt), a0, a1, b0, b1, c0, c1);
            }
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_CAM_PROCESS_EDITOR,
    HOOK_CAM_PROCESS_WHEEL_CAM,
    HOOK_CAM_PROCESS_PEDS_DEAD_BABY,
    HOOK_CAM_PROCESS_SPECIAL_FIXED_FOR_SYPHON,
    HOOK_CAM_PROCESS_ATTACHED_CAM,
];
