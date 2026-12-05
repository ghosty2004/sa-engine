//! The MatFX D3D9 bump-map render of one mesh and the bump vertices it draws.
//!
//! The BUMPMAP effect slot (slot 0, `material + [0xC9AB74]`): +0 frame (its light lights the bumps; the
//! camera's frame without one), +4 bumped texture, +8 bump texture, +0xC -coefficient, +0x10 1/width.
//! A BUMPENVMAP material has its ENVMAP slot as slot 1. The bump vertices go to a dynamic vertex
//! buffer as XYZ | NORMAL | DIFFUSE | TEX2: texture set 0 is the mesh's, set 1 the same moved along
//! the light direction in texture space.

use sa_core::abi::HookReg;
use sa_core::bindings::{rw_v3d_transform_point, rw_v3d_transform_vector};
use sa_core::field::addr32;
use sa_core::hook;
use sa_core::input::rw_render_state_set;
use sa_core::mem::GPtr;
use sa_math::x87::X87;

use crate::bindings::{
    dynamic_vertex_buffer_lock, flush_cache, frame_get_ltm, rw_inv_sqrt, rw_matrix_invert, set_stream_source, set_streams,
    vertex_alpha_enable,
};
use crate::common::{g, p8, rd, rw_free, rw_malloc, rw_globals, wr};
use crate::d3d9dev::{dev_draw_indexed_primitive, dev_draw_primitive, dev_set_fvf, dev_set_ps_constant, dev_set_vertex_declaration, get_transform};
use crate::d3d9_skin_node::{find_element, DECL_END_TYPE};
use crate::d3d9inst::{decl_get_declaration, fist, ib_lock, ib_unlock, uninst_v2d, uninst_v3d, vb_lock, vb_unlock};
use crate::d3d9state::{
    device, get_render_state, rs_dest_blend, rs_is_vertex_alpha_enable, rs_src_blend, set_render_state, set_texture,
    set_texture_stage_state as tss,
};
use crate::d3d9vb::dynamic_vertex_buffer_unlock;
use crate::matfx::{matfx_default_render, MATFX_MATERIAL_OFFSET};
use crate::matfx_env::{finish_env_stage, matfx_render_env, matfx_set_env_map_texture, rw_render_state_get, set_pixel_shader, set_vertex_shader};
use crate::raster::d3d9_raster_has_alpha;

/// The bump vertex: position, normal, colour, two texture coordinate sets.
const BUMP_FVF: u32 = 0x252;
const BUMP_STRIDE: u32 = 0x2C;
const LAST_FVF: usize = 0x8E_2440;
const LAST_DECL: usize = 0x8E_2444;
/// The bump pixel shaders: alone, and with the env map (by itself, over frame-buffer alpha with and
/// without an env alpha).
const PS_BUMP: usize = 0xC9_AB94;
const PS_BUMP_ENV: usize = 0xC9_ABA0;
const PS_BUMP_ENV_FB_ALPHA: usize = 0xC9_ABA4;
const PS_BUMP_ENV_FB: usize = 0xC9_ABA8;
const D3DTS_WORLD: u32 = 0x100;
const D3DTSS_TEXCOORDINDEX: u32 = 0xB;
const D3DDECLTYPE_FLOAT2: u32 = 1;
const D3DDECLTYPE_FLOAT3: u32 = 2;
const D3DPT_TRIANGLELIST: u32 = 4;
const D3DPT_TRIANGLESTRIP: u32 = 5;

fn dwords(m: &mut [u32; 16]) -> GPtr<u8> {
    GPtr::from_raw(m.as_mut_ptr()).cast()
}

fn ptr_of<T>(v: &mut T) -> GPtr<u32> {
    GPtr::from_raw(v).cast()
}

/// The first light (`rpLIGHT`) attached to `frame` decides: directional, point or spot.
fn frame_has_light(frame: GPtr<u8>) -> bool {
    let head = frame.byte_add(0x90);
    let mut link = p8(rd::<u32>(frame, 0x90));
    while link != head {
        let object = link.byte_add(-8);
        if rd::<u8>(object, 0) == 3 {
            return !object.is_null() && matches!(rd::<u8>(object, 1), 1 | 0x81 | 0x82);
        }
        link = p8(rd::<u32>(link, 0));
    }
    false
}

/// One vertex declaration element, resolved into the locked stream it reads.
#[derive(Clone, Copy)]
struct Element {
    data: u32,
    stride: u32,
    ty: u32,
}

impl Element {
    fn at(&self, i: u32) -> u32 {
        self.data.wrapping_add(self.stride.wrapping_mul(i))
    }

    fn v3(&self, i: u32) -> [f32; 3] {
        let mut v = [0f32; 3];
        let src = self.at(i);
        if self.ty == D3DDECLTYPE_FLOAT3 {
            for (k, c) in v.iter_mut().enumerate() {
                *c = rd::<f32>(p8(src), 4 * k as isize);
            }
        } else {
            uninst_v3d(self.ty, addr32(GPtr::from_raw(v.as_mut_ptr()).cast()), src);
        }
        v
    }

    fn v2(&self, i: u32) -> [f32; 2] {
        let mut v = [0f32; 2];
        let src = self.at(i);
        if self.ty == D3DDECLTYPE_FLOAT2 {
            v[0] = rd::<f32>(p8(src), 0);
            v[1] = rd::<f32>(p8(src), 4);
        } else {
            uninst_v2d(self.ty, addr32(GPtr::from_raw(v.as_mut_ptr()).cast()), src);
        }
        v
    }
}

/// The mesh's vertex declaration elements with the vertex streams they read.
struct Layout {
    els: [u8; 65 * 8],
    locked: [u32; 2],
    header: GPtr<u8>,
}

impl Layout {
    fn elements(&self) -> GPtr<u8> {
        GPtr::from_raw(self.els.as_ptr().cast_mut())
    }

    fn resolve(&self, el: GPtr<u8>) -> Element {
        let stream = u32::from(rd::<u16>(el, 0));
        let locked = GPtr::from_raw(self.locked.as_ptr().cast_mut()).wrapping_index(stream as i32).read();
        Element {
            data: locked.wrapping_add(u32::from(rd::<u16>(el, 2))),
            stride: rd::<u32>(self.header, 0x18 + 0x10 * stream as isize),
            ty: u32::from(rd::<u8>(el, 4)),
        }
    }

    /// The element with `usage` index 0.
    fn find(&self, usage: u8) -> Element {
        self.resolve(find_element(self.elements(), usage, 0))
    }

    /// The element with `usage` index 0, `None` when the declaration ends first or the element's data
    /// address is null (its stream was not locked).
    fn find_optional(&self, usage: u8) -> Option<Element> {
        let mut el = self.elements();
        while !(rd::<u8>(el, 6) == usage && rd::<u8>(el, 7) == 0) && rd::<u8>(el, 4) != DECL_END_TYPE {
            el = el.byte_add(8);
        }
        (rd::<u8>(el, 4) != DECL_END_TYPE).then(|| self.resolve(el)).filter(|e| e.data != 0)
    }
}

/// The vertex streams' elements of one mesh, its texture coordinates and the light position in
/// object space: what every bump vertex is built from.
struct Source {
    pos: Element,
    uv: Element,
    normal: Option<Element>,
    colour: Option<Element>,
    light: [f32; 3],
    /// 1/width * -coefficient
    scale: f32,
}

impl Source {
    fn normal(&self, i: u32) -> [f32; 3] {
        self.normal.map_or([0.0; 3], |n| n.v3(i))
    }

    /// The bump vertex `i` with the light offset `(du, dv)` already scaled into set 1.
    fn write(&self, out: GPtr<u8>, i: u32, p: [f32; 3], n: [f32; 3], uv: [f32; 2], uv1: [f32; 2]) {
        let o = out.byte_add(i.wrapping_mul(BUMP_STRIDE) as i32 as isize);
        for k in 0..3 {
            wr::<f32>(o, 4 * k as isize, p[k]);
            wr::<f32>(o, 0xC + 4 * k as isize, n[k]);
        }
        let colour = self.colour.map_or(u32::MAX, |c| rd::<u32>(p8(c.at(i)), 0));
        wr::<u32>(o, 0x18, colour);
        wr::<f32>(o, 0x1C, uv[0]);
        wr::<f32>(o, 0x20, uv[1]);
        wr::<f32>(o, 0x24, uv1[0]);
        wr::<f32>(o, 0x28, uv1[1]);
    }

    /// The direction from `p` to the light, normalised in the registers.
    fn light_dir(&self, p: [f32; 3]) -> (X87, X87, X87) {
        let d: [f32; 3] = core::array::from_fn(|k| X87::from_f32(self.light[k]).fsub_m(p[k]).to_f32());
        let r = rw_inv_sqrt(length_sq(d));
        (X87::from_f32(d[0]).fmul(r), r.fmul_m(d[1]), r.fmul_m(d[2]))
    }

    /// One vertex of a triangle `(a, b, c)` without tangents: the tangent from the triangle's edges
    /// and its second texture coordinate, the light direction projected onto tangent and binormal.
    fn triangle_vertex(&self, out: GPtr<u8>, a: u32, b: u32, c: u32) {
        let (p0, p1, p2) = (self.pos.v3(a), self.pos.v3(b), self.pos.v3(c));
        let (uv0, uv1, uv2) = (self.uv.v2(a), self.uv.v2(b), self.uv.v2(c));
        let n = self.normal(a);
        let (lx, ly, lz) = self.light_dir(p0);
        let l = [lx.to_f32(), ly.to_f32(), lz.to_f32()];
        let e1x = X87::from_f32(p1[0]).fsub_m(p0[0]);
        let e1y = X87::from_f32(p1[1]).fsub_m(p0[1]);
        let e1z = X87::from_f32(p1[2]).fsub_m(p0[2]).to_f32();
        let e2: [f32; 3] = core::array::from_fn(|k| X87::from_f32(p2[k]).fsub_m(p0[k]).to_f32());
        let dv2 = X87::from_f32(uv2[1]).fsub_m(uv0[1]).to_f32();
        let e1x_dv2 = e1x.fmul_m(dv2).to_f32();
        let e1y_dv2 = e1y.fmul_m(dv2);
        let e1z_dv2 = X87::from_f32(e1z).fmul_m(dv2);
        let dv1 = X87::from_f32(uv1[1]).fsub_m(uv0[1]);
        let e2x_dv1 = X87::from_f32(e2[0]).fmul(dv1);
        let e2y_dv1 = X87::from_f32(e2[1]).fmul(dv1).to_f32();
        let e2z_dv1 = X87::from_f32(e2[2]).fmul(dv1).to_f32();
        let t = [
            X87::from_f32(e1x_dv2).fsub(e2x_dv1).to_f32(),
            e1y_dv2.fsub_m(e2y_dv1).to_f32(),
            e1z_dv2.fsub_m(e2z_dv1).to_f32(),
        ];
        let r = rw_inv_sqrt(length_sq(t));
        let (tx, ty, tz) = (X87::from_f32(t[0]).fmul(r), X87::from_f32(t[1]).fmul(r), X87::from_f32(t[2]).fmul(r));
        let bx = ty.fmul_m(n[2]).fsub(tz.fmul_m(n[1])).to_f32();
        let by = X87::from_f32(n[0]).fmul(tz).fsub(tx.fmul_m(n[2])).to_f32();
        let bz = tx.fmul_m(n[1]).fsub(ty.fmul_m(n[0])).to_f32();
        let du = ty.fmul_m(l[1]).fadd(tx.fmul_m(l[0])).fadd(tz.fmul_m(l[2]));
        let dv = X87::from_f32(by).fmul_m(l[1]).fadd(X87::from_f32(bx).fmul_m(l[0])).fadd(X87::from_f32(bz).fmul_m(l[2]));
        let shifted = [du.fmul_m(self.scale).fsubr_m(uv0[0]).to_f32(), dv.fmul_m(self.scale).fsubr_m(uv0[1]).to_f32()];
        self.write(out, a, p0, n, uv0, shifted);
    }
}

/// `(y*y + x*x) + z*z` rounded to f32.
fn length_sq(v: [f32; 3]) -> f32 {
    let sq = |c: f32| X87::from_f32(c).fmul_m(c);
    sq(v[1]).fadd(sq(v[0])).fadd(sq(v[2])).to_f32()
}

/// The other two vertices of the triangle vertex `k` belongs to: in a list its triangle's next two
/// corners, in a strip the neighbours in the strip's winding.
fn triangle_of(prim: u32, k: i32) -> Option<(i32, i32)> {
    match prim {
        D3DPT_TRIANGLELIST => {
            let base = k / 3 * 3;
            Some(((k + 1) % 3 + base, (k + 2) % 3 + base))
        }
        D3DPT_TRIANGLESTRIP => Some(match (k < 2, k % 2 != 0) {
            (true, true) => (k + 2, k + 1),
            (true, false) => (k + 1, k + 2),
            (false, true) => (k - 1, k - 2),
            (false, false) => (k - 2, k - 1),
        }),
        _ => None,
    }
}

/// `_rpMatFXD3D9BumpMapVertices`-like builder (0x8149E0, cdecl `(header, mesh, out)`): the bump vertices
/// of `mesh` into `out` (the light position, from the bump frame's light or the frame itself, taken into
/// object space through the inverse of the world transform). The mesh's vertex streams are locked for
/// reading. With tangents in the declaration every vertex is offset along the light direction in
/// tangent space; without, each vertex's tangent comes from the first triangle using it (indexed meshes
/// mark the vertices done in a scratch array; non-indexed meshes take every vertex in order). Returns 1.
#[hook(addr = 0x8149E0, conv = cdecl, name = "FUN_008149e0", expect = "81 EC F0 01 00 00 8B 84 24 F8 01 00 00",
       unverified = "frontier2-bump", route = "L2", hazards = "heap-writes",
       note = "reads the locked vertex / index buffers, writes the locked dynamic vertex buffer; the element buffer is larger than the original's 18 entries")]
pub fn matfx_bump_vertices(header: GPtr<u8>, mesh: GPtr<u8>, out: GPtr<u8>) -> u32 {
    let fx = p8(rd::<u32>(p8(rd::<u32>(mesh, 8)), g::<i32>(MATFX_MATERIAL_OFFSET).read() as isize));
    let scale = X87::from_f32(rd::<f32>(fx, 0x10)).fmul_m(rd::<f32>(fx, 0xC)).to_f32();
    let mut frame = p8(rd::<u32>(fx, 0));
    if frame.is_null() {
        frame = p8(rd::<u32>(p8(rd::<u32>(rw_globals(), 0)), 4));
    }
    let (mut world, mut inv) = ([0u32; 16], [0u32; 16]);
    get_transform(D3DTS_WORLD, dwords(&mut world));
    rw_matrix_invert(dwords(&mut inv), dwords(&mut world));
    let mut light = [0f32; 3];
    let light_p: GPtr<u8> = GPtr::from_raw(light.as_mut_ptr()).cast();
    if frame_has_light(frame) {
        let at = frame_get_ltm(frame).byte_add(0x20);
        let mut dir: [f32; 3] = core::array::from_fn(|k| -rd::<f32>(at, 4 * k as isize));
        rw_v3d_transform_vector(light_p, GPtr::from_raw(dir.as_mut_ptr()).cast(), dwords(&mut inv));
    } else {
        rw_v3d_transform_point(light_p, frame_get_ltm(frame).byte_add(0x30), dwords(&mut inv));
    }
    let mut layout = Layout { els: [0; 65 * 8], locked: [0; 2], header };
    let mut count = 0u32;
    decl_get_declaration(p8(rd::<u32>(header, 0x34)), GPtr::from_raw(layout.els.as_mut_ptr()), ptr_of(&mut count));
    for i in 0..2 {
        let s = header.byte_add(0x10 + 0x10 * i as isize);
        layout.locked[i] = 0;
        let vb = rd::<u32>(s, 0);
        if vb != 0 && rd::<u16>(s, 0xC) & 0xFF6 != 0 {
            let stride = rd::<u32>(s, 8);
            let offset = rd::<u32>(mesh, 4).wrapping_mul(stride).wrapping_add(rd::<u32>(s, 4));
            vb_lock(p8(vb), offset, rd::<u32>(mesh, 0x18).wrapping_mul(stride), ptr_of(&mut layout.locked[i]), 0x800);
        }
    }
    let pos = layout.find(0);
    let normal = layout.find_optional(3);
    let colour = layout.find_optional(0xA);
    let uv = layout.find(5);
    let tangent = layout.find_optional(6);
    let src = Source { pos, uv, normal, colour, light, scale };
    let nv = rd::<i32>(mesh, 0x18);
    if let Some(tangent) = tangent {
        for i in 0..nv.max(0) as u32 {
            let p = pos.v3(i);
            let uv0 = uv.v2(i);
            let n = src.normal(i);
            let t = tangent.v3(i);
            let (lx, ly, lz) = src.light_dir(p);
            let bx = X87::from_f32(t[1]).fmul_m(n[2]).fsub(X87::from_f32(t[2]).fmul_m(n[1]));
            let by = X87::from_f32(t[2]).fmul_m(n[0]).fsub(X87::from_f32(t[0]).fmul_m(n[2]));
            let bz = X87::from_f32(t[0]).fmul_m(n[1]).fsub(X87::from_f32(t[1]).fmul_m(n[0])).to_f32();
            let du = X87::from_f32(t[1]).fmul(ly).fadd(X87::from_f32(t[0]).fmul(lx)).fadd(X87::from_f32(t[2]).fmul(lz)).to_f32();
            let dv = by.fmul(ly).fadd(bx.fmul(lx)).fadd(X87::from_f32(bz).fmul(lz)).to_f32();
            let shifted = [
                X87::from_f32(du).fmul_m(scale).fadd_m(uv0[0]).to_f32(),
                X87::from_f32(dv).fmul_m(scale).fadd_m(uv0[1]).to_f32(),
            ];
            src.write(out, i, p, n, uv0, shifted);
        }
    } else if rd::<u32>(header, 8) != 0 {
        let done = rw_malloc(nv as u32, 0x30120);
        for k in 0..nv.max(0) as isize {
            wr::<u8>(done, k, 0);
        }
        let num_index = rd::<i32>(mesh, 0);
        let ib = p8(rd::<u32>(header, 8));
        let mut indices = 0u32;
        ib_lock(ib, rd::<u32>(mesh, 0x1C).wrapping_mul(2), (num_index as u32).wrapping_mul(2), ptr_of(&mut indices), 0x800);
        let index = |k: i32| u32::from(rd::<u16>(p8(indices), 2 * k as isize));
        let (mut a, mut b, mut c) = (num_index as u32, num_index as u32, num_index as u32);
        for k in 0..num_index.max(0) {
            if rd::<u8>(done, index(k) as isize) != 0 {
                continue;
            }
            if let Some((kb, kc)) = triangle_of(rd::<u32>(header, 0xC), k) {
                (a, b, c) = (index(k), index(kb), index(kc));
            }
            src.triangle_vertex(out, a, b, c);
            wr::<u8>(done, a as isize, 1);
        }
        ib_unlock(ib);
        rw_free(done);
    } else {
        let (mut a, mut b, mut c) = (nv as u32, nv as u32, nv as u32);
        for k in 0..nv.max(0) {
            if let Some((kb, kc)) = triangle_of(rd::<u32>(header, 0xC), k) {
                (a, b, c) = (k as u32, kb as u32, kc as u32);
            }
            src.triangle_vertex(out, a, b, c);
        }
    }
    for i in 0..2 {
        if layout.locked[i] != 0 {
            vb_unlock(p8(rd::<u32>(header, 0x10 + 0x10 * i as isize)));
        }
    }
    1
}

/// The cache flushed, then the bump vertices drawn from `base` in the dynamic vertex buffer with the
/// mesh's indices.
fn flush_draw_bump(header: GPtr<u8>, mesh: GPtr<u8>, base: u32) {
    flush_cache();
    if rd::<u32>(header, 8) != 0 {
        dev_draw_indexed_primitive(device(), rd(header, 0xC), base, 0, rd(mesh, 0x18), rd(mesh, 0x1C), rd(mesh, 0x20));
    } else {
        dev_draw_primitive(device(), rd(header, 0xC), base, rd(mesh, 0x20));
    }
}

/// The bump through the pixel shaders (bump texture in stages 0 and 1, the env map in stage 2 for
/// BUMPENVMAP with a non-zero shininess), alpha blending and alpha test off for the draw.
fn shader_pass(header: GPtr<u8>, mesh: GPtr<u8>, bump: GPtr<u8>, env: GPtr<u8>, base: u32) {
    vertex_alpha_enable(0);
    set_texture(bump, 1);
    let (mut blend, mut alpha_test) = (0u32, 0u32);
    get_render_state(0x1B, ptr_of(&mut blend));
    get_render_state(0xF, ptr_of(&mut alpha_test));
    set_render_state(0x1B, 0);
    set_render_state(0xF, 0);
    let env_slot = p8(rd::<u32>(p8(rd::<u32>(mesh, 8)), g::<i32>(MATFX_MATERIAL_OFFSET).read() as isize)).byte_add(0x18);
    let with_env = !env.is_null()
        && g::<u32>(PS_BUMP_ENV).read() != 0
        && fist(rd::<f32>(env_slot, 8) * 255.0) as u8 != 0;
    if with_env {
        let mut consts = [rd::<u32>(env_slot, 8); 4];
        matfx_set_env_map_texture(env, 2, p8(rd::<u32>(env_slot, 0)));
        let ps = if rd::<u32>(env_slot, 0xC) == 0 {
            PS_BUMP_ENV
        } else if d3d9_raster_has_alpha(env) != 0 {
            PS_BUMP_ENV_FB_ALPHA
        } else {
            PS_BUMP_ENV_FB
        };
        set_pixel_shader(g::<u32>(ps).read());
        dev_set_ps_constant(device(), 0, addr32(GPtr::from_raw(consts.as_mut_ptr()).cast()), 1);
        flush_draw_bump(header, mesh, base);
        finish_env_stage(2);
    } else {
        set_pixel_shader(g::<u32>(PS_BUMP).read());
        flush_draw_bump(header, mesh, base);
    }
    set_render_state(0x1B, blend);
    set_render_state(0xF, alpha_test);
    set_texture(GPtr::NULL, 1);
}

/// The fixed-function bump: the bump texture through set 0 scaled by its inverse alpha, then added
/// through set 1 scaled by its alpha (z writes off).
fn fixed_function_pass(header: GPtr<u8>, mesh: GPtr<u8>, base: u32) {
    for (ty, v) in [(1, 4), (2, 2), (3, 0), (4, 4), (5, 2), (6, 0)] {
        tss(0, ty, v);
    }
    set_pixel_shader(0);
    if rs_is_vertex_alpha_enable() == 0 {
        vertex_alpha_enable(1);
    }
    set_render_state(0xF, 0);
    let (mut src, mut dst) = (0u32, 0u32);
    rw_render_state_get(10, ptr_of(&mut src));
    rw_render_state_get(11, ptr_of(&mut dst));
    rs_src_blend(6);
    rs_dest_blend(1);
    flush_draw_bump(header, mesh, base);
    set_render_state(0xF, 1);
    rs_src_blend(5);
    rs_dest_blend(2);
    let mut zwrite = 0u32;
    get_render_state(0xE, ptr_of(&mut zwrite));
    set_render_state(0xE, 0);
    tss(0, D3DTSS_TEXCOORDINDEX, 1);
    flush_draw_bump(header, mesh, base);
    tss(0, D3DTSS_TEXCOORDINDEX, 0);
    set_render_state(0xE, zwrite);
    vertex_alpha_enable(0);
    rw_render_state_set(10, src);
    rw_render_state_set(11, dst);
}

/// `_rpMatFXD3D9RenderBumpMap(header, mesh, flags, texture, bumpedTexture, envTexture)` (0x814460): without a
/// bumped texture the base texture is the bump (the default render when it has no alpha). The bump
/// vertices are built into the dynamic vertex buffer and drawn with the pixel shaders where the device
/// has them, else in two fixed-function passes; the mesh's streams and declaration are restored after.
/// A BUMPENVMAP material the shaders cannot do in one pass gets the env map as a second render pass.
#[hook(addr = 0x814460, conv = cdecl, name = "FUN_00814460", expect = "83 EC 20 53 8B 5C 24 38",
       unverified = "frontier2-bump", route = "L2", hazards = "heap-writes",
       note = "keeps the vertex buffer, base index and saved render states in its own argument slots (not reproduced)")]
pub fn matfx_render_bump(header: GPtr<u8>, mesh: GPtr<u8>, flags: u32, tex: GPtr<u8>, bumped: GPtr<u8>, env: GPtr<u8>) {
    let mut bump = bumped;
    if bump.is_null() {
        bump = tex;
        if tex.is_null() || d3d9_raster_has_alpha(tex) == 0 {
            matfx_default_render(header, mesh, flags, addr32(tex));
            return;
        }
    }
    let (mut vb, mut base, mut locked) = (0u32, 0u32, 0u32);
    let ok = dynamic_vertex_buffer_lock(BUMP_STRIDE, rd(mesh, 0x18), ptr_of(&mut vb), addr32(ptr_of(&mut locked).cast()), ptr_of(&mut base));
    if ok == 0 {
        return;
    }
    matfx_bump_vertices(header, mesh, p8(locked));
    dynamic_vertex_buffer_unlock(p8(vb));
    set_texture(bump, 0);
    if g::<u32>(LAST_FVF).read() != BUMP_FVF {
        g::<u32>(LAST_FVF).write(BUMP_FVF);
        g::<u32>(LAST_DECL).write(u32::MAX);
        dev_set_fvf(device(), BUMP_FVF);
    }
    set_stream_source(0, vb, 0, BUMP_STRIDE);
    set_vertex_shader(rd::<u32>(mesh, 0x10));
    let env_shader = !env.is_null() && g::<u32>(PS_BUMP_ENV).read() != 0;
    if env_shader || g::<u32>(PS_BUMP).read() != 0 {
        shader_pass(header, mesh, bump, if env_shader { env } else { GPtr::NULL }, base);
    } else {
        fixed_function_pass(header, mesh, base);
    }
    set_streams(header.byte_add(0x10), rd(header, 0x30));
    let decl = rd::<u32>(header, 0x34);
    if g::<u32>(LAST_DECL).read() != decl {
        g::<u32>(LAST_DECL).write(decl);
        g::<u32>(LAST_FVF).write(u32::MAX);
        dev_set_vertex_declaration(device(), decl);
    }
    if !env.is_null() && g::<u32>(PS_BUMP_ENV).read() == 0 {
        matfx_render_env(header, mesh, flags, 1, tex, env);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_MATFX_BUMP_VERTICES, HOOK_MATFX_RENDER_BUMP];
