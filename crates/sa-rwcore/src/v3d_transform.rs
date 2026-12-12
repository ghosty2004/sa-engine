//! The VECTORMODULE transform functions `RwV3dTransformPoint(s)` / `RwV3dTransformVector(s)` dispatch to
//! (`V + 8 .. V + 0x14`, set by `_rwVectorSetMultFn`): the x87 defaults (0x7ED670..0x7ED905) and the SSE
//! versions the D3D9 driver installs on a CPU with SSE (0x80D070..0x80D3E0). Ported from the 1.0 US bytes
//! (RenderWare is not reversed in gta-reversed).
//!
//! The x87 versions keep the original's mix of 80-bit sums and f32 spills: x·right.y / x·right.z (points) or
//! x·right.y / x·right.z (vectors) go through a stack f32 before the sums that use them, and the y sum of a
//! point / the z sum of a vector is spilled once more before its last term. Every input component is read
//! before the first store (in place is allowed). The SSE versions compute in single precision per lane:
//! points `(z·at + y·up) + (x·right + pos)`, vectors `z·at + (y·up + x·right)`; their loops are `dec; jne`
//! on the count (0 wraps, as in the original).

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::x87::X87;

use crate::common::{f32_of, rd, wr, x};

/// The f32 at `m + off`.
fn m(mat: GPtr<u8>, off: isize) -> f32 {
    rd::<f32>(mat, off)
}

/// One point of `_rwV3dTransformPointDefault` / `_rwV3dTransformPointsDefault` (`inp` → `out`).
fn x87_point(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) {
    let vx = x(rd::<f32>(inp, 0));
    let (vy, vz) = (rd::<f32>(inp, 4), rd::<f32>(inp, 8));
    let a = vx.fmul_m(m(mat, 0));
    let t1 = f32_of(x(m(mat, 4)).fmul(vx));
    let t2 = f32_of(x(m(mat, 8)).fmul(vx));
    let s0 = x(m(mat, 0x10)).fmul_m(vy).fadd(a);
    let s1 = x(m(mat, 0x14)).fmul_m(vy).fadd_m(t1);
    let s2 = x(m(mat, 0x18)).fmul_m(vy).fadd_m(t2);
    let t1 = f32_of(x(m(mat, 0x24)).fmul_m(vz).fadd(s1));
    let s2 = x(m(mat, 0x28)).fmul_m(vz).fadd(s2);
    let ox = x(m(mat, 0x20)).fmul_m(vz).fadd(s0).fadd_m(m(mat, 0x30));
    wr::<f32>(out, 0, f32_of(ox));
    wr::<f32>(out, 4, f32_of(x(m(mat, 0x34)).fadd_m(t1)));
    wr::<f32>(out, 8, f32_of(x(m(mat, 0x38)).fadd(s2)));
}

/// One vector of `_rwV3dTransformVectorDefault` / `_rwV3dTransformVectorsDefault` (`inp` → `out`).
fn x87_vector(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) {
    let vx = x(rd::<f32>(inp, 0));
    let (vy, vz) = (rd::<f32>(inp, 4), rd::<f32>(inp, 8));
    let a = vx.fmul_m(m(mat, 0));
    let t1 = f32_of(x(m(mat, 4)).fmul(vx));
    let t2 = f32_of(x(m(mat, 8)).fmul(vx));
    let s0: X87 = x(m(mat, 0x10)).fmul_m(vy).fadd(a);
    let s1 = x(m(mat, 0x14)).fmul_m(vy).fadd_m(t1);
    let t2 = f32_of(x(m(mat, 0x18)).fmul_m(vy).fadd_m(t2));
    wr::<f32>(out, 0, f32_of(x(m(mat, 0x20)).fmul_m(vz).fadd(s0)));
    wr::<f32>(out, 4, f32_of(x(m(mat, 0x24)).fmul_m(vz).fadd(s1)));
    wr::<f32>(out, 8, f32_of(x(m(mat, 0x28)).fmul_m(vz).fadd_m(t2)));
}

/// `_rwV3dTransformPointsDefault(out, in, n, m)` (0x7ED670): `n <= 0` does nothing; returns `out`.
#[hook(addr = 0x7ED670, conv = cdecl, name = "_rwV3dTransformPointsDefault", expect = "8B 54 24 04 56 8B 74 24 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_v3d_transform_points_default(out: GPtr<u8>, inp: GPtr<u8>, n: i32, mat: GPtr<u8>) -> GPtr<u8> {
    for i in 0..n.max(0) as isize {
        x87_point(out.byte_add(i * 0xC), inp.byte_add(i * 0xC), mat);
    }
    out
}

/// `_rwV3dTransformPointDefault(out, in, m)` (0x7ED730): returns `out`.
#[hook(addr = 0x7ED730, conv = cdecl, name = "_rwV3dTransformPointDefault", expect = "51 8B 44 24 0C 8B 4C 24 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_v3d_transform_point_default(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) -> GPtr<u8> {
    x87_point(out, inp, mat);
    out
}

/// `_rwV3dTransformVectorsDefault(out, in, n, m)` (0x7ED7D0): `n <= 0` does nothing; returns `out`.
#[hook(addr = 0x7ED7D0, conv = cdecl, name = "_rwV3dTransformVectorsDefault", expect = "8B 54 24 04 56 8B 74 24 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_v3d_transform_vectors_default(out: GPtr<u8>, inp: GPtr<u8>, n: i32, mat: GPtr<u8>) -> GPtr<u8> {
    for i in 0..n.max(0) as isize {
        x87_vector(out.byte_add(i * 0xC), inp.byte_add(i * 0xC), mat);
    }
    out
}

/// `_rwV3dTransformVectorDefault(out, in, m)` (0x7ED880): returns `out`.
#[hook(addr = 0x7ED880, conv = cdecl, name = "_rwV3dTransformVectorDefault", expect = "51 8B 44 24 0C 8B 4C 24 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_v3d_transform_vector_default(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) -> GPtr<u8> {
    x87_vector(out, inp, mat);
    out
}

/// One SSE point or vector: lane `k` of `(z·at + y·up) + (x·right + pos)` (points) or `z·at + (y·up + x·right)`
/// (vectors); the matrix rows are read before the input.
fn sse_one(out: GPtr<u8>, inp: GPtr<u8>, rows: &[[f32; 3]; 4], point: bool) {
    let (vx, vy, vz) = (rd::<f32>(inp, 0), rd::<f32>(inp, 4), rd::<f32>(inp, 8));
    let mut r = [0f32; 3];
    for (k, o) in r.iter_mut().enumerate() {
        let (a, b, c) = (vx * rows[0][k], vy * rows[1][k], vz * rows[2][k]);
        *o = if point { (c + b) + (a + rows[3][k]) } else { c + (b + a) };
    }
    for (k, v) in r.into_iter().enumerate() {
        wr::<f32>(out, 4 * k as isize, v);
    }
}

/// The right / up / at / pos rows of an `RwMatrix` (the flag / pad words are not used).
fn sse_rows(mat: GPtr<u8>, point: bool) -> [[f32; 3]; 4] {
    let mut rows = [[0f32; 3]; 4];
    for (i, row) in rows.iter_mut().enumerate().take(if point { 4 } else { 3 }) {
        for (k, v) in row.iter_mut().enumerate() {
            *v = m(mat, (i * 0x10 + k * 4) as isize);
        }
    }
    rows
}

/// The SSE loops: `n` elements, counted down with `dec; jne` (0 wraps).
fn sse_many(out: GPtr<u8>, inp: GPtr<u8>, n: i32, mat: GPtr<u8>, point: bool) -> GPtr<u8> {
    let rows = sse_rows(mat, point);
    let mut c = n as u32;
    let mut i = 0isize;
    loop {
        sse_one(out.byte_add(i * 0xC), inp.byte_add(i * 0xC), &rows, point);
        i += 1;
        c = c.wrapping_sub(1);
        if c == 0 {
            break;
        }
    }
    out
}

/// `_rwSSEV3dTransformPoints(out, in, n, m)` (0x80D070): returns `out`.
#[hook(addr = 0x80D070, conv = cdecl, name = "_rwSSEV3dTransformPoints", expect = "55 8B EC 56 57 8B 45 14",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_sse_v3d_transform_points(out: GPtr<u8>, inp: GPtr<u8>, n: i32, mat: GPtr<u8>) -> GPtr<u8> {
    sse_many(out, inp, n, mat, true)
}

/// `_rwSSEV3dTransformVectors(out, in, n, m)` (0x80D180): returns `out`.
#[hook(addr = 0x80D180, conv = cdecl, name = "_rwSSEV3dTransformVectors", expect = "55 8B EC 56 57 8B 45 14",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_sse_v3d_transform_vectors(out: GPtr<u8>, inp: GPtr<u8>, n: i32, mat: GPtr<u8>) -> GPtr<u8> {
    sse_many(out, inp, n, mat, false)
}

/// `_rwSSEV3dTransformPoint(out, in, m)` (0x80D280): returns `out`.
#[hook(addr = 0x80D280, conv = cdecl, name = "_rwSSEV3dTransformPoint", expect = "55 8B EC 8B 45 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_sse_v3d_transform_point(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) -> GPtr<u8> {
    sse_one(out, inp, &sse_rows(mat, true), true);
    out
}

/// `_rwSSEV3dTransformVector(out, in, m)` (0x80D370): returns `out`.
#[hook(addr = 0x80D370, conv = cdecl, name = "_rwSSEV3dTransformVector", expect = "55 8B EC 8B 45 10",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn rw_sse_v3d_transform_vector(out: GPtr<u8>, inp: GPtr<u8>, mat: GPtr<u8>) -> GPtr<u8> {
    sse_one(out, inp, &sse_rows(mat, false), false);
    out
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RW_V3D_TRANSFORM_POINTS_DEFAULT,
    HOOK_RW_V3D_TRANSFORM_POINT_DEFAULT,
    HOOK_RW_V3D_TRANSFORM_VECTORS_DEFAULT,
    HOOK_RW_V3D_TRANSFORM_VECTOR_DEFAULT,
    HOOK_RW_SSE_V3D_TRANSFORM_POINTS,
    HOOK_RW_SSE_V3D_TRANSFORM_VECTORS,
    HOOK_RW_SSE_V3D_TRANSFORM_POINT,
    HOOK_RW_SSE_V3D_TRANSFORM_VECTOR,
];
