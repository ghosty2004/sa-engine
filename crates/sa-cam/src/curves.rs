//! PORT-CAM: `CCurves` (pure x87 math, cdecl, results in ST0). Ported from the 1.0 US bytes;
//! gta-reversed `Curves.cpp` as a reading aid. Literal x87 sequences on [`Fpu`].

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::rdata;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{Fpu, rd};
use sa_core::views::Vector;

/// 0.0 (0x858B50), -1.0 (0x858C1C), 1/3 (0x8594EC), 0.7 (0x858CB0), 1/0.7 (0x8594E8), 1.0 (0x858624),
/// 5.0 (0x858C80), 1e-5 (0x858C14), pi (0x858CB8), 2 pi (0x858CBC), 0.5 (0x858B8C), 1/(2 pi) (0x8594F0)
const ZERO: Global<f32> = sa_core::rdata::ZERO;
const NEG_ONE: Global<f32> = sa_core::rdata::MINUS_ONE;
const THIRD: Global<f32> = crate::data::ZERO_POINT_3333333;
const P07: Global<f32> = sa_core::rdata::SEVEN_TENTHS;
const INV_P07: Global<f32> = crate::data::TEN_SEVENTHS;
const ONE: Global<f32> = sa_core::rdata::ONE;
const FIVE: Global<f32> = sa_core::rdata::FIVE;
const EPS: Global<f32> = crate::data::ONE_HUNDRED_THOUSANDTH;
const PI: Global<f32> = sa_core::rdata::PI;
const TWO_PI: Global<f32> = sa_core::rdata::TWO_PI;
const HALF: Global<f32> = sa_core::rdata::HALF;
const INV_TWO_PI: Global<f32> = crate::data::ONE_OVER_TWO_PI;

/// This module's globals (none).
pub const GLOBALS: &[GlobalDesc] = &[];

/// `CCollision::DistToMathematicalLine2D` through its ST0 (sa-world's port returns the x87 value).
#[cfg_attr(sa_phase_a, allow(dead_code))]
fn dist_to_mathematical_line_2d_abi(x: f32, y: f32, dx: f32, dy: f32, px: f32, py: f32) -> f64 {
    sa_world::collision::prim::dist_to_mathematical_line_2d(x, y, dx, dy, px, py).to_f64()
}

pub use crate::bindings::calc_speed_variation_in_bend_bits as calc_speed_variation_in_bend_call;
pub use crate::bindings::calc_speed_variation_in_bend_bits;
orig! {
    /// `CCollision::DistToMathematicalLine2D(x, y, dx, dy, px, py)` (0x412A30, ST0)
    pub fn dist_to_mathematical_line_2d(x: f32, y: f32, dx: f32, dy: f32, px: f32, py: f32) -> f64 = cdecl 0x412A30 => dist_to_mathematical_line_2d_abi;
    /// `CCurves::CalcCorrectedDist(curr, total, speedVariation, float* interp)` (0x43C880, ST0); dwords
    pub fn calc_corrected_dist_bits(curr: u32, total: u32, var: u32, interp: GPtr<f32>) -> f64 = cdecl 0x43C880 => calc_corrected_dist_bits_abi;
}

#[cfg_attr(sa_phase_a, allow(dead_code))]
fn calc_corrected_dist_bits_abi(curr: u32, total: u32, var: u32, interp: GPtr<f32>) -> f64 {
    let f = f32::from_bits;
    calc_corrected_dist(f(curr), f(total), f(var), interp).to_f64()
}

/// `fld -1.0; fdiv st, st(2); fmulp st(1), st`: `n * (-1 / st1)` with `n` in ST0, the cross product
/// in ST1.
fn scale_by_neg_inv_cross(f: &mut Fpu) {
    f.fld(NEG_ONE.get());
    f.fdiv_st(2);
    f.fmulp(1);
}

/// `CCurves::DistForLineToCrossOtherLine(lineBase, lineDir, otherBase, otherDir)` (0x43C610, all
/// CVector2D by value): `c = ldx*ody - ldy*odx`; `c == 0` (ordered) gives -1.0, else
/// `((lbx-obx)*ody - (lby-oby)*odx) * (-1/c)` (registers only).
#[hook(addr = 0x43C610, conv = cdecl, name = "CCurves::DistForLineToCrossOtherLine", expect = "D9 44 24 0C D8 4C 24 20")]
#[allow(clippy::too_many_arguments)]
pub fn dist_for_line_to_cross_other_line(
    lbx: f32,
    lby: f32,
    ldx: f32,
    ldy: f32,
    obx: f32,
    oby: f32,
    odx: f32,
    ody: f32,
) -> X87 {
    let mut f = Fpu::new();
    f.fld(ldx);
    f.fmul_m(ody);
    f.fld(ldy);
    f.fmul_m(odx);
    f.fsubp(1);
    f.fcom_m(ZERO.get());
    if !f.jp(0x44) {
        f.fstp_st(0);
        f.fld(NEG_ONE.get());
        return f.pop();
    }
    f.fld(lbx);
    f.fsub_m(obx);
    f.fmul_m(ody);
    f.fld(lby);
    f.fsub_m(oby);
    f.fmul_m(odx);
    f.fsubp(1);
    scale_by_neg_inv_cross(&mut f);
    f.fstp_st(1);
    f.pop()
}

/// `CCurves::CalcCorrectedDist(curr, total, speedVariation, float* interp)` (0x43C880): `total < 1e-5`
/// (ordered) gives 0.0 and `*interp = 0.5`; else `t = curr/total`, `*interp = 0.5 - cos(pi t) * 0.5`
/// (stored f32), result `sin(2 pi t) * (total / (2 pi)) * var + ((1 - 2 var) + 1) * 0.5 * curr`.
#[hook(addr = 0x43C880, conv = cdecl, name = "CCurves::CalcCorrectedDist", expect = "D9 44 24 08 D8 1D 14 8C 85 00")]
pub fn calc_corrected_dist(curr: f32, total: f32, var: f32, interp: GPtr<f32>) -> X87 {
    let mut f = Fpu::new();
    f.fld(total);
    f.fcomp_m(EPS.get());
    if !f.jp(0x05) {
        interp.write(HALF.get());
        f.fld(ZERO.get());
        return f.pop();
    }
    f.fld(curr);
    f.fdiv_m(total);
    f.fld(PI.get());
    f.fmul_st(1);
    let v = f.pop();
    f.push(v.fcos());
    f.fmul_m(HALF.get());
    f.fsubr_m(HALF.get());
    interp.write(f.fstp());
    f.fmul_m(TWO_PI.get());
    let v = f.pop();
    f.push(v.fsin());
    f.fld(total);
    f.fmul_m(INV_TWO_PI.get());
    f.fmulp(1);
    f.fmul_m(var);
    f.fld(var);
    f.fadd_st(0);
    f.fsubr_m(ONE.get());
    f.fadd_m(ONE.get());
    f.fmul_m(HALF.get());
    f.fmul_m(curr);
    f.faddp(1);
    f.pop()
}

/// `CCurves::CalcSpeedVariationInBend(const CVector& start, const CVector& end, CVector2D startDir,
/// CVector2D endDir)` (0x43C660): `d = sd . ed` (stored f32); `d <= 0` gives 1/3; `d <= 0.7` (or NaN)
/// gives `(1 - d * (1/0.7)) * (1/3)`; else `DistToMathematicalLine2D(end, endDir, start) /
/// |start - end|(2D) * (1/3)`.
#[hook(addr = 0x43C660, conv = cdecl, name = "CCurves::CalcSpeedVariationInBend", expect = "D9 44 24 0C D8 4C 24 14")]
pub fn calc_speed_variation_in_bend(
    start: GPtr<u8>,
    end: GPtr<u8>,
    sdx: f32,
    sdy: f32,
    edx: f32,
    edy: f32,
) -> X87 {
    let mut f = Fpu::new();
    f.fld(sdx);
    f.fmul_m(edx);
    f.fld(sdy);
    f.fmul_m(edy);
    f.faddp(1);
    let d = f.fst();
    f.fcomp_m(ZERO.get());
    if !f.jp(0x41) {
        f.fld(THIRD.get());
        return f.pop();
    }
    f.fld(d);
    f.fcomp_m(P07.get());
    if f.jne(0x41) {
        f.fld(d);
        f.fmul_m(INV_P07.get());
        f.fsubr_m(ONE.get());
        f.fmul_m(THIRD.get());
        return f.pop();
    }
    let r = dist_to_mathematical_line_2d(rd(end, 0), rd(end, 4), edx, edy, rd(start, 0), rd(start, 4));
    f.push(X87::from_f64_exact(r));
    f.fld(rd(start, 0));
    f.fsub_m(rd(end, 0));
    f.fld(rd(start, 4));
    f.fsub_m(rd(end, 4));
    hypot_st1_st0(&mut f);
    f.fdivp(1);
    f.fmul_m(THIRD.get());
    f.pop()
}

/// `fld st(1); fmulp st(2); fld st0; fmul st, st1; faddp st(2); fxch st1; fsqrt; fstp st(1)`: with
/// `b` in ST0 and `a` in ST1, leaves `sqrt(a*a + b*b)` in ST0 (the two popped).
fn hypot_st1_st0(f: &mut Fpu) {
    f.fld_st(1);
    f.fmulp(2);
    f.fld_st(0);
    f.fmul_st(1);
    f.faddp(2);
    f.fxch(1);
    f.fsqrt();
    f.fstp_st(1);
}

/// `CCurves::CalcSpeedScaleFactor(start, end, sdx, sdy, edx, edy)` (0x43C710): `v =
/// CalcSpeedVariationInBend(..)`; `d1`, `d2` = the distances along each line to the other one (as
/// `DistForLineToCrossOtherLine`, -1.0 when parallel, stored f32 in the argument slots); both `> 0`:
/// `m = min(d1 < d2 ? d1 : d2, 5)` (5 unless `5 < m` is false), result `2m + (d2 - m) + (d1 - m)`;
/// else `|start - end|(2D) / (1 - v) + 0.0 + 0.0`.
#[hook(addr = 0x43C710, conv = cdecl, name = "CCurves::CalcSpeedScaleFactor", expect = "8B 44 24 18 8B 4C 24 14")]
pub fn calc_speed_scale_factor(
    start: GPtr<u8>,
    end: GPtr<u8>,
    sdx: f32,
    sdy: f32,
    edx: f32,
    edy: f32,
) -> X87 {
    let mut f = Fpu::new();
    let v = calc_speed_variation_in_bend_call(start, end, sdx, sdy, edx, edy).to_f64();
    f.push(X87::from_f64_exact(v));
    f.fld(sdx);
    f.fmul_m(edy);
    f.fld(sdy);
    f.fmul_m(edx);
    // ST0 = A (sdy*edx), ST1 = B (sdx*edy), ST2 = v
    f.fld_st(1);
    f.fsub_st(1);
    f.fcom_m(ZERO.get());
    let d1 = if !f.jp(0x44) {
        NEG_ONE.get()
    } else {
        f.fld(rd(start, 0));
        f.fsub_m(rd(end, 0));
        f.fmul_m(edy);
        f.fld(rd(start, 4));
        f.fsub_m(rd(end, 4));
        f.fmul_m(edx);
        f.fsubp(1);
        scale_by_neg_inv_cross(&mut f);
        f.fstp()
    };
    f.fstp_st(0);
    f.fchs();
    f.fxch(1);
    f.fchs();
    f.fsubp(1);
    f.fcom_m(ZERO.get());
    let d2 = if !f.jp(0x44) {
        NEG_ONE.get()
    } else {
        f.fld(rd(end, 0));
        f.fsub_m(rd(start, 0));
        f.fmul_m(sdy);
        f.fld(rd(end, 4));
        f.fsub_m(rd(start, 4));
        f.fmul_m(sdx);
        f.fsubp(1);
        scale_by_neg_inv_cross(&mut f);
        f.fstp()
    };
    f.fstp_st(0);
    // ST0 = v
    let pos = |f: &mut Fpu, d: f32| {
        f.fld(d);
        f.fcomp_m(ZERO.get());
        !f.jne(0x41)
    };
    if pos(&mut f, d1) && pos(&mut f, d2) {
        f.fstp_st(0);
        f.fld(d1);
        f.fcomp_m(d2);
        let m = if f.jp(0x05) { d2 } else { d1 };
        f.fld(m);
        f.fld(FIVE.get());
        f.fcomp_st(1);
        if !f.jp(0x05) {
            f.fstp_st(0);
            f.fld(FIVE.get());
        }
        f.fld(d1);
        f.fsub_st(1);
        let r1 = f.fstp();
        f.fld(d2);
        f.fsub_st(1);
        let r2 = f.fstp();
        f.fadd_st(0);
        f.fadd_m(r2);
        f.fadd_m(r1);
        return f.pop();
    }
    f.fld(rd(start, 0));
    f.fsub_m(rd(end, 0));
    f.fld(rd(start, 4));
    f.fsub_m(rd(end, 4));
    hypot_st1_st0(&mut f);
    f.fld(ONE.get());
    f.fsub_st(2);
    f.fdivp(1);
    f.fstp_st(1);
    f.fadd_m(ZERO.get());
    f.fadd_m(ZERO.get());
    f.pop()
}

/// `CCurves::CalcCurvePoint(const CVector& start, const CVector& end, const CVector& startDir,
/// const CVector& endDir, float time, int32 traversalTimeInMS, CVector& resultCoor, CVector& resultSpeed)`
/// (0x43C900, cdecl). A literal transcription of the bytes on the [`Fpu`] machine: `time` clamped to
/// [0, 1] (NaN -> 0), the speed variation (`CalcSpeedVariationInBend`), both line crossings inlined;
/// the straight path (a crossing <= 0 or NaN) through `CalcCorrectedDist`, else the bend with
/// `m = min(d1, d2, 5)` in three segments; the speed `Lerp(startDir, endDir, time) * total / (ms * 0.001)`
/// with `z = 0`. The `sNN` f32 values are the original's stack slots (`s48` .. `s54` its reused argument
/// slots).
#[hook(addr = 0x43C900, conv = cdecl, name = "CCurves::CalcCurvePoint", expect = "D9 44 24 14 83 EC 34")]
#[allow(clippy::too_many_arguments)]
pub fn calc_curve_point(
    start: GPtr<u8>,
    end: GPtr<u8>,
    sd: GPtr<u8>,
    ed: GPtr<u8>,
    time: f32,
    traversal_ms: i32,
    out: Vector,
    speed: GPtr<u8>,
) {
    let sd_vector = Vector::from(sd);
    let ed_vector = Vector::from(ed);
    let speed_vector = Vector::from(speed);
    let v = |p: GPtr<u8>, i: isize| rd::<f32>(p, 4 * i);
    let mut f = Fpu::new();
    // time clamp: `fcomp 0.0; test ah, 0x41; je` / `fcomp 1.0; test ah, 5; jnp`
    let mut time = time;
    f.fld(time);
    f.fcomp_m(ZERO.get());
    if f.jne(0x41) {
        time = ZERO.get();
    } else {
        f.fld(time);
        f.fcomp_m(ONE.get());
        if f.jp(0x5) {
            time = ONE.get();
        }
    }
    let sv = calc_speed_variation_in_bend_bits(
        start,
        end,
        f32::from_bits(sd_vector.x().bits().read()),
        f32::from_bits(sd_vector.y().bits().read()),
        f32::from_bits(ed_vector.x().bits().read()),
        f32::from_bits(ed_vector.y().bits().read()),
    ).to_f64();
    let mut s54 = X87::from_f64_exact(sv).to_f32();
    let mut s50: f32;
    let s48: f32;
    // first crossing (start, sd, end, ed)
    f.fld(v(ed, 1));
    f.fld(v(ed, 0));
    f.fld_st(1);
    f.fmul_m(v(sd, 0));
    f.fld_st(1);
    f.fmul_m(v(sd, 1));
    f.fsubp(1);
    f.fcom_m(ZERO.get());
    if !f.jp(0x44) {
        s50 = NEG_ONE.get();
    } else {
        f.fld(v(start, 0));
        f.fsub_m(v(end, 0));
        f.fmul_st(3);
        f.fld(v(start, 1));
        f.fsub_m(v(end, 1));
        f.fmul_st(3);
        f.fsubp(1);
        scale_by_neg_inv_cross(&mut f);
        s50 = f.fstp();
    }
    f.fstp_st(0);
    f.fstp_st(0);
    f.fstp_st(0);
    // second crossing (end, -ed, start, sd), left on the stack
    f.fld(v(sd, 1));
    f.fld(v(sd, 0));
    f.fld_st(1);
    f.fmul_m(v(ed, 0));
    f.fchs();
    f.fld_st(1);
    f.fmul_m(v(ed, 1));
    f.fchs();
    f.fsubp(1);
    f.fcom_m(ZERO.get());
    if !f.jp(0x44) {
        f.fstp_st(0);
        f.fstp_st(0);
        f.fstp_st(0);
        f.fld(NEG_ONE.get());
    } else {
        f.fld(v(end, 0));
        f.fsub_m(v(start, 0));
        f.fmulp(3);
        f.fld(v(end, 1));
        f.fsub_m(v(start, 1));
        f.fmul_st(2);
        f.fsubp(3);
        f.fld(NEG_ONE.get());
        f.fdiv_st(1);
        f.fmulp(3);
        f.fstp_st(0);
        f.fstp_st(0);
    }
    let straight = {
        f.fld(s50);
        f.fcomp_m(ZERO.get());
        f.jne(0x41)
    } || {
        f.fcom_m(ZERO.get());
        f.jne(0x41)
    };
    if straight {
        f.fstp_st(0);
        f.fld(v(start, 0));
        f.fsub_m(v(end, 0));
        f.fld(v(start, 1));
        f.fsub_m(v(end, 1));
        f.fld_st(1);
        f.fmulp(2);
        f.fld_st(0);
        f.fmul_st(1);
        f.faddp(2);
        f.fxch(1);
        f.fsqrt();
        f.fstp_st(1);
        s48 = f.fstp();
        f.fld(ONE.get());
        f.fsub_m(s54);
        f.fdivr_m(s48);
        s50 = f.fstp();
        f.fld(s50);
        f.fmul_m(time);
        let cur = f.fstp();
        // CalcCorrectedDist writes its interpolation into the speed-variation slot
        let mut our = [s54; 1];
        let cd = calc_corrected_dist_bits(
            cur.to_bits(),
            s50.to_bits(),
            s54.to_bits(),
            GPtr::from_raw(our.as_mut_ptr()),
        );
        s54 = our[0];
        f.push(X87::from_f64_exact(cd));
        f.fld_st(0);
        f.fmul_m(v(sd, 0));
        f.fld_st(1);
        f.fmul_m(v(sd, 1));
        f.fld_st(2);
        f.fmul_m(v(sd, 2));
        let s40 = f.fstp();
        f.fxch(1);
        f.fadd_m(v(start, 0));
        let s14 = f.fstp();
        f.fadd_m(v(start, 1));
        f.fld(s40);
        f.fadd_m(v(start, 2));
        let s1c = f.fstp();
        f.fxch(1);
        f.fsub_m(s48);
        f.fld_st(0);
        f.fmul_m(v(ed, 0));
        f.fld_st(1);
        f.fmul_m(v(ed, 1));
        let s30 = f.fstp();
        f.fxch(1);
        f.fmul_m(v(ed, 2));
        let s34 = f.fstp();
        f.fadd_m(v(end, 0));
        let s20 = f.fstp();
        f.fld(s30);
        f.fadd_m(v(end, 1));
        let s24 = f.fstp();
        f.fld(s34);
        f.fadd_m(v(end, 2));
        let s28 = f.fstp();
        f.fld(ONE.get());
        f.fsub_m(s54);
        let w = f.fst();
        f.fmul_m(s14);
        let s38 = f.fstp();
        f.fmul_m(w);
        f.fld(s1c);
        f.fmul_m(w);
        s50 = 0.0;
        f.fld(s20);
        f.fmul_m(s54);
        f.fld(s24);
        f.fmul_m(s54);
        f.fld(s28);
        f.fmul_m(s54);
        let s34 = f.fstp();
        f.fxch(1);
        f.fadd_m(s38);
        let rx = f.fstp();
        f.fadd_st(2);
        let ry = f.fstp();
        f.fld(s34);
        f.fadd_st(1);
        let rz = f.fstp();
        f.fstp_st(0);
        f.fstp_st(0);
        f.fld(ZERO.get());
        out.x().write(rx);
        out.y().write(ry);
        out.z().write(rz);
    } else {
        // m = min(d1, d2) (`test ah, 5; jp`: d1 >= d2 or unordered takes d2), then min(5, m)
        f.fld(s50);
        f.fcomp_st(1);
        s54 = if f.jp(0x5) { f.fst() } else { s50 };
        f.fld(FIVE.get());
        f.fcomp_m(s54);
        if !f.jp(0x5) {
            s54 = FIVE.get();
        }
        f.fld(s50);
        f.fsub_m(s54);
        s50 = f.fstp();
        f.fsub_m(s54);
        f.fld(s54);
        f.fadd_st(0);
        s48 = f.fst();
        f.fadd_st(1);
        f.fadd_m(s50);
        let s10 = f.fst();
        f.fmul_m(time);
        let s4c = f.fst();
        f.fcomp_m(s50);
        if !f.jp(0x5) {
            // on the first straight
            f.fld(s4c);
            f.fmul_m(v(sd, 0));
            f.fld(s4c);
            f.fmul_m(v(sd, 1));
            f.fld(s4c);
            f.fmul_m(v(sd, 2));
            let s34 = f.fstp();
            f.fxch(1);
            f.fadd_m(v(start, 0));
            let rx = f.fstp();
            f.fadd_m(v(start, 1));
            let ry = f.fstp();
            f.fld(s34);
            f.fadd_m(v(start, 2));
            let rz = f.fstp();
            out.x().write(rx);
            out.y().write(ry);
            out.z().write(rz);
        } else {
            f.fld(s48);
            f.fadd_m(s50);
            f.fcomp_m(s4c);
            f.fld(s4c);
            if f.jne(0x41) {
                // on the second straight
                f.fsub_m(s10);
                f.fld_st(0);
                f.fmul_m(v(ed, 0));
                f.fld_st(1);
                f.fmul_m(v(ed, 1));
                let s30 = f.fstp();
                f.fxch(1);
                f.fmul_m(v(ed, 2));
                let s34 = f.fstp();
                f.fadd_m(v(end, 0));
                let rx = f.fstp();
                f.fld(s30);
                f.fadd_m(v(end, 1));
                let ry = f.fstp();
                f.fld(s34);
                f.fadd_m(v(end, 2));
                let rz = f.fstp();
                out.x().write(rx);
                out.y().write(ry);
                out.z().write(rz);
            } else {
                // in the bend
                f.fsub_m(s50);
                f.fdiv_m(s48);
                f.fld(s50);
                f.fmul_m(v(sd, 0));
                f.fld(s50);
                f.fmul_m(v(sd, 1));
                f.fld(s50);
                f.fmul_m(v(sd, 2));
                let s34 = f.fstp();
                f.fxch(1);
                f.fadd_m(v(start, 0));
                let s38 = f.fstp();
                f.fadd_m(v(start, 1));
                f.fld(s34);
                f.fadd_m(v(start, 2));
                f.fld_st(3);
                f.fmul_m(v(ed, 0));
                f.fld_st(4);
                f.fmul_m(v(ed, 1));
                f.fld_st(5);
                f.fmul_m(v(ed, 2));
                let s34 = f.fstp();
                f.fld(v(end, 0));
                f.fsub_st(2);
                let s14 = f.fstp();
                f.fld(v(end, 1));
                f.fsub_st(1);
                let s18 = f.fstp();
                f.fstp_st(0);
                f.fstp_st(0);
                f.fld(v(end, 2));
                f.fsub_m(s34);
                let s1c = f.fstp();
                f.fld_st(2);
                f.fmul_m(v(sd, 0));
                f.fld_st(3);
                f.fmul_m(v(sd, 1));
                f.fld_st(4);
                f.fmul_m(v(sd, 2));
                let s34 = f.fstp();
                f.fxch(1);
                f.fmul_m(s54);
                let s20 = f.fstp();
                f.fmul_m(s54);
                f.fld(s34);
                f.fmul_m(s54);
                let s28 = f.fstp();
                f.fld(s20);
                f.fadd_m(s38);
                let s2c = f.fstp();
                f.fadd_st(2);
                let s30 = f.fstp();
                f.fld(s28);
                f.fadd_st(1);
                f.fstp_st(2);
                f.fstp_st(0);
                f.fld(ONE.get());
                f.fsub_st(2);
                f.fld_st(0);
                f.fld_st(0);
                f.fmul_m(v(ed, 0));
                f.fld_st(1);
                f.fmul_m(v(ed, 1));
                let s24 = f.fstp();
                f.fxch(1);
                f.fmul_m(v(ed, 2));
                let s28 = f.fstp();
                f.fmul_m(s54);
                f.fld(s24);
                f.fmul_m(s54);
                f.fld(s28);
                f.fmul_m(s54);
                let s40 = f.fstp();
                f.fld(s14);
                f.fsub_st(2);
                let s20 = f.fstp();
                f.fld(s18);
                f.fsub_st(1);
                let s24 = f.fstp();
                f.fstp_st(0);
                f.fstp_st(0);
                f.fld(s1c);
                f.fsub_m(s40);
                let s28 = f.fstp();
                f.fld(s2c);
                f.fmul_st(1);
                let s14 = f.fstp();
                f.fld(s30);
                f.fmul_st(1);
                let s18 = f.fstp();
                f.fxch(1);
                f.fmul_st(1);
                f.fxch(1);
                f.fstp_st(0);
                f.fld(s20);
                f.fmul_st(2);
                f.fld(s24);
                f.fmul_st(3);
                f.fld(s28);
                f.fmul_st(4);
                let s40 = f.fstp();
                f.fxch(1);
                f.fadd_m(s14);
                let rx = f.fstp();
                out.x().write(rx);
                f.fadd_m(s18);
                let ry = f.fstp();
                f.fld(s40);
                out.y().write(ry);
                f.fadd_st(1);
                let rz = f.fstp();
                f.fstp_st(0);
                out.z().write(rz);
                f.fstp_st(0);
            }
        }
    }
    // 0x43CDFB: the speed; the stack holds bend2 (0.0 on the straight path)
    f.fld(ONE.get());
    f.fsub_m(time);
    f.fld(s48);
    f.fadd_st(2);
    f.fadd_m(s50);
    f.fild(traversal_ms);
    f.fmul_m(rdata::ONE_THOUSANDTH.get()); // 0x858CDC: 0.001
    f.fld(time);
    f.fmul_m(v(ed, 0));
    f.fld_st(3);
    f.fmul_m(v(sd, 0));
    f.faddp(1);
    f.fmul_st(2);
    f.fdiv_st(1);
    speed_vector.x().write(f.fstp());
    f.fld(time);
    f.fmul_m(v(ed, 1));
    f.fxch(3);
    f.fmul_m(v(sd, 1));
    f.faddp(3);
    speed_vector.z().write(0.0);
    f.fxch(2);
    f.fmul_st(1);
    f.fdiv_st(2);
    speed_vector.y().write(f.fstp());
    f.fstp_st(1);
    f.fstp_st(0);
    f.fstp_st(0);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_DIST_FOR_LINE_TO_CROSS_OTHER_LINE,
    HOOK_CALC_CORRECTED_DIST,
    HOOK_CALC_SPEED_VARIATION_IN_BEND,
    HOOK_CALC_SPEED_SCALE_FACTOR,
    HOOK_CALC_CURVE_POINT,
];
