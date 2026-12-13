//! ANIM: `CPedIK` (PORT-ANIM-INPUT, fork D). Ported from the 1.0 US bytes; gta-reversed `PedIK.cpp`
//! as a reading aid. See `docs/arch/anim-input-port.md`.
//!
//! `CPedIK` (0x20): +0x00 `m_pPed`, +0x04 torso orientation (yaw, pitch), +0x0C upper arm, +0x14
//! lower arm, +0x1C flags. `LimbOrientation` = {yaw, pitch}; `LimbMovementInfo` (0x18) = {max yaw,
//! min yaw, yaw step, max pitch, min pitch, pitch step}.
//!
//! Deferred (see the port doc): `PointGunInDirection`, `PointGunAtPosition` (ped bone/task glue with
//! an `RwMatrixCreate`/`Destroy` temporary and argument-slot stores) and `PitchForSlope` (2 KB, SEH,
//! ped/world collision tests); `PitchForSlope` is now ported (batch `mvpk-anim-1`).

use sa_core::view::View;
use crate::views::PedIkFlags;
use crate::views::PedIk;
use sa_core::views::Entity;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::orig;
use sa_math::x87::{Cmp, X87};

use crate::common::{g, rd, wr, x};
use crate::ik::rt_quat_rotate;
use sa_core::views::RwFrame;
use sa_core::rdata::ZERO;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::MINUS_ONE_HUNDREDTH;
use sa_core::rdata::ZERO_POINT_5235988_AT_86C870;
use sa_core::rdata::MINUS_ZERO_POINT_61086524;
use sa_core::rdata::ONE_AT_86C878;
use sa_core::rdata::ZERO_POINT_85_AT_86C87C;
use sa_core::rdata::NINE_TENTHS_AT_86C880;
use sa_core::rdata::ZERO_POINT_7853982;
use sa_core::rdata::ZERO_POINT_5235988_AT_86C888;
use sa_core::rdata::SIX_EIGHTHS;
use sa_core::rdata::THREE_TENTHS_AT_86C890;
use sa_core::rdata::HALF_AT_86C894;
use sa_core::rdata::SIX_EIGHTHS_AT_86C898;
use sa_core::rdata::MINUS_THIRTY_AT_86C89C;
use sa_core::rdata::THIRTY_AT_86C8A0;
use sa_core::rdata::MINUS_THIRTY_AT_86C8A4;
use crate::globals::GUN_FLASH_AXIS;

sa_core::globals! {
    list GLOBALS;
    /// `bRotateWithNeck` (1 in .data)
    pub static ROTATE_WITH_NECK @ 0x8D2354: u8 = 1;
    pub(crate) static SLOPE_ABS_SWITCH @ 0xC0AFC0: u8 = 0;
}

const Z_AXIS: usize = 0x8D2344;
const RAD2DEG: f32 = f32::from_bits(0x4265_2EE0); // 0x859878
const PI: f32 = f32::from_bits(0x4049_0FDB); // 0x858CB8
const TWO_PI: f32 = f32::from_bits(0x40C9_0FDB); // 0x858CBC
const ARM_MAX: f32 = f32::from_bits(0x3F49_0FDB); // 0x86C860 / 0x86C864 (pi/4)
const ARM_MIN: f32 = f32::from_bits(0xBF86_0A92); // 0x86C868 (-pi/3)
const ARM_MIN_CLAMP: f32 = f32::from_bits(0xBEB2_B8C3); // 0x86C86C
const RATIO_LIMIT: f32 = f32::from_bits(0x3F66_6666); // 0x858C20 (0.9)

pub use sa_core::bindings::rw_matrix_transform;

#[hook]
impl PedIk {
    /// `CPedIK::CPedIK(CPed* ped)` (0x5FD8C0): `m_pPed = ped`, everything else 0; returns this.
    #[hook(addr = 0x5FD8C0, conv = thiscall, name = "CPedIK::Constructor", expect = "8B C1 8B 4C 24 04", this = "CPedIK")]
    pub fn constructor(self, ped: Entity) -> GPtr<u8> {
        self.ped().ptr().cast::<u32>().write(ped.ptr().addr() as u32);
        self.flags().write(PedIkFlags::from_bits_retain(0));
        for o in (4..0x1C).step_by(4) {
            wr::<u32>(self.ptr(), o, 0);
        }
        self.ptr()
    }

    /// `CPedIK::GetWorldMatrix(RwFrame* frame, RwMatrix* out)` (0x5FD8F0, cdecl): the frame's modelling
    /// matrix, post-concatenated with every parent's (`RwMatrixTransform(out, &parent->modelling, 2)`);
    /// returns `out`.
    #[hook(addr = 0x5FD8F0, conv = cdecl, name = "CPedIK::GetWorldMatrix", expect = "8B 44 24 04 53")]
    pub fn get_world_matrix(frame: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> {
        let rw_frame = RwFrame::from(frame);
        for k in 0..16 {
            wr::<u32>(out, 4 * k, rd::<u32>(frame, 0x10 + 4 * k));
        }
        let mut p = rw_frame.object().parent().read();
        while !p.is_null() {
            rw_matrix_transform(out, p.byte_add(0x10), 2);
            p = rd::<GPtr<u8>>(p, 4);
        }
        out
    }
}

fn lt(a: X87, b: f32) -> bool {
    a.fcom(x(b)) == Cmp::Less
}
fn gt(a: X87, b: f32) -> bool {
    a.fcom(x(b)) == Cmp::Greater
}
use sa_math::fpu::fabs;

#[hook]
impl PedIk {
    /// `CPedIK::MoveLimb(LimbOrientation& limb, float yaw, float pitch, LimbMovementInfo& info)`
    /// (0x5FDA60, stdcall): step yaw and pitch toward the target by the steps (a target closer than a
    /// step is taken directly), clamp to max then min. Status: 2 when the yaw target was taken
    /// directly, 0 when the yaw was clamped, else 1; a pitch step sets 1, a pitch taken directly keeps
    /// the status, a pitch clamp returns 0 at once.
    #[hook(addr = 0x5FDA60, conv = stdcall, name = "CPedIK::MoveLimb-non-normalized", expect = "8B 4C 24 04 D9 01")]
    pub fn move_limb(limb: GPtr<u32>, yaw: f32, pitch: f32, info: GPtr<f32>) -> i32 {
        let lf = |k: i32| f32::from_bits(limb.wrapping_index(k).read());
        let inf = |k: i32| info.wrapping_index(k).read();
        let mut st = 1;
        // yaw
        if lt(fabs(x(lf(0)).fsub_m(yaw)), inf(2)) {
            limb.write(yaw.to_bits());
            st = 2;
        } else if lt(x(lf(0)), yaw) {
            limb.write(x(lf(0)).fadd_m(inf(2)).to_f32().to_bits());
        } else if gt(x(lf(0)), yaw) {
            limb.write(x(lf(0)).fsub_m(inf(2)).to_f32().to_bits());
        }
        if gt(x(lf(0)), inf(0)) {
            limb.write(info.cast::<u32>().read());
            st = 0;
        } else if lt(x(lf(0)), inf(1)) {
            limb.write(info.cast::<u32>().wrapping_index(1).read());
            st = 0;
        }
        // pitch
        let lp = limb.wrapping_index(1);
        if lt(fabs(x(lf(1)).fsub_m(pitch)), inf(5)) {
            lp.write(pitch.to_bits());
        } else if lt(x(lf(1)), pitch) {
            lp.write(x(lf(1)).fadd_m(inf(5)).to_f32().to_bits());
            st = 1;
        } else if gt(x(lf(1)), pitch) {
            lp.write(x(lf(1)).fsub_m(inf(5)).to_f32().to_bits());
            st = 1;
        }
        if gt(x(lf(1)), inf(3)) {
            lp.write(info.cast::<u32>().wrapping_index(3).read());
            return 0;
        }
        if lt(x(lf(1)), inf(4)) {
            lp.write(info.cast::<u32>().wrapping_index(4).read());
            return 0;
        }
        st
    }

    /// `CPedIK::MoveLimb(LimbOrientation& limb, float yaw, float pitch, LimbMovementInfo& info, float
    /// ratio)` (0x5FDB60, stdcall): `limb = (yaw, pitch) * ratio`, the yaw compared unrounded with max
    /// then min, the pitch as stored; any clamp returns 0 (the pitch clamps return at once); otherwise
    /// 2 when the yaw was not clamped and `ratio > 0.9`, else 1 / 0. The original also stores the
    /// scaled pitch over its own `yaw` argument slot (stack only, not reproduced).
    #[hook(addr = 0x5FDB60, conv = stdcall, name = "CPedIK::MoveLimb-normalized", expect = "D9 44 24 08 8B 54 24 04")]
    pub fn move_limb_normalized(limb: GPtr<u32>, yaw: f32, pitch: f32, info: GPtr<u32>, ratio: f32) -> i32 {
        let mut st = 1;
        let y = x(yaw).fmul_m(ratio);
        limb.write(y.to_f32().to_bits());
        let pf = x(pitch).fmul_m(ratio).to_f32();
        limb.wrapping_index(1).write(pf.to_bits());
        let inf = |k: i32| f32::from_bits(info.wrapping_index(k).read());
        if gt(y, inf(0)) {
            limb.write(info.read());
            st = 0;
        } else if lt(y, inf(1)) {
            limb.write(info.wrapping_index(1).read());
            st = 0;
        }
        if gt(x(pf), inf(3)) {
            limb.wrapping_index(1).write(info.wrapping_index(3).read());
            return 0;
        }
        if lt(x(pf), inf(4)) {
            limb.wrapping_index(1).write(info.wrapping_index(4).read());
            return 0;
        }
        if st != 0 && gt(x(ratio), RATIO_LIMIT) {
            return 2;
        }
        st
    }

    /// `CPedIK::RotateTorso(AnimBlendFrameData* bone, LimbOrientation& orient, bool changeYaw)`
    /// (0x5FDDB0): rotate the bone's keyframe quaternion about the X axis by `yaw` degrees (combine
    /// op 1 when `changeYaw`, else 0 = replace), then about Z by `pitch` (op 1); set ped flag 0x4000
    /// at +0x470.
    #[hook(addr = 0x5FDDB0, conv = thiscall, name = "CPedIK::RotateTorso", expect = "8B 44 24 04 53", this = "CPedIK")]
    pub fn rotate_torso(self, bone: GPtr<u8>, orient: GPtr<f32>, change_yaw: u8) {
        let q = rd::<GPtr<f32>>(bone, 0x10);
        let a = x(orient.read()).fmul_m(RAD2DEG).to_f32();
        rt_quat_rotate(q.cast::<u8>(), GPtr::<f32>::cast::<u8>(GUN_FLASH_AXIS.ptr().cast()), a, i32::from(change_yaw != 0) as u32);
        let b = x(orient.wrapping_index(1).read()).fmul_m(RAD2DEG).to_f32();
        rt_quat_rotate(q.cast::<u8>(), GPtr::<f32>::cast::<u8>(g(Z_AXIS)), b, 1);
        let ped = self.ped().read();
        wr::<u32>(ped, 0x470, rd::<u32>(ped, 0x470) | 0x4000);
    }

    /// `CPedIK::RotateTorsoForArm(const CVector& target)` (0x5FDF90): the heading difference to the
    /// target (`atan2(-(dx), dy)` wrapped into heading ± pi, minus the heading), reduced above pi/4
    /// (clamped to pi/4) or below -pi/3 (clamped to -0.349), nothing when it ends exactly 0 or lies in
    /// between; rotate the neck bone (+0x4CC) by half of it when `bRotateWithNeck` (the half goes
    /// through an f32 argument slot and is reloaded), then the torso bone (+0x48C) by it (op 2).
    #[hook(addr = 0x5FDF90, conv = thiscall, name = "CPedIK::RotateTorsoForArm", expect = "56 57 8B F9 8B 0F", this = "CPedIK")]
    pub fn rotate_torso_for_arm(self, target: GPtr<f32>) {
        let ped = Entity::from(self.ped().read());
        let m = ped.matrix().get().ptr();
        let pos: GPtr<f32> = if m.is_null() { ped.placement().ptr().cast() } else { m.byte_add(0x30).cast() };
        let a = x(target.read()).fsub_m(pos.read()).fchs();
        let b = x(target.wrapping_index(1).read()).fsub_m(pos.wrapping_index(1).read());
        let mut ang = a.fpatan(b);
        let heading = rd::<f32>(ped.ptr(), 0x558);
        if ang.fcom(x(heading).fadd_m(PI)) == Cmp::Greater {
            ang = ang.fsub_m(TWO_PI);
        } else if ang.fcom(x(heading).fsub_m(PI)) == Cmp::Less {
            ang = ang.fadd_m(TWO_PI);
        }
        let mut d = ang.fsub_m(heading);
        if d.fcom(x(ARM_MAX)) == Cmp::Greater {
            d = d.fsub_m(ARM_MAX);
            if d.fcom(x(ARM_MAX)) == Cmp::Greater {
                d = x(ARM_MAX);
            }
        } else if d.fcom(x(ARM_MIN)) == Cmp::Less {
            d = d.fsub_m(ARM_MIN);
            if d.fcom(x(ARM_MIN_CLAMP)) == Cmp::Less {
                d = x(ARM_MIN_CLAMP);
            }
        } else {
            return;
        }
        if d.fcom(x(0.0)) == Cmp::Equal {
            return;
        }
        if ROTATE_WITH_NECK.get() != 0 {
            let half = d.fmul_m(0.5).to_f32();
            let q = rd::<GPtr<f32>>(rd::<GPtr<u8>>(ped.ptr(), 0x4CC), 0x10);
            rt_quat_rotate(q.cast::<u8>(), GPtr::<f32>::cast::<u8>(GUN_FLASH_AXIS.ptr().cast()), x(half).fmul_m(RAD2DEG).to_f32(), 2);
            d = x(half);
        }
        let q = rd::<GPtr<f32>>(rd::<GPtr<u8>>(ped.ptr(), 0x48C), 0x10);
        rt_quat_rotate(q.cast::<u8>(), GPtr::<f32>::cast::<u8>(GUN_FLASH_AXIS.ptr().cast()), d.fmul_m(RAD2DEG).to_f32(), 2);
    }
}

use sa_core::bindings::entity_update_rw_frame;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump;
use sa_core::bindings::matrix_dtor;
use sa_core::bindings::matrix_mul_assign;
use sa_core::bindings::matrix_rotate_x;
use sa_core::bindings::matrix_rotate_y;
use sa_core::bindings::matrix_set_translate;
use sa_core::bindings::matrix_update_rw;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array;
use sa_core::bindings::rp_hanim_id_get_index;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::matrix_ctor_rw as matrix_ctor_attach;
orig! {
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

/// The anim blend clump data plugin offset (0xB5F878)
const CLUMP_DATA_OFFSET: usize = 0xB5F878;

/// Outside the dead zone (-0.01, 0.01): above 0.01 (`test ah, 0x41`), else below -0.01 (`test ah, 5`).
fn outside_dead_zone(v: f32) -> bool {
    !x(v).fcom(x(ONE_HUNDREDTH.get())).test_any(0x41) || !x(v).fcom(x(MINUS_ONE_HUNDREDTH.get())).test_parity(5)
}
/// Clamps `this + off` to ±`limit` (f32 compares; the negative bound stored from the register negation).
fn clamp_sym(this: GPtr<u8>, off: isize, limit: f32) {
    if !x(rd::<f32>(this, off)).fcom(x(limit)).test_any(0x41) {
        wr::<f32>(this, off, limit);
    }
    let n = x(limit).fchs();
    if !n.fcom(x(rd::<f32>(this, off))).test_any(0x41) {
        wr::<f32>(this, off, n.to_f32());
    }
}
/// The keyframe quaternion of bone `id` (`clumpData->frames[RpHAnimIDGetIndex(h, id)].keyFrame`, 0x18 per frame).
fn bone_quat(clump_data: GPtr<u8>, h: GPtr<u8>, id: i32) -> GPtr<f32> {
    let idx = rp_hanim_id_get_index(h, id as u32);
    rd::<GPtr<f32>>(rd::<GPtr<u8>>(clump_data, 0x10), idx as isize * 0x18 + 0x10)
}
/// The ped's RW frame modelling matrix (clump +4 → frame +0x10), or NULL without an RW object.
fn ped_rw_matrix(ped: Entity) -> GPtr<u8> {
    let rw = ped.rw_object().read();
    if rw.is_null() { GPtr::NULL } else { rd::<GPtr<u8>>(rw, 4).byte_add(0x10) }
}

/// One leg of `PitchForSlope`: `s = f32 acos(up.z)` of bone `hip`'s matrix (`_CIacos`), then three `RtQuatRotate(.., Z
/// axis, angle, 2)` on `hip`, `knee`, `foot`: `f32(the 0xC0AFC0 switch ? |s| * pitch * 30 : 30 * pitch * s)`, `f32(max(-(s *
/// pitch), 0) * -30)` and `f32(max(s, 0) * pitch * -30)` (the maxima keep NaN).
fn pitch_leg(cd: GPtr<u8>, h: GPtr<u8>, pitch: f32, hip: i32, knee: i32, foot: i32) {
    let idx = rp_hanim_id_get_index(h, hip as u32);
    let m = rp_hanim_hierarchy_get_matrix_array(h).byte_add(idx as isize * 0x40);
    let s = X87::from_f64_exact(sa_core::orig::x87_unary(0x821E70, f64::from(rd::<f32>(m, 0x18)))).to_f32();
    let a1 = if SLOPE_ABS_SWITCH.get() != 0 {
        x(s).fabs().fmul_m(pitch).fmul_m(THIRTY_AT_86C8A0.get())
    } else {
        x(THIRTY_AT_86C8A0.get()).fmul_m(pitch).fmul_m(s)
    }
    .to_f32();
    let z = GPtr::<f32>::from_addr(Z_AXIS);
    rt_quat_rotate(GPtr::<f32>::cast::<u8>(bone_quat(cd, h, hip)), z.cast::<u8>(), a1, 2);
    let t = x(s).fmul_m(pitch).fchs();
    let zero = x(ZERO.get());
    let t = if !zero.fcom(t).test_any(0x41) { zero } else { t };
    let a2 = t.fmul_m(MINUS_THIRTY_AT_86C89C.get()).to_f32();
    rt_quat_rotate(GPtr::<f32>::cast::<u8>(bone_quat(cd, h, knee)), z.cast::<u8>(), a2, 2);
    let u = if !zero.fcom(x(s)).test_any(0x41) { zero } else { x(s) };
    let a3 = u.fmul_m(pitch).fmul_m(MINUS_THIRTY_AT_86C8A4.get()).to_f32();
    rt_quat_rotate(GPtr::<f32>::cast::<u8>(bone_quat(cd, h, foot)), z.cast::<u8>(), a3, 2);
}

/// One bone of the roll part: `r = LimitRadianAngle(f32(fpatan(at.y, at.x) - ped heading +0x558))` of the bone matrix,
/// `RtQuatRotate(quat, &(0, f32 cos r, f32 sin r), f32(roll * rad2deg), 1)` (register r).
fn roll_bone(cd: GPtr<u8>, h: GPtr<u8>, ped: Entity, id: i32, roll: f32) {
    let idx = rp_hanim_id_get_index(h, id as u32);
    let q = rd::<GPtr<f32>>(rd::<GPtr<u8>>(cd, 0x10), idx as isize * 0x18 + 0x10);
    let m = rp_hanim_hierarchy_get_matrix_array(h).byte_add(idx as isize * 0x40);
    let a = x(rd::<f32>(m, 0x24)).fpatan(x(rd::<f32>(m, 0x20))).fsub_m(rd::<f32>(ped.ptr(), 0x558)).to_f32();
    let r = X87::from_f64_exact(general_limit_radian_angle(a));
    let mut axis = [0f32, r.fcos().to_f32(), r.fsin().to_f32()];
    rt_quat_rotate(q.cast::<u8>(), GPtr::<f32>::cast::<u8>(GPtr::from_raw(axis.as_mut_ptr())), x(roll).fmul_m(RAD2DEG).to_f32(), 1);
}

#[hook]
impl PedIk {
    /// `CPedIK::PitchForSlope()` (0x5FE0E0, thiscall). x87 (FSIN, FCOS, FPATAN, `_CIacos`). `CPedIK` +0xC body pitch, +0x10
    /// smoothed slope limit, +0x14 roll, +0x18 third angle, +0x1C flags. `dead` = the ped's state +0x530 is 0x36/0x37 or
    /// +0x474 bit 20.
    ///
    /// - Pitch outside the dead zone ±0.01 and not dying: `f` = 0.85 (move state 4) or 1.0; +0x10 = f32(0.1 f + 0.9
    ///   +0x10); the pitch is raised to `+0x10 * 0.5236` when below it, else lowered to `+0x10 * -0.6109` when above it.
    ///   Roll outside the dead zone and not dying: clamped to ±π/4; +0x18 outside it: clamped to ±π/6.
    /// - Dying: a stack `CMatrix` on the ped's RW frame matrix times a translation (0, 0, 1) rotated by `-pitch` (X) and
    ///   the roll (Y), its z - 1, `UpdateRW`, `UpdateRwFrame`.
    /// - Else the pitch inside the dead zone → 0; outside: bone 2 rotates by `pitch * rad2deg` when the active task is
    ///   0x403, otherwise by `-pitch * rad2deg * 0.75` plus both legs (bones 0x33/0x34/0x35 and 0x29/0x2A/0x2B, see
    ///   `pitch_leg`) and the frame moves: a stack `CMatrix` on the RW frame matrix times `RotateX(-(0.5 pitch))`, its
    ///   position += `sin(pitch) * 0.75 * up` (x, y) and z += that + `0.3 / cos(roll) - 0.3`; `UpdateRW`, `UpdateRwFrame`.
    ///   Ped +0x470 |= 0x4000. Then the roll inside the dead zone → 0; outside: bones 0x2B and 0x35 roll (`roll_bone`) and
    ///   +0x470 |= 0x4000.
    /// - +0x1C bit 3 cleared.
    #[hook(addr = 0x5fe0e0, conv = thiscall, name = "CPedIK::PitchForSlope", expect = "6A FF 64 A1 00 00 00 00",
           this = "CPedIK", route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
           note = "two CMatrix temporaries live on the Rust stack; rotates bone keyframe quaternions and the RW frame (RW heap)")]
    pub fn ped_ik_pitch_for_slope(self) {
        let ped = Entity::from(self.ped().read());
        let clump = ped.rw_object().read();
        let cd = rd::<GPtr<u8>>(clump, g::<u32>(CLUMP_DATA_OFFSET).read() as isize);
        let h = get_anim_hierarchy_from_skin_clump(clump);
        let st = rd::<u32>(ped.ptr(), 0x530);
        let dying = st == 0x36 || st == 0x37 || rd::<u32>(ped.ptr(), 0x474) & 0x10_0000 != 0;
        if outside_dead_zone(self.slope_pitch().read()) && st != 0x36 && st != 0x37 {
            let f = if rd::<u32>(ped.ptr(), 0x534) == 4 { x(ZERO_POINT_85_AT_86C87C.get()) } else { x(ONE_AT_86C878.get()) };
            let k = NINE_TENTHS_AT_86C880.get();
            let v = x(ONE.get()).fsub_m(k).fmul(f).fadd(x(k).fmul_m(self.slope_pitch_limit_mult().read())).to_f32();
            self.slope_pitch_limit_mult().write(v);
            let hi = x(v).fmul_m(ZERO_POINT_5235988_AT_86C870.get());
            if !hi.fcom(x(self.slope_pitch().read())).test_parity(5) {
                self.slope_pitch().write(hi.to_f32());
            } else {
                let lo = x(v).fmul_m(MINUS_ZERO_POINT_61086524.get());
                if !lo.fcom(x(self.slope_pitch().read())).test_any(0x41) {
                    self.slope_pitch().write(lo.to_f32());
                }
            }
        }
        let st = rd::<u32>(ped.ptr(), 0x530);
        if outside_dead_zone(self.slope_roll().read()) && st != 0x36 && st != 0x37 {
            clamp_sym(self.ptr(), 0x14, ZERO_POINT_7853982.get());
        }
        if outside_dead_zone(self.body_roll().read()) {
            clamp_sym(self.ptr(), 0x18, ZERO_POINT_5235988_AT_86C888.get());
        }
        if dying {
            let mut a = [0u32; 0x12];
            let a_p: GPtr<u8> = GPtr::from_raw(a.as_mut_ptr()).cast();
            matrix_ctor_attach(a_p, ped_rw_matrix(ped), 0);
            let mut b = [0u32; 0x12];
            let b_p: GPtr<u8> = GPtr::from_raw(b.as_mut_ptr()).cast();
            matrix_set_translate(b_p, f32::from_bits(0), f32::from_bits(0), f32::from_bits(0x3F80_0000));
            matrix_rotate_x(b_p, x(self.slope_pitch().read()).fchs().to_f32());
            matrix_rotate_y(b_p, self.slope_roll().read());
            matrix_mul_assign(a_p, b_p);
            wr::<f32>(a_p, 0x38, x(rd::<f32>(a_p, 0x38)).fsub_m(ONE.get()).to_f32());
            matrix_update_rw(a_p);
            entity_update_rw_frame(self.ped().read());
            matrix_dtor(b_p);
            matrix_dtor(a_p);
        } else {
            if !outside_dead_zone(self.slope_pitch().read()) {
                self.slope_pitch().write(0.0);
            } else {
                let q = bone_quat(cd, h, 2);
                let z = GPtr::<f32>::from_addr(Z_AXIS);
                let tm = rd::<GPtr<u8>>(self.ped().read(), 0x47C).byte_add(4);
                if !tm_get_active_task(tm).is_null() && v_task_type(tm_get_active_task(tm)) == 0x403 {
                    rt_quat_rotate(q.cast::<u8>(), z.cast::<u8>(), x(self.slope_pitch().read()).fmul_m(RAD2DEG).to_f32(), 1);
                    let p = self.ped().read();
                    wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) | 0x4000);
                } else {
                    let a = x(self.slope_pitch().read()).fchs().fmul_m(RAD2DEG).fmul_m(SIX_EIGHTHS_AT_86C898.get()).to_f32();
                    rt_quat_rotate(q.cast::<u8>(), z.cast::<u8>(), a, 1);
                    let p = self.ped().read();
                    wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) | 0x4000);
                    let pitch = self.slope_pitch().read();
                    pitch_leg(cd, h, pitch, 0x33, 0x34, 0x35);
                    pitch_leg(cd, h, self.slope_pitch().read(), 0x29, 0x2A, 0x2B);
                    let mut c = [0u32; 0x12];
                    let c_p: GPtr<u8> = GPtr::from_raw(c.as_mut_ptr()).cast();
                    matrix_ctor_attach(c_p, ped_rw_matrix(Entity::from(self.ped().read())), 0);
                    let mut d = [0u32; 0x12];
                    let d_p: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
                    matrix_set_translate(d_p, f32::from_bits(0), f32::from_bits(0), f32::from_bits(0));
                    matrix_rotate_x(d_p, x(HALF_AT_86C894.get()).fmul_m(self.slope_pitch().read()).fchs().to_f32());
                    matrix_mul_assign(c_p, d_p);
                    let s = x(self.slope_pitch().read()).fsin().fmul_m(SIX_EIGHTHS.get());
                    let m = rd::<GPtr<u8>>(self.ped().read(), 0x14);
                    let (sz, sy, sx) = (s.fmul_m(rd::<f32>(m, 0x18)), s.fmul_m(rd::<f32>(m, 0x14)), s.fmul_m(rd::<f32>(m, 0x10)));
                    wr::<f32>(c_p, 0x30, x(rd::<f32>(c_p, 0x30)).fadd(sx).to_f32());
                    wr::<f32>(c_p, 0x34, x(rd::<f32>(c_p, 0x34)).fadd(sy).to_f32());
                    let k = THREE_TENTHS_AT_86C890.get();
                    let w = x(self.slope_roll().read()).fcos().fdivr_m(k).fsub_m(k);
                    wr::<f32>(c_p, 0x38, x(rd::<f32>(c_p, 0x38)).fadd(sz).fadd(w).to_f32());
                    matrix_update_rw(c_p);
                    entity_update_rw_frame(self.ped().read());
                    matrix_dtor(d_p);
                    matrix_dtor(c_p);
                }
            }
            if !outside_dead_zone(self.slope_roll().read()) {
                self.slope_roll().write(0.0);
            } else {
                roll_bone(cd, h, Entity::from(self.ped().read()), 0x2B, self.slope_roll().read());
                roll_bone(cd, h, Entity::from(self.ped().read()), 0x35, self.slope_roll().read());
                let p = self.ped().read();
                wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) | 0x4000);
            }
        }
        self.flags().write(PedIkFlags::from_bits_retain(self.flags().read().bits() & !8));
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_PED_IK_PED_IK_PITCH_FOR_SLOPE,
    HOOK_PED_IK_CONSTRUCTOR,
    HOOK_PED_IK_GET_WORLD_MATRIX,
    HOOK_PED_IK_MOVE_LIMB,
    HOOK_PED_IK_MOVE_LIMB_NORMALIZED,
    HOOK_PED_IK_ROTATE_TORSO,
    HOOK_PED_IK_ROTATE_TORSO_FOR_ARM,
];
