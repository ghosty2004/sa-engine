//! PORT-RW-5 module `d3d9cam`: D3D9 camera begin / end update and the driver's system entry (see
//! docs/arch/rw-port.md, PORT-RW-5). Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::field::addr32 as a32;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RwRaster, RwRgba};
use sa_core::{hook, orig};

use crate::common::{element, p8, rd, word, wr};
use crate::d3d9dev::{CURRENT_DEPTH_STENCIL, NUM_LIGHTS, RESTORE_DEVICE_CALLBACK, light_entry, render_target};
use crate::d3d9state::device;
use crate::d3d9sys::{
    ACTIVE_VIEW_PROJ_TRANSFORM, ADAPTER_INDEX, ADAPTER_TYPE, CURRENT_CAMERA, CURRENT_MODE_INDEX, DEPTH_STENCIL_SURFACE,
    DIRECT3D_OBJECT, DISPLAY_MODES, HAS_STENCIL_BUFFER, INSIDE_SCENE, MAX_MULTISAMPLING_LEVELS,
    MAX_MULTISAMPLING_LEVELS_NON_MASK, NEED_TO_COPY_FROM_BACK_BUFFER, NUM_DISPLAY_MODES, PROJ_TRANSFORM, RENDER_SURFACE,
    SELECTED_MULTISAMPLING_LEVELS, SELECTED_MULTISAMPLING_LEVELS_NON_MASK, STENCIL_CLEAR_VALUE, SYSTEM_STARTED,
    VIEW_TRANSFORM, WINDOW_HANDLE, adapter_information, desktop_mode, device_caps, present_parameters,
    present_parameters_word,
};
use crate::views::{D3dMatrix, RwCamera, RwD3D9RasterExt, RxD3D9DisplayMode};

orig! {
    /// `IDirect3D9::CheckDeviceMultiSampleType(adapter, type, format, windowed, samples, quality*)` (+0x2C)
    fn d3d_check_multisample(d3d: GPtr<u8>, adapter: u32, dev_type: u32, format: u32, windowed: u32, samples: u32, quality: u32) -> i32
        = stdcall vslot 0x2C => unported;
}


/// `RwD3D9ChangeMultiSamplingLevels(int32 levels)` (0x7F8A90, cdecl). Nothing (1) before the mode list
/// exists or when the level is unchanged. Saves the present parameters and the level / quality, clamps the
/// level to the maximum (unsigned); below 2 the level and the quality become 1; else it steps the level down
/// while `CheckDeviceMultiSampleType(adapter, devType, format, windowed = !(mode flags & 1), level)` fails
/// (stopping below 2 without forcing 1), and the quality becomes `scale * clamped / max` (unsigned). Then
/// `D3D9DeviceReleaseVideoMemory`, `TestCooperativeLevel`, the present parameters for the current mode and
/// `Reset`: on success the post-reset sequence and the restore callback, 1 when the sequence succeeded; a
/// failed `Reset` or sequence (after releasing video memory again) restores the saved parameters, level and
/// quality and resets again: failure → 0, else the post-reset sequence and the callback → 1.
#[hook(addr = 0x7F8A90, conv = cdecl, name = "RwD3D9ChangeMultiSamplingLevels", expect = "A1 38 7C C9 00 83 EC 38",
       route = "L3-only", hazards = "none", recs = "menus-hud",
       note = "device reset (OS effects); not double-runnable")]
pub fn change_multisampling_levels(levels: u32) -> u32 {
    if SYSTEM_STARTED.get() == 0 || SELECTED_MULTISAMPLING_LEVELS.get() == levels {
        return 1;
    }
    let mut saved = [0u32; 0xE];
    for (k, v) in saved.iter_mut().enumerate() {
        *v = present_parameters_word(k).read();
    }
    let old_levels = SELECTED_MULTISAMPLING_LEVELS.get();
    let old_quality = SELECTED_MULTISAMPLING_LEVELS_NON_MASK.get();
    let max = MAX_MULTISAMPLING_LEVELS.get();
    let clamped = if levels > max { max } else { levels };
    SELECTED_MULTISAMPLING_LEVELS.set(clamped);
    let quality = if clamped < 2 {
        SELECTED_MULTISAMPLING_LEVELS.set(1);
        1
    } else {
        loop {
            let windowed = !adapter_information().flags().read() & 1;
            let d3d = p8(DIRECT3D_OBJECT.get());
            let hr = d3d_check_multisample(d3d, ADAPTER_INDEX.get(), ADAPTER_TYPE.get(),
                adapter_information().mode().format().read(), windowed, SELECTED_MULTISAMPLING_LEVELS.get(), 0);
            if hr >= 0 {
                break;
            }
            let l = SELECTED_MULTISAMPLING_LEVELS.get().wrapping_sub(1);
            SELECTED_MULTISAMPLING_LEVELS.set(l);
            if l < 2 {
                break;
            }
        }
        MAX_MULTISAMPLING_LEVELS_NON_MASK.get().wrapping_mul(clamped) / max
    };
    SELECTED_MULTISAMPLING_LEVELS_NON_MASK.set(quality);
    release_video_memory();
    dev_test_cooperative_level(device());
    set_present_parameters(a32(adapter_information().mode().ptr()), adapter_information().flags().read(), desktop_mode().format().read());
    if dev_reset(device(), a32(present_parameters().ptr())) >= 0 {
        let ok = after_reset();
        rcb();
        if ok {
            return 1;
        }
        release_video_memory();
    }
    for (k, v) in saved.iter().enumerate() {
        present_parameters_word(k).write(*v);
    }
    SELECTED_MULTISAMPLING_LEVELS.set(old_levels);
    SELECTED_MULTISAMPLING_LEVELS_NON_MASK.set(old_quality);
    if dev_reset(device(), a32(present_parameters().ptr())) < 0 {
        return 0;
    }
    after_reset();
    rcb();
    1
}


orig! {
    /// `IDirect3DTexture9::GetSurfaceLevel(level, surface)` (+0x48)
    fn tex_get_surface_level(tex: GPtr<u8>, level: u32, out: GPtr<u32>) -> i32 = stdcall vslot 0x48 => unported;
    /// `IDirect3DCubeTexture9::GetCubeMapSurface(face, level, surface)` (+0x48)
    fn cube_get_cube_map_surface(tex: GPtr<u8>, face: u32, level: u32, out: GPtr<u32>) -> i32 = stdcall vslot 0x48 => unported;
    /// `IDirect3DDevice9::StretchRect(src, srcRect, dst, dstRect, filter)` (+0x88)
    fn dev_stretch_rect(dev: GPtr<u8>, src: u32, src_rect: GPtr<u8>, dst: u32, dst_rect: GPtr<u8>, filter: u32) -> i32 = stdcall vslot 0x88 => unported;
    /// `IUnknown::Release()` (+8)
    fn release(o: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
}

/// `_rwD3D9CameraEndUpdate(out, camera, flags)` (0x7F98D0; reads none of its arguments). For the current
/// camera (0xC9BCC0) whose frame buffer's parent raster has no swap chain (extension +0x1C), is a camera
/// texture (type byte +0x20 == 5) and has a pending copy (0xC97C34): the texture's level-0 surface
/// (`GetCubeMapSurface(face = ext byte +9 >> 4, 0)` when the low nibble of that byte is set, else
/// `GetSurfaceLevel(0)`), the rectangle `{x, y, x + width, y + height}` of the frame buffer (offsets i16
/// +0x1C / +0x1E, size +0xC / +0x10) and `StretchRect(0xC97C30, &rect, surface, &rect, POINT when
/// 0xC9BFF4 & 0x1000100 else NONE)`, the surface released and the pending flag cleared. Always clears
/// the current camera and returns 1. A failed surface query leaves the original's surface local
/// uninitialised (port: 0).
#[hook(addr = 0x7F98D0, conv = cdecl, name = "_rwD3D9CameraEndUpdate", expect = "A1 C0 BC C9 00",
       route = "L2", hazards = "uninit-locals", recs = "grove-walk")]
pub fn camera_end_update(_out: u32, _camera: u32, _flags: u32) -> u32 {
    let cam = p8(CURRENT_CAMERA.get());
    let fb = p8(RwCamera::from(cam).frame_buffer().bits().read());
    let parent = p8(RwRaster::from(fb).parent().bits().read());
    let ext = ext_of(parent);
    if ext.swap_chain().bits().read() == 0 && RwRaster::from(parent).kind().read() == 5 && NEED_TO_COPY_FROM_BACK_BUFFER.get() != 0 {
        let face = ext.cube_face().read();
        let tex = p8(ext.texture().bits().read());
        let mut surf: u32 = 0;
        if face & 0xF != 0 {
            cube_get_cube_map_surface(tex, (face >> 4) as u32, 0, GPtr::from_raw(&mut surf));
        } else {
            tex_get_surface_level(tex, 0, GPtr::from_raw(&mut surf));
        }
        let left = RwRaster::from(fb).offset_x().read() as i32;
        let top = RwRaster::from(fb).offset_y().read() as i32;
        let mut rect = [
            left as u32,
            top as u32,
            (RwRaster::from(fb).width().read() as u32).wrapping_add(left as u32),
            (RwRaster::from(fb).height().read() as u32).wrapping_add(top as u32),
        ];
        let filter = (device_caps().stretch_rect_filter_caps().read() & 0x100_0100 != 0) as u32;
        let rp: GPtr<u8> = GPtr::from_raw(rect.as_mut_ptr()).cast();
        dev_stretch_rect(device(), RENDER_SURFACE.get(), rp, surf, rp, filter);
        release(p8(surf));
        NEED_TO_COPY_FROM_BACK_BUFFER.set(0);
    }
    CURRENT_CAMERA.set(0);
    1
}


use crate::bindings::im2d_render_open;
use crate::bindings::d3d9_im3d_render_open_call as im3d_render_open;
use crate::bindings::set_present_parameters;
orig! {
    /// `IDirect3DDevice9::TestCooperativeLevel()` (+0xC)
    fn dev_test_cooperative_level(dev: GPtr<u8>) -> i32 = stdcall vslot 0xC => unported;
    /// `IDirect3DDevice9::Reset(params)` (+0x40)
    fn dev_reset(dev: GPtr<u8>, params: u32) -> i32 = stdcall vslot 0x40 => unported;
    /// `IDirect3DDevice9::GetRenderTarget(index, out)` (+0x98)
    fn dev_get_render_target(dev: GPtr<u8>, index: u32, out: u32) -> i32 = stdcall vslot 0x98 => unported;
    /// `IDirect3DDevice9::GetDepthStencilSurface(out)` (+0xA0)
    fn dev_get_depth_stencil_surface(dev: GPtr<u8>, out: u32) -> i32 = stdcall vslot 0xA0 => unported;
    /// `IDirect3DDevice9::SetLight(index, light)` (+0xCC)
    fn dev_set_light(dev: GPtr<u8>, index: u32, light: u32) -> i32 = stdcall vslot 0xCC => unported;
    /// `IDirect3DDevice9::LightEnable(index, enable)` (+0xD4)
    fn dev_light_enable(dev: GPtr<u8>, index: u32, enable: u32) -> i32 = stdcall vslot 0xD4 => unported;

    /// Releases the default-pool driver objects before a reset (0x7F7F70)
    fn release_video_memory() = cdecl 0x7F7F70 => unported;
    /// Re-creates the VM rasters after a reset (0x4CC970)
    fn restore_video_memory_rasters() -> u32 = cdecl 0x4CC970 => unported;
    /// `_rwD3D9DynamicVertexBufferRestore()` (0x7F58D0)
    fn dynamic_vertex_buffer_restore() -> u32 = cdecl 0x7F58D0 => crate::d3d9vb::dynamic_vertex_buffer_restore;
    /// `_rwD3D9RenderStateReset()` (0x7FD100)
    fn render_state_reset() = cdecl 0x7FD100 => unported;
    /// The device restore callback through its pointer
    fn call_restore_cb(f: u32) = cdecl dyn => unported;

    /// USER32 `GetWindowLongA(hwnd, index)` (IAT 0x858260)
    fn get_window_long(hwnd: u32, index: i32) -> u32 = stdcall cell 0x858260 => unported;
    /// USER32 `GetMenu(hwnd)` (IAT 0x858264)
    fn get_menu(hwnd: u32) -> u32 = stdcall cell 0x858264 => unported;
    /// USER32 `AdjustWindowRectEx(rect, style, menu, exStyle)` (IAT 0x858268)
    fn adjust_window_rect_ex(rect: GPtr<u8>, style: u32, menu: u32, ex_style: u32) -> u32 = stdcall cell 0x858268 => unported;
    /// USER32 `SetWindowLongA(hwnd, index, value)` (IAT 0x858274)
    fn set_window_long(hwnd: u32, index: i32, value: u32) -> u32 = stdcall cell 0x858274 => unported;
    /// USER32 `SetWindowPos(hwnd, after, x, y, cx, cy, flags)` (IAT 0x8582E0)
    fn set_window_pos(hwnd: u32, after: u32, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> u32 = stdcall cell 0x8582E0 => unported;
    /// USER32 `GetClientRect(hwnd, rect)` (IAT 0x858304)
    fn get_client_rect(hwnd: u32, rect: GPtr<u8>) -> u32 = stdcall cell 0x858304 => unported;
}

/// The device reset sequence shared by both attempts of [`change_video_mode`] after a successful
/// `Reset`: re-fetch (and release) the render target and depth surface, then the VM rasters and dynamic
/// buffers, render states, the cached lights (`SetLight` + `LightEnable` each; the last HRESULT < 0
/// stops), Im2D and Im3D. True when all succeeded.
fn after_reset() -> bool {
    dev_get_render_target(device(), 0, a32(RENDER_SURFACE.ptr().cast::<u8>()));
    release(p8(RENDER_SURFACE.get()));
    dev_get_depth_stencil_surface(device(), a32(DEPTH_STENCIL_SURFACE.ptr().cast()));
    release(p8(DEPTH_STENCIL_SURFACE.get()));
    if restore_video_memory_rasters() == 0 || dynamic_vertex_buffer_restore() == 0 {
        return false;
    }
    render_state_reset();
    let n = NUM_LIGHTS.get() as i32;
    if n > 0 {
        let mut i: i32 = 0;
        let mut hr: i32;
        loop {
            dev_set_light(device(), i as u32, a32(light_entry(i as u32).ptr()));
            hr = dev_light_enable(device(), i as u32, light_entry(i as u32).enabled().read());
            i += 1;
            if i >= NUM_LIGHTS.get() as i32 {
                break;
            }
        }
        if hr < 0 {
            return false;
        }
    }
    im2d_render_open() != 0 && im3d_render_open() != 0
}

/// `AdjustWindowRectEx` of `rect` for the window's style, menu and extended style, then
/// `SetWindowPos(hwnd, NULL, left, bottom, right - left, bottom - top, flags)` (the original passes the
/// bottom as `y`; both callers' flags include SWP_NOMOVE, so it is ignored).
fn fit_window(rect: &mut [i32; 4], flags: u32) {
    let hwnd = WINDOW_HANDLE.get();
    let ex = get_window_long(hwnd, -20);
    let menu = (get_menu(WINDOW_HANDLE.get()) != 0) as u32;
    let style = get_window_long(WINDOW_HANDLE.get(), -16);
    adjust_window_rect_ex(GPtr::from_raw(rect.as_mut_ptr()).cast(), style, menu, ex);
    let [l, t, r, b] = *rect;
    set_window_pos(WINDOW_HANDLE.get(), 0, l, b, r.wrapping_sub(l), b.wrapping_sub(t), flags);
}

/// `RwD3D9ChangeVideoMode(mode)` (0x7F8640). Returns 1 without doing anything before the video modes
/// are set up (0xC97C38), for a mode outside `[0, numModes)` or the current one. Otherwise the present
/// parameters are saved, the default-pool objects released (0x7F7F70), `TestCooperativeLevel`, the
/// parameters set from the mode (0x7F6CB0 with the mode's flags and the create flags) and the device
/// `Reset`; on success the post-reset sequence, then the restore callback (0xC980B0) when set. When
/// the reset or the sequence failed: (only after a failed sequence: release again) the saved
/// parameters are put back and the device reset again (failure returns 0), the same sequence (result
/// ignored) and the restore callback; returns 1. On success: the current mode, the engine mode
/// globals (width, height, refresh, format, flags; depth 32 for formats 0x15 / 0x16 / 0x23, 16 for
/// 0x17-0x19, else 0) and the window: fullscreen sizes it to the mode (`AdjustWindowRectEx`,
/// `SetWindowPos` flags 6), windowed sets WS_OVERLAPPEDWINDOW | WS_VISIBLE, sizes it to the back buffer
/// (flags 0x26) and stores the client size as the engine width / height. Returns 1.
#[hook(addr = 0x7F8640, conv = cdecl, name = "RwD3D9ChangeVideoMode", expect = "A1 38 7C C9 00",
       route = "L3-only", hazards = "none", recs = "menus-hud",
       note = "device reset and window changes (OS effects); not double-runnable")]
pub fn change_video_mode(mode: i32) -> u32 {
    if SYSTEM_STARTED.get() == 0
        || mode < 0
        || mode >= (NUM_DISPLAY_MODES.get() as i32)
        || (CURRENT_MODE_INDEX.get() as i32) == mode
    {
        return 1;
    }
    let mut saved = [0u32; 14];
    for (k, v) in saved.iter_mut().enumerate() {
        *v = present_parameters_word(k).read();
    }
    release_video_memory();
    dev_test_cooperative_level(device());
    let m = (mode as u32).wrapping_mul(0x14);
    let modes = DISPLAY_MODES.get();
    set_present_parameters(
        modes.wrapping_add(m),
        rd::<u32>(p8(modes.wrapping_add(m)), 0x10),
        desktop_mode().format().read(),
    );
    let mut ok = false;
    let reset_ok = dev_reset(device(), a32(present_parameters().ptr())) >= 0;
    if reset_ok {
        ok = after_reset();
        let cb = RESTORE_DEVICE_CALLBACK.get();
        if cb != 0 {
            call_restore_cb(cb);
        }
    }
    if !ok {
        if reset_ok {
            release_video_memory();
        }
        for (k, v) in saved.iter().enumerate() {
            present_parameters_word(k).write(*v);
        }
        if dev_reset(device(), a32(present_parameters().ptr())) < 0 {
            return 0;
        }
        after_reset();
        let cb = RESTORE_DEVICE_CALLBACK.get();
        if cb != 0 {
            call_restore_cb(cb);
        }
        return 1;
    }
    CURRENT_MODE_INDEX.set((mode) as u32);
    let entry = RxD3D9DisplayMode::from(p8(DISPLAY_MODES.get().wrapping_add(m)));
    let (w, h) = (entry.mode().width().read(), entry.mode().height().read());
    adapter_information().mode().width().write(w);
    adapter_information().mode().height().write(h);
    adapter_information().mode().refresh_rate().write(entry.mode().refresh_rate().read());
    adapter_information().mode().format().write(entry.mode().format().read());
    adapter_information().flags().write(entry.flags().read());
    let depth = match entry.mode().format().read() {
        0x15 | 0x16 | 0x23 => 32,
        0x17..=0x19 => 16,
        _ => 0,
    };
    adapter_information().display_depth().write(depth);
    if present_parameters().windowed().read() == 0 {
        let mut r = [0, 0, w as i32, h as i32];
        fit_window(&mut r, 6);
    } else {
        set_window_long(WINDOW_HANDLE.get(), -16, 0x10CF_0000);
        let mut r = [
            0,
            0,
            (present_parameters().back_buffer_width().read() as i32),
            (present_parameters().back_buffer_height().read() as i32),
        ];
        fit_window(&mut r, 0x26);
        get_client_rect(WINDOW_HANDLE.get(), GPtr::from_raw(r.as_mut_ptr()).cast());
        adapter_information().mode().width().write((r[2]) as u32);
        adapter_information().mode().height().write((r[3]) as u32);
    }
    1
}

// ------------------------------------------------------------------ STD-4 -------------------------
// `_rwD3D9CameraBeginUpdate`, `_rwD3D9CameraClear`, `_rwD3D9RasterShowRaster` (they replace sa-game's
// `rw_standin.rs` stand-ins).

sa_core::globals! {
    list CAMERA_GLOBALS;
    /// RW clear flags -> `D3DCLEAR`
    static CLEAR_FLAGS @ 0x8847E0: [u32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
}

const D3DERR_DEVICELOST: i32 = 0x8876_0868u32 as i32;
const D3DERR_DEVICENOTRESET: i32 = 0x8876_0869u32 as i32;
const D3DERR_INVALIDCALL: i32 = 0x8876_086Cu32 as i32;

use crate::bindings::frame_get_ltm;
use crate::bindings::rw_matrix_invert as matrix_invert;
use crate::bindings::rw_raster_create as raster_create;
use crate::bindings::rw_raster_destroy as raster_destroy;
use crate::bindings::set_transform;
use crate::d3d9rast::{dev_create_additional_swap_chain, swap_chain_get_back_buffer};
use crate::raster::pixel_format;
use crate::d3d9sys::get_window_rect;
orig! {
    /// `IDirect3DDevice9::SetRenderTarget(index, surface)` (+0x94)
    fn dev_set_render_target(dev: GPtr<u8>, index: u32, surface: u32) -> i32 = stdcall vslot 0x94 => unported;
    /// `IDirect3DDevice9::SetDepthStencilSurface(surface)` (+0x9C)
    fn dev_set_depth_stencil_surface(dev: GPtr<u8>, surface: u32) -> i32 = stdcall vslot 0x9C => unported;
    /// `IDirect3DDevice9::BeginScene()` (+0xA4)
    fn dev_begin_scene(dev: GPtr<u8>) -> i32 = stdcall vslot 0xA4 => unported;
    /// `IDirect3DDevice9::EndScene()` (+0xA8)
    fn dev_end_scene(dev: GPtr<u8>) -> i32 = stdcall vslot 0xA8 => unported;
    /// `IDirect3DDevice9::Clear(count, rects, flags, color, z, stencil)` (+0xAC)
    pub(crate) fn dev_clear(dev: GPtr<u8>, count: u32, rects: u32, flags: u32, color: u32, z: f32, stencil: u32) -> i32 = stdcall vslot 0xAC => unported;
    /// `IDirect3DDevice9::SetViewport(viewport)` (+0xBC)
    pub fn dev_set_viewport(dev: GPtr<u8>, vp: GPtr<u32>) -> i32 = stdcall vslot 0xBC => unported;
    /// `IDirect3DDevice9::Present(src, dst, hwnd, dirty)` (+0x44)
    fn dev_present(dev: GPtr<u8>, src: u32, dst: u32, hwnd: u32, dirty: u32) -> i32 = stdcall vslot 0x44 => unported;
    /// `IDirect3DSwapChain9::Present(src, dst, hwnd, dirty, flags)` (+0xC)
    fn swap_chain_present(sc: GPtr<u8>, src: u32, dst: u32, hwnd: u32, dirty: u32, flags: u32) -> i32 = stdcall vslot 0xC => unported;
    /// `IDirect3DSurface9::GetDesc(desc)` (+0x30)
    fn surf_get_desc(s: GPtr<u8>, desc: GPtr<u32>) -> i32 = stdcall vslot 0x30 => unported;
    /// `IDirect3D9::GetAdapterDisplayMode(adapter, out)` (+0x20)
    fn d3d_get_adapter_display_mode(d: GPtr<u8>, adapter: u32, out: GPtr<u32>) -> i32 = stdcall vslot 0x20 => unported;

    /// USER32 `IsIconic(hwnd)` (IAT 0x85825C)
    fn is_iconic(hwnd: u32) -> u32 = stdcall cell 0x85825C => unported;
    /// `_rwProcessorForceSinglePrecision()` (0x857432)
    fn force_single_precision() = cdecl 0x857432 => crate::d3d9sys::processor_force_single_precision;
    /// `FUN_007f5800()`: the dynamic vertex buffers' frame advance
    fn dynamic_vertex_buffer_frame() = cdecl 0x7F5800 => crate::d3d9vb::dynamic_vertex_buffer_manager_frame;
}

fn rcb() {
    let cb = RESTORE_DEVICE_CALLBACK.get();
    if cb != 0 {
        call_restore_cb(cb);
    }
}
fn ext_of(r: GPtr<u8>) -> RwD3D9RasterExt {
    crate::raster::ext(r)
}
fn set_rt(s: u32) {
    if render_target(0).read() != s {
        render_target(0).write(s);
        dev_set_render_target(device(), 0, s);
    }
}
fn set_ds(s: u32) {
    if CURRENT_DEPTH_STENCIL.get() != s {
        CURRENT_DEPTH_STENCIL.set(s);
        dev_set_depth_stencil_surface(device(), s);
    }
}
fn viewport(x: u32, y: u32, w: u32, h: u32) {
    let mut vp = [x, y, w, h, 0, 0x3F80_0000];
    dev_set_viewport(device(), GPtr::from_raw(vp.as_mut_ptr()));
}
/// The level-0 surface of a camera texture's extension (cube face from the high nibble of +9).
fn texture_surface(e: RwD3D9RasterExt) -> u32 {
    let mut s: u32 = 0;
    let cube = e.cube_face().read();
    let tex = p8(e.texture().bits().read());
    if cube & 0xF != 0 {
        cube_get_cube_map_surface(tex, (cube >> 4) as u32, 0, GPtr::from_raw(&mut s));
    } else {
        tex_get_surface_level(tex, 0, GPtr::from_raw(&mut s));
    }
    s
}

/// A swap-chain camera's Z raster when the window's client size `(w, h)` equals the frame buffer's
/// original size: a top-level Z raster of another size is destroyed and re-created at that size
/// (`RwRasterCreate(w, h, 0, ZBUFFER)`, kept when it succeeds). Returns the camera's Z raster
/// (the new one, or NULL when the re-creation failed).
fn swap_chain_zbuffer(camera: GPtr<u8>, w: i32, h: i32) -> u32 {
    let rw_camera = RwCamera::from(camera);
    let z = rw_camera.z_buffer().bits().read();
    if z == 0 || RwRaster::from(p8(z)).parent().bits().read() != z || (w == RwRaster::from(p8(z)).width().read() && h == RwRaster::from(p8(z)).height().read()) {
        return z;
    }
    rw_camera.z_buffer().clear();
    raster_destroy(p8(z));
    let nz = raster_create((w as u32) as i32, (h as u32) as i32, 0, 1);
    if !nz.is_null() {
        rw_camera.z_buffer().bits().write(nz.addr() as u32);
    }
    nz.addr() as u32
}

/// The swap-chain branch shared by begin update and clear: the client size of the extension's
/// window (+0x20; empty: `None`), the Z raster re-created at that size or the window attached
/// (`RwD3D9CameraAttachWindow`, when the frame buffer is its own parent), the swap chain's surface
/// and the Z raster's surface (or none) as render target / depth. Returns the frame buffer.
fn swap_chain_targets(camera: GPtr<u8>) -> Option<GPtr<u8>> {
    let rw_camera = RwCamera::from(camera);
    let mut fb = p8(rw_camera.frame_buffer().bits().read());
    let top = p8(RwRaster::from(fb).parent().bits().read());
    let mut e = ext_of(top);
    let mut rc = [0i32; 4];
    get_client_rect(e.window().read(), GPtr::from_raw(rc.as_mut_ptr()).cast());
    if rc[2] == 0 || rc[3] == 0 {
        return None;
    }
    let z = if rc[2] == RwRaster::from(top).original_width().read() && rc[3] == RwRaster::from(top).original_height().read() {
        swap_chain_zbuffer(camera, rc[2], rc[3])
    } else {
        if fb == top {
            camera_attach_window(camera, e.window().read());
            fb = p8(rw_camera.frame_buffer().bits().read());
            e = ext_of(p8(RwRaster::from(fb).parent().bits().read()));
        }
        rw_camera.z_buffer().bits().read()
    };
    set_rt(e.texture().bits().read());
    if z != 0 {
        set_ds(ext_of(p8(RwRaster::from(p8(z)).parent().bits().read())).texture().bits().read());
    } else if CURRENT_DEPTH_STENCIL.get() != 0 {
        CURRENT_DEPTH_STENCIL.set(0);
        dev_set_depth_stencil_surface(device(), 0);
    }
    Some(fb)
}

/// The main-window resize shared by begin update and clear (client size `rc` differs from the
/// engine mode): default-pool objects released, a windowed device takes the client size (when
/// `TestCooperativeLevel` succeeds), `Reset` and the post-reset sequence (+ restore callback); on
/// success the client size becomes the engine size. Otherwise (released again after a failed
/// sequence) a fullscreen device fails; a windowed one is reset at the engine size (failure:
/// false), the window resized to it (maximised style removed, `AdjustWindowRectEx`,
/// `SetWindowPos` flags 6) and the post-reset sequence run again (+ callback).
fn resize_device(rc: &[i32; 4]) -> bool {
    release_video_memory();
    if dev_test_cooperative_level(device()) >= 0 && present_parameters().windowed().read() != 0 {
        present_parameters().back_buffer_width().write((rc[2]) as u32);
        present_parameters().back_buffer_height().write((rc[3]) as u32);
    }
    if dev_reset(device(), a32(present_parameters().ptr())) >= 0 {
        let ok = after_reset();
        rcb();
        if ok {
            adapter_information().mode().width().write((rc[2]) as u32);
            adapter_information().mode().height().write((rc[3]) as u32);
            return true;
        }
        release_video_memory();
    }
    if present_parameters().windowed().read() == 0 {
        return false;
    }
    present_parameters().back_buffer_height().write(adapter_information().mode().height().read());
    present_parameters().back_buffer_width().write(adapter_information().mode().width().read());
    if dev_reset(device(), a32(present_parameters().ptr())) < 0 {
        return false;
    }
    let mut r = [
        rc[0],
        rc[1],
        (adapter_information().mode().width().read() as i32).wrapping_add(rc[0]),
        (adapter_information().mode().height().read() as i32).wrapping_add(rc[1]),
    ];
    if get_window_long(WINDOW_HANDLE.get(), -16) & 0x100_0000 != 0 {
        let s = get_window_long(WINDOW_HANDLE.get(), -16);
        set_window_long(WINDOW_HANDLE.get(), -16, s & 0xFEFF_FFFF);
    }
    fit_window(&mut r, 6);
    after_reset();
    rcb();
    true
}

/// The main window's client rectangle for begin update / clear: `None` when empty or minimised;
/// a size other than the engine mode's resizes the device first ([`resize_device`]; `None` when
/// that fails).
fn main_window_ready() -> Option<()> {
    let mut rc = [0i32; 4];
    get_client_rect(WINDOW_HANDLE.get(), GPtr::from_raw(rc.as_mut_ptr()).cast());
    if rc[2] == 0 || rc[3] == 0 || is_iconic(WINDOW_HANDLE.get()) != 0 {
        return None;
    }
    if (rc[2] != (adapter_information().mode().width().read() as i32) || rc[3] != (adapter_information().mode().height().read() as i32)) && !resize_device(&rc) {
        return None;
    }
    Some(())
}

/// `_rwD3D9CameraBeginUpdate(out, camera, flags)` (0x7F8F20, `stdFunc[1]`). x87 single precision
/// (0x857432); the current camera (0xC9BCC0); the view matrix = inverse of the frame's LTM with the
/// first column negated and the last column (0, 0, 0, 1), set as D3DTS_VIEW; the projection (view
/// window, view offset, near / far; parallel: z scale 1/(far-near), w 1; perspective: far/(far-near),
/// w from z) as D3DTS_PROJECTION (x87 single-precision arithmetic). Then the targets: a swap-chain
/// frame buffer (extension +0x1C) its swap chain's surface and the camera's Z raster; the main
/// window (client area empty or minimised: 0; another size: device resize) a camera texture's level
/// surface when it was created as a render target (with the Z raster's surface, or a level-0
/// surface of a non-Z raster), else the back buffer with the copy-at-end-update flag 0xC97C34; any
/// other raster the back buffer and depth surface. The viewport is the frame buffer's sub-rectangle.
/// `TestCooperativeLevel`: DEVICENOTRESET resets the device (an INVALIDCALL reset of a windowed
/// device retries with the desktop format) and runs the post-reset sequence; a failure clears the
/// in-scene flag and returns 0. Otherwise `BeginScene` unless already in a scene; returns the
/// in-scene flag.
#[hook(addr = 0x7F8F20, conv = cdecl, name = "WindowedModeHooks::RenderWare::_rwD3D9CameraBeginUpdate", expect = "83 EC 50 53 55 56 57",
       route = "L2", hazards = "none", recs = "boot,menus-hud",
       note = "x87 control word; device reset / window paths need OS effects (L3)")]
pub fn camera_begin_update(_out: u32, camera: GPtr<u8>, _flags: u32) -> u32 {
    use sa_math::x87::X87;
    let ld = |f: Field<f32>| X87::from_f32(f.read());
    let st = |f: Field<f32>, v: X87| f.write(v.to_f32());
    let cam = RwCamera::from(camera);
    let (recip, offset) = (cam.recip_view_window(), cam.view_offset());
    force_single_precision();
    CURRENT_CAMERA.set(camera.addr() as u32);
    let ltm = frame_get_ltm(cam.object().object().parent().read());
    let view = D3dMatrix::from(VIEW_TRANSFORM.ptr().cast::<u8>());
    matrix_invert(view.ptr(), ltm);
    for m in [view.m11(), view.m21(), view.m31(), view.m41()] {
        st(m, ld(m).fchs());
    }
    word(view.m14()).write(0);
    word(view.m24()).write(0);
    word(view.m34()).write(0);
    word(view.m44()).write(0x3F80_0000);
    set_transform(2, view.ptr());
    let proj = D3dMatrix::from(PROJ_TRANSFORM.ptr().cast::<u8>());
    word(proj.m11()).write(word(recip.x()).read());
    word(proj.m22()).write(word(recip.y()).read());
    st(proj.m31(), ld(offset.x()).fmul_m(recip.x().read()));
    st(proj.m32(), ld(offset.y()).fmul_m(recip.y().read()));
    st(proj.m41(), ld(offset.x()).fmul_m(recip.x().read()).fchs());
    st(proj.m42(), ld(offset.y()).fmul_m(recip.y().read()).fchs());
    let d = ld(cam.far_plane()).fsub_m(cam.near_plane().read());
    let zs = if word(cam.projection_type()).read() == 2 {
        word(proj.m34()).write(0);
        word(proj.m44()).write(0x3F80_0000);
        d.fdivr_m(1.0)
    } else {
        word(proj.m34()).write(0x3F80_0000);
        word(proj.m44()).write(0);
        d.fdivr_m(cam.far_plane().read())
    };
    st(proj.m33(), zs);
    st(proj.m43(), ld(proj.m33()).fmul_m(cam.near_plane().read()).fchs());
    set_transform(3, proj.ptr());
    ACTIVE_VIEW_PROJ_TRANSFORM.set(0);

    let fb0 = p8(cam.frame_buffer().bits().read());
    let top = p8(RwRaster::from(fb0).parent().bits().read());
    let fb = if ext_of(top).swap_chain().bits().read() != 0 {
        match swap_chain_targets(camera) {
            Some(fb) => fb,
            None => return 0,
        }
    } else {
        if main_window_ready().is_none() {
            return 0;
        }
        if RwRaster::from(top).kind().read() == 5 {
            let e = ext_of(top);
            let surf = texture_surface(e);
            let mut desc = [0u32; 8];
            surf_get_desc(p8(surf), GPtr::from_raw(desc.as_mut_ptr()));
            if desc[2] & 1 != 0 {
                set_rt(surf);
                let z = cam.z_buffer().bits().read();
                if z != 0 {
                    let zp = p8(RwRaster::from(p8(z)).parent().bits().read());
                    let zt = ext_of(zp).texture().bits().read();
                    if RwRaster::from(zp).kind().read() & 7 == 1 {
                        set_ds(zt);
                    } else {
                        let mut zs: u32 = 0;
                        tex_get_surface_level(p8(zt), 0, GPtr::from_raw(&mut zs));
                        set_ds(zs);
                        release(p8(zs));
                    }
                } else if CURRENT_DEPTH_STENCIL.get() != 0 {
                    CURRENT_DEPTH_STENCIL.set(0);
                    dev_set_depth_stencil_surface(device(), 0);
                }
            } else {
                NEED_TO_COPY_FROM_BACK_BUFFER.set(1);
                set_rt(RENDER_SURFACE.get());
                set_ds(DEPTH_STENCIL_SURFACE.get());
            }
            release(p8(surf));
        } else {
            set_rt(RENDER_SURFACE.get());
            set_ds(DEPTH_STENCIL_SURFACE.get());
        }
        fb0
    };
    viewport(
        RwRaster::from(fb).offset_x().read() as i32 as u32,
        RwRaster::from(fb).offset_y().read() as i32 as u32,
        RwRaster::from(fb).width().read() as u32,
        RwRaster::from(fb).height().read() as u32,
    );
    test_state()
}

/// `RwD3D9CameraAttachWindow(camera, hwnd)` (0x7F8D70): 0 for a fullscreen device or the main window.
/// `GetWindowRect(hwnd)`; the camera's frame buffer and Z rasters destroyed (fields cleared first);
/// the present parameters copied with back-buffer width / height = 1 when the window's width /
/// height is 0, else 0 (the original's `neg; sbb; inc`), the window as device window and no
/// automatic depth stencil; `CreateAdditionalSwapChain` (failure: 0). Its back buffer (`GetBackBuffer(0,
/// 0)`) described: a camera raster `RwRasterCreate(w, h, 0, 0x82)` of its size takes the depth, RW
/// format and alpha from the D3D format table 0xB4E7E0 and the surface, format, swap chain and window
/// in its extension, and becomes the frame buffer; a Z raster `RwRasterCreate(w, h, 0, 1)` the Z
/// buffer when created. The surface is released; returns 1.
#[hook(addr = 0x7F8D70, conv = cdecl, name = "RwD3D9CameraAttachWindow", expect = "8B 0D 60 C0 C9 00",
       route = "L3-only", hazards = "heap-writes",
       note = "creates a D3D9 swap chain for another window (OS effects)")]
pub fn camera_attach_window(camera: GPtr<u8>, hwnd: u32) -> u32 {
    let rw_camera = RwCamera::from(camera);
    if present_parameters().windowed().read() == 0 || WINDOW_HANDLE.get() == hwnd {
        return 0;
    }
    let mut rc = [0i32; 4];
    get_window_rect(hwnd, GPtr::from_raw(rc.as_mut_ptr()).cast());
    for o in [0x60, 0x64] {
        let r = rd::<u32>(camera, o);
        if r != 0 {
            wr::<u32>(camera, o, 0);
            raster_destroy(p8(r));
        }
    }
    let mut pp = [0u32; 14];
    for (k, v) in pp.iter_mut().enumerate() {
        *v = present_parameters_word(k).read();
    }
    pp[0] = u32::from(rc[2].wrapping_sub(rc[0]) == 0);
    pp[1] = u32::from(rc[3].wrapping_sub(rc[1]) == 0);
    pp[7] = hwnd;
    pp[9] = 0;
    let mut sc: u32 = 0;
    if dev_create_additional_swap_chain(device(), GPtr::from_raw(pp.as_mut_ptr()), GPtr::from_raw(&mut sc).cast()) != 0 {
        return 0;
    }
    // the original's surface out-parameter is the hwnd argument slot
    let mut surf: u32 = hwnd;
    swap_chain_get_back_buffer(p8(sc), 0, 0, GPtr::from_raw(&mut surf).cast());
    let mut desc = [0u32; 8];
    surf_get_desc(p8(surf), GPtr::from_raw(desc.as_mut_ptr()));
    let (w, h) = (desc[6] as i32, desc[7] as i32);
    let fmt = desc[0] as usize;
    let fb = raster_create(w, h, 0, 0x82);
    if !fb.is_null() {
        RwRaster::from(fb).width().write(w);
        RwRaster::from(fb).height().write(h);
        RwRaster::from(fb).depth().write((pixel_format(fmt as u32).depth().read() as u32) as i32);
        RwRaster::from(fb).format().write(pixel_format(fmt as u32).c_format().read());
        let e = ext_of(fb);
        e.texture().bits().write(surf);
        e.alpha().write(pixel_format(fmt as u32).alpha().read());
        e.d3d_format().write(desc[0]);
        e.window().write(hwnd);
        e.swap_chain().bits().write(sc);
        rw_camera.frame_buffer().bits().write(fb.addr() as u32);
    }
    let z = raster_create(w, h, 0, 1);
    if !z.is_null() {
        rw_camera.z_buffer().bits().write(z.addr() as u32);
    }
    release(p8(surf));
    1
}

/// `_rwD3D9TestState()` (0x7F8300; begin update ends with the same code inlined):
/// `TestCooperativeLevel`; DEVICENOTRESET releases the default-pool objects and resets the device (an
/// INVALIDCALL reset of a windowed device retries with the desktop format and its depth, a fullscreen
/// one fails), then the post-reset sequence (result ignored) and the restore callback. A failure
/// clears the in-scene flag and returns 0. Otherwise `BeginScene` unless already in a scene (a failed
/// `BeginScene` leaves the flag); returns the in-scene flag.
#[hook(addr = 0x7F8300, conv = cdecl, name = "_rwD3D9TestState", expect = "A1 28 7C C9 00 83 EC 10",
       route = "L3-only", hazards = "none", recs = "boot,menus-hud",
       note = "device reset path needs a lost device (OS effects)")]
pub fn test_state() -> u32 {
    let mut hr = dev_test_cooperative_level(device());
    if hr == D3DERR_DEVICENOTRESET {
        release_video_memory();
        hr = dev_reset(device(), a32(present_parameters().ptr()));
        if hr == D3DERR_INVALIDCALL {
            if present_parameters().windowed().read() == 0 {
                INSIDE_SCENE.set(0);
                return 0;
            }
            let mut dm = [0u32; 4];
            d3d_get_adapter_display_mode(p8(DIRECT3D_OBJECT.get()), ADAPTER_INDEX.get(), GPtr::from_raw(dm.as_mut_ptr()));
            adapter_information().mode().format().write(dm[3]);
            present_parameters().back_buffer_format().write(dm[3]);
            adapter_information().display_depth().write(crate::d3d9sys::format_depth(dm[3]));
            hr = dev_reset(device(), a32(present_parameters().ptr()));
        }
        if hr < 0 {
            INSIDE_SCENE.set(0);
            return 0;
        }
        after_reset();
        rcb();
    }
    if hr < 0 {
        INSIDE_SCENE.set(0);
        return 0;
    }
    if INSIDE_SCENE.get() == 0 && dev_begin_scene(device()) >= 0 {
        INSIDE_SCENE.set(1);
    }
    INSIDE_SCENE.get()
}

/// `_rwD3D9CameraClear(camera, RwRGBA*, flags)` (0x7F7730, `stdFunc[0x15]`): the colour as D3DCOLOR
/// (0 without rwCAMERACLEARIMAGE), targets as in begin update (swap chain: its surface and the Z
/// raster, viewport at 0, 0; main window: empty / minimised client area 0, other size resizes the
/// device), the frame buffer's viewport, then `Clear(0, NULL, flags, colour, 1.0, [0xC97C44])`:
/// swap chain and camera texture with the flag table 0x8847E0 (a camera texture without Z raster
/// drops Z / stencil); a camera texture that is not a render target is cleared on the back buffer
/// and that rectangle copied into the texture (`StretchRect`, point filter when the caps allow);
/// other rasters IMAGE / Z as requested and stencil with Z or STENCIL when the depth format has a
/// stencil. Returns 1.
#[hook(addr = 0x7F7730, conv = cdecl, name = "WindowedModeHooks::RenderWare::_rwD3D9CameraClear", expect = "83 EC 68 8B 44 24 74",
       route = "L2", hazards = "none", recs = "boot,menus-hud",
       note = "device reset / window paths need OS effects (L3)")]
pub fn camera_clear(camera: GPtr<u8>, color: GPtr<u8>, flags: u32) -> u32 {
    let rw_camera = RwCamera::from(camera);
    let rw_rgba = RwRgba::from(color);
    let mut c: u32 = 0;
    let image = flags & 1;
    if image != 0 {
        c = ((rw_rgba.alpha().read() as u32) << 24)
            | ((rw_rgba.red().read() as u32) << 16)
            | ((rw_rgba.green().read() as u32) << 8)
            | rw_rgba.blue().read() as u32;
    }
    let stencil = || STENCIL_CLEAR_VALUE.get();
    let table = |f: u32| element::<Field<u32>>(CLEAR_FLAGS.ptr().cast(), f as usize).read();
    let fb0 = p8(rw_camera.frame_buffer().bits().read());
    let top = p8(RwRaster::from(fb0).parent().bits().read());
    if ext_of(top).swap_chain().bits().read() != 0 {
        let Some(fb) = swap_chain_targets(camera) else { return 0 };
        viewport(0, 0, RwRaster::from(fb).width().read() as u32, RwRaster::from(fb).height().read() as u32);
        dev_clear(device(), 0, 0, table(flags), c, 1.0, stencil());
        return 1;
    }
    if main_window_ready().is_none() {
        return 0;
    }
    let fb = fb0;
    let vp = || {
        viewport(
            RwRaster::from(fb).offset_x().read() as i32 as u32,
            RwRaster::from(fb).offset_y().read() as i32 as u32,
            RwRaster::from(fb).width().read() as u32,
            RwRaster::from(fb).height().read() as u32,
        )
    };
    if RwRaster::from(top).kind().read() == 5 {
        let e = ext_of(top);
        let surf = texture_surface(e);
        let mut desc = [0u32; 8];
        surf_get_desc(p8(surf), GPtr::from_raw(desc.as_mut_ptr()));
        let status: i32 = if desc[2] & 1 != 0 {
            set_rt(surf);
            let z = rw_camera.z_buffer().bits().read();
            if z != 0 {
                let zp = p8(RwRaster::from(p8(z)).parent().bits().read());
                let zt = ext_of(zp).texture().bits().read();
                if RwRaster::from(zp).kind().read() & 7 == 1 {
                    set_ds(zt);
                } else {
                    let mut zs: u32 = 0;
                    tex_get_surface_level(p8(zt), 0, GPtr::from_raw(&mut zs));
                    set_ds(zs);
                    release(p8(zs));
                }
            } else if CURRENT_DEPTH_STENCIL.get() != 0 {
                CURRENT_DEPTH_STENCIL.set(0);
                dev_set_depth_stencil_surface(device(), 0);
            }
            0
        } else {
            0x8000_4005u32 as i32
        };
        vp();
        let mut cfl = table(flags);
        if cfl & 6 != 0 && !rw_camera.z_buffer().is_some() {
            cfl &= !6;
        }
        dev_clear(device(), 0, 0, cfl, c, 1.0, stencil());
        if status < 0 {
            let x = RwRaster::from(fb).offset_x().read() as i32;
            let y = RwRaster::from(fb).offset_y().read() as i32;
            let mut rect = [
                x as u32,
                y as u32,
                (RwRaster::from(fb).width().read() as u32).wrapping_add(x as u32),
                (RwRaster::from(fb).height().read() as u32).wrapping_add(y as u32),
            ];
            let filter = (device_caps().stretch_rect_filter_caps().read() & 0x100_0100 != 0) as u32;
            let rp: GPtr<u8> = GPtr::from_raw(rect.as_mut_ptr()).cast();
            dev_stretch_rect(device(), RENDER_SURFACE.get(), rp, surf, rp, filter);
        }
        release(p8(surf));
        return 1;
    }
    set_rt(RENDER_SURFACE.get());
    set_ds(DEPTH_STENCIL_SURFACE.get());
    vp();
    let mut cfl = (image != 0) as u32;
    if flags & 2 != 0 {
        cfl |= 2;
    }
    if (flags & 2 != 0 || flags & 4 != 0) && HAS_STENCIL_BUFFER.get() != 0 {
        cfl |= 4;
    }
    dev_clear(device(), 0, 0, cfl, c, 1.0, stencil());
    1
}

/// `_rwD3D9RasterShowRaster(raster, -, flags)` (0x7F99B0, `stdFunc[0x14]`): ends an open scene;
/// a change of the vsync request (rwRASTERFLIPWAITVSYNC vs. the presentation interval, ONE /
/// IMMEDIATE) resets the device with the new interval and runs the post-reset sequence; then
/// `Present` on the raster's swap chain (extension +0x1C) or the device. DEVICELOST: when
/// `TestCooperativeLevel` says DEVICENOTRESET, reset and post-reset sequence. The dynamic vertex
/// buffers advance (0x7F5800). Returns `hr >= 0` of the last of Present / TestCooperativeLevel.
#[hook(addr = 0x7F99B0, conv = cdecl, name = "_rwD3D9RasterShowRaster", expect = "A1 54 7C C9 00 85 C0",
       route = "L3-only", hazards = "none", recs = "boot,menus-hud",
       note = "presents the frame (OS effect)")]
pub fn raster_show_raster(raster: GPtr<u8>, _dev: u32, flags: u32) -> u32 {
    let rw_raster = RwRaster::from(raster);
    if INSIDE_SCENE.get() != 0 {
        dev_end_scene(device());
        INSIDE_SCENE.set(0);
    }
    let interval = present_parameters().presentation_interval();
    let change = if flags & 1 != 0 {
        if interval.read() == 0x8000_0000 {
            interval.write(1);
            true
        } else {
            false
        }
    } else if interval.read() == 1 {
        interval.write(0x8000_0000);
        true
    } else {
        false
    };
    if change {
        release_video_memory();
        dev_reset(device(), a32(present_parameters().ptr()));
        after_reset();
        rcb();
    }
    let sc = ext_of(p8(rw_raster.parent().bits().read())).swap_chain().bits().read();
    let mut hr = if sc != 0 {
        swap_chain_present(p8(sc), 0, 0, 0, 0, 0)
    } else {
        dev_present(device(), 0, 0, 0, 0)
    };
    if hr == D3DERR_DEVICELOST {
        hr = dev_test_cooperative_level(device());
        if hr == D3DERR_DEVICENOTRESET {
            release_video_memory();
            dev_reset(device(), a32(present_parameters().ptr()));
            after_reset();
            rcb();
        }
    }
    dynamic_vertex_buffer_frame();
    (hr >= 0) as u32
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CHANGE_MULTISAMPLING_LEVELS,
    HOOK_CAMERA_END_UPDATE,
    HOOK_CHANGE_VIDEO_MODE,
    HOOK_TEST_STATE,
    HOOK_CAMERA_ATTACH_WINDOW,
    HOOK_CAMERA_BEGIN_UPDATE,
    HOOK_CAMERA_CLEAR,
    HOOK_RASTER_SHOW_RASTER,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = CAMERA_GLOBALS;
