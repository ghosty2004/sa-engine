//! PORT-RW-4 module `d3d9vsmat`: the D3D9 vertex-shader matrix helpers (`_rwD3D9VS*`, 0x764650..0x765020)
//! and the vertex-shader constant uploads (`_rpD3D9VertexShaderUpdate*` / `Set*Matrix`, 0x761720..0x761C25).
//! Ported from the 1.0 US bytes; `docs/re/specs/RW/RwD3D9VertexShader*.md` as reading aids.
//!
//! State: the active world `RwMatrix*` (NULL = identity) and its D3DMATRIX copy (rows 0..3, the w column
//! keeps its image values 0, 0, 0, 1); the cached inverse world (its storage or the identity), normal
//! matrix (its storage, the inverse's or the identity) and orthonormalised world; the view and projection
//! D3DMATRIXes of `d3d9sys`, their product and its pointer (NULL = recompute).
//!
//! The default lighting callback of the vertex-shader pipelines (0x761170) fills the light constants that
//! `_rpD3D9VertexShaderUpdateLightsColors` scales and uploads.
//!
//! D3DX helpers linked into the exe are called by address (stdcall) and the D3D9 constant uploads through
//! the device vtable (`SetVertexShaderConstantF`, +0x178), with the original arguments and order.
//! Local matrices are 16-byte aligned (the SSE multiply kernel may be reached through `RwMatrixMultiply`).
//! Pads that the multiply kernel leaves unwritten in the originals' stack temporaries are 0 here; every
//! such pad is overwritten or dropped before it reaches memory outside the function.
//!
//! Not reproduced (stack only): `_rpD3D9VertexShaderUpdateMaterialColor` keeps its integer temporaries in
//! its `color` argument slot; `_rpD3D9VertexShaderUpdateFogData` stores the fog density over its `desc`
//! argument slot, and with fog mode 0 uploads its 4 uninitialised stack floats (here: zeros).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, Global, GlobalDesc};
use sa_core::rdata::{NINE_HUNDRED_NINETY_NINE_THOUSANDTHS, ONE_OVER_255};
use sa_core::shared_globals::RW_D3D9_DEVICE;
use sa_core::view::{Field, View};
use sa_core::views::{RpAtomic, RpGeometry, RwLlLink, RwMatrix, RwSphere, RwV3d};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, p8, rd, rw_globals, wr, x};
use crate::d3d9light::light_ltm;
use crate::d3d9sys::{ACTIVE_VIEW_PROJ_TRANSFORM, PROJ_TRANSFORM, VIEW_TRANSFORM};
use crate::views::{
    D3dMatrix, RpD3D9VertexShaderDescriptor, RpD3D9VertexShaderDispatchDescriptor, RpLight, RpLightTie, RpTie, RpWorld,
    RpWorldSector, RwRgbaReal,
};

/// `rwMATRIXINTERNALIDENTITY`.
const MAT_IDENTITY: u32 = 0x20000;
/// 1.0f (0x858624).
const ONE: f32 = 1.0;
/// 1/sqrt(3) (`0x3F13CD3A`), the probe vector of `_rwD3D9VSGetRadiusInLocalSpace`.
const INV_SQRT3_BITS: u32 = 0x3F13_CD3A;
const ONE_BITS: u32 = 0x3F80_0000;
const HALF_BITS: u32 = 0x3F00_0000;
const MINUS_HALF_BITS: u32 = 0xBF00_0000;
/// The D3DMATRIX identity.
const D3D_IDENTITY: [u32; 16] = [ONE_BITS, 0, 0, 0, 0, ONE_BITS, 0, 0, 0, 0, ONE_BITS, 0, 0, 0, 0, ONE_BITS];

sa_core::globals! {
    list VSMAT_GLOBALS;
    /// The active world matrix (`RwMatrix*`, NULL = identity)
    static ACTIVE_WORLD @ 0xC94C70: u32 = 0;
    /// The cached inverse world matrix
    static INVERSE_CACHE @ 0xC94C74: u32 = 0;
    /// The cached normal matrix
    static NORMAL_CACHE @ 0xC94C78: u32 = 0;
    /// The cached orthonormalised world matrix
    static ORTHO_CACHE @ 0xC94C7C: u32 = 0;
    /// The active world matrix as a D3DMATRIX
    static WORLD_MATRIX @ 0x8D7390: [u32; 16] = D3D_IDENTITY;
    /// The inverse world matrix's storage
    static INVERSE_MATRIX @ 0x8D73D0: [u32; 16] = D3D_IDENTITY;
    /// The normal matrix's storage
    static NORMAL_MATRIX @ 0x8D7410: [u32; 16] = D3D_IDENTITY;
    /// The orthonormalised world matrix's storage
    static ORTHO_MATRIX @ 0x8D7450: [u32; 16] = D3D_IDENTITY;
    /// The identity (.rdata), its `RwMatrix` flags dword `rwMATRIXINTERNALIDENTITY | rwMATRIXTYPEORTHONORMAL`
    static IDENTITY @ 0x8753D0: [u32; 16] = [
        ONE_BITS, 0, 0, 0x2_0003, 0, ONE_BITS, 0, 0, 0, 0, ONE_BITS, 0, 0, 0, 0, ONE_BITS,
    ];
    /// View * projection
    static VIEW_PROJ_MATRIX @ 0xC94C30: [u32; 16] = [0; 16];
    /// The environment-map texture matrix (.rdata)
    static ENV_TEX_MATRIX @ 0x875250: [u32; 16] = [
        HALF_BITS, 0, 0, 0, 0, MINUS_HALF_BITS, 0, 0, 0, 0, ONE_BITS, 0, 0, 0, 0, 0,
    ];
    /// A hard spot's falloff scale (999.99994, .rdata)
    static HARD_CONE_SCALE @ 0x875290: f32 = f32::from_bits(HARD_CONE_SCALE_BITS);
    /// The fog density scale (1 / ln 2, .rdata)
    static FOG_DENSITY_SCALE @ 0x875294: f32 = f32::from_bits(0x3FB8_AA3B);
}

use crate::bindings::matrix_ortho_normalize as rw_matrix_ortho_normalize;
use crate::bindings::frame_get_ltm as rw_frame_get_ltm;
use crate::bindings::get_render_state as rw_d3d9_get_render_state;
use crate::bindings::{
    atomic_get_world_bounding_sphere, rp_light_get_cone_angle, rw_inv_sqrt, rw_matrix_invert, rw_matrix_multiply,
};
use crate::d3d9pipe::squared_distance;
orig! {
    /// `D3DXMatrixMultiply(out, a, b)` (0x7672E1)
    pub fn d3dx_matrix_multiply(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) -> GPtr<u8> = stdcall 0x7672E1 => unported;
    /// `D3DXMatrixMultiplyTranspose(out, a, b)` (0x7676C7)
    pub fn d3dx_matrix_multiply_transpose(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) -> GPtr<u8> = stdcall 0x7676C7 => unported;
    /// `D3DXMatrixTranspose(out, m)` (0x7675EE)
    pub fn d3dx_matrix_transpose(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> = stdcall 0x7675EE => unported;
    /// `D3DXVec3TransformNormal(out, v, m)` (0x766AB7)
    pub fn d3dx_vec3_transform_normal(out: GPtr<u8>, v: GPtr<u8>, m: GPtr<u8>) -> u32 = stdcall 0x766AB7 => unported;
    /// `D3DXVec3TransformCoord(out, v, m)` (0x766A32)
    pub fn d3dx_vec3_transform_coord(out: GPtr<u8>, v: GPtr<u8>, m: GPtr<u8>) -> u32 = stdcall 0x766A32 => unported;
    /// `IDirect3DDevice9::SetVertexShaderConstantF(reg, data, count)` (vtable +0x178)
    pub fn device_set_vs_constant_f(dev: GPtr<u8>, reg: u32, data: GPtr<u8>, count: u32) -> i32 = stdcall vslot 0x178 => unported;

    /// `_rwD3D9MatrixInvertOrthonormal` (0x764890)
    fn invert_orthonormal_call(dst: GPtr<u8>, src: GPtr<u8>) -> u32 = cdecl 0x764890 => rw_d3d9_matrix_invert_orthonormal;
    /// `_rwD3D9VSGetNormalInLocalSpace` (0x764D30)
    fn get_normal_in_local_space_call(v: GPtr<u8>, out: GPtr<u8>) -> u32 = cdecl 0x764D30 => vs_get_normal_in_local_space;
    /// `_rwD3D9VSGetRadiusInLocalSpace` (0x764F60)
    fn get_radius_in_local_space_call(radius: f32, out: GPtr<u8>) = cdecl 0x764F60 => vs_get_radius_in_local_space;
    /// `_rwD3D9VSGetPointInLocalSpace` (0x764E70)
    fn get_point_in_local_space_call(v: GPtr<u8>, out: GPtr<u8>) -> u32 = cdecl 0x764E70 => vs_get_point_in_local_space;
    /// `_rwD3D9VSGetWorldNormalizedTransposeMatrix` (0x764C60)
    fn get_world_normalized_transpose_call(out: GPtr<u8>) -> u32 = cdecl 0x764C60 => vs_get_world_normalized_transpose_matrix;
    /// `_rwD3D9VSGetWorldNormalizedMultiplyTransposeMatrix` (0x764A70)
    fn get_world_normalized_multiply_transpose_call(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> = cdecl 0x764A70 => vs_get_world_normalized_multiply_transpose_matrix;
    /// `_rwD3D9VSGetWorldNormalizedViewMultiplyTransposeMatrix` (0x764B50)
    fn get_world_normalized_view_multiply_transpose_call(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> = cdecl 0x764B50 => vs_get_world_normalized_view_multiply_transpose_matrix;
    /// `_rwD3D9VSGetWorldMultiplyTransposeMatrix` (0x764960)
    fn get_world_multiply_transpose_call(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> = cdecl 0x764960 => vs_get_world_multiply_transpose_matrix;
}

/// A 16-byte aligned local D3DMATRIX / RwMatrix.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct Mat([u32; 16]);

impl Mat {
    fn new() -> Mat {
        Mat([0; 16])
    }
    fn p(&mut self) -> GPtr<u8> {
        GPtr::from_raw(self.0.as_mut_ptr()).cast()
    }
}

fn device() -> GPtr<u8> {
    RW_D3D9_DEVICE.get()
}

fn world() -> GPtr<u8> {
    p8(ACTIVE_WORLD.get())
}

/// A matrix global's storage.
fn matrix(m: &Global<[u32; 16]>) -> GPtr<u8> {
    m.ptr().cast()
}

/// A matrix global's address, as the caches hold it.
fn cached(m: &Global<[u32; 16]>) -> u32 {
    matrix(m).addr() as u32
}

/// `world != NULL && !(world.flags & rwMATRIXINTERNALIDENTITY)`.
fn world_not_identity(w: GPtr<u8>) -> bool {
    !w.is_null() && RwMatrix::from(w).flags().read() & MAT_IDENTITY != MAT_IDENTITY
}

/// `(flags & 3) == 3` (orthonormal), as `and reg, 3; cmp reg8, 3`.
fn is_orthonormal(w: GPtr<u8>) -> bool {
    RwMatrix::from(w).flags().read() & 3 == 3
}

/// The w column of a matrix at `m` = (0, 0, 0, 1.0f).
fn fix_w_column(m: GPtr<u8>) {
    let m = D3dMatrix::from(m);
    m.m14().bits().write(0);
    m.m24().bits().write(0);
    m.m34().bits().write(0);
    m.m44().bits().write(ONE_BITS);
}

/// Row 3 of a D3DMATRIX at `m` = (0, 0, 0, 1.0f).
fn fix_row3(m: GPtr<u8>) {
    let m = D3dMatrix::from(m);
    m.m41().bits().write(0);
    m.m42().bits().write(0);
    m.m43().bits().write(0);
    m.m44().bits().write(ONE_BITS);
}

/// The w column of a matrix at `m` = (0, 0, 0, 1.0f), stored from the bottom up.
fn fix_w_column_reversed(m: GPtr<u8>) {
    let m = D3dMatrix::from(m);
    m.m44().bits().write(ONE_BITS);
    m.m34().bits().write(0);
    m.m24().bits().write(0);
    m.m14().bits().write(0);
}

/// `RwMatrixInvert(inverse, world)` with its w column fixed, cached; returns the inverse.
fn inverse_general(w: GPtr<u8>) -> GPtr<u8> {
    rw_matrix_invert(matrix(&INVERSE_MATRIX), w);
    fix_w_column(matrix(&INVERSE_MATRIX));
    INVERSE_CACHE.set(cached(&INVERSE_MATRIX));
    matrix(&INVERSE_MATRIX)
}

/// The orthonormalised world cache: computed into its storage when the cache is NULL; returns the cache.
fn ortho_cache(w: GPtr<u8>) -> GPtr<u8> {
    let c = ORTHO_CACHE.get();
    if c != 0 {
        return p8(c);
    }
    rw_matrix_ortho_normalize(matrix(&ORTHO_MATRIX), w);
    fix_w_column(matrix(&ORTHO_MATRIX));
    ORTHO_CACHE.set(cached(&ORTHO_MATRIX));
    matrix(&ORTHO_MATRIX)
}

fn copy16(dst: GPtr<u8>, src: GPtr<u8>) {
    for k in 0..16 {
        wr::<u32>(dst, k * 4, rd::<u32>(src, k * 4));
    }
}

/// `_rwD3D9VSSetActiveWorldMatrix(m)` (0x764650): [0xC94C70] = m; m's right/up/at/pos copied into the rows of
/// 0x8D7390; the three caches cleared. EAX: m's dword +0x38, or 0.
#[hook(addr = 0x764650, conv = cdecl, name = "_rwD3D9VSSetActiveWorldMatrix", expect = "55 8B EC 8B 45 08")]
pub fn vs_set_active_world_matrix(m: GPtr<u8>) -> u32 {
    ACTIVE_WORLD.set(m.addr() as u32);
    let mut eax = 0;
    if !m.is_null() {
        let d = matrix(&WORLD_MATRIX);
        for row in 0..4isize {
            for k in 0..3isize {
                let v = rd::<u32>(m, row * 0x10 + k * 4);
                wr::<u32>(d, row * 0x10 + k * 4, v);
                eax = v;
            }
        }
    }
    INVERSE_CACHE.set(0);
    NORMAL_CACHE.set(0);
    ORTHO_CACHE.set(0);
    eax
}

/// `_rwD3D9VSGetComposedTransformMatrix(out)` (0x7646E0): view*projection recomputed into 0xC94C30 when
/// [0xC97C64] is NULL; out = transpose(world * viewProj) or transpose(viewProj).
#[hook(addr = 0x7646E0, conv = cdecl, name = "_rwD3D9VSGetComposedTransformMatrix", expect = "55 8B EC A1 64 7C C9 00")]
pub fn vs_get_composed_transform_matrix(out: GPtr<u8>) -> GPtr<u8> {
    let mut vp = ACTIVE_VIEW_PROJ_TRANSFORM.get();
    if vp == 0 {
        d3dx_matrix_multiply(matrix(&VIEW_PROJ_MATRIX), VIEW_TRANSFORM.ptr().cast::<u8>(), PROJ_TRANSFORM.ptr().cast::<u8>());
        vp = cached(&VIEW_PROJ_MATRIX);
        ACTIVE_VIEW_PROJ_TRANSFORM.set(vp);
    }
    if ACTIVE_WORLD.get() != 0 {
        d3dx_matrix_multiply_transpose(out, matrix(&WORLD_MATRIX), p8(vp))
    } else {
        d3dx_matrix_transpose(out, p8(vp))
    }
}

/// `_rwD3D9VSGetWorldViewTransposedMatrix(out)` (0x764730): transpose(world * view) or transpose(view).
#[hook(addr = 0x764730, conv = cdecl, name = "_rwD3D9VSGetWorldViewTransposedMatrix", expect = "55 8B EC A1 70 4C C9 00")]
pub fn vs_get_world_view_transposed_matrix(out: GPtr<u8>) -> GPtr<u8> {
    if ACTIVE_WORLD.get() != 0 {
        d3dx_matrix_multiply_transpose(out, matrix(&WORLD_MATRIX), VIEW_TRANSFORM.ptr().cast::<u8>())
    } else {
        d3dx_matrix_transpose(out, VIEW_TRANSFORM.ptr().cast::<u8>())
    }
}

/// `_rwD3D9VSGetWorldViewMatrix(out)` (0x764760): `RwMatrixMultiply(out, world, view)` with the w column
/// fixed, or a copy of the view matrix (EAX 0).
#[hook(addr = 0x764760, conv = cdecl, name = "_rwD3D9VSGetWorldViewMatrix", expect = "A1 70 4C C9 00")]
pub fn vs_get_world_view_matrix(out: GPtr<u8>) -> u32 {
    let w = world();
    if !w.is_null() {
        let r = rw_matrix_multiply(out, w, VIEW_TRANSFORM.ptr().cast::<u8>());
        fix_w_column(out);
        r.addr() as u32
    } else {
        copy16(out, VIEW_TRANSFORM.ptr().cast::<u8>());
        0
    }
}

/// `_rwD3D9VSGetInverseWorldMatrix(out)` (0x7647B0): the cached inverse, or identity (both caches), or the
/// orthonormal inverse (both caches), or the general inverse with its w column fixed (inverse cache only);
/// 16 dwords copied to out. EAX is left undefined on the cached path (void).
#[hook(addr = 0x7647B0, conv = cdecl, name = "_rwD3D9VSGetInverseWorldMatrix", expect = "55 8B EC 56 8B 35 74 4C C9 00")]
pub fn vs_get_inverse_world_matrix(out: GPtr<u8>) {
    let c = INVERSE_CACHE.get();
    let src = if c != 0 {
        p8(c)
    } else {
        let w = world();
        if !world_not_identity(w) {
            NORMAL_CACHE.set(cached(&IDENTITY));
            INVERSE_CACHE.set(cached(&IDENTITY));
            matrix(&IDENTITY)
        } else if is_orthonormal(w) {
            invert_orthonormal_call(matrix(&INVERSE_MATRIX), w);
            NORMAL_CACHE.set(cached(&INVERSE_MATRIX));
            INVERSE_CACHE.set(cached(&INVERSE_MATRIX));
            matrix(&INVERSE_MATRIX)
        } else {
            inverse_general(w)
        }
    };
    copy16(out, src);
}

/// `_rwD3D9MatrixInvertOrthonormal(dst, src)` (0x764890): transposed rotation, pos = -(R^T pos) per row
/// (x87, `(p.y*r.y + p.x*r.x) + p.z*r.z` grouping); dst pads untouched. EAX = src's dword +0x28.
/// Reads and writes interleave as in the original (dst == src behaves the same).
#[hook(addr = 0x764890, conv = cdecl, name = "_rwD3D9MatrixInvertOrthonormal", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn rw_d3d9_matrix_invert_orthonormal(dst: GPtr<u8>, src: GPtr<u8>) -> u32 {
    let (d, s) = (RwMatrix::from(dst), RwMatrix::from(src));
    let pos = s.pos();
    // row 0
    let a = x(pos.y().read()).fmul_m(s.right().y().read());
    let b = x(pos.x().read()).fmul_m(s.right().x().read());
    let sum = a.fadd(b);
    let c = x(pos.z().read()).fmul_m(s.right().z().read());
    d.pos().x().write(f32_of(sum.fadd(c).fchs()));
    d.right().x().bits().write(s.right().x().bits().read());
    d.up().x().bits().write(s.right().y().bits().read());
    d.forward().x().bits().write(s.right().z().bits().read());
    // row 1
    let a = x(pos.x().read()).fmul_m(s.up().x().read());
    let b = x(s.up().y().read()).fmul_m(pos.y().read());
    let sum = a.fadd(b);
    let c = x(pos.z().read()).fmul_m(s.up().z().read());
    d.pos().y().write(f32_of(sum.fadd(c).fchs()));
    d.right().y().bits().write(s.up().x().bits().read());
    d.up().y().bits().write(s.up().y().bits().read());
    d.forward().y().bits().write(s.up().z().bits().read());
    // row 2
    let a = x(pos.x().read()).fmul_m(s.forward().x().read());
    let b = x(s.forward().y().read()).fmul_m(pos.y().read());
    let sum = a.fadd(b);
    let c = x(pos.z().read()).fmul_m(s.forward().z().read());
    d.pos().z().write(f32_of(sum.fadd(c).fchs()));
    d.right().z().bits().write(s.forward().x().bits().read());
    d.up().z().bits().write(s.forward().y().bits().read());
    let e = s.forward().z().bits().read();
    d.forward().z().bits().write(e);
    e
}

/// `_rwD3D9VSGetWorldMultiplyMatrix(out, m)` (0x764920): `RwMatrixMultiply(out, world, m)` (no identity
/// test), or a copy of m (EAX 0).
#[hook(addr = 0x764920, conv = cdecl, name = "_rwD3D9VSGetWorldMultiplyMatrix", expect = "A1 70 4C C9 00")]
pub fn vs_get_world_multiply_matrix(out: GPtr<u8>, m: GPtr<u8>) -> u32 {
    let w = world();
    if !w.is_null() {
        rw_matrix_multiply(out, w, m).addr() as u32
    } else {
        copy16(out, m);
        0
    }
}

/// `_rwD3D9VSGetWorldMultiplyTransposeMatrix(out, m)` (0x764960): transpose(world * m) (non-identity world)
/// or transpose(m); row 3 of out = (0, 0, 0, 1).
#[hook(addr = 0x764960, conv = cdecl, name = "_rwD3D9VSGetWorldMultiplyTransposeMatrix", expect = "A1 70 4C C9 00")]
pub fn vs_get_world_multiply_transpose_matrix(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let w = world();
    let mut t = Mat::new();
    let src = if world_not_identity(w) {
        rw_matrix_multiply(t.p(), w, m);
        t.p()
    } else {
        m
    };
    let r = d3dx_matrix_transpose(out, src);
    fix_row3(out);
    r
}

/// `_rwD3D9VSGetWorldViewMultiplyTransposeMatrix(out, m)` (0x7649D0): transpose((world * view) * m) or
/// transpose(view * m), with the product's w column set to (0, 0, 0, 1) before transposing.
#[hook(addr = 0x7649D0, conv = cdecl, name = "_rwD3D9VSGetWorldViewMultiplyTransposeMatrix", expect = "55 8B EC 83 E4 F0")]
pub fn vs_get_world_view_multiply_transpose_matrix(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let w = world();
    let (mut l0, mut l1) = (Mat::new(), Mat::new());
    if world_not_identity(w) {
        rw_matrix_multiply(l1.p(), w, VIEW_TRANSFORM.ptr().cast::<u8>());
        rw_matrix_multiply(l0.p(), l1.p(), m);
    } else {
        rw_matrix_multiply(l0.p(), VIEW_TRANSFORM.ptr().cast::<u8>(), m);
    }
    let p = l0.p();
    fix_w_column_reversed(p);
    d3dx_matrix_transpose(out, p)
}

/// `_rwD3D9VSGetWorldNormalizedMultiplyTransposeMatrix(out, m)` (0x764A70): transpose(W * m) with W the
/// orthonormal world or the cached orthonormalised world, or transpose(m); row 3 = (0, 0, 0, 1).
#[hook(addr = 0x764A70, conv = cdecl, name = "_rwD3D9VSGetWorldNormalizedMultiplyTransposeMatrix", expect = "55 8B EC 83 EC 40")]
pub fn vs_get_world_normalized_multiply_transpose_matrix(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let w = world();
    let mut t = Mat::new();
    let src = if world_not_identity(w) {
        let wm = if is_orthonormal(w) { w } else { ortho_cache(w) };
        rw_matrix_multiply(t.p(), wm, m);
        t.p()
    } else {
        m
    };
    let r = d3dx_matrix_transpose(out, src);
    fix_row3(out);
    r
}

/// `_rwD3D9VSGetWorldNormalizedViewMultiplyTransposeMatrix(out, m)` (0x764B50): transpose((W * view) * m)
/// (W as in 0x764A70) or transpose(view * m); product w column (0, 0, 0, 1) before transposing.
#[hook(addr = 0x764B50, conv = cdecl, name = "_rwD3D9VSGetWorldNormalizedViewMultiplyTransposeMatrix", expect = "55 8B EC 83 E4 F0")]
pub fn vs_get_world_normalized_view_multiply_transpose_matrix(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let w = world();
    let (mut l0, mut l1) = (Mat::new(), Mat::new());
    if world_not_identity(w) {
        let wm = if is_orthonormal(w) { w } else { ortho_cache(w) };
        rw_matrix_multiply(l1.p(), wm, VIEW_TRANSFORM.ptr().cast::<u8>());
        rw_matrix_multiply(l0.p(), l1.p(), m);
    } else {
        rw_matrix_multiply(l0.p(), VIEW_TRANSFORM.ptr().cast::<u8>(), m);
    }
    let p = l0.p();
    fix_w_column_reversed(p);
    d3dx_matrix_transpose(out, p)
}

/// `_rwD3D9VSGetWorldNormalizedTransposeMatrix(out)` (0x764C60): transpose(world copy 0x8D7390) for an
/// orthonormal world, transpose(orthonormalised cache) otherwise (no row-3 fix on either), or the identity
/// with its w column rewritten (EAX = out).
#[hook(addr = 0x764C60, conv = cdecl, name = "_rwD3D9VSGetWorldNormalizedTransposeMatrix", expect = "55 8B EC 8B 0D 70 4C C9 00")]
pub fn vs_get_world_normalized_transpose_matrix(out: GPtr<u8>) -> u32 {
    let w = world();
    if world_not_identity(w) {
        let src = if is_orthonormal(w) { matrix(&WORLD_MATRIX) } else { ortho_cache(w) };
        d3dx_matrix_transpose(out, src).addr() as u32
    } else {
        copy16(out, matrix(&IDENTITY));
        fix_w_column(out);
        out.addr() as u32
    }
}

/// `_rwD3D9VSGetProjectionTransposedMatrix(out)` (0x764D20): transpose(projection).
#[hook(addr = 0x764D20, conv = cdecl, name = "_rwD3D9VSGetProjectionTransposedMatrix", expect = "8B 44 24 04 68 58 24 8E 00")]
pub fn vs_get_projection_transposed_matrix(out: GPtr<u8>) -> GPtr<u8> {
    d3dx_matrix_transpose(out, PROJ_TRANSFORM.ptr().cast::<u8>())
}

/// `_rwD3D9VSGetNormalInLocalSpace(v, out)` (0x764D30): the normal matrix (cached; identity for no or an
/// identity world; the orthonormal inverse for an orthonormal world; else orthonormalise(inverse) into
/// 0x8D7410 with its w column fixed); identity copies v (EAX = v.z dword), else
/// `D3DXVec3TransformNormal(out, v, M)`.
#[hook(addr = 0x764D30, conv = cdecl, name = "_rwD3D9VSGetNormalInLocalSpace", expect = "55 8B EC A1 78 4C C9 00")]
pub fn vs_get_normal_in_local_space(v: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let mut n = NORMAL_CACHE.get();
    if n == 0 {
        let w = world();
        if !world_not_identity(w) {
            INVERSE_CACHE.set(cached(&IDENTITY));
            NORMAL_CACHE.set(cached(&IDENTITY));
            return copy_v3(v, out);
        }
        let mut inv = INVERSE_CACHE.get();
        if is_orthonormal(w) {
            if inv == 0 {
                invert_orthonormal_call(matrix(&INVERSE_MATRIX), w);
                inv = cached(&INVERSE_MATRIX);
                INVERSE_CACHE.set(inv);
            }
            NORMAL_CACHE.set(inv);
            n = inv;
        } else {
            if inv == 0 {
                inv = inverse_general(w).addr() as u32;
            }
            rw_matrix_ortho_normalize(matrix(&NORMAL_MATRIX), p8(inv));
            let nm = D3dMatrix::from(matrix(&NORMAL_MATRIX));
            nm.m14().bits().write(0);
            NORMAL_CACHE.set(cached(&NORMAL_MATRIX));
            nm.m24().bits().write(0);
            nm.m34().bits().write(0);
            nm.m44().bits().write(ONE_BITS);
            return d3dx_vec3_transform_normal(out, v, nm.ptr());
        }
    }
    if n == cached(&IDENTITY) {
        return copy_v3(v, out);
    }
    d3dx_vec3_transform_normal(out, v, p8(n))
}

/// `*out = *v` (3 dwords); EAX = v.z.
fn copy_v3(v: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let (v, out) = (RwV3d::from(v), RwV3d::from(out));
    out.x().bits().write(v.x().bits().read());
    out.y().bits().write(v.y().bits().read());
    let z = v.z().bits().read();
    out.z().bits().write(z);
    z
}

/// `_rwD3D9VSGetPointInLocalSpace(v, out)` (0x764E70): the inverse world (cached; identity for no or an
/// identity world, only [0xC94C74] set; orthonormal or general inverse into 0x8D73D0); identity copies v,
/// else `D3DXVec3TransformCoord(out, v, M)`.
#[hook(addr = 0x764E70, conv = cdecl, name = "_rwD3D9VSGetPointInLocalSpace", expect = "55 8B EC A1 74 4C C9 00")]
pub fn vs_get_point_in_local_space(v: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let inv = INVERSE_CACHE.get();
    if inv != 0 {
        if inv == cached(&IDENTITY) {
            return copy_v3(v, out);
        }
        return d3dx_vec3_transform_coord(out, v, p8(inv));
    }
    let w = world();
    if !world_not_identity(w) {
        INVERSE_CACHE.set(cached(&IDENTITY));
        return copy_v3(v, out);
    }
    let m = if is_orthonormal(w) {
        invert_orthonormal_call(matrix(&INVERSE_MATRIX), w);
        INVERSE_CACHE.set(cached(&INVERSE_MATRIX));
        matrix(&INVERSE_MATRIX)
    } else {
        inverse_general(w)
    };
    d3dx_vec3_transform_coord(out, v, m)
}

/// `_rwD3D9VSGetRadiusInLocalSpace(radius, out)` (0x764F60): for a non-orthonormal world (no identity
/// test): v = (1/sqrt 3) x3 through the inverse world (cached or computed), `*out = _rwInvSqrt(|v|^2) *
/// radius` (x87, `(y*y + x*x) + z*z` stored as f32); else `*out = radius` (fld/fstp). EAX undefined (void).
#[hook(addr = 0x764F60, conv = cdecl, name = "_rwD3D9VSGetRadiusInLocalSpace", expect = "55 8B EC 83 EC 10")]
pub fn vs_get_radius_in_local_space(radius: f32, out: GPtr<u8>) {
    let w = world();
    if w.is_null() || is_orthonormal(w) {
        Field::<f32>::at(out).write(f32_of(x(radius)));
        return;
    }
    let mut inv = INVERSE_CACHE.get();
    if inv == 0 {
        inv = inverse_general(w).addr() as u32;
    }
    let mut v = [INV_SQRT3_BITS; 3];
    let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
    d3dx_vec3_transform_normal(vp, vp, p8(inv));
    let v = RwV3d::from(vp);
    let (vx, vy, vz) = (v.x().read(), v.y().read(), v.z().read());
    let s = x(vy).fmul_m(vy).fadd(x(vx).fmul_m(vx));
    let len2 = f32_of(s.fadd(x(vz).fmul_m(vz)));
    let r = X87::from_f64_exact(rw_inv_sqrt(len2).to_f64()).fmul_m(radius);
    Field::<f32>::at(out).write(f32_of(r));
}

/// The most lights of each kind (directional, point, spot) the lighting callback collects.
const MAX_LIGHTS: usize = 15;
/// The lighting callback's object is an atomic (else a world sector).
const OBJECT_ATOMIC: u32 = 1;
/// Geometry / world flags.
const PRELIT: u32 = 0x8;
const NORMALS: u32 = 0x10;
const LIGHT: u32 = 0x20;
/// `RpLight` flags.
const LIGHT_ATOMICS: u8 = 1;
const LIGHT_WORLD: u8 = 2;
/// `RpLight` sub-types.
const DIRECTIONAL: u8 = 1;
const AMBIENT: u8 = 2;
const POINT: u8 = 0x80;
const SPOT: u8 = 0x81;
const SOFT_SPOT: u8 = 0x82;
/// A hard spot's falloff scale (999.99994), read by the multiply and written as an immediate.
const HARD_CONE_SCALE_BITS: u32 = 0x4479_FFFF;

/// Up to [`MAX_LIGHTS`] lights of one kind, in the order the callback meets them.
struct LightList {
    lights: [GPtr<u8>; MAX_LIGHTS],
    len: usize,
}

impl LightList {
    const fn new() -> LightList {
        LightList { lights: [GPtr::NULL; MAX_LIGHTS], len: 0 }
    }

    /// Appends `light` unless the list is full; true when it was appended.
    fn push(&mut self, light: GPtr<u8>) -> bool {
        if self.len >= MAX_LIGHTS {
            return false;
        }
        self.lights[self.len] = light;
        self.len += 1;
        true
    }

    fn iter(&self) -> impl Iterator<Item = GPtr<u8>> + '_ {
        self.lights[..self.len].iter().copied()
    }
}

struct Collected {
    directional: LightList,
    point: LightList,
    spot: LightList,
}

impl Collected {
    /// Appends a point or spot light to its list; true when it was appended.
    fn push_local(&mut self, light: GPtr<u8>) -> bool {
        match RpLight::from(light).object().object().sub_type().read() {
            POINT => self.point.push(light),
            SPOT | SOFT_SPOT => self.spot.push(light),
            _ => false,
        }
    }
}

/// Adds an ambient light's colour to the ambient constant (`fld colour; fadd acc; fstp acc`).
fn add_ambient(acc: GPtr<u8>, light: GPtr<u8>) {
    let (acc, colour) = (RwRgbaReal::from(acc), RpLight::from(light).color());
    for (sum, c) in [(acc.red(), colour.red()), (acc.green(), colour.green()), (acc.blue(), colour.blue())] {
        sum.write(f32_of(x(c.read()).fadd_m(sum.read())));
    }
}

/// Starts a new light frame, so that every light is collected at most once.
fn next_light_frame() {
    let frame = rw_globals().light_frame();
    frame.write(frame.read().wrapping_add(1));
}

/// Marks `light` with the current light frame; false when it already carries the mark.
fn mark_light(light: GPtr<u8>) -> bool {
    let frame = rw_globals().light_frame().read();
    let mark = RpLight::from(light).light_frame();
    if mark.read() == frame {
        return false;
    }
    mark.write(frame);
    true
}

/// The world's global lights that carry `flag`: their ambient colours summed into `acc`, the directional ones
/// collected when `with_directional`. True when a light was collected.
fn collect_global_lights(world: GPtr<u8>, flag: u8, with_directional: bool, acc: GPtr<u8>, lights: &mut Collected) -> bool {
    let mut lit = false;
    let head = RpWorld::from(world).directional_light_list().link();
    let mut link = p8(head.next().bits().read());
    while link != head.ptr() {
        let light = link.byte_add(-0x34);
        let object = RpLight::from(light).object().object();
        if !light.is_null() && object.flags().read() & flag != 0 {
            match object.sub_type().read() {
                DIRECTIONAL if with_directional => lit |= lights.directional.push(light),
                AMBIENT => add_ambient(acc, light),
                _ => {}
            }
        }
        link = p8(RwLlLink::from(link).next().bits().read());
    }
    lit
}

/// The light's frame direction (the LTM's at vector).
fn light_direction(light: GPtr<u8>) -> GPtr<u8> {
    light_ltm(RpLight::from(light)).forward().ptr()
}

/// The light's frame position.
fn light_position(light: GPtr<u8>) -> GPtr<u8> {
    light_ltm(RpLight::from(light)).pos().ptr()
}

/// The w of the vec4 at `p` = 0.
fn clear_w(p: GPtr<u8>) {
    RwRgbaReal::from(p).alpha().bits().write(0);
}

/// Writes `(r, g, b, 0)` of the light's colour at `p`; returns the next vec4.
fn write_colour(p: GPtr<u8>, light: GPtr<u8>) -> GPtr<u8> {
    let (out, colour) = (RwRgbaReal::from(p), RpLight::from(light).color());
    out.red().bits().write(colour.red().bits().read());
    out.green().bits().write(colour.green().bits().read());
    out.blue().bits().write(colour.blue().bits().read());
    out.alpha().bits().write(0);
    p.byte_add(0x10)
}

/// The light's radius in object space into `slot`, then its reciprocal (`fld 1.0; fdiv slot; fstp slot`).
fn write_inverse_radius(slot: GPtr<u8>, light: GPtr<u8>) {
    get_radius_in_local_space_call(f32_of(x(RpLight::from(light).radius().read())), slot);
    let slot = Field::<f32>::at(slot);
    slot.write(f32_of(x(ONE).fdiv_m(slot.read())));
}

/// `_rxD3D9VertexShaderDefaultLightingCallBack(object, type, constants, desc)` (0x761170): the light constants
/// of an atomic (`type` 1) or a world sector for the generated vertex shaders, and the light counts in the
/// descriptor (byte 0: directional in bits 0-3, point in bits 4-7; byte 1 bits 0-3: spot).
///
/// `constants[0]` is the ambient colour (alpha 0 for prelit geometry, else 1) summed over the world's ambient
/// lights. Unless the object is lit (`rpGEOMETRYLIGHT` / `rpWORLDLIGHT`) in a world, nothing else is written.
/// An atomic takes the world's directional lights when its geometry has normals, and then the point and spot
/// lights of its sectors whose spheres reach its bounding sphere; a sector takes the world's directional
/// lights and its own local lights without a sphere test.
///
/// Then, in object space: each directional light's direction and colour; each point light's position and
/// colour, with a vec4 of reciprocal radii reserved ahead of every fourth light; each spot light's position,
/// direction, falloff `(k, -cos * k, 0.5, 0)` with `k = 1 / (1 - cos)` (999.99994 for a hard spot or a cone
/// cosine of at least 0.999) and colour, with reciprocal-radius slots of their own. Returns the vec4 after the
/// last one written.
#[hook(addr = 0x761170, conv = cdecl, name = "_rxD3D9VertexShaderDefaultLightingCallBack", expect = "8B 44 24 10 81 EC CC 00 00 00",
       route = "L2", hazards = "heap-writes,x87-transcendental",
       note = "writes the lights' frame marks and RwGlobals' light-frame counter")]
pub fn vs_default_lighting_callback(object: GPtr<u8>, ty: u32, constants: GPtr<u8>, desc: GPtr<u8>) -> GPtr<u8> {
    let d = RpD3D9VertexShaderDescriptor::from(desc);
    d.light_counts().write(0);
    d.spot_lights_tex_coords().write(d.spot_lights_tex_coords().read() & 0xF0);
    // A geometry's and a world's flags are both at +8.
    let owner = if ty == OBJECT_ATOMIC {
        RpAtomic::from(object).geometry().bits().read()
    } else {
        rw_globals().cur_world().bits().read()
    };
    let flags = RpGeometry::from(p8(owner)).flags().read();
    let ambient = RwRgbaReal::from(constants);
    ambient.red().bits().write(0);
    ambient.green().bits().write(0);
    ambient.blue().bits().write(0);
    ambient.alpha().bits().write(if flags & PRELIT != 0 { 0 } else { ONE_BITS });
    let mut p = constants.byte_add(0x10);
    if flags & LIGHT == 0 {
        return p;
    }
    let world = p8(rw_globals().cur_world().bits().read());
    if world.is_null() {
        return p;
    }

    let mut lights = Collected { directional: LightList::new(), point: LightList::new(), spot: LightList::new() };
    let lit = if ty == OBJECT_ATOMIC {
        let normals = flags & NORMALS != 0;
        let mut lit = collect_global_lights(world, LIGHT_ATOMICS, normals, constants, &mut lights);
        if normals {
            next_light_frame();
            let ties = RpAtomic::from(object).ll_world_sectors_in_atomic().link();
            let mut tie = p8(ties.next().bits().read());
            while tie != ties.ptr() {
                let sector = RpTie::from(tie.byte_add(-0xC)).world_sector().bits().read();
                let sector_lights = RpWorldSector::from(p8(sector)).lights_in_world_sector().link();
                let mut lt = p8(sector_lights.next().bits().read());
                while lt != sector_lights.ptr() {
                    let light = p8(RpLightTie::from(lt).light().bits().read());
                    if !light.is_null()
                        && RpLight::from(light).object().object().flags().read() & LIGHT_ATOMICS != 0
                        && mark_light(light)
                    {
                        let pos = light_position(light);
                        let sphere = atomic_get_world_bounding_sphere(object);
                        let d = squared_distance(sphere, pos);
                        let r = x(RpLight::from(light).radius().read()).fadd_m(RwSphere::from(sphere).radius().read());
                        if !r.fmul(r).fcom(d).test_any(0x41) {
                            lit |= lights.push_local(light);
                        }
                    }
                    lt = p8(RwLlLink::from(lt).next().bits().read());
                }
                tie = p8(RwLlLink::from(tie).next().bits().read());
            }
        }
        lit
    } else {
        let mut lit = collect_global_lights(world, LIGHT_WORLD, true, constants, &mut lights);
        next_light_frame();
        let local = RpWorldSector::from(object).lights_in_world_sector().link();
        let mut lt = p8(local.next().bits().read());
        while lt != local.ptr() {
            let light = p8(RpLightTie::from(lt).light().bits().read());
            if !light.is_null()
                && RpLight::from(light).object().object().flags().read() & LIGHT_WORLD != 0
                && mark_light(light)
            {
                lit |= lights.push_local(light);
            }
            lt = p8(RwLlLink::from(lt).next().bits().read());
        }
        lit
    };
    if !lit {
        return p;
    }

    if lights.directional.len != 0 {
        for light in lights.directional.iter() {
            get_normal_in_local_space_call(light_direction(light), p);
            clear_w(p);
            p = write_colour(p.byte_add(0x10), light);
        }
        let n = lights.directional.len as u8;
        d.light_counts().write((d.light_counts().read() & 0xF0) | n);
    }

    if lights.point.len != 0 {
        let mut slot = GPtr::NULL;
        for (i, light) in lights.point.iter().enumerate() {
            if i & 3 == 0 {
                slot = p;
                p = p.byte_add(0x10);
            }
            get_point_in_local_space_call(light_position(light), p);
            clear_w(p);
            p = write_colour(p.byte_add(0x10), light);
            write_inverse_radius(slot, light);
            slot = slot.byte_add(4);
        }
        let n = lights.point.len as u8;
        d.light_counts().write((d.light_counts().read() & 0x0F) | (n << 4));
    }

    if lights.spot.len == 0 {
        return p;
    }
    let mut slot = GPtr::NULL;
    for (i, light) in lights.spot.iter().enumerate() {
        if i & 3 == 0 {
            slot = p;
            p = p.byte_add(0x10);
        }
        get_point_in_local_space_call(light_position(light), p);
        clear_w(p);
        p = p.byte_add(0x10);
        get_normal_in_local_space_call(light_direction(light), p);
        clear_w(p);
        p = p.byte_add(0x10);
        let cos = rp_light_get_cone_angle(light).fcos();
        let falloff = RwRgbaReal::from(p);
        if RpLight::from(light).object().object().sub_type().read() == SPOT
            || !cos.fcom(x(NINE_HUNDRED_NINETY_NINE_THOUSANDTHS.get())).c0()
        {
            let f = cos.fchs().fmul_m(HARD_CONE_SCALE.get());
            falloff.red().bits().write(HARD_CONE_SCALE_BITS);
            falloff.green().write(f32_of(f));
        } else {
            let k = x(ONE).fsub(cos).fdivr_m(ONE);
            falloff.red().write(f32_of(k));
            falloff.green().write(f32_of(cos.fchs().fmul(k)));
        }
        falloff.blue().bits().write(HALF_BITS);
        falloff.alpha().bits().write(0);
        p = write_colour(p.byte_add(0x10), light);
        write_inverse_radius(slot, light);
        slot = slot.byte_add(4);
    }
    let n = lights.spot.len as u8;
    d.spot_lights_tex_coords().write((d.spot_lights_tex_coords().read() & 0xF0) | n);
    p
}

/// `_rpD3D9VertexShaderUpdateLightsColors(p, desc, ambientCoef, diffuseCoef)` (0x761720): scales the
/// ambient rgb by `ambientCoef` and every light colour rgb by `diffuseCoef` in the constant block at `p`
/// (directional: direction + colour; point: a radius slot before lights 0, 4, 8, ..., then position +
/// colour; spot: radius slot grouping, position, direction, cone, colour), then uploads it to register 4.
#[hook(addr = 0x761720, conv = cdecl, name = "_rpD3D9VertexShaderUpdateLightsColors", expect = "8B 44 24 04 56")]
pub fn vs_update_lights_colors(p: GPtr<u8>, desc: GPtr<u8>, ambient: f32, diffuse: f32) -> i32 {
    let scale3 = |at: GPtr<u8>, k: f32| {
        let c = RwRgbaReal::from(at);
        for f in [c.red(), c.green(), c.blue()] {
            f.write(f32_of(x(k).fmul_m(f.read())));
        }
    };
    let d = RpD3D9VertexShaderDescriptor::from(desc);
    scale3(p, ambient);
    let mut e = p.byte_add(0x10);
    let dirs = d.light_counts().read() & 0xF;
    for _ in 0..dirs {
        scale3(e.byte_add(0x10), diffuse);
        e = e.byte_add(0x20);
    }
    let points = (d.light_counts().read() >> 4) as u32;
    let mut i = 0u32;
    while i < points {
        if i & 3 == 0 {
            e = e.byte_add(0x10);
        }
        scale3(e.byte_add(0x10), diffuse);
        e = e.byte_add(0x20);
        i += 1;
    }
    let spots = (d.spot_lights_tex_coords().read() & 0xF) as u32;
    let mut i = 0u32;
    while i < spots {
        if i & 3 == 0 {
            e = e.byte_add(0x10);
        }
        scale3(e.byte_add(0x30), diffuse);
        e = e.byte_add(0x40);
        i += 1;
    }
    let n = ((e.addr() as u32).wrapping_sub(p.addr() as u32)) >> 4;
    device_set_vs_constant_f(device(), 4, p, n)
}

/// `_rpD3D9VertexShaderUpdateMaterialColor(color, dispatch)` (0x761820): the RwRGBA as 4 floats
/// (`fild` * 1/255) uploaded to register `dispatch[0]`.
#[hook(addr = 0x761820, conv = cdecl, name = "_rpD3D9VertexShaderUpdateMaterialColor", expect = "83 EC 10 8B 44 24 14")]
pub fn vs_update_material_color(color: GPtr<u8>, dispatch: GPtr<u8>) -> i32 {
    let k = ONE_OVER_255.get();
    let mut d = [0f32; 4];
    for (i, v) in d.iter_mut().enumerate() {
        *v = f32_of(X87::from_i32(Field::<u8>::at(color.byte_add(i as isize)).read() as i32).fmul_m(k));
    }
    let reg = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).material_color().read() as u32;
    device_set_vs_constant_f(device(), reg, GPtr::from_raw(d.as_mut_ptr()).cast(), 1)
}

/// `_rpD3D9VertexShaderUpdateFogData(desc, dispatch)` (0x7618B0): fog mode 1 (linear): `k = 1 / (fogPlane -
/// farPlane)` of the current camera (+0x84 / +0x88), data (k, -(k * far), 0, 1); modes 2/3: (density *
/// [0x875294], 0, 0, 1) with the density from `RwD3D9GetRenderState(D3DRS_FOGDENSITY)`; mode 0 uploads the
/// uninitialised stack data (zeros here). Register `dispatch[1]`.
#[hook(addr = 0x7618B0, conv = cdecl, name = "_rpD3D9VertexShaderUpdateFogData", expect = "8B 44 24 04 83 EC 10")]
pub fn vs_update_fog_data(desc: GPtr<u8>, dispatch: GPtr<u8>) -> i32 {
    let mut d = [0u32; 4];
    let mode = RpD3D9VertexShaderDescriptor::from(desc).fog_mode_effect().read() & 3;
    if mode == 1 {
        let cam = rw_globals().cur_camera().get();
        let far = x(cam.fog_plane().read());
        let k = x(cam.far_plane().read()).fsub(far).fdivr_m(ONE);
        d[0] = f32_of(k).to_bits();
        d[1] = f32_of(k.fmul(far).fchs()).to_bits();
        d[2] = 0;
        d[3] = ONE_BITS;
    } else if mode != 0 {
        let mut density = 0u32;
        rw_d3d9_get_render_state(0x26, GPtr::from_raw(&mut density));
        let scale = FOG_DENSITY_SCALE.get();
        d[0] = f32_of(x(f32::from_bits(density)).fmul_m(scale)).to_bits();
        d[1] = 0;
        d[2] = 0;
        d[3] = ONE_BITS;
    }
    let reg = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).fog().read() as u32;
    device_set_vs_constant_f(device(), reg, GPtr::from_raw(d.as_mut_ptr()).cast(), 1)
}

/// `_rpD3D9VertexShaderUpdateMorphingCoef(coef, dispatch)` (0x761950): (coef, 1 - coef, 1, 0) to register
/// `dispatch[3]`.
#[hook(addr = 0x761950, conv = cdecl, name = "_rpD3D9VertexShaderUpdateMorphingCoef", expect = "83 EC 10 D9 05 24 86 85 00")]
pub fn vs_update_morphing_coef(coef: u32, dispatch: GPtr<u8>) -> i32 {
    let mut d = [coef, 0, ONE_BITS, 0];
    d[1] = f32_of(x(ONE).fsub_m(f32::from_bits(coef))).to_bits();
    let reg = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).morphing_coef().read() as u32;
    device_set_vs_constant_f(device(), reg, GPtr::from_raw(d.as_mut_ptr()).cast(), 1)
}

/// Locals of `_rpD3D9VertexShaderSetEnvMatrix` in the original layout: the point at +4 and the matrix at
/// +0x10, so the 1-vec4 upload of the point carries `m[0]` as its w.
#[repr(C, align(16))]
struct EnvLocals {
    _pad: u32,
    v: [u32; 3],
    m: [u32; 16],
}

/// `_rpD3D9VertexShaderSetEnvMatrix(frame, desc, dispatch)` (0x761A10). Effect (`desc[3] >> 2`) other than
/// 2/3: camera position in local space + the normalised world (transposed) to `dispatch[2]` and
/// `dispatch[2]+1` (effect 10) or `+2` / `+3`; effects 2/3: transpose(W * inverse(frame LTM) * envTex)
/// (or the view variant without a frame), rows 0..1 with w = 0.5, to `dispatch[2]` (effect 2) or `+2`.
#[hook(addr = 0x761A10, conv = cdecl, name = "_rpD3D9VertexShaderSetEnvMatrix", expect = "55 8B EC 83 E4 F0")]
pub fn vs_set_env_matrix(frame: GPtr<u8>, desc: GPtr<u8>, dispatch: GPtr<u8>) -> i32 {
    let effect = (RpD3D9VertexShaderDescriptor::from(desc).fog_mode_effect().read() >> 2) as u32;
    let mut l = EnvLocals {
        _pad: 0,
        v: [0; 3],
        m: [0; 16],
    };
    let lp: GPtr<u8> = GPtr::from_raw(&mut l).cast();
    let (vp, mp) = (lp.byte_add(4), lp.byte_add(0x10));
    if effect != 2 && effect != 3 {
        let cam = rw_globals().cur_camera().get();
        let ltm = RwMatrix::from(rw_frame_get_ltm(cam.object().object().parent().read()));
        get_point_in_local_space_call(ltm.pos().ptr(), vp);
        get_world_normalized_transpose_call(mp);
        let base = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).effect().read() as u32;
        let (r0, r1) = if effect == 10 { (base, base + 1) } else { (base + 2, base + 3) };
        device_set_vs_constant_f(device(), r0, vp, 1);
        return device_set_vs_constant_f(device(), r1, mp, 3);
    }
    if !frame.is_null() {
        let ltm = rw_frame_get_ltm(frame);
        let (mut inv, mut prod) = (Mat::new(), Mat::new());
        rw_matrix_invert(inv.p(), ltm);
        rw_matrix_multiply(prod.p(), inv.p(), matrix(&ENV_TEX_MATRIX));
        get_world_normalized_multiply_transpose_call(mp, prod.p());
    } else {
        get_world_normalized_view_multiply_transpose_call(mp, matrix(&ENV_TEX_MATRIX));
    }
    let m = D3dMatrix::from(mp);
    m.m14().bits().write(HALF_BITS);
    m.m24().bits().write(HALF_BITS);
    let base = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).effect().read() as u32;
    let reg = if effect == 2 { base } else { base + 2 };
    device_set_vs_constant_f(device(), reg, mp, 2)
}

/// `_rpD3D9VertexShaderSetBumpMatrix(frame, coef, dispatch)` (0x761B70): transpose(W * inverse(LTM of the
/// frame, or of the camera's frame)), rows 0..1 scaled by coef (x87 `m * coef`) with w = 0, to
/// `dispatch[2]`.
#[hook(addr = 0x761B70, conv = cdecl, name = "_rpD3D9VertexShaderSetBumpMatrix", expect = "55 8B EC 83 E4 F0")]
pub fn vs_set_bump_matrix(frame: GPtr<u8>, coef: f32, dispatch: GPtr<u8>) -> i32 {
    let f = if frame.is_null() {
        rw_globals().cur_camera().get().object().object().parent().read()
    } else {
        frame
    };
    let ltm = rw_frame_get_ltm(f);
    let (mut inv, mut m) = (Mat::new(), Mat::new());
    rw_matrix_invert(inv.p(), ltm);
    get_world_multiply_transpose_call(m.p(), inv.p());
    let mp = m.p();
    let dm = D3dMatrix::from(mp);
    dm.m14().bits().write(0);
    dm.m24().bits().write(0);
    for e in [dm.m11(), dm.m12(), dm.m13(), dm.m21(), dm.m22(), dm.m23()] {
        e.write(f32_of(x(e.read()).fmul_m(coef)));
    }
    let reg = RpD3D9VertexShaderDispatchDescriptor::from(dispatch).effect().read() as u32;
    device_set_vs_constant_f(device(), reg, mp, 2)
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_VS_SET_ACTIVE_WORLD_MATRIX,
    HOOK_VS_GET_COMPOSED_TRANSFORM_MATRIX,
    HOOK_VS_GET_WORLD_VIEW_TRANSPOSED_MATRIX,
    HOOK_VS_GET_WORLD_VIEW_MATRIX,
    HOOK_VS_GET_INVERSE_WORLD_MATRIX,
    HOOK_RW_D3D9_MATRIX_INVERT_ORTHONORMAL,
    HOOK_VS_GET_WORLD_MULTIPLY_MATRIX,
    HOOK_VS_GET_WORLD_MULTIPLY_TRANSPOSE_MATRIX,
    HOOK_VS_GET_WORLD_VIEW_MULTIPLY_TRANSPOSE_MATRIX,
    HOOK_VS_GET_WORLD_NORMALIZED_MULTIPLY_TRANSPOSE_MATRIX,
    HOOK_VS_GET_WORLD_NORMALIZED_VIEW_MULTIPLY_TRANSPOSE_MATRIX,
    HOOK_VS_GET_WORLD_NORMALIZED_TRANSPOSE_MATRIX,
    HOOK_VS_GET_PROJECTION_TRANSPOSED_MATRIX,
    HOOK_VS_GET_NORMAL_IN_LOCAL_SPACE,
    HOOK_VS_GET_POINT_IN_LOCAL_SPACE,
    HOOK_VS_GET_RADIUS_IN_LOCAL_SPACE,
    HOOK_VS_DEFAULT_LIGHTING_CALLBACK,
    HOOK_VS_UPDATE_LIGHTS_COLORS,
    HOOK_VS_UPDATE_MATERIAL_COLOR,
    HOOK_VS_UPDATE_FOG_DATA,
    HOOK_VS_UPDATE_MORPHING_COEF,
    HOOK_VS_SET_ENV_MATRIX,
    HOOK_VS_SET_BUMP_MATRIX,
];

pub const GLOBALS: &[GlobalDesc] = VSMAT_GLOBALS;
