//! `CPostEffects::HeatHazeFX(float intensity, bool alwaysOn)` (0x701780, batch `std12-render-2`): the heat-haze post
//! effect (copy of the frame into the haze raster, then 180 drifting jittered quads drawn from it, or one full-screen
//! quad). Unreversed in gta-reversed; ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::common::{ftol32, g, rd, x, xi};

use crate::bindings::draw_quad;
use crate::bindings::im_render_states_store as rs_store;
use crate::bindings::rw_raster_push_context;
use crate::bindings::rw_raster_render_fast;
use sa_core::bindings::rw_camera_clear;
use sa_core::bindings::rw_camera_end_update;
use sa_core::bindings::fx_render;
use crate::bindings::heat_haze_fx_init;
use crate::bindings::rs_restore;
use crate::bindings::rs_set_immediate as rs_set;
use crate::bindings::rw_im2d_render_indexed_primitive as im2d_render_indexed;
use crate::bindings::rw_raster_pop_context;
use sa_core::bindings::rs_camera_begin_update;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE;
use sa_core::platform::RS_MAXIMUM_WIDTH;
use sa_core::platform::RS_MAXIMUM_HEIGHT;
use crate::posteffects::HEAT_HAZE_MASK_MODE_TEST;
use crate::posteffects::RASTER_FRONT_BUFFER;
orig! {
    fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
}

/// `Scene.m_pRwCamera`, `RwEngineInstance`, the haze raster, the full-screen switch, the jitter.
const CAMERA: usize = 0xC1703C;
/// The quad rectangle (x0, y0, x1, y1) and the particle arrays (x, y, speed; 180 each).
const RECT: usize = 0xC40304;
const PX: usize = 0xC3FE08;
const PY: usize = 0xC3FB38;
const SPEED: usize = 0xC3F868;
/// The Im2D vertex buffer (0x1C-byte vertices), the vertex count, the index count and the index buffer.
const VERTS: usize = 0xC5F958;
const NVERTS: usize = 0xC4B950;
const IDX: usize = 0xC4B958;

fn rs(s: u32, v: u32) {
    rw_render_state_set(s, v);
}

use crate::birds_render::TEMP_INDICES_STORED;
use crate::car_env_map_render::RW_ENGINE_INSTANCE;
use crate::postfx_render::THE_CAMERA_RW;
use sa_core::rdata;

sa_core::globals! {
    list GLOBALS;
    pub static FULL_SCREEN @ 0xC402BB: u8 = 0;
}


fn gi(a: usize) -> i32 {
    g::<i32>(a).read()
}

/// `(a - b) / 2` as `cdq; sub eax, edx; sar eax, 1` (truncating).
fn half(a: i32, b: i32) -> i32 {
    a.wrapping_sub(b) / 2
}

/// `_ftol((rand() & 0xFFFF) / 32768 * n)` with `rand` returning to `site`.
fn rand_mul(site: u32, n: i32) -> i32 {
    let r = at_site(site, sa_core::crt::rand);
    ftol32(xi(r & 0xFFFF).fmul_m(rdata::ONE_OVER_32768.get()).fmul(xi(n)))
}

/// `1 / camera near plane` as stored into each vertex's rhw.
fn rhw() -> f32 {
    x(ONE.get()).fdiv_m(rd::<f32>(g::<GPtr<u8>>(CAMERA).read(), 0x80)).to_f32()
}

fn near_z() -> u32 {
    rd::<u32>(RW_ENGINE_INSTANCE.get(), 0x18)
}

/// Vertex `n`'s field at `off` (x 0, y 4, z 8, rhw 0xC, colour 0x10, u 0x14, v 0x18).
fn vtx(n: i32, off: usize) -> GPtr<u8> {
    GPtr::from_addr(VERTS + (n as u32).wrapping_mul(0x1C) as usize + off)
}

/// Six indices of two triangles `(b, b+2, b+1), (b+1, b+2, b+3)` at index `i`.
fn quad_indices(i: i32, b: i32) {
    for (j, v) in [b, b + 2, b + 1, b + 1, b + 2, b + 3].into_iter().enumerate() {
        g::<u16>(IDX + (i as usize + j) * 2).write(v as u16);
    }
}

/// `CPostEffects::HeatHazeFX(float intensity, bool alwaysOn)` (0x701780, cdecl).
///
/// `alwaysOn`: the camera is cleared to transparent black (the RwRGBA is built in the original's own `alwaysOn`
/// argument slot), the immediate-mode states stored and set, blend 5 / 2, on non-16-bit frame buffers stencil
/// states (0x15..0x1A), a full-screen `DrawQuad` (alpha 255), `Fx_c::Render(camera, true)` and the states restored;
/// otherwise the full-screen switch 0xC402BB is cleared. Intensity clamped to [0, 1] (in its argument slot).
/// `HeatHazeFXInit`, the frame copied into the haze raster (`RwRasterRenderFast` inside the raster's context between
/// `RwCameraEndUpdate` / `RsCameraBeginUpdate`), alpha `_ftol([0x8D50E8] * intensity)`. Full-screen switch: one quad
/// (vertex 2 and 3 keep the old rhw: the original stores vertex 0's and 1's twice; u / v not written), colour
/// `alpha << 24 | 0xFF0000`. Else for each of the 180 particles: the quad at the particle minus half the rectangle,
/// jittered by `±[0xC402C0]` (two `rand`), clamped to the raster (moving the texture position by half the rectangle),
/// u / v from the particle position over the raster size; the particle's y drops by `_ftol(timeStep * [0x858B8C] *
/// speed)` and below 0 it respawns at a random x, the bottom, and a random speed in `[0x8D50EC, 0x8D50F0)`. Then the
/// indexed triangle list with the haze raster and the states reset.
#[hook(addr = 0x701780, conv = cdecl, name = "CPostEffects::HeatHazeFX", expect = "83 EC 34 A1 3C 70 C1 00",
       route = "L2", hazards = "stack-residue,heap-writes", recs = "grove-walk",
       note = "writes its own argument slots (the clear colour, the clamped intensity)")]
pub fn heat_haze_fx(intensity: f32, always_on: u32) {
    let cam = g::<GPtr<u8>>(CAMERA).read();
    let not16 = rd::<i32>(rd::<GPtr<u8>>(cam, 0x60), 0x14) != 0x10;
    if always_on as u8 != 0 {
        let mut col = [0u8; 4];
        rw_camera_clear(cam, GPtr::from_raw(col.as_mut_ptr()), 2);
        rs_store();
        rs_set();
        rs(0xA, 5);
        rs(0xB, 2);
        if not16 {
            for (s, v) in [(0x15, 1), (0x16, 1), (0x17, 1), (0x18, 3), (0x1A, 0), (0x19, 8)] {
                rs(s, v);
            }
        }
        let w = xi(RS_MAXIMUM_WIDTH.get()).to_f32();
        let h = xi(RS_MAXIMUM_HEIGHT.get()).to_f32();
        draw_quad(0, 0, w.to_bits(), h.to_bits(), 0, 0, 0, 0xFF, 0);
        if not16 {
            rs(0x1A, 1);
        }
        fx_render(GPtr::<u8>::from_addr((THE_CAMERA_RW.ptr().cast::<u32>().read()) as usize), 1);
        rs_restore();
    } else {
        FULL_SCREEN.set(0);
    }
    let mut intensity = intensity;
    if !x(intensity).fcom(x(ZERO.get())).test_parity(0x05) {
        intensity = 0.0;
    } else if !x(intensity).fcom(x(ONE.get())).test_any(0x41) {
        intensity = 1.0;
    }
    heat_haze_fx_init();
    rs(2, 3);
    let cam = g::<GPtr<u8>>(CAMERA).read();
    rw_camera_end_update(cam);
    rw_raster_push_context(RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read());
    rw_raster_render_fast(rd::<GPtr<u8>>(g::<GPtr<u8>>(CAMERA).read(), 0x60), 0, 0);
    rw_raster_pop_context();
    rs_camera_begin_update(g::<GPtr<u8>>(CAMERA).read());
    g::<i32>(NVERTS).write(0);
    TEMP_INDICES_STORED.ptr().cast::<i32>().write(0);
    rs(0xE, 0);
    rs(0xC, 1);
    let alpha = ftol32(xi(gi(0x8D50E8)).fmul_m(intensity));
    g::<i32>(NVERTS).write(0);
    if not16 {
        rs(0x18, 1);
        rs(0x1A, 1);
        rs(0x19, 3);
    }
    rs(6, 0);
    rs(8, 0);
    rs(1, RASTER_FRONT_BUFFER.get());
    rs(9, 2);
    rs(0xA, 5);
    rs(0xB, 6);

    if FULL_SCREEN.get() != 0 {
        full_screen_quad(alpha);
    } else {
        particles(alpha);
    }
    rs(1, RASTER_FRONT_BUFFER.get());
    let n = g::<i32>(NVERTS).read();
    if n != 0 {
        im2d_render_indexed(3, GPtr::from_addr((VERTS as u32) as usize), n as u32, GPtr::from_addr((IDX as u32) as usize), TEMP_INDICES_STORED.get());
    }
    rs(0xE, 0);
    g::<i32>(NVERTS).write(0);
    for (s, v) in [(6, 1), (8, 1), (1, 0), (0xC, 0), (0xA, 5), (0xB, 6)] {
        rs(s, v);
    }
    if not16 {
        rs(0x15, 0);
    }
}

/// The full-screen quad of [`heat_haze_fx`] (0x701E84).
fn full_screen_quad(alpha: i32) {
    let n = g::<i32>(NVERTS).read();
    let r = RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read();
    let (rw, rh) = (xi(rd::<i32>(r, 0xC)).to_f32(), xi(rd::<i32>(r, 0x10)).to_f32());
    vtx(n, 0).cast::<u32>().write(0);
    vtx(n, 4).cast::<u32>().write(0);
    vtx(n, 8).cast::<u32>().write(near_z());
    vtx(n, 0xC).cast::<f32>().write(rhw());
    vtx(n + 1, 0).cast::<f32>().write(rw);
    vtx(n + 1, 4).cast::<u32>().write(0);
    vtx(n + 1, 8).cast::<u32>().write(near_z());
    vtx(n + 1, 0xC).cast::<f32>().write(rhw());
    vtx(n + 2, 0).cast::<u32>().write(0);
    vtx(n + 2, 4).cast::<f32>().write(rh);
    vtx(n + 2, 8).cast::<u32>().write(near_z());
    vtx(n, 0xC).cast::<f32>().write(rhw());
    vtx(n + 3, 0).cast::<f32>().write(rw);
    vtx(n + 3, 4).cast::<f32>().write(rh);
    vtx(n + 3, 8).cast::<u32>().write(near_z());
    vtx(n + 1, 0xC).cast::<f32>().write(rhw());
    let col = ((alpha as u32) << 24) | 0xFF_0000;
    for i in 0..4 {
        vtx(n + i, 0x10).cast::<u32>().write(col);
    }
    let ni = TEMP_INDICES_STORED.ptr().cast::<i32>().read();
    quad_indices(ni, n);
    g::<i32>(NVERTS).write(n + 4);
    TEMP_INDICES_STORED.ptr().cast::<i32>().write(ni + 6);
}

/// The 180 particle quads of [`heat_haze_fx`] (0x7019FD..0x701E79).
fn particles(alpha: i32) {
    let (x0, y0, x1, y1) = (gi(RECT), gi(RECT + 4), gi(RECT + 8), gi(RECT + 0xC));
    let hw = half(x1, x0);
    let hh = half(y1, y0);
    let col = ((alpha as u32) << 24) | 0xFF_FFFF;
    for i in 0..180usize {
        let mut px = gi(PX + 4 * i);
        let mut py = gi(PY + 4 * i);
        let mut a = px.wrapping_sub(hw);
        let mut c = py.wrapping_sub(hh);
        let j = HEAT_HAZE_MASK_MODE_TEST.ptr().cast::<i32>().read();
        if j > 0 {
            a = a.wrapping_add(rand_mul(0x701AB1, j.wrapping_sub(j.wrapping_neg())).wrapping_sub(j));
            let j = HEAT_HAZE_MASK_MODE_TEST.ptr().cast::<i32>().read();
            c = c.wrapping_add(rand_mul(0x701AEF, j.wrapping_sub(j.wrapping_neg())).wrapping_sub(j));
        }
        let r = RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read();
        if a < 0 {
            px = px.wrapping_add(hw);
            a = 0;
        }
        let rw = rd::<i32>(r, 0xC);
        let lim = rw.wrapping_sub(x1);
        if a > lim {
            a = lim;
            px = px.wrapping_sub(hw);
        }
        if c < 0 {
            py = py.wrapping_add(hh);
            c = 0;
        }
        let rh = rd::<i32>(r, 0x10);
        let lim = rh.wrapping_sub(y1);
        if c > lim {
            c = lim;
            py = py.wrapping_sub(hh);
        }
        let n = g::<i32>(NVERTS).read();
        let pyf = xi(py).to_f32();
        let v0 = xi(rh).fdivr_m(pyf);
        let pxf = xi(px).to_f32();
        vtx(n, 0x14).cast::<f32>().write(xi(rw).fdivr_m(pxf).to_f32());
        vtx(n, 0x18).cast::<f32>().write(v0.to_f32());
        vtx(n, 0).cast::<f32>().write(xi(a).to_f32());
        vtx(n, 4).cast::<f32>().write(xi(c).to_f32());
        vtx(n, 8).cast::<u32>().write(near_z());
        vtx(n, 0xC).cast::<f32>().write(rhw());
        let ux = px.wrapping_add(x0);
        let ax = a.wrapping_add(x1);
        let v1 = xi(rd::<i32>(r, 0x10)).fdivr_m(pyf);
        let uxf = xi(ux).to_f32();
        vtx(n + 1, 0x14).cast::<f32>().write(xi(rd::<i32>(r, 0xC)).fdivr_m(uxf).to_f32());
        vtx(n + 1, 0x18).cast::<f32>().write(v1.to_f32());
        let axf = xi(ax).to_f32();
        vtx(n + 1, 0).cast::<f32>().write(axf);
        vtx(n + 1, 4).cast::<f32>().write(xi(c).to_f32());
        vtx(n + 1, 8).cast::<u32>().write(near_z());
        vtx(n + 1, 0xC).cast::<f32>().write(rhw());
        let vy = py.wrapping_add(y0);
        let cy = c.wrapping_add(y1);
        let vyf = xi(vy).to_f32();
        let v2 = xi(rd::<i32>(r, 0x10)).fdivr_m(vyf);
        vtx(n + 2, 0x14).cast::<f32>().write(xi(rd::<i32>(r, 0xC)).fdivr_m(pxf).to_f32());
        vtx(n + 2, 0x18).cast::<f32>().write(v2.to_f32());
        vtx(n + 2, 0).cast::<f32>().write(xi(a).to_f32());
        vtx(n + 2, 4).cast::<f32>().write(xi(cy).to_f32());
        vtx(n + 2, 8).cast::<u32>().write(near_z());
        vtx(n + 2, 0xC).cast::<f32>().write(rhw());
        let v3 = xi(rd::<i32>(r, 0x10)).fdivr_m(vyf);
        vtx(n + 3, 0x14).cast::<f32>().write(xi(rd::<i32>(r, 0xC)).fdivr_m(uxf).to_f32());
        vtx(n + 3, 0x18).cast::<f32>().write(v3.to_f32());
        vtx(n + 3, 0).cast::<f32>().write(axf);
        vtx(n + 3, 4).cast::<f32>().write(xi(cy).to_f32());
        vtx(n + 3, 8).cast::<u32>().write(near_z());
        vtx(n + 3, 0xC).cast::<f32>().write(rhw());
        let ni = TEMP_INDICES_STORED.ptr().cast::<i32>().read();
        quad_indices(ni, n);
        TEMP_INDICES_STORED.ptr().cast::<i32>().write(ni + 6);
        for q in 0..4 {
            vtx(n + q, 0x10).cast::<u32>().write(col);
        }
        g::<i32>(NVERTS).write(n + 4);
        let drop = ftol32(x(g::<f32>(0xB7CB5C).read()).fmul_m(HALF.get()).fmul(xi(gi(SPEED + 4 * i))));
        let ny = gi(PY + 4 * i).wrapping_sub(drop);
        g::<i32>(PY + 4 * i).write(ny);
        if ny < 0 {
            let r = RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read();
            g::<i32>(PX + 4 * i).write(rand_mul(0x701DE6, rd::<i32>(r, 0xC).wrapping_sub(x0)));
            let r = RASTER_FRONT_BUFFER.ptr().cast::<GPtr<u8>>().read();
            g::<i32>(PY + 4 * i).write(rd::<i32>(r, 0x10).wrapping_sub(y0));
            let (hi, lo) = (gi(0x8D50F0), gi(0x8D50EC));
            g::<i32>(SPEED + 4 * i).write(rand_mul(0x701E2E, hi.wrapping_sub(lo)).wrapping_add(lo));
        }
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_HEAT_HAZE_FX];
