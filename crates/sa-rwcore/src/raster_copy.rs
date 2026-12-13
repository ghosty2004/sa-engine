//! The RW D3D9 driver's raster-to-raster copy helper 0x4CAAE0 (batch `mvpn-rw-1`), the one the
//! generic raster render dispatcher `_rwD3D9RasterRenderGeneric` (0x4CAD90) calls for texture-type
//! destinations, and its textured-quad twin 0x4CA5A0 for camera destinations (FRONTIER-2 lane C, batch
//! `frontier2-c13`, a native for the same reason). Ported from the 1.0 US bytes (no gta-reversed counterpart). Register convention:
//! source raster in EAX, stack `(rect, scaled)`, caller pops. Not hookable in phase A as a
//! `conv = reg(...)` hook: every path reaches an indirect (D3D vtable) call before its `ret`, so
//! sa-hook's `regconv_check` cannot derive the convention; registered `#[native]` for phase B with
//! the register argument modelled as the first cdecl argument (phase B callers are Rust and call it
//! directly). Not verified.
//!
//! The raster extension (`RwD3D9RasterExt`): the texture / surface, the cube face (low nibble set;
//! face in the high one) and the swap chain.

use sa_core::abi::NativeReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::shared_globals::RW_D3D9_DEVICE;
use sa_core::view::{Array, View};
use sa_core::views::RwRaster;
use sa_core::{native, orig};

use crate::common::{p8, word};
use crate::d3d9sys::{DEPTH_STENCIL_SURFACE, RENDER_SURFACE, device_caps};
use crate::raster::{RASTER_CONTEXT, ext};
use crate::views::{RwD3D9RasterExt, RwIm2DVertex, RwRect};
use crate::d3d9cam::dev_set_viewport;
use crate::d3d9dev::{set_depth_stencil_surface, set_render_target, set_render_target_surface};
use crate::d3d9state::{
    get_render_state, rs_dest_blend, rs_src_blend, rs_vertex_alpha_enable, rw_get_render_state, rw_set_render_state,
    set_render_state, set_texture_internal,
};
use crate::im2d::im2d_render_primitive;
use sa_math::fpu::xi;

sa_core::globals! {
    list RASTER_COPY_GLOBALS;
    /// The quad 0x4CA5A0 draws: four `RwIm2DVertex`
    static QUAD @ 0xB4E770: [u32; 28] = [0; 28];
}

/// The raster `_rwD3D9SetRasterContext` made current.
pub(crate) fn context() -> RwRaster {
    RwRaster::from(p8(RASTER_CONTEXT.get()))
}

/// The camera raster type.
const CAMERA: u8 = 2;

orig! {
    /// `IUnknown::Release()` (+8)
    pub(crate) fn release(o: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
    /// `IDirect3DTexture9::GetSurfaceLevel(level, out)` (+0x48)
    fn tex_get_surface_level(tex: GPtr<u8>, level: u32, out: GPtr<u32>) -> i32 = stdcall vslot 0x48 => unported;
    /// `IDirect3DCubeTexture9::GetCubeMapSurface(face, level, out)` (+0x48)
    fn cube_get_cube_map_surface(tex: GPtr<u8>, face: u32, level: u32, out: GPtr<u32>) -> i32 = stdcall vslot 0x48 => unported;
    /// `IDirect3DDevice9::UpdateSurface(src, srcRect, dst, dstPoint)` (+0x78)
    fn dev_update_surface(dev: GPtr<u8>, src: GPtr<u8>, rect: GPtr<u8>, dst: GPtr<u8>, pt: GPtr<u8>) -> i32 = stdcall vslot 0x78 => unported;
    /// `IDirect3DDevice9::GetRenderTargetData(rt, dst)` (+0x80)
    fn dev_get_render_target_data(dev: GPtr<u8>, rt: GPtr<u8>, dst: GPtr<u8>) -> i32 = stdcall vslot 0x80 => unported;
    /// `_rwD3D9TestState()` (0x7F8300): the device's cooperative level (resets a lost device); 0 = not renderable
    fn test_state() -> u32 = cdecl 0x7F8300 => crate::d3d9cam::test_state;
    /// `IDirect3DDevice9::StretchRect(src, srcRect, dst, dstRect, filter)` (+0x88)
    fn dev_stretch_rect(dev: GPtr<u8>, src: GPtr<u8>, src_rect: GPtr<u8>, dst: GPtr<u8>, dst_rect: GPtr<u8>, filter: u32) -> i32 = stdcall vslot 0x88 => unported;
}

/// A `RECT` (or a `POINT` in the first two words) local.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Rect {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

// SAFETY: four integers.
#[allow(unsafe_code)]
unsafe impl sa_core::mem::GameData for Rect {}

/// The top parent: follow the parent until it points at itself (the walk starts at the raster itself).
pub(crate) fn top_of(r: GPtr<u8>) -> GPtr<u8> {
    let mut t = r;
    loop {
        let n = RwRaster::from(t).parent().get().ptr();
        if n == t {
            return t;
        }
        t = n;
    }
}

/// The surface of a top raster: a camera (type 2) uses its texture field with a swap chain, else the
/// render surface (no reference taken); any other type takes level 0 of its texture
/// (`GetCubeMapSurface(face, 0)` when the cube nibble is set, else `GetSurfaceLevel(0)`), the result
/// ignored. The extension offset is re-read on every call, as the original does.
fn surface_of(top: GPtr<u8>, out: &mut u32) {
    let e = ext(top);
    if RwRaster::from(top).kind().read() == CAMERA {
        *out = if word(e.swap_chain()).read() != 0 { word(e.texture()).read() } else { RENDER_SURFACE.get() };
        return;
    }
    level0_surface(e, out);
}

/// Level 0 of an extension's texture: `GetCubeMapSurface(face, 0)` when the cube nibble is set (face =
/// its high nibble), else `GetSurfaceLevel(0)`; the result is ignored.
pub(crate) fn level0_surface(e: RwD3D9RasterExt, out: &mut u32) {
    let cube = e.cube_face().read();
    let tex = e.texture().read();
    if cube & 0xF != 0 {
        cube_get_cube_map_surface(tex, u32::from(cube) >> 4, 0, GPtr::from_raw(out));
    } else {
        tex_get_surface_level(tex, 0, GPtr::from_raw(out));
    }
}

/// `FUN_004caae0(src (EAX), rect, scaled)` (0x4CAAE0; caller pops): copies the source raster into the
/// current context raster `[0xB4E9E4]`. Takes the surfaces of both top parents (see `surface_of`), the
/// source rectangle `{ox, oy, ox + width, oy + height}` of the source sub-raster and the destination
/// rectangle `{dx + rect.x, dy + rect.y, ...}` (dx/dy = the context raster's sub-raster offsets; right
/// / bottom = `rect.w + left` / `rect.h + top` when `scaled`, else the source width / height + left /
/// top). By top types (camera = 2 or 5): neither a camera, or only the destination one →
/// `UpdateSurface(src, &srcRect, dst, &point)` with the point = the source's own offset `{ox, oy}` (the
/// original's, not the destination rectangle); a camera source into a non-camera destination →
/// `GetRenderTargetData(src, dst)`; both cameras → `StretchRect(src, &srcRect, dst, &dstRect, filter)`,
/// filter = linear (2) when scaled and the caps allow it, else point (1) when unscaled and allowed, else
/// none (0). Surfaces of non-type-2 top parents are released (destination first). Returns `hr >= 0`.
///
/// The destination rectangle is computed but only `StretchRect` reads it, as in the original.
#[native(addr = 0x4CAAE0, conv = cdecl, name = "FUN_004caae0")]
pub fn raster_copy_to_context(src: GPtr<u8>, rect: GPtr<u8>, scaled: u32) -> u32 {
    let src_top = top_of(src);
    let mut src_surf: u32 = 0;
    surface_of(src_top, &mut src_surf);
    let dst_top = top_of(context().ptr());
    let mut dst_surf: u32 = 0;
    surface_of(dst_top, &mut dst_surf);
    let dst = context();
    let (src, rect) = (RwRaster::from(src), RwRect::from(rect));

    let ox = src.offset_x().read() as i32;
    let oy = src.offset_y().read() as i32;
    let mut src_rect = Rect {
        left: ox,
        top: oy,
        right: ox.wrapping_add(src.width().read()),
        bottom: oy.wrapping_add(src.height().read()),
    };
    let left = (dst.offset_x().read() as i32).wrapping_add(rect.x().read());
    let top = (dst.offset_y().read() as i32).wrapping_add(rect.y().read());
    let (right, bottom) = if scaled != 0 {
        (rect.w().read().wrapping_add(left), rect.h().read().wrapping_add(top))
    } else {
        (src.width().read().wrapping_add(left), src.height().read().wrapping_add(top))
    };
    let mut dst_rect = Rect { left, top, right, bottom };
    let mut point = Rect { left: ox, top: oy, ..Default::default() };

    let camera = |t: GPtr<u8>| matches!(RwRaster::from(t).kind().read(), CAMERA | 5);
    let dev = RW_D3D9_DEVICE.get();
    let update = |sr: &mut Rect, pt: &mut Rect| {
        dev_update_surface(dev, p8(src_surf), GPtr::from_raw(sr).cast(), p8(dst_surf), GPtr::from_raw(pt).cast())
    };
    let hr = if !camera(dst_top) {
        if !camera(src_top) {
            update(&mut src_rect, &mut point)
        } else {
            dev_get_render_target_data(dev, p8(src_surf), p8(dst_surf))
        }
    } else if !camera(src_top) {
        update(&mut src_rect, &mut point)
    } else {
        let filter = stretch_filter(scaled);
        dev_stretch_rect(
            dev,
            p8(src_surf),
            GPtr::from_raw(&mut src_rect).cast(),
            p8(dst_surf),
            GPtr::from_raw(&mut dst_rect).cast(),
            filter,
        )
    };
    if RwRaster::from(dst_top).kind().read() != CAMERA {
        release(p8(dst_surf));
    }
    if RwRaster::from(src_top).kind().read() != CAMERA {
        release(p8(src_surf));
    }
    (hr >= 0) as u32
}

/// The `StretchRect` filter: linear (2) when scaled and the caps allow it, else point (1) when unscaled and allowed, else
/// none (0).
fn stretch_filter(scaled: u32) -> u32 {
    let caps = device_caps().stretch_rect_filter_caps().read();
    if scaled != 0 {
        if caps & 0x0200_0200 != 0 { 2 } else { 0 }
    } else if caps & 0x0100_0100 != 0 {
        1
    } else {
        0
    }
}

fn quad(v: usize) -> RwIm2DVertex {
    QUAD.place::<Array<RwIm2DVertex, 4>>().at(v)
}

/// `fild a; fidiv b; fstp dword`: a texture coordinate.
fn uv(a: i32, b: i32) -> u32 {
    xi(a).fdiv(xi(b)).to_f32().to_bits()
}

/// `FUN_004ca5a0(src (ESI), scaled (EBX), rect, blend)` (0x4CA5A0, proposed `_rwD3D9RasterRenderQuad`; caller pops):
/// draws the source raster into the current context raster `[0xB4E9E4]` as a textured quad. A non-camera context
/// becomes the render target (`RwD3D9SetRenderTarget(0, ctx)`); a camera one, or a failed set, renders into the default
/// surface. Depth-stencil off, the viewport = the context's sub-raster `{x, y, w, h, 0.0, 1.0}`. When
/// `_rwD3D9TestState` passes: the quad at 0xB4E770 (screen corners from `rect`, its width / height when `scaled`, else
/// the source's; z 0, rhw 1, colour -1; u / v = the source's sub-raster corners over its top parent's width / height,
/// x87 `fidiv`), the RW states 0xA / 0xB / 0xC / 0xE / 9 / 3 / 4 / 1 and the D3D states 7 / 0x16 saved, the top
/// parent's texture on stage 0, vertex alpha (plus blend 5 / 6) when `blend` and its alpha byte (ext +8) are set,
/// states 0xE = 0, 9 = scaled ? 2 : 1, 2 = 3, D3D 7 = 0, 0x16 = 1, `_rwD3D9Im2DRenderPrimitive(4, quad, 4)`, then
/// every state restored (the texture through the saved state 1). A camera context ends there. With the render target
/// set, the default surface and depth surface are restored; otherwise the drawn region is copied back: level 0 of the
/// top parent's texture (its cube face when cube), `StretchRect(default surface, context rect, that surface, source
/// rect, filter)`, the surface released.
#[native(addr = 0x4CA5A0, conv = cdecl, name = "FUN_004ca5a0")]
pub fn raster_render_quad(src: GPtr<u8>, scaled: u32, rect: GPtr<u8>, blend: u32) {
    let top = top_of(src);
    let e = ext(top);
    let (src, top, rect) = (RwRaster::from(src), RwRaster::from(top), RwRect::from(rect));
    let mut target = 0;
    let ctx = context();
    if ctx.kind().read() != CAMERA {
        target = set_render_target(0, ctx.ptr());
    }
    if target == 0 {
        set_render_target_surface(0, RENDER_SURFACE.get());
    }
    set_depth_stencil_surface(0);
    let ctx = context();
    let mut vp = [
        ctx.offset_x().read() as i32 as u32,
        ctx.offset_y().read() as i32 as u32,
        ctx.width().read() as u32,
        ctx.height().read() as u32,
        0,
        0x3F80_0000,
    ];
    dev_set_viewport(RW_D3D9_DEVICE.get(), GPtr::from_raw(vp.as_mut_ptr()));
    if test_state() != 0 {
        let f = |v: i32| (v as f32).to_bits();
        let (w, h) = if scaled != 0 { (rect.w().read(), rect.h().read()) } else { (src.width().read(), src.height().read()) };
        let (x, y) = (rect.x(), rect.y());
        word(quad(0).x()).write(f(x.read()));
        word(quad(0).y()).write(f(y.read()));
        word(quad(1).x()).write(f(x.read()));
        word(quad(1).y()).write(f(y.read().wrapping_add(h)));
        word(quad(2).x()).write(f(x.read().wrapping_add(w)));
        word(quad(2).y()).write(f(y.read()));
        word(quad(3).x()).write(f(x.read().wrapping_add(w)));
        word(quad(3).y()).write(f(h.wrapping_add(y.read())));
        let (ox, oy) = (i32::from(src.offset_x().read()), i32::from(src.offset_y().read()));
        let (sw, sh) = (src.width().read(), src.height().read());
        let (tw, th) = (top.width().read(), top.height().read());
        for v in 0..4 {
            word(quad(v).z()).write(0);
            word(quad(v).rhw()).write(0x3F80_0000);
            quad(v).emissive_color().write(0xFFFF_FFFF);
            let x = if v >= 2 { ox.wrapping_add(sw) } else { ox };
            let y = if v & 1 == 1 { oy.wrapping_add(sh) } else { oy };
            word(quad(v).u()).write(uv(x, tw));
            word(quad(v).v()).write(uv(y, th));
        }
        const RW_STATES: [u32; 8] = [0xA, 0xB, 0xC, 0xE, 9, 3, 4, 1];
        let mut saved = [0u32; 8];
        for (s, out) in RW_STATES.iter().zip(saved.iter_mut()) {
            rw_get_render_state(*s, GPtr::from_raw(out));
        }
        let (mut d7, mut d16) = (0u32, 0u32);
        get_render_state(7, GPtr::from_raw(&mut d7));
        get_render_state(0x16, GPtr::from_raw(&mut d16));
        set_texture_internal(top.ptr(), 0);
        if blend != 0 && e.alpha().read() != 0 {
            rs_vertex_alpha_enable(1);
            rs_src_blend(5);
            rs_dest_blend(6);
        } else {
            rs_vertex_alpha_enable(0);
        }
        rw_set_render_state(0xE, 0);
        rw_set_render_state(9, u32::from(scaled != 0) + 1);
        rw_set_render_state(2, 3);
        set_render_state(7, 0);
        set_render_state(0x16, 1);
        im2d_render_primitive(4, QUAD.ptr().cast(), 4);
        set_render_state(7, d7);
        set_render_state(0x16, d16);
        for (s, v) in RW_STATES[..5].iter().zip(saved) {
            rw_set_render_state(*s, v);
        }
        set_texture_internal(p8(saved[7]), 0);
        rw_set_render_state(3, saved[5]);
        rw_set_render_state(4, saved[6]);
    }
    if context().kind().read() == CAMERA {
        return;
    }
    if target != 0 {
        set_render_target_surface(0, RENDER_SURFACE.get());
        set_depth_stencil_surface(DEPTH_STENCIL_SURFACE.get());
        return;
    }
    let mut surf: u32 = 0;
    level0_surface(e, &mut surf);
    let ctx = context();
    let (cx, cy) = (i32::from(ctx.offset_x().read()), i32::from(ctx.offset_y().read()));
    let mut ctx_rect =
        Rect { left: cx, top: cy, right: ctx.width().read().wrapping_add(cx), bottom: ctx.height().read().wrapping_add(cy) };
    let (ox, oy) = (i32::from(src.offset_x().read()), i32::from(src.offset_y().read()));
    let mut src_rect =
        Rect { left: ox, top: oy, right: src.width().read().wrapping_add(ox), bottom: src.height().read().wrapping_add(oy) };
    let filter = stretch_filter(scaled);
    dev_stretch_rect(
        RW_D3D9_DEVICE.get(),
        p8(RENDER_SURFACE.get()),
        GPtr::from_raw(&mut ctx_rect).cast(),
        p8(surf),
        GPtr::from_raw(&mut src_rect).cast(),
        filter,
    );
    release(p8(surf));
}

/// Every `#[native]` of this module.
pub const NATIVES: &[NativeReg] = &[NATIVE_RASTER_COPY_TO_CONTEXT, NATIVE_RASTER_RENDER_QUAD];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = RASTER_COPY_GLOBALS;
