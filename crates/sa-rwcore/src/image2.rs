//! RW-5 helper B, module `image2`: the RwImage / D3D9 image functions PORT-RW-4 left out (see
//! docs/arch/rw-port.md). Ported from the 1.0 US bytes; `docs/re/specs/RW/RwImage.md`,
//! `RwTexture.md` and `RwD3D9Raster.md` are reading aids.
//!
//! Layouts as in [`crate::image`] (`RwImage`: +0 flags, +4 width, +8 height, +0xC depth, +0x10 stride,
//! +0x14 cpPixels, +0x18 palette) and [`crate::raster`] (`RwRaster`: +4 cpPixels, +8 palette, +0xC
//! width, +0x10 height, +0x14 depth, +0x18 stride, +0x20 cType, +0x21 flags, +0x22 privateFlags,
//! +0x23 cFormat; the D3D9 extension at `raster + [0xB4E9E0]`).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{
    RwError, copy_bytes, error2, p8, rd, rw_error_set, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free,
    rw_realloc, word, wr,
};
use crate::raster::{pixel_format, raster_format};
use crate::texture::{STR_NULL, TEXTURE_REGISTRY, texture_globals};
use crate::image::image_free_list;
use crate::imagemod::{IMAGE_REGISTRY, image_globals};
use crate::views::{RwImage, RwImageFormat};
use sa_core::field::addr32 as a32;
use sa_core::view::Field;
use sa_core::views::{RwRaster, RwTexture};
use sa_math::x87::X87;

/// E_RW_STRING_TRUNCATION.
const E_RW_TRUNCATED: u32 = 0x8000_001E;

sa_core::globals! {
    list IMAGE2_GLOBALS;
    /// The empty string the texture read callbacks give a texture without a mask name
    static EMPTY_STRING @ 0xC97904: u8 = 0;
    /// `".dds"`, appended by `RwD3D9DDSTextureRead`
    static DDS_EXTENSION @ 0x8E2B24: [u8; 5] = *b".dds\0";
}

use crate::bindings::image_allocate_pixels as rw_image_allocate_pixels;
use crate::bindings::image_destroy as rw_image_destroy;
use crate::bindings::image_find_format;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use sa_core::bindings::rw_error1;
use crate::bindings::rw_image_create_resample;
use crate::bindings::rw_image_read as rw_image_read_call;
use crate::bindings::rw_raster_lock_palette;
use crate::bindings::rw_raster_unlock_palette;
use crate::bindings::rw_texture_set_mask_name;
use crate::bindings::raster_set_from_image as rw_raster_set_from_image;
use crate::bindings::rw_raster_create;
use crate::bindings::rw_raster_destroy;
use crate::bindings::rw_raster_lock;
use crate::bindings::rw_raster_unlock;
use crate::bindings::rw_stream_close;
use crate::bindings::rw_stream_open;
use crate::bindings::rw_texture_create;
use crate::bindings::rw_texture_set_name;
use crate::bindings::rw_image_create;
use crate::bindings::rw_image_find_raster_format;
use crate::palquant::{rw_pal_quant_add_image, rw_pal_quant_init, rw_pal_quant_match_image, rw_pal_quant_resolve_palette, rw_pal_quant_term};
use crate::image::rw_image_resample as rw_image_resample_call;
use sa_core::common::rw_image_set_from_raster;
orig! {
    /// `_rwerror(code, a)` (0x8088D0, two arguments)
    fn rw_error2(code: u32, a: u32) -> u32 = cdecl 0x8088D0 => unported;
    /// `_rwerror(code, a, b, c, d)` (0x8088D0, five arguments)
    fn rw_error5(code: u32, a: u32, b: u32, c: u32, d: i32) -> u32 = cdecl 0x8088D0 => unported;
    /// `G->stringFuncs.rwstrncpy(dst, src, n)` (G+0xFC)
    fn rw_strncpy(dst: GPtr<u8>, src: GPtr<u8>, n: u32) -> GPtr<u8> = cdecl table 0xC97B24 0xFC => unported;
    /// `G->stringFuncs.rwstrlen(s)` (G+0x120)
    fn rw_strlen(s: GPtr<u8>) -> u32 = cdecl table 0xC97B24 0x120 => unported;
    /// The texture module's mipmap name callback (M+0x30)
    fn call_mipmap_name_cb(f: u32, name: GPtr<u8>, mask: GPtr<u8>, level: u32, format: u32) -> u32 = cdecl dyn => unported;
    /// `RwImageGammaCorrect(image)` (0x803E30)
    fn rw_image_gamma_correct(img: GPtr<u8>) -> GPtr<u8> = cdecl 0x803E30 => crate::image::rw_image_gamma_correct;
    /// `FUN_007ff450(image, raster)`: a 32-bit image from the raster pixels (0x7FF450)
    fn d3d9_image_get_raster32(img: GPtr<u8>, r: GPtr<u8>) = cdecl 0x7FF450 => crate::raster_to_image::d3d9_image_get_raster32;
    /// `FUN_00800810(d3dFormat)`: the RGBA -> pixel converter for a D3D format (0x800810)
    fn get_rgba_to_pixel_converter(fmt: u32) -> u32 = cdecl 0x800810 => unported;
    /// A converter returned by 0x800810: `u16 conv(const RwRGBA*)`
    pub(crate) fn call_converter(f: u32, rgba: GPtr<u8>) -> u32 = cdecl dyn => unported;
    /// `FUN_00800c80(raster, image)`: 4/8-bit raster from an image (0x800C80)
    fn raster_set_image_pal(r: GPtr<u8>, img: GPtr<u8>) = cdecl 0x800C80 => crate::raster_to_image::d3d9_raster_set_image_pal;
    /// `FUN_00801390(raster, image)`: 24/32-bit raster from an image (0x801390)
    fn raster_set_image_32(r: GPtr<u8>, img: GPtr<u8>) = cdecl 0x801390 => crate::raster_to_image::d3d9_raster_set_image_32;
    /// `FUN_00803790(dst, src)`: image copy for equal depths (0x803790)
    fn image_copy_same_depth(dst: GPtr<u8>, src: GPtr<u8>) -> u32 = cdecl 0x803790 => unported;
    /// `FUN_00803840(dst, src)`: image copy with depth conversion (0x803840)
    fn image_copy_convert(dst: GPtr<u8>, src: GPtr<u8>) -> u32 = cdecl 0x803840 => unported;
    /// `G->stringFuncs.rwstrrchr(s, c)` (G+0x108)
    fn rw_strrchr(s: GPtr<u8>, c: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x108 => unported;
    /// `G->stringFuncs.rwstrcmp(a, b)` (G+0x114)
    pub(crate) fn rw_strcmp(a: GPtr<u8>, b: GPtr<u8>) -> i32 = cdecl table 0xC97B24 0x114 => unported;
    /// `_rwImageFindFileAndCall(name, extra, cb, data)` (0x8030C0)
    fn image_find_file_and_call(name: GPtr<u8>, extra: u32, cb: u32, data: GPtr<u8>) -> GPtr<u8> = cdecl 0x8030C0 => image_find_file_and_call_port;
    /// The search callback `cb(path, data)` of `_rwImageFindFileAndCall`: 0 stops the search
    fn call_find_file_cb(f: u32, path: GPtr<u8>, data: GPtr<u8>) -> u32 = cdecl dyn => unported;
    /// An image reader `RwImage* reader(const RwChar* path)` (the `RwImageRead` block's first field)
    fn call_image_reader(f: u32, path: GPtr<u8>) -> u32 = cdecl dyn => unported;
    /// `RwImageMakeMask(image)` (0x802A20)
    fn rw_image_make_mask(img: GPtr<u8>) -> GPtr<u8> = cdecl 0x802A20 => crate::image::rw_image_make_mask;
    /// `RwImageApplyMask(image, mask)` (0x802AF0)
    fn rw_image_apply_mask_call(img: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> = cdecl 0x802AF0 => rw_image_apply_mask;
    /// `FUN_0080ca20(src, x0, x1, yfixed, acc)`: accumulates one source row of the 16.16 column span
    /// `[x0, x1]` into four floats (0x80CA20)
    fn resample_accumulate(src: GPtr<u8>, x0: i32, x1: i32, y: i32, acc: GPtr<f32>) -> u32 = cdecl 0x80CA20 => image_resample_accumulate;
    /// `_rwerror(code, a, b)` (0x8088D0, three arguments)
    fn rw_error3(code: u32, a: u32, b: u32) -> u32 = cdecl 0x8088D0 => unported;
    /// `RwImageGetPath()` (0x802F60)
    fn rw_image_get_path() -> GPtr<u8> = cdecl 0x802F60 => unported;
    /// `_rwpathisabsolute(name)` (0x80E9B0)
    fn path_is_absolute(name: GPtr<u8>) -> u32 = cdecl 0x80E9B0 => unported;
    /// `G->stringFuncs.rwstrcpy(dst, src)` (G+0xF8)
    fn rw_strcpy(dst: GPtr<u8>, src: GPtr<u8>) -> GPtr<u8> = cdecl table 0xC97B24 0xF8 => unported;
    /// `G->stringFuncs.rwstrcat(dst, src)` (G+0x100)
    pub(crate) fn rw_strcat(dst: GPtr<u8>, src: GPtr<u8>) -> GPtr<u8> = cdecl table 0xC97B24 0x100 => unported;
    /// `G->stringFuncs.rwstrchr(s, c)` (G+0x10C)
    fn rw_strchr(s: GPtr<u8>, c: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x10C => unported;
    /// `G->fileFuncs.rwfexist(name)` (G+0xC4)
    fn rw_fexist(name: GPtr<u8>) -> u32 = cdecl table 0xC97B24 0xC4 => unported;
    /// `RwD3D9RasterStreamReadDDS(stream)` (0x81F360)
    fn rw_d3d9_raster_stream_read_dds(s: GPtr<u8>) -> GPtr<u8> = cdecl 0x81F360 => crate::dds::raster_stream_read_dds;
}

/// `RwErrorSet({1, code})` with a code already returned by `_rwerror`.
pub(crate) fn error_set_code(code: u32) {
    let mut e = RwError {
        plugin_id: 1,
        error_code: 0,
    };
    e.error_code = code as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// `rep movsd` of `n >> 2` dwords then `rep movsb` of `n & 3` bytes, forwards.
pub(crate) fn rep_movs(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    let words = (n >> 2) as isize;
    for i in 0..words {
        wr::<u32>(dst, i * 4, rd::<u32>(src, i * 4));
    }
    let base = words * 4;
    for i in 0..(n & 3) as isize {
        wr::<u8>(dst, base + i, rd::<u8>(src, base + i));
    }
}

/// `rwstrncpy(dst, src, n)`; when `rwstrlen(src) >= n`: E_RW_STRING_TRUNCATION (src, n, n - 1,
/// `(signed char)src[n - 1]`) and `dst[n - 1] = 0`.
fn strncpy_checked(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    rw_strncpy(dst, src, n);
    if rw_strlen(src) >= n {
        let c = rd::<i8>(src, (n - 1) as isize) as i32;
        error_set_code(rw_error5(E_RW_TRUNCATED, a32(src), n, n - 1, c));
        wr::<u8>(dst, (n - 1) as isize, 0);
    }
}

/// `_rwTextureDefaultReadCallBack(name, maskName)` (0x7F40F0), the default `RwTextureRead` read
/// callback. With mipmapping on (texture module +0x1C) it returns `_rwTextureReadAutoMipmap(name,
/// mask)` (0x7F4AE0). Otherwise, in the original's order: `name` and (when non-NULL and non-empty)
/// `mask` are copied into 256-byte stack buffers (`rwstrncpy`; 256+ chars raise E_RW_STRING_TRUNCATION
/// and terminate at [0xFF]; the mask buffer is "" otherwise); the module's mipmap name callback (+0x30),
/// when set, is called as `cb(nameBuf, maskBuf, 0, 4)` (result ignored); `_rwTextureImageReadAndMask
/// (nameBuf, maskBuf, 4, &w, &h, &depth, &format)` (0x7F4690; NULL -> NULL); `RwRasterCreate(w, h,
/// depth, format)` (NULL -> image destroyed, NULL). A palettised raster (cFormat & 0x60) gets a shared
/// palette in a 1 KB stack buffer, `FUN_007f44c0(buf, 0, &image, 1, PAL8 ? 4 : 8)` (as the bytes have
/// it: 4 for PAL8, 8 for PAL4), and `image->palette = buf` (the image may have been replaced through
/// `&image`). Then `RwImageGammaCorrect(image)` (result ignored), `RwRasterSetFromImage` (failure:
/// raster and image destroyed, NULL), the image is destroyed (its palette pointer still points at the
/// stack buffer), and a texture is built inline (texture freelist, hint 0x30006; NULL -> raster
/// destroyed, NULL; the stores of `RwTextureCreate` in this function's order, plugin init) named after
/// the caller's `name` (32-byte copy, truncation error at [0x1F]); a non-NULL `mask` is copied into the
/// mask name the same way (even when empty), a NULL one goes through `RwTextureSetMaskName(texture,
/// (char*)0xC97904)`. Returns the texture.
#[hook(addr = 0x7F40F0, conv = cdecl, name = "_rwTextureDefaultReadCallBack", expect = "A1 24 7B C9 00",
       route = "split", hazards = "heap-writes,uninit-locals",
       recs = "grove-walk",
       note = "file reads (RwImageRead via 0x7F4690); the 1 KB stack palette may be partly unwritten by 0x7F44C0 before RwRasterSetFromImage reads it (port: zeros)")]
pub fn rw_texture_default_read_callback(name: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> {
    if texture_globals().mipmapping().read() != 0 {
        return texture_read_auto_mipmap(name, mask);
    }
    let mut name_buf = [0u8; 0x100];
    let mut mask_buf = [0u8; 0x100];
    let mut pal_buf = [0u8; 0x400];
    let nb: GPtr<u8> = GPtr::from_raw(&mut name_buf).cast();
    let mb: GPtr<u8> = GPtr::from_raw(&mut mask_buf).cast();
    let pb: GPtr<u8> = GPtr::from_raw(&mut pal_buf).cast();
    copy_name_and_mask(nb, mb, name, mask);
    let cb = texture_globals().mipmap_name_callback().read();
    if cb != 0 {
        call_mipmap_name_cb(cb, nb, mb, 0, 4);
    }
    let mut w = 0i32;
    let mut h = 0i32;
    let mut depth = 0i32;
    let mut format = 0u32;
    let img = texture_image_read_and_mask(
        nb,
        mb,
        4,
        GPtr::from_raw(&mut w),
        GPtr::from_raw(&mut h),
        GPtr::from_raw(&mut depth),
        GPtr::from_raw(&mut format),
    );
    if img.is_null() {
        return GPtr::NULL;
    }
    let mut image = a32(img);
    let raster = rw_raster_create((w as u32) as i32, (h as u32) as i32, (depth as u32) as i32, format);
    if raster.is_null() {
        rw_image_destroy(p8(image));
        return GPtr::NULL;
    }
    let cf = RwRaster::from(raster).format().read();
    if cf & 0x60 != 0 {
        let bits = if cf & 0x40 != 0 { 4 } else { 8 };
        images_make_shared_palette(pb, 0, GPtr::from_raw(&mut image), 1, bits);
        word(RwImage::from(p8(image)).palette()).write(a32(pb));
    }
    rw_image_gamma_correct(p8(image));
    if rw_raster_set_from_image(raster, p8(image)).is_null() {
        rw_raster_destroy(raster);
        rw_image_destroy(p8(image));
        return GPtr::NULL;
    }
    rw_image_destroy(p8(image));
    let t = new_named_texture(raster, name);
    if t.is_null() {
        return GPtr::NULL;
    }
    if mask.is_null() {
        rw_texture_set_mask_name(t, EMPTY_STRING.ptr().cast());
        return t;
    }
    strncpy_checked(RwTexture::from(t).mask().ptr().cast(), mask, 0x20);
    t
}

/// `name` and (when non-NULL and non-empty) `mask` into the 256-byte read buffers; the mask buffer is ""
/// otherwise.
fn copy_name_and_mask(nb: GPtr<u8>, mb: GPtr<u8>, name: GPtr<u8>, mask: GPtr<u8>) {
    strncpy_checked(nb, name, 0x100);
    mb.write(0);
    if !mask.is_null() && mask.read() != 0 {
        strncpy_checked(mb, mask, 0x100);
    }
}

/// The inline `RwTextureCreate(raster)` of the texture read callbacks, named `name` (NULL, with the
/// raster destroyed, when the texture free list is exhausted).
fn new_named_texture(raster: GPtr<u8>, name: GPtr<u8>) -> GPtr<u8> {
    let t = rw_memory_alloc(p8(word(texture_globals().texture_free_list()).read()), 0x30006);
    if t.is_null() {
        rw_raster_destroy(raster);
        return GPtr::NULL;
    }
    RwTexture::from(t).filter_addressing().write(0);
    RwTexture::from(t).addressing().write(0x11);
    RwTexture::from(t).dict().clear();
    Field::<u8>::at(RwTexture::from(t).name().ptr()).write(0);
    Field::<u8>::at(RwTexture::from(t).mask().ptr()).write(0);
    word(RwTexture::from(t).raster()).write(a32(raster));
    RwTexture::from(t).ref_count().write(1);
    RwTexture::from(t).filter().write(1);
    plugin_init_object(TEXTURE_REGISTRY.ptr().cast(), t);
    strncpy_checked(RwTexture::from(t).name().ptr().cast(), name, 0x20);
    t
}

/// `_rwD3D9ImageGetRaster(image, raster, flags)` (0x7FF270), `stdFunc[6]` (IMAGEGETRASTER). A raster
/// whose D3D9 extension byte +0xA has bits 0xF0 set (compressed) raises `_rwerror(2, 0x8E2600)` and
/// returns 0. Otherwise the raster is locked when not already locked (`privateFlags & 2`;
/// `RwRasterLock(raster, 0, 2)`, result ignored) and its palette when palettised (cFormat & 0x60) and
/// not already palette-locked (`privateFlags & 8`; `RwRasterLockPalette(raster, 2)`, result ignored). A
/// 32-bit image is filled by `FUN_007ff450(image, raster)` (result ignored). An 8-bit image needs an
/// 8-bit raster with a palette format (cFormat & 0xF): the pixels are copied with one block copy of
/// `height * stride` bytes when the image stride equals the raster stride and the raster width equals
/// its stride, else row by row (`width` bytes per row, rows by the two strides); the palette is the
/// raster's (1 KB copy) or, without one, a grey ramp (i, i, i, 0xFF). Other combinations raise
/// `_rwerror(2, 0x8E25B8)` (8-bit image, unsuitable raster) or `_rwerror(2, 0x8E257C)` (other image
/// depths). The locks this function took are released, palette first. Original quirk kept: every path
/// after the compressed check returns 1, the two format errors included.
#[hook(addr = 0x7FF270, conv = cdecl, name = "_rwD3D9ImageGetRaster", expect = "83 EC 14 A1 E0 E9 B4 00",
       route = "L2", hazards = "heap-writes",
       note = "locks/unlocks the raster (D3D9 LockRect stream); writes the image pixels and palette")]
pub fn d3d9_image_get_raster(img: GPtr<u8>, r: GPtr<u8>, _flags: u32) -> u32 {
    let raster_view = RwRaster::from(r);
    let image = RwImage::from(img);
    let ext = crate::raster::ext(r);
    if ext.mip_flags().read() & 0xF0 != 0 {
        error_set_code(rw_error2(2, 0x8E2600));
        return 0;
    }
    let mut pixels_locked = 0u32;
    let mut palette_locked = 0u32;
    if raster_view.private_flags().read() & 2 == 0 {
        rw_raster_lock(r, 0, 2);
        pixels_locked = 1;
    }
    if raster_view.format().read() & 0x60 != 0 && raster_view.private_flags().read() & 8 == 0 {
        rw_raster_lock_palette(r, 2);
        palette_locked = 1;
    }
    let d = image.depth().read();
    if d == 0x20 {
        d3d9_image_get_raster32(img, r);
    } else if d == 8 {
        if raster_view.depth().read() == 8 && raster_view.format().read() & 0xF != 0 {
            let stride = raster_view.stride().read();
            if image.stride().read() == stride && raster_view.width().read() == stride {
                let n = raster_view.height().read().wrapping_mul(stride) as u32;
                rep_movs(p8(word(image.cp_pixels()).read()), p8(word(raster_view.cp_pixels()).read()), n);
            } else if raster_view.height().read() > 0 {
                let mut y = 0i32;
                loop {
                    let src = raster_view.stride().read().wrapping_mul(y).wrapping_add(word(raster_view.cp_pixels()).read() as i32);
                    let dst = image.stride().read().wrapping_mul(y).wrapping_add(word(RwImage::from(img).cp_pixels()).read() as i32);
                    rep_movs(p8(dst as u32), p8(src as u32), raster_view.width().read() as u32);
                    y += 1;
                    if y >= raster_view.height().read() {
                        break;
                    }
                }
            }
            let pal = p8(word(raster_view.palette()).read());
            if !pal.is_null() {
                rep_movs(p8(word(image.palette()).read()), pal, 0x400);
            } else {
                for i in 0..0x100isize {
                    wr::<u8>(p8(word(image.palette()).read()), i * 4, i as u8);
                    wr::<u8>(p8(word(image.palette()).read()), i * 4 + 1, i as u8);
                    wr::<u8>(p8(word(image.palette()).read()), i * 4 + 2, i as u8);
                    wr::<u8>(p8(word(image.palette()).read()), i * 4 + 3, 0xFF);
                }
            }
        } else {
            error_set_code(rw_error2(2, 0x8E25B8));
        }
    } else {
        error_set_code(rw_error2(2, 0x8E257C));
    }
    if palette_locked == 1 {
        rw_raster_unlock_palette(r);
    }
    if pixels_locked == 1 {
        rw_raster_unlock(r);
    }
    1
}
/// Rows `0..raster.height`, columns `0..raster.width` (both re-read every step as the original does):
/// `dst(raster row, u16) = f(src(image row, 4 bytes per pixel))`.
fn convert_rows(r: GPtr<u8>, img: GPtr<u8>, mut f: impl FnMut(GPtr<u8>) -> u16) {
    let image = RwImage::from(img);
    let raster_view = RwRaster::from(r);
    let mut y = 0i32;
    while y < raster_view.height().read() {
        let mut src = p8(image.stride().read().wrapping_mul(y).wrapping_add(word(image.cp_pixels()).read() as i32) as u32);
        let mut dst = p8(raster_view.stride().read().wrapping_mul(y).wrapping_add(word(raster_view.cp_pixels()).read() as i32) as u32);
        let mut x = 0i32;
        while x < raster_view.width().read() {
            dst.cast::<u16>().write(f(src));
            src = src.byte_add(4);
            dst = dst.byte_add(2);
            x += 1;
        }
        y += 1;
    }
}

/// `_rwD3D9RasterSetImage(raster, image, flags)` (0x8001E0), `stdFunc[7]` (RASTERSETIMAGE). A
/// compressed raster (D3D9 extension byte +0xA & 0xF0) raises `_rwerror(2, 0x8E2638)` and returns 0.
/// Then the extension's alpha byte (+8) is set: for cType 0 from the byte at `0x85C675 + 8 *
/// ((_rwD3D9ImageFindFormat(image) >> 8) & 0xF)`, else for D3DFMT_P8 (0x29) `(format & 0xF00) == 0x500`
/// (format = cFormat << 8), else the byte at `0xB4E7E0 + 4 * d3dFormat`; a set flag is also set on the
/// parent raster when the raster is a sub-raster. An image of another size is replaced by
/// `RwImageCreateResample(image, raster.w, raster.h)` (no NULL check, kept). Unless already locked
/// (`privateFlags & 4`) the raster is locked with `RwRasterLock(raster, 0, 5)` (NULL -> return 0; the
/// resampled image leaks, kept); a palette format (format & 0x6000) locks the palette unless
/// `privateFlags & 0x10` (`RwRasterLockPalette(raster, 5)`, NULL -> return 0 with the pixel lock held
/// and the image leaked, kept). By raster depth: 4/8 -> `FUN_00800c80(raster, image)`; 24/32 ->
/// `FUN_00801390(raster, image)`; 64 -> nothing; 16 -> by image depth: 4/8 build a 16-bit lookup of
/// the palette (16 entries for depth 4, 256 for 8) through the converter `FUN_00800810(d3dFormat)` and
/// map each image byte through it; 32 packs RGBA directly for X1R5G5B5 (24), R5G6B5 (23), A1R5G5B5 (25),
/// A4R4G4B4 (26) or calls the converter per pixel for other D3D formats; other image depths do nothing.
/// Other raster depths raise 0x8000000C. Afterwards the locks this function took are released (palette
/// first), a resampled image is destroyed, and it returns 1. Uninitialised read kept as a difference:
/// a 4-bit image whose pixel bytes exceed 15 reads lookup entries the original never wrote (stack
/// garbage); the port's lookup is zero-filled.
#[hook(addr = 0x8001E0, conv = cdecl, name = "_rwD3D9RasterSetImage", expect = "81 EC 20 02 00 00",
       route = "L2", hazards = "heap-writes,uninit-locals",
       note = "locks/unlocks the raster (D3D9 LockRect stream) and writes its pixels; may create and destroy a resampled image")]
pub fn d3d9_raster_set_image(r: GPtr<u8>, image: GPtr<u8>, _flags: u32) -> u32 {
    let raster_view = RwRaster::from(r);
    let ext = crate::raster::ext(r);
    let mut was_locked = 0u32;
    let mut pal_was_locked = 0u32;
    if ext.mip_flags().read() & 0xF0 != 0 {
        error_set_code(rw_error2(2, 0x8E2638));
        return 0;
    }
    let format = (raster_view.format().read() as u32) << 8;
    let mut img = image;
    if raster_view.kind().read() == 0 {
        let f = image_find_format(img);
        let idx = ((f as i32) >> 8) & 0xF;
        ext.alpha().write(raster_format(idx as u32).alpha().read());
    } else {
        let fmt = ext.d3d_format().read();
        if fmt == 0x29 {
            ext.alpha().write((format & 0xF00 == 0x500) as u8);
        } else {
            ext.alpha().write(pixel_format(fmt).alpha().read());
        }
    }
    if ext.alpha().read() != 0 {
        let parent = word(raster_view.parent()).read();
        if a32(r) != parent {
            crate::raster::ext(p8(parent)).alpha().write(1);
        }
    }
    let rw = raster_view.width().read();
    if rw != RwImage::from(img).width().read() || raster_view.height().read() != RwImage::from(img).height().read() {
        img = rw_image_create_resample(img, rw, raster_view.height().read());
    }
    if raster_view.private_flags().read() & 4 != 0 {
        was_locked = 1;
    } else if GPtr::<u8>::addr(GPtr::from_addr(rw_raster_lock(r, 0, 5) as usize)) as u32 == 0 {
        return 0;
    }
    let pal_format = format & 0x6000;
    if pal_format != 0 {
        if raster_view.private_flags().read() & 0x10 != 0 {
            pal_was_locked = 1;
        } else if rw_raster_lock_palette(r, 5) == 0 {
            return 0;
        }
    }
    match raster_view.depth().read() {
        4 | 8 => {
            raster_set_image_pal(r, img);
        }
        24 | 32 => {
            raster_set_image_32(r, img);
        }
        64 => {}
        16 => {
            let id = RwImage::from(img).depth().read();
            if id == 4 || id == 8 {
                let conv = get_rgba_to_pixel_converter(ext.d3d_format().read());
                let mut lut = [0u16; 0x100];
                let n = if id == 4 { 0x10 } else { 0x100 };
                for (i, e) in lut.iter_mut().enumerate().take(n) {
                    *e = call_converter(conv, p8(word(RwImage::from(img).palette()).read()).byte_add(i as isize * 4)) as u16;
                }
                let mut y = 0i32;
                while y < raster_view.height().read() {
                    let src = p8(RwImage::from(img).stride().read().wrapping_mul(y).wrapping_add(word(RwImage::from(img).cp_pixels()).read() as i32) as u32);
                    let dst = p8(raster_view.stride().read().wrapping_mul(y).wrapping_add(word(raster_view.cp_pixels()).read() as i32) as u32);
                    let mut x = 0i32;
                    while x < raster_view.width().read() {
                        wr::<u16>(dst, x as isize * 2, lut[rd::<u8>(src, x as isize) as usize]);
                        x += 1;
                    }
                    y += 1;
                }
            } else if id == 0x20 {
                let b = |p: GPtr<u8>, k: isize| rd::<u8>(p, k) as u16;
                match ext.d3d_format().read() {
                    24 => convert_rows(r, img, |p| ((b(p, 0) & 0xF8) << 7) | ((b(p, 1) & 0xF8) << 2) | (b(p, 2) >> 3)),
                    23 => convert_rows(r, img, |p| ((b(p, 0) & 0xF8) << 8) | ((b(p, 1) & 0xFC) << 3) | (b(p, 2) >> 3)),
                    25 => convert_rows(r, img, |p| {
                        ((b(p, 3) & 0x80) << 8) | ((b(p, 0) & 0xF8) << 7) | ((b(p, 1) & 0xF8) << 2) | (b(p, 2) >> 3)
                    }),
                    26 => convert_rows(r, img, |p| {
                        ((b(p, 3) & 0xF0) << 8) | ((b(p, 0) & 0xF0) << 4) | (b(p, 1) & 0xF0) | (b(p, 2) >> 4)
                    }),
                    fmt => {
                        let conv = get_rgba_to_pixel_converter(fmt);
                        convert_rows(r, img, |p| call_converter(conv, p) as u16);
                    }
                }
            }
        }
        _ => {
            let mut e = RwError {
                plugin_id: 1,
                error_code: 0,
            };
            e.error_code = rw_error1(0x8000_000C) as i32;
            rw_error_set(GPtr::from_raw(&mut e).cast());
        }
    }
    if pal_format != 0 && pal_was_locked == 0 {
        rw_raster_unlock_palette(r);
    }
    if was_locked == 0 {
        rw_raster_unlock(r);
    }
    if img != image {
        rw_image_destroy(img);
    }
    1
}

/// The inline `RwImageDestroy` of the originals: owned pixels freed (flags bit 0), plugin
/// destructors, freelist free.
fn image_destroy_inline(img: GPtr<u8>) {
    let image = RwImage::from(img);
    if Field::<u8>::at(image.flags().ptr()).read() & 1 != 0 {
        rw_free(p8(word(image.cp_pixels()).read()));
        image.cp_pixels().clear();
        image.palette().clear();
        image.flags().write(image.flags().read() & !1);
    }
    plugin_deinit_object(IMAGE_REGISTRY.ptr().cast(), img);
    rw_memory_free(image_free_list(), img);
}

/// `flags = (flags & ~2) | (src.flags & 2)` (gamma-corrected bit) as the originals store it twice.
fn copy_gamma_flag(dst: GPtr<u8>, src: GPtr<u8>) {
    let f = RwImage::from(dst).flags().read() & !2;
    RwImage::from(dst).flags().write(f);
    RwImage::from(dst).flags().write((RwImage::from(src).flags().read() & 2) | f);
}

/// `RwImageApplyMask(image, mask)` (0x802AF0). Sizes must match (else error 0x8000000A, NULL). A 4/8-bit
/// image is first made 32-bit in place: a temporary image of its size and depth is created inline
/// (image freelist, hint 0x30018, plugin init; NULL -> NULL) and allocated (failure: inline destroy,
/// NULL), filled from the image (`FUN_00803790(tmp, image)` for equal depths, else `FUN_00803840`), its
/// gamma bit taken from the image; the image's owned pixels are freed, its depth set to 32 and its
/// pixels re-allocated (result ignored); the image is filled back from the temporary (equal depths:
/// palette copy of `4 << depth` bytes when both have one and depth <= 8, then rows of `((depth + 7) >> 3)
/// * width` bytes; unequal, the only reachable case: `FUN_00803840(image, tmp)`), the gamma bit is
/// copied back, and the temporary's pixels are freed unconditionally before its plugin destructors and
/// freelist free. Other image depths than 4/8/32: error 0x80000009, NULL. Then, row by row, the alpha
/// byte of every image pixel becomes the mask's: the mask palette entry's alpha for a 4/8-bit mask, the
/// pixel's alpha for a 32-bit mask (other mask depths change nothing). Returns the image. Original bugs
/// kept: a failing fill (0 from 0x803790/0x803840) makes the gamma-bit store write through NULL (crash).
/// Not reproduced: the original keeps `image.width` and row pointers in its `image` argument slot.
#[hook(addr = 0x802AF0, conv = cdecl, name = "RwImageApplyMask", expect = "83 EC 10 53 8B 5C 24 18",
       route = "L2", hazards = "heap-writes",
       note = "palettised images are converted to 32 bits in place (pixels freed and re-allocated)")]
pub fn rw_image_apply_mask(img: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> {
    let image = RwImage::from(img);
    let mask_image = RwImage::from(mask);
    let w = image.width().read();
    if w != mask_image.width().read() || image.height().read() != mask_image.height().read() {
        error_set_code(rw_error1(0x8000_000A));
        return GPtr::NULL;
    }
    let h = image.height().read();
    let d = image.depth().read();
    if d == 4 || d == 8 {
        let tmp = rw_memory_alloc(image_free_list(), 0x30018);
        if tmp.is_null() {
            return GPtr::NULL;
        }
        RwImage::from(tmp).width().write(w);
        RwImage::from(tmp).height().write(h);
        RwImage::from(tmp).depth().write(d);
        RwImage::from(tmp).cp_pixels().clear();
        RwImage::from(tmp).palette().clear();
        RwImage::from(tmp).flags().write(0);
        plugin_init_object(IMAGE_REGISTRY.ptr().cast(), tmp);
        if rw_image_allocate_pixels(tmp).is_null() {
            image_destroy_inline(tmp);
            return GPtr::NULL;
        }
        let ok = if RwImage::from(tmp).depth().read() == image.depth().read() {
            image_copy_same_depth(tmp, img)
        } else {
            image_copy_convert(tmp, img)
        };
        copy_gamma_flag(if ok != 0 { tmp } else { GPtr::NULL }, img);
        if Field::<u8>::at(image.flags().ptr()).read() & 1 != 0 {
            rw_free(p8(word(image.cp_pixels()).read()));
            image.cp_pixels().clear();
            image.palette().clear();
            image.flags().write(image.flags().read() & !1);
        }
        image.depth().write(0x20);
        rw_image_allocate_pixels(img);
        let td = RwImage::from(tmp).depth().read();
        let mut dst = img;
        if image.depth().read() == td {
            let ipal = word(image.palette()).read();
            let tpal = word(RwImage::from(tmp).palette()).read();
            if ipal != 0 && tpal != 0 && td <= 8 {
                rep_movs(p8(ipal), p8(tpal), (1u32 << (td as u32 & 31)) << 2);
            }
            let row = ((image.depth().read() + 7) >> 3).wrapping_mul(image.width().read()) as u32;
            let mut src = word(RwImage::from(tmp).cp_pixels()).read();
            let mut out = word(image.cp_pixels()).read();
            let mut y = 0i32;
            while y < image.height().read() {
                rep_movs(p8(out), p8(src), row);
                src = src.wrapping_add(RwImage::from(tmp).stride().read() as u32);
                out = out.wrapping_add(image.stride().read() as u32);
                y += 1;
            }
        } else if image_copy_convert(img, tmp) == 0 {
            dst = GPtr::NULL;
        }
        copy_gamma_flag(dst, tmp);
        rw_free(p8(word(RwImage::from(tmp).cp_pixels()).read()));
        let f = RwImage::from(tmp).flags().read() & !1;
        RwImage::from(tmp).cp_pixels().clear();
        RwImage::from(tmp).palette().clear();
        RwImage::from(tmp).flags().write(f);
        plugin_deinit_object(IMAGE_REGISTRY.ptr().cast(), tmp);
        rw_memory_free(image_free_list(), tmp);
    } else if d != 0x20 {
        error_set_code(rw_error1(0x8000_0009));
        return GPtr::NULL;
    }
    let mpal = word(mask_image.palette()).read();
    let mut irow = word(image.cp_pixels()).read();
    let mut mrow = word(mask_image.cp_pixels()).read();
    let mut y = 0i32;
    while y < image.height().read() {
        let md = mask_image.depth().read();
        if md == 4 || md == 8 {
            let mut x = 0i32;
            while x < image.width().read() {
                let idx = rd::<u8>(p8(mrow), x as isize) as isize;
                wr::<u8>(p8(irow), x as isize * 4 + 3, rd::<u8>(p8(mpal), idx * 4 + 3));
                x += 1;
            }
        } else if md == 0x20 {
            let mut x = 0i32;
            while x < image.width().read() {
                wr::<u8>(p8(irow), x as isize * 4 + 3, rd::<u8>(p8(mrow), x as isize * 4 + 3));
                x += 1;
            }
        }
        mrow = mrow.wrapping_add(mask_image.stride().read() as u32);
        irow = irow.wrapping_add(image.stride().read() as u32);
        y += 1;
    }
    img
}
/// The `{reader, result}` block `RwImageRead` hands to `_rwImageFindFileAndCall`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ReadCbData {
    reader: u32,
    image: u32,
}

// SAFETY: two integers.
#[allow(unsafe_code)]
unsafe impl sa_core::mem::GameData for ReadCbData {}

/// Finds the extension (the last '.' after the last ':', '/' and '\\', each searched with `rwstrrchr`
/// from the previous hit) and its file format in the image module's format list (M+0x21C, next at
/// +0x30; an entry matches when `rwstrcmp` of its lower-case (+0) or upper-case (+0x14) extension
/// with the extension is 0). Returns the entry's reader (+0x28), or 0 when there is no extension, no
/// matching entry or no reader.
fn find_image_reader(name: GPtr<u8>) -> u32 {
    let mut s = name;
    for ch in *b":/\\" {
        let p = rw_strrchr(s, ch as u32);
        if !p.is_null() {
            s = p;
        }
    }
    let ext = rw_strrchr(s, b'.' as u32);
    if ext.is_null() {
        return 0;
    }
    let mut e = p8(word(image_globals().image_formats()).read());
    while !e.is_null() {
        let format = RwImageFormat::from(e);
        if rw_strcmp(e, ext) == 0 || rw_strcmp(format.uc_extension().ptr().cast(), ext) == 0 {
            return format.image_read().read();
        }
        e = p8(word(format.next_format()).read());
    }
    0
}

/// The scratch buffer's memory hint.
const SCRATCH_HINT: u32 = 0x0104_0018;

/// `_rwImageGrowScratchBuffer(size)` (0x803210): the image module's scratch buffer (M+0x210) grows to `size` bytes
/// when `size` is larger than its size (M+0x214, signed): `G->rwrealloc` of the old buffer, or `G->rwmalloc` without
/// one (hint 0x1040018); a failure sets `_rwerror(E_RW_NOMEM, size)` and returns null, the old buffer kept. Returns
/// the buffer.
#[hook(addr = 0x803210, conv = cdecl, name = "FUN_00803210", expect = "8B 0D 5C A6 C9 00",
       route = "L2", hazards = "heap-writes")]
pub fn image_grow_scratch_buffer(size: i32) -> GPtr<u8> {
    if size > image_globals().scratch_mem_size().read() {
        let old = image_globals().scratch_mem().read();
        let p = if old.is_null() {
            rw_malloc(size as u32, SCRATCH_HINT)
        } else {
            rw_realloc(old, size as u32, SCRATCH_HINT)
        };
        if p.is_null() {
            error2(0x8000_0013, size as u32);
            return GPtr::NULL;
        }
        image_globals().scratch_mem().write(p);
        image_globals().scratch_mem_size().write(size);
    }
    image_globals().scratch_mem().read()
}

/// `_rwImageFindFileAndCall(name, extra, cb, data)` (0x8030C0): `cb(path, data)` for the name itself when it is
/// absolute or the image path (M+4, read once) is null or empty; otherwise for every `;`-separated entry of the
/// path (an empty rest ends the search), `entry + name`, until `cb` returns 0 or the entries run out. Each path is
/// built in the scratch buffer, grown to `strlen(name) (+ entry length) + extra`; a failed growth returns null.
/// Returns `name`. (`strchr(entry, ';')` runs twice per entry, as in the original.)
#[hook(addr = 0x8030C0, conv = cdecl, name = "FUN_008030c0", expect = "51 A1 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn image_find_file_and_call_port(name: GPtr<u8>, extra: u32, cb: u32, data: GPtr<u8>) -> GPtr<u8> {
    let paths = image_globals().search_path().read();
    if path_is_absolute(name) != 0 || paths.is_null() || paths.read() == 0 {
        let buf = image_grow_scratch_buffer(rw_strlen(name).wrapping_add(extra) as i32);
        if buf.is_null() {
            return GPtr::NULL;
        }
        rw_strcpy(buf, name);
        call_find_file_cb(cb, buf, data);
        return name;
    }
    let mut cur = paths;
    loop {
        if cur.read() == 0 {
            return name;
        }
        rw_strchr(cur, u32::from(b';'));
        let semi = rw_strchr(cur, u32::from(b';'));
        let (len, next) = if semi.is_null() {
            (rw_strlen(cur), GPtr::NULL)
        } else {
            ((semi.addr() as u32).wrapping_sub(cur.addr() as u32), semi.byte_add(1))
        };
        let buf = image_grow_scratch_buffer(rw_strlen(name).wrapping_add(len).wrapping_add(extra) as i32);
        if buf.is_null() {
            return GPtr::NULL;
        }
        copy_bytes(buf, cur, len);
        rw_strcpy(buf.byte_add(len as isize), name);
        if call_find_file_cb(cb, buf, data) == 0 || next.is_null() {
            return name;
        }
        cur = next;
    }
}

/// `_rwImageReadFileCB(path, data)` (0x8032D0; the `RwImageRead` callback of `_rwImageFindFileAndCall`): when
/// `G->rwfexist(path)`, `data->image = data->reader(path)`; a read image stops the search (returns 0), anything
/// else returns `path` (go on).
#[hook(addr = 0x8032D0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "A1 24 7B C9 00 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn image_read_file_cb(path: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> {
    if rw_fexist(path) != 0 {
        let img = call_image_reader(data.cast::<u32>().read(), path);
        data.byte_add(4).cast::<u32>().write(img);
        if img != 0 {
            return GPtr::NULL;
        }
    }
    path
}

/// `RwImageRead(name)` (0x802FD0): finds the reader of the file's extension (see
/// [`find_image_reader`]; none -> NULL) and returns the image `_rwImageFindFileAndCall(name, 5,
/// _rwImageReadFileCB (0x8032D0), &{reader, NULL})` (0x8030C0) leaves in the block.
#[hook(addr = 0x802FD0, conv = cdecl, name = "RwImageRead", expect = "A1 24 7B C9 00",
       route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "opens and reads the image file (through the image path search 0x8030C0)")]
pub fn rw_image_read(name: GPtr<u8>) -> GPtr<u8> {
    let reader = find_image_reader(name);
    if reader == 0 {
        return GPtr::NULL;
    }
    let mut d = ReadCbData { reader, image: 0 };
    let dp: GPtr<ReadCbData> = GPtr::from_raw(&mut d);
    image_find_file_and_call(name, 5, 0x8032D0, dp.cast());
    p8(dp.read().image)
}
/// `RwImageReadMaskedImage(name, maskName)` (0x8035C0): `RwImageRead(name)` (NULL -> NULL); without a
/// mask name (NULL or "") the image is returned. Otherwise `RwImageRead(maskName)` (NULL -> the image is
/// destroyed inline, NULL), `RwImageMakeMask(mask)` and `RwImageApplyMask(image, mask)`; both
/// succeeding destroy the mask and return the image, else image and mask are destroyed (inline
/// `RwImageDestroy`, image first) and NULL is returned.
#[hook(addr = 0x8035C0, conv = cdecl, name = "RwImageReadMaskedImage", expect = "8B 44 24 04 53 56 57",
       route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "reads the image and mask files")]
pub fn rw_image_read_masked_image(name: GPtr<u8>, mask_name: GPtr<u8>) -> GPtr<u8> {
    let img = rw_image_read_call(name);
    if img.is_null() {
        return GPtr::NULL;
    }
    if mask_name.is_null() || mask_name.read() == 0 {
        return img;
    }
    let mask = rw_image_read_call(mask_name);
    if mask.is_null() {
        image_destroy_inline(img);
        return GPtr::NULL;
    }
    if !rw_image_make_mask(mask).is_null() && !rw_image_apply_mask_call(img, mask).is_null() {
        image_destroy_inline(mask);
        return img;
    }
    image_destroy_inline(img);
    image_destroy_inline(mask);
    GPtr::NULL
}
/// `fistp dword` with RC = chop (the inline `fnstcw; or ah, 0xC; fldcw; fistp` sequences) of a value
/// just stored as f32 and reloaded: truncation toward zero; NaN and values outside the i32 range give
/// the integer indefinite 0x80000000.
pub(crate) fn fistp_chop_f32(v: f32) -> i32 {
    let d = v as f64;
    if v.is_nan() || !(-2_147_483_648.0..2_147_483_648.0).contains(&d) {
        i32::MIN
    } else {
        d as i32
    }
}

/// 65536.0 (0x885050).
const F_65536: u32 = 0x4780_0000;
/// 1/65536 (0x859D5C).
const F_INV_65536: u32 = 0x3780_0000;
/// 1.0 (0x858624).
const F_ONE: u32 = 0x3F80_0000;
/// 255.0 (0x859AAC).
const F_255: u32 = 0x437F_0000;
/// 0.5 (0x858B8C).
const F_HALF: u32 = 0x3F00_0000;

/// `RwImageResample(dst, src)` (0x80C600): box-filter resample of a 32-bit `src` into the 32-bit `dst`.
/// `dst.flags |= src.flags & 2`; 16.16 steps `xstep = chop(f32(fild(src.w) / fild(dst.w) * 65536))`,
/// `ystep` likewise from the heights. For each destination row `y` (`yf = y * ystep`) and column `x`
/// (`xf = x * xstep`): `FUN_0080ca20(src, xf, xf + xstep - 1, yfixed, acc)` (0x80CA20) accumulates one
/// source row band into four floats. When the band `[yf, yf + ystep - 1]` stays in one source row the
/// colour is `acc * yspan` (`yspan = f32((ystep - 1) * 2^-16)`); otherwise the first row is weighted by
/// `(next row - yf) * 2^-16`, whole rows in between are added (`acc1[0] + acc0[0]`, then `acc0[i] +
/// acc1[i]`, as the bytes order them) and the last row is weighted by `(yf + ystep - 1 - row) * 2^-16`.
/// The colour is then scaled by `k = 1 / yspan` (r with the register value of k, g/b/a with its stored
/// f32; r and g stay x87 register values until this multiply) and every channel is stored as
/// `chop(f32(c * 255 + 0.5))` (low byte). All x87 operations follow the bytes under PC=24 ([`X87`]).
/// Returns `dst`.
#[hook(addr = 0x80C600, conv = cdecl, name = "RwImageResample", expect = "83 EC 70 8B 44 24 78",
       route = "L2", hazards = "heap-writes",
       note = "x87 (PC=24) arithmetic without transcendentals; writes the dst pixels")]
pub fn rw_image_resample(dst: GPtr<u8>, src: GPtr<u8>) -> GPtr<u8> {
    let src_image = RwImage::from(src);
    let dst_image = RwImage::from(dst);
    let dw = dst_image.width().read();
    let sw = src_image.width().read();
    let sh = src_image.height().read();
    let sflags = src_image.flags().read();
    let dh = dst_image.height().read();
    dst_image.flags().write(dst_image.flags().read() | (sflags & 2));
    let c65536 = f32::from_bits(F_65536);
    let cinv = f32::from_bits(F_INV_65536);
    let xstep = fistp_chop_f32(X87::from_i32(sw).fdiv(X87::from_i32(dw)).fmul_m(c65536).to_f32());
    let ystep = fistp_chop_f32(X87::from_i32(sh).fdiv(X87::from_i32(dh)).fmul_m(c65536).to_f32());
    let mut yf = 0i32;
    let mut y = 0i32;
    while y < dh {
        let mut out = dst_image.stride().read().wrapping_mul(y).wrapping_add(word(dst_image.cp_pixels()).read() as i32) as u32;
        if dw > 0 {
            let yend = ystep.wrapping_add(yf).wrapping_sub(1);
            let yspan = X87::from_i32(yend.wrapping_sub(yf)).fmul_m(cinv).to_f32();
            let y0 = yf >> 16;
            let y1 = yend >> 16;
            let mut xf = 0i32;
            let mut count = dw;
            loop {
                let xend = xstep.wrapping_add(xf).wrapping_sub(1);
                let mut acc0 = [0f32; 4];
                let mut acc1 = [0f32; 4];
                let a0: GPtr<f32> = GPtr::from_raw(&mut acc0).cast();
                let a1: GPtr<f32> = GPtr::from_raw(&mut acc1).cast();
                let (r, g);
                if y0 == y1 {
                    resample_accumulate(src, xf, xend, yf, a0);
                    let w = yspan;
                    let v = |i: isize| a0.byte_add(i * 4).read();
                    r = X87::from_f32(w).fmul_m(v(0));
                    g = X87::from_f32(v(1)).fmul_m(w);
                    a0.byte_add(8).write(X87::from_f32(v(2)).fmul_m(w).to_f32());
                    a0.byte_add(12).write(X87::from_f32(v(3)).fmul_m(w).to_f32());
                } else {
                    let mut row = (yf as u32 & 0xFFFF_0000).wrapping_add(0x1_0000) as i32;
                    resample_accumulate(src, xf, xend, yf, a0);
                    let wf = X87::from_i32(row.wrapping_sub(yf)).fmul_m(cinv);
                    for i in 0..4 {
                        let p = a0.byte_add(i * 4);
                        p.write(X87::from_f32(p.read()).fmul(wf).to_f32());
                    }
                    while row >> 16 != y1 {
                        resample_accumulate(src, xf, xend, row, a1);
                        a0.write(X87::from_f32(a1.read()).fadd_m(a0.read()).to_f32());
                        row = row.wrapping_add(0x1_0000);
                        for i in 1..4 {
                            let p = a0.byte_add(i * 4);
                            p.write(X87::from_f32(p.read()).fadd_m(a1.byte_add(i * 4).read()).to_f32());
                        }
                    }
                    resample_accumulate(src, xf, xend, row, a1);
                    let wl = X87::from_i32(ystep.wrapping_add(yf).wrapping_sub(1).wrapping_sub(row)).fmul_m(cinv);
                    for i in 0..4 {
                        let p = a1.byte_add(i * 4);
                        p.write(X87::from_f32(p.read()).fmul(wl).to_f32());
                    }
                    r = X87::from_f32(a1.read()).fadd_m(a0.read());
                    g = X87::from_f32(a0.byte_add(4).read()).fadd_m(a1.byte_add(4).read());
                    for i in 2..4 {
                        let p = a0.byte_add(i * 4);
                        p.write(X87::from_f32(p.read()).fadd_m(a1.byte_add(i * 4).read()).to_f32());
                    }
                }
                let k = X87::from_f32(f32::from_bits(F_ONE)).fdiv_m(yspan);
                let k32 = k.to_f32();
                a0.write(k.fmul(r).to_f32());
                a0.byte_add(4).write(g.fmul_m(k32).to_f32());
                for i in 2..4 {
                    let p = a0.byte_add(i * 4);
                    p.write(X87::from_f32(p.read()).fmul_m(k32).to_f32());
                }
                for i in 0..4 {
                    let t = X87::from_f32(a0.byte_add(i * 4).read())
                        .fmul_m(f32::from_bits(F_255))
                        .fadd_m(f32::from_bits(F_HALF))
                        .to_f32();
                    wr::<u8>(p8(out), i, fistp_chop_f32(t) as u8);
                }
                xf = xf.wrapping_add(xstep);
                out = out.wrapping_add(4);
                count = count.wrapping_sub(1);
                if count == 0 {
                    break;
                }
            }
        }
        yf = yf.wrapping_add(ystep);
        y += 1;
    }
    dst
}

/// 1/255 (0x859A3C).
const F_INV_255: u32 = 0x3B80_8081;

/// One 16.16 column span `[x0, x1]` of the 32-bit `src` row `y >> 16` box-filtered into the four floats at
/// `acc` (0x80CA20, cdecl, returns `acc`): each channel byte scaled by 1/255; a span within one column is that
/// pixel times the span width, otherwise the first column weighted by its covered part, the whole columns
/// added unweighted and the last column weighted by `x1 - its start`; finally every float divided by the span
/// width (`k = 1 / width`, as an f32). x87 under PC=24: r / g of the middle and last columns stay register
/// values, b / a are stored first, as the bytes order them.
#[hook(addr = 0x80CA20, conv = cdecl, name = "FUN_0080ca20", expect = "83 EC 10 8B 4C 24 20 8B 54 24 1C",
       route = "L2", hazards = "heap-writes",
       note = "keeps temporaries in its own argument slots (x0, x1, acc); the caller is RwImageResample")]
pub fn image_resample_accumulate(src: GPtr<u8>, x0: i32, x1: i32, y: i32, acc: GPtr<f32>) -> u32 {
    let src_image = RwImage::from(src);
    let inv = f32::from_bits(F_INV_65536);
    let k255 = f32::from_bits(F_INV_255);
    let row = src_image.stride().read().wrapping_mul(y >> 16) as u32;
    let mut px = row.wrapping_add(((x0 >> 16) as u32).wrapping_mul(4)).wrapping_add(word(src_image.cp_pixels()).read());
    let ch = |p: u32, i: isize| X87::from_i32(i32::from(rd::<u8>(p8(p), i))).fmul_m(k255);
    let at = |i: isize| acc.byte_add(i * 4);
    let span = X87::from_i32(x1.wrapping_sub(x0)).fmul_m(inv);
    let span32 = span.to_f32();
    let last = x1 >> 16;
    if x0 >> 16 == last {
        for i in 0..4 {
            at(i).write(ch(px, i).to_f32());
        }
        at(0).write(span.fmul_m(at(0).read()).to_f32());
        for i in 1..4 {
            at(i).write(X87::from_f32(at(i).read()).fmul(span).to_f32());
        }
    } else {
        let mut col = (x0 as u32 & 0xFFFF_0000).wrapping_add(0x1_0000) as i32;
        for i in 0..4 {
            at(i).write(ch(px, i).to_f32());
        }
        px = px.wrapping_add(4);
        let w = X87::from_i32(col.wrapping_sub(x0)).fmul_m(inv);
        at(0).write(w.fmul_m(at(0).read()).to_f32());
        for i in 1..4 {
            at(i).write(X87::from_f32(at(i).read()).fmul(w).to_f32());
        }
        while col >> 16 != last {
            col = col.wrapping_add(0x1_0000);
            let (c0, c1) = (ch(px, 0), ch(px, 1));
            let (c2, c3) = (ch(px, 2).to_f32(), ch(px, 3).to_f32());
            px = px.wrapping_add(4);
            at(0).write(c0.fadd_m(at(0).read()).to_f32());
            at(1).write(X87::from_f32(at(1).read()).fadd(c1).to_f32());
            at(2).write(X87::from_f32(at(2).read()).fadd_m(c2).to_f32());
            at(3).write(X87::from_f32(at(3).read()).fadd_m(c3).to_f32());
        }
        let (c0, c1) = (ch(px, 0), ch(px, 1));
        let (c2, c3) = (ch(px, 2).to_f32(), ch(px, 3).to_f32());
        let w = X87::from_i32(x1.wrapping_sub(col)).fmul_m(inv).to_f32();
        let c0w = c0.fmul_m(w).to_f32();
        let c1w = c1.fmul_m(w);
        let c2w = X87::from_f32(c2).fmul_m(w);
        let c3w = X87::from_f32(c3).fmul_m(w).to_f32();
        at(0).write(X87::from_f32(c0w).fadd_m(at(0).read()).to_f32());
        at(1).write(X87::from_f32(at(1).read()).fadd(c1w).to_f32());
        at(2).write(X87::from_f32(at(2).read()).fadd(c2w).to_f32());
        at(3).write(X87::from_f32(at(3).read()).fadd_m(c3w).to_f32());
    }
    let k = X87::from_f32(f32::from_bits(F_ONE)).fdiv_m(span32);
    at(0).write(k.fmul_m(at(0).read()).to_f32());
    for i in 1..4 {
        at(i).write(X87::from_f32(at(i).read()).fmul(k).to_f32());
    }
    acc.addr() as u32
}
/// `_rwD3D9DecompressDXT1(width, height, dst, src)` (0x81E720): decodes DXT1 blocks (8 bytes each,
/// `width / 4` per block row and `height / 4` block rows, both signed divisions truncating toward
/// zero) into 32-bit pixels at `dst` (row pitch `width * 4` bytes; colours stored as the bytes R, G, B,
/// A). Per block: c0/c1 from the two RGB565 words (`r << 3`, `g << 2`, `b << 3`, A 0xFF). When the c0
/// word is greater than the c1 word (unsigned): c2 = (2 c0 + c1) / 3, c3 = (c0 + 2 c1) / 3 per channel,
/// both opaque; else c2 = (c0 + c1) / 2 (opaque) and c3 = 0 (transparent black), and any pixel using
/// c3 makes the result 1. Each of the four index bytes (+4..+7) gives one pixel row, two bits per pixel
/// from the low bits up. Returns 1 when a transparent pixel was decoded, else 0.
#[hook(addr = 0x81E720, conv = cdecl, name = "_rwD3D9DecompressDXT1", expect = "83 EC 34 56 8B 74 24 3C",
       route = "L2", hazards = "heap-writes",
       note = "pure integer decoder (no game state); writes the dst pixel buffer")]
pub fn d3d9_decompress_dxt1(width: i32, height: i32, dst: GPtr<u8>, src: GPtr<u8>) -> u32 {
    let bw = width / 4;
    let bh = height / 4;
    let mut result = 0u32;
    if bh <= 0 {
        return 0;
    }
    let row_pitch = (width as u32).wrapping_shl(4);
    let next_row = (width as u32).wrapping_mul(4).wrapping_sub(16);
    let mut drow = a32(dst);
    let mut srow = a32(src);
    for _ in 0..bh {
        if bw > 0 {
            let mut d = drow;
            let mut s = p8(srow);
            for _ in 0..bw {
                let w0 = rd::<u16>(s, 0) as u32;
                let w1 = rd::<u16>(s, 2) as u32;
                let (r0, g0, b0) = (((w0 >> 11) << 3) & 0xFF, ((w0 >> 5) << 2) & 0xFF, (w0 << 3) & 0xFF);
                let (r1, g1, b1) = (((w1 >> 11) << 3) & 0xFF, ((w1 >> 5) << 2) & 0xFF, (w1 << 3) & 0xFF);
                let rgba = |r: u32, g: u32, b: u32, a: u32| r | (g << 8) | (b << 16) | (a << 24);
                let c0 = rgba(r0, g0, b0, 0xFF);
                let c1 = rgba(r1, g1, b1, 0xFF);
                let four = w0 > w1;
                let (c2, c3) = if four {
                    (
                        rgba((r1 + 2 * r0) / 3, (g1 + 2 * g0) / 3, (b1 + 2 * b0) / 3, 0xFF),
                        rgba((r0 + 2 * r1) / 3, (g0 + 2 * g1) / 3, (b0 + 2 * b1) / 3, 0xFF),
                    )
                } else {
                    (rgba((r1 + r0) / 2, (g1 + g0) / 2, (b1 + b0) / 2, 0xFF), 0)
                };
                let mut transparent = 0u32;
                let mut p = d;
                for row in 0..4isize {
                    let mut idx = rd::<u8>(s, 4 + row) as u32;
                    for _ in 0..4 {
                        let c = match idx & 3 {
                            0 => c0,
                            1 => c1,
                            2 => c2,
                            _ => {
                                if !four {
                                    transparent = 1;
                                }
                                c3
                            }
                        };
                        wr::<u32>(p8(p), 0, c);
                        p = p.wrapping_add(4);
                        idx >>= 2;
                    }
                    p = p.wrapping_add(next_row);
                }
                if !four {
                    result |= transparent;
                }
                d = d.wrapping_add(16);
                s = s.byte_add(8);
            }
        }
        srow = srow.wrapping_add((bw as u32).wrapping_mul(8));
        drow = drow.wrapping_add(row_pitch);
    }
    result
}
/// `RwD3D9DDSTextureRead(name, maskName)` (0x820A10): `maskName` is ignored. The file name is
/// `<dir><name>.dds` (".dds" from 0x8E2B24) in a 256-byte stack buffer: with a relative `name`
/// (`_rwpathisabsolute(name) != 1`) and a non-empty `RwImageGetPath()`, each ';'-separated entry of
/// the path is tried in order (`rwstrchr(entry, ';')` is called twice, the first result unused; the
/// entry is copied with `rep movs`, then `rwstrcpy(buf + len, name)`, `rwstrcat(buf, ".dds")`) until
/// `rwfexist(buf)` succeeds; an empty entry or the end of the list raises `_rwerror(0x16, name,
/// "(null)")` (0x8E240C) and returns NULL. An absolute `name` or an empty path uses `name` alone (one
/// `rwfexist`, same error) and the part after its last '\\' as the texture name. Then `RwStreamOpen(
/// FILESYSTEM, READ, buf)` (NULL -> NULL), `RwD3D9RasterStreamReadDDS(stream)`, `RwStreamClose(stream,
/// NULL)`; no raster -> NULL; `RwTextureCreate(raster)` (NULL -> NULL, raster leaked, kept); the filter
/// mode byte (+0x50) becomes 6 (linear mip linear) for a mipmapped raster (cFormat bit 7), else 2;
/// `RwTextureSetName(texture, name or its base name)`. Original bug not reproduced 1:1: nothing bounds
/// the 256-byte buffer (a longer path entry + name overflows the original's frame into its saved
/// registers and return address; the port's buffer is the same size and overflows its own stack).
#[hook(addr = 0x820A10, conv = cdecl, name = "RwD3D9DDSTextureRead", expect = "81 EC 08 01 00 00",
       route = "split", hazards = "heap-writes",
       note = "file system probes (rwfexist) and a file stream; creates raster and texture")]
pub fn rw_d3d9_dds_texture_read(name: GPtr<u8>, _mask: GPtr<u8>) -> GPtr<u8> {
    let path = rw_image_get_path();
    let mut buf = [0u8; 0x100];
    let b: GPtr<u8> = GPtr::from_raw(&mut buf).cast();
    let tex_name = if path_is_absolute(name) == 1 || path.is_null() || path.read() == 0 {
        let mut p = a32(name).wrapping_add(rw_strlen(name));
        loop {
            p = p.wrapping_sub(1);
            if p < a32(name) || p8(p).read() == b'\\' {
                break;
            }
        }
        rw_strcpy(b, name);
        rw_strcat(b, DDS_EXTENSION.ptr().cast());
        if rw_fexist(b) == 0 {
            return dds_not_found(name);
        }
        p8(p.wrapping_add(1))
    } else {
        let mut entry = path;
        loop {
            if entry.read() == 0 {
                return dds_not_found(name);
            }
            rw_strchr(entry, b';' as u32);
            let sep = rw_strchr(entry, b';' as u32);
            let (len, next) = if sep.is_null() {
                (rw_strlen(entry), GPtr::NULL)
            } else {
                (a32(sep).wrapping_sub(a32(entry)), sep.byte_add(1))
            };
            rep_movs(b, entry, len);
            rw_strcpy(b.byte_add(len as isize), name);
            rw_strcat(b, DDS_EXTENSION.ptr().cast());
            if rw_fexist(b) != 0 {
                break;
            }
            if next.is_null() {
                return dds_not_found(name);
            }
            entry = next;
        }
        name
    };
    let s = rw_stream_open(2, 1, b);
    if s.is_null() {
        return GPtr::NULL;
    }
    let raster = rw_d3d9_raster_stream_read_dds(s);
    rw_stream_close(s, GPtr::NULL);
    if raster.is_null() {
        return GPtr::NULL;
    }
    let t = rw_texture_create(raster);
    if t.is_null() {
        return GPtr::NULL;
    }
    RwTexture::from(t).filter().write(if RwRaster::from(raster).format().read() & 0x80 != 0 { 6 } else { 2 });
    rw_texture_set_name(t, tex_name);
    t
}

/// The not-found tail of `RwD3D9DDSTextureRead`: `RwErrorSet({1, _rwerror(0x16, name, "(null)")})`,
/// NULL.
fn dds_not_found(name: GPtr<u8>) -> GPtr<u8> {
    error_set_code(rw_error3(0x16, a32(name), a32(STR_NULL.ptr().cast())));
    GPtr::NULL
}

/// `_rpMatFXBumpMapCreateRaster`-like (0x810830, cdecl `(base, bump)`; name from the RW symbols, low confidence):
/// the bumped texture of a MatFX bump map. The bump raster is read into a 32-bit image; the base raster likewise
/// (without a base, an all-0xFFFFFFFF image of the bump size). The bump image, resampled to the base size when the
/// sizes differ, becomes a mask (`RwImageMakeMask`) applied to the base image; a raster of the base image's
/// `RwImageFindRasterFormat(.., rwRASTERTYPETEXTURE)` format (plus MIPMAP | AUTOMIPMAP when the base raster, else the
/// bump raster, is mipmapped) is set from it and wrapped in a texture whose filter and addressing come from the base
/// (else the bump) texture, U and V both the old U when they matched, else 0. Its name interleaves the base's (else
/// the bump's) and the bump's names a character each, at most 31 characters. Both images are destroyed. The
/// original keeps the new texture in the caller's `base` argument slot.
#[hook(addr = 0x810830, conv = cdecl, name = "FUN_00810830", expect = "83 EC 38 8B 44 24 40",
       route = "L2", hazards = "heap-writes,stack-residue",
       note = "keeps the new texture in the caller's base argument slot")]
pub fn matfx_bump_map_create_raster(base: GPtr<u8>, bump: GPtr<u8>) -> GPtr<u8> {
    let bump_raster = p8(word(RwTexture::from(bump).raster()).read());
    let (bw, bh) = (RwRaster::from(bump_raster).width().read(), RwRaster::from(bump_raster).height().read());
    let bump_image = rw_image_create(bw, bh, 0x20);
    rw_image_allocate_pixels(bump_image);
    rw_image_set_from_raster(bump_image, bump_raster);
    let base_raster = if base.is_null() { GPtr::NULL } else { p8(word(RwTexture::from(base).raster()).read()) };
    let (w, h, base_image);
    if !base.is_null() {
        (w, h) = (RwRaster::from(base_raster).width().read(), RwRaster::from(base_raster).height().read());
        base_image = rw_image_create(w, h, 0x20);
        rw_image_allocate_pixels(base_image);
        rw_image_set_from_raster(base_image, base_raster);
    } else {
        (w, h) = (bw, bh);
        base_image = rw_image_create(w, h, 0x20);
        rw_image_allocate_pixels(base_image);
        for y in 0..h {
            for xx in 0..w {
                let image = RwImage::from(base_image);
                let row = p8(word(image.cp_pixels()).read()).byte_add(image.stride().read().wrapping_mul(y) as isize);
                row.byte_add(4 * xx as isize).cast::<u32>().write(0xFFFF_FFFF);
            }
        }
    }
    let mask = if w == bw && h == bh {
        bump_image
    } else {
        let m = rw_image_create(w, h, 0x20);
        rw_image_allocate_pixels(m);
        rw_image_resample_call(m, bump_image);
        rw_image_destroy(bump_image);
        m
    };
    rw_image_make_mask(mask);
    rw_image_apply_mask_call(base_image, mask);
    let mut fmt = [0u32; 4];
    let at = GPtr::<u32>::from_raw(fmt.as_mut_ptr());
    rw_image_find_raster_format(base_image, 4, at, at.wrapping_index(1), at.wrapping_index(2), at.wrapping_index(3));
    let src_raster = if base.is_null() { bump_raster } else { base_raster };
    if RwRaster::from(src_raster).format().read() & 0x80 != 0 {
        fmt[3] |= 0x9000;
    }
    let raster = rw_raster_create(fmt[0] as i32, fmt[1] as i32, fmt[2] as i32, fmt[3]);
    rw_raster_set_from_image(raster, base_image);
    let tex = rw_texture_create(raster);
    let fa = RwTexture::from(if base.is_null() { bump } else { base }).filter_addressing().read();
    let (u, v) = ((fa >> 8) & 0xF, (fa >> 12) & 0xF);
    let e = if u == v { v } else { 0 };
    let old = RwTexture::from(tex).filter_addressing().read();
    RwTexture::from(tex).filter_addressing().write((old & 0xFFFF_0000) | (e << 4 | e) << 8 | (fa & 0xFF));
    rw_image_destroy(base_image);
    rw_image_destroy(mask);
    let mut name = [0u8; 32];
    let name_of = |t: GPtr<u8>| RwTexture::from(t).name().ptr().cast::<u8>();
    let mut src = [name_of(if base.is_null() { bump } else { base }), name_of(bump)];
    let mut n = 0usize;
    while src[0].read() != 0 || src[1].read() != 0 {
        for p in src.iter_mut() {
            let c = p.read();
            if c != 0 {
                name[n] = c;
                n += 1;
                *p = p.byte_add(1);
            }
        }
        if n >= 0x1E {
            break;
        }
    }
    rw_texture_set_name(tex, GPtr::from_raw(name.as_mut_ptr()));
    tex
}

/// `_rwImageFindFileTypeCB(path, data)` (0x803340): `path` with each registered image format's lower-case,
/// then upper-case extension appended until such a file exists; that extension goes to `*data` and the
/// search stops (0). Returns `path` (go on) when none exists.
#[hook(addr = 0x803340, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "A1 24 7B C9 00",
       route = "L2", hazards = "heap-writes",
       note = "probes the file system (rwfexist)")]
pub fn image_find_file_type_cb(path: GPtr<u8>, data: GPtr<u32>) -> GPtr<u8> {
    let end = path.byte_add(rw_strlen(path) as isize);
    let mut format = p8(word(image_globals().image_formats()).read());
    while !format.is_null() {
        for ext in [format, RwImageFormat::from(format).uc_extension().ptr().cast()] {
            rw_strcpy(end, ext);
            if rw_fexist(path) != 0 {
                data.write(a32(ext));
                return GPtr::NULL;
            }
        }
        format = p8(word(RwImageFormat::from(format).next_format()).read());
    }
    path
}

/// `_rwImageFindFileType(name)` (0x803310): the extension of the first registered image format whose
/// file exists along the image path, or NULL.
#[hook(addr = 0x803310, conv = cdecl, name = "FUN_00803310", expect = "51 8B 4C 24 08",
       route = "L2", hazards = "heap-writes",
       note = "probes the file system (rwfexist)")]
pub fn image_find_file_type(name: GPtr<u8>) -> GPtr<u8> {
    let mut ext = 0u32;
    image_find_file_and_call(name, 0x14, 0x80_3340, GPtr::from_raw(&mut ext).cast());
    p8(ext)
}

/// `name` into a 256-byte read buffer with its image file extension appended when one exists.
fn copy_with_extension(buf: GPtr<u8>, name: GPtr<u8>) {
    strncpy_checked(buf, name, 0x100);
    let ext = image_find_file_type(name);
    if !ext.is_null() {
        rw_strcat(buf, ext);
    }
}

/// `_rwTextureImageReadMipmaps(palette, keep, images, count, bits)` (0x7F44C0): one palette of `1 << bits`
/// colours for `count` images, each image then replaced by its `bits`-deep palettised copy (the
/// originals destroyed except `keep`). Images that already share one palette keep their pixels and give
/// it out. Returns 0 when the quantiser or an image cannot be created.
#[hook(addr = 0x7F44C0, conv = cdecl, name = "FUN_007f44c0", expect = "B8 10 40 00 00",
       route = "L2", hazards = "heap-writes",
       note = "the quantiser is a zeroed local in the port; the original's (0x4008 bytes of stack) is only read past its last split box")]
pub fn images_make_shared_palette(pal: GPtr<u8>, keep: u32, images: GPtr<u32>, count: i32, bits: u32) -> u32 {
    let image = |i: i32| p8(images.wrapping_index(i).read());
    let first = image(0);
    let shared = p8(word(RwImage::from(first).palette()).read());
    if !shared.is_null() {
        let mut k = 1i32;
        while k < count {
            let other = p8(word(RwImage::from(image(k)).palette()).read());
            if shared.is_null() || other.is_null() {
                k = 0x40;
                break;
            }
            let n = 1i32 << (bits & 0x1F);
            let mut i = 0i32;
            while i < n {
                if shared.cast::<u32>().wrapping_index(i).read() != other.cast::<u32>().wrapping_index(i).read() {
                    k = 0x40;
                    break;
                }
                i += 1;
            }
            k += 1;
        }
        if k == count {
            let bytes = (1u32 << (RwImage::from(first).depth().read() as u32 & 0x1F)) << 2;
            rep_movs(pal, shared, bytes);
            return 1;
        }
    }
    let mut pq = [0u8; 0x4008];
    let q = GPtr::<u8>::from_raw(pq.as_mut_ptr());
    if rw_pal_quant_init(q) == 0 {
        return 0;
    }
    for i in 0..count.max(0) {
        rw_pal_quant_add_image(q, image(i), 1.0);
    }
    rw_pal_quant_resolve_palette(pal, 1 << (bits & 0x1F), q);
    for i in 0..count.max(0) {
        let src = image(i);
        let dst = rw_image_create(RwImage::from(src).width().read(), RwImage::from(src).height().read(), bits as i32);
        if dst.is_null() {
            return 0;
        }
        rw_image_allocate_pixels(dst);
        let dst_image = RwImage::from(dst);
        rw_pal_quant_match_image(
            p8(word(dst_image.cp_pixels()).read()),
            dst_image.stride().read(),
            dst_image.depth().read() as u32,
            0,
            q,
            src,
        );
        word(dst_image.palette()).write(a32(pal));
        images.wrapping_index(i).write(a32(dst));
        if a32(src) != keep {
            rw_image_destroy(src);
        }
    }
    rw_pal_quant_term(q);
    1
}

/// `_rwTextureImageReadAndMask(name, mask, type, &w, &h, &depth, &format)` (0x7F4690): the masked image
/// (file extensions found along the image path), its raster format found when `*w` or `*h` is 0, and
/// the image resampled to `*w` x `*h` (32-bit); a 4/8-bit source comes back palettised again with a
/// palette of its own.
#[hook(addr = 0x7F4690, conv = cdecl, name = "FUN_007f4690", expect = "B8 10 46 00 00",
       route = "split", hazards = "heap-writes",
       note = "reads the image files; the quantiser is a zeroed local in the port")]
pub fn texture_image_read_and_mask(
    name: GPtr<u8>,
    mask: GPtr<u8>,
    ty: u32,
    w: GPtr<i32>,
    h: GPtr<i32>,
    depth: GPtr<i32>,
    format: GPtr<u32>,
) -> GPtr<u8> {
    let mut name_buf = [0u8; 0x100];
    let mut mask_buf = [0u8; 0x100];
    let nb = GPtr::<u8>::from_raw(name_buf.as_mut_ptr());
    let mb = GPtr::<u8>::from_raw(mask_buf.as_mut_ptr());
    copy_with_extension(nb, name);
    mb.write(0);
    if !mask.is_null() && mask.read() != 0 {
        copy_with_extension(mb, mask);
    }
    let img = rw_image_read_masked_image(nb, mb);
    if img.is_null() {
        return GPtr::NULL;
    }
    if (w.read() == 0 || h.read() == 0)
        && rw_image_find_raster_format(img, ty, w.cast(), h.cast(), depth.cast(), format).is_null()
    {
        rw_image_destroy(img);
        error_set_code(rw_error1(0x8000_0009));
        return GPtr::NULL;
    }
    if RwImage::from(img).width().read() == w.read() && RwImage::from(img).height().read() == h.read() {
        return img;
    }
    let source_depth = RwImage::from(img).depth().read();
    let mut src = img;
    if source_depth != 0x20 {
        let wide = rw_image_create(RwImage::from(img).width().read(), RwImage::from(img).height().read(), 0x20);
        if wide.is_null() {
            rw_image_destroy(img);
            return GPtr::NULL;
        }
        if rw_image_allocate_pixels(wide).is_null() {
            rw_image_destroy(wide);
            rw_image_destroy(img);
            return GPtr::NULL;
        }
        crate::image::rw_image_copy_port(wide, img);
        rw_image_destroy(img);
        src = wide;
    }
    let sized = rw_image_create(w.read(), h.read(), 0x20);
    if sized.is_null() {
        rw_image_destroy(src);
        return GPtr::NULL;
    }
    if rw_image_allocate_pixels(sized).is_null() {
        rw_image_destroy(sized);
        rw_image_destroy(src);
        return GPtr::NULL;
    }
    rw_image_resample_call(sized, src);
    rw_image_destroy(src);
    let colours = match source_depth {
        4 => 0x10,
        8 => 0x100,
        _ => return sized,
    };
    let mut palette = [0u32; 0x100];
    let mut pq = [0u8; 0x4008];
    let q = GPtr::<u8>::from_raw(pq.as_mut_ptr());
    if rw_pal_quant_init(q) == 0 {
        return sized;
    }
    rw_pal_quant_add_image(q, sized, 1.0);
    let pp = GPtr::<u32>::from_raw(palette.as_mut_ptr()).cast::<u8>();
    rw_pal_quant_resolve_palette(pp, colours, q);
    let out = rw_image_create(RwImage::from(sized).width().read(), RwImage::from(sized).height().read(), source_depth);
    if out.is_null() {
        return sized;
    }
    rw_image_allocate_pixels(out);
    let out_image = RwImage::from(out);
    rw_pal_quant_match_image(
        p8(word(out_image.cp_pixels()).read()),
        out_image.stride().read(),
        out_image.depth().read() as u32,
        0,
        q,
        sized,
    );
    for i in 0..colours as isize {
        p8(word(out_image.palette()).read()).byte_add(i * 4).cast::<u32>().write(palette[i as usize]);
    }
    rw_image_destroy(sized);
    rw_pal_quant_term(q);
    out
}

/// `_rwTextureReadAutoMipmap(name, mask)` (0x7F4AE0), the texture read callback with mipmapping on: the
/// image (and with mipmaps but no automatic generation every level's own image, the mipmap name
/// callback telling each level's name) into a raster of the found format; palettised rasters share one
/// palette over all levels. The texture is built inline and named like the default read callback's.
#[hook(addr = 0x7F4AE0, conv = cdecl, name = "FUN_007f4ae0", expect = "81 EC 68 06 00 00",
       route = "split", hazards = "heap-writes",
       note = "reads the image files")]
pub fn texture_read_auto_mipmap(name: GPtr<u8>, mask: GPtr<u8>) -> GPtr<u8> {
    let mut name_buf = [0u8; 0x100];
    let mut mask_buf = [0u8; 0x100];
    let mut pal_buf = [0u8; 0x400];
    let mut images = [0u32; 0x10];
    let nb = GPtr::<u8>::from_raw(name_buf.as_mut_ptr());
    let mb = GPtr::<u8>::from_raw(mask_buf.as_mut_ptr());
    copy_name_and_mask(nb, mb, name, mask);
    let m = || texture_globals();
    let ty = if m().mipmapping().read() == 0 {
        4
    } else if m().auto_mipmapping().read() == 0 {
        0x8004
    } else {
        0x9004
    };
    let cb = m().mipmap_name_callback().read();
    if cb != 0 {
        call_mipmap_name_cb(cb, nb, mb, 0, ty);
    }
    let (mut w, mut h, mut depth, mut format) = (0i32, 0i32, 0i32, 0u32);
    let read = |w: &mut i32, h: &mut i32, depth: &mut i32, format: &mut u32| {
        texture_image_read_and_mask(nb, mb, ty, GPtr::from_raw(w), GPtr::from_raw(h), GPtr::from_raw(depth), GPtr::from_raw(format))
    };
    let img = read(&mut w, &mut h, &mut depth, &mut format);
    if img.is_null() {
        return GPtr::NULL;
    }
    images[0] = a32(img);
    let raster = rw_raster_create(w, h, depth, format);
    if raster.is_null() {
        rw_image_destroy(img);
        return GPtr::NULL;
    }
    if format & 0x8000 != 0 && format & 0x1000 == 0 {
        let levels = crate::raster::rw_raster_get_num_levels(raster);
        let mut level = 1i32;
        while level < levels {
            copy_name_and_mask(nb, mb, name, mask);
            let cb = m().mipmap_name_callback().read();
            if cb != 0 {
                call_mipmap_name_cb(cb, nb, mb, level as u32, ty);
            }
            rw_raster_lock(raster, level as u32, 5);
            w = RwRaster::from(raster).width().read();
            h = RwRaster::from(raster).height().read();
            depth = RwRaster::from(raster).depth().read();
            format = u32::from(RwRaster::from(raster).format().read()) << 8 | u32::from(RwRaster::from(raster).kind().read());
            rw_raster_unlock(raster);
            let lvl = read(&mut w, &mut h, &mut depth, &mut format);
            images[level as usize] = a32(lvl);
            if lvl.is_null() {
                while level > 0 {
                    level -= 1;
                    rw_image_destroy(p8(images[level as usize]));
                }
                rw_raster_destroy(raster);
                return GPtr::NULL;
            }
            level += 1;
        }
        let cf = RwRaster::from(raster).format().read();
        if cf & 0x60 == 0 {
            for i in 0..levels.max(0) {
                rw_image_gamma_correct(p8(images[i as usize]));
            }
        } else {
            let bits = if cf & 0x40 == 0 { 8 } else { 4 };
            let pb = GPtr::<u8>::from_raw(pal_buf.as_mut_ptr());
            images_make_shared_palette(pb, 0, GPtr::from_raw(images.as_mut_ptr()), levels, bits);
            rw_image_gamma_correct(p8(images[0]));
        }
        let mut i = 0i32;
        while i < levels {
            if rw_raster_lock(raster, i as u32, 5) != 0 {
                if rw_raster_set_from_image(raster, p8(images[i as usize])).is_null() {
                    while i < levels {
                        rw_image_destroy(p8(images[i as usize]));
                        i += 1;
                    }
                    rw_raster_destroy(raster);
                    return GPtr::NULL;
                }
                rw_raster_unlock(raster);
            }
            rw_image_destroy(p8(images[i as usize]));
            i += 1;
        }
    } else {
        if format & 0x8000 == 0 {
            rw_image_gamma_correct(img);
        }
        if rw_raster_set_from_image(raster, img).is_null() {
            rw_raster_destroy(raster);
            rw_image_destroy(img);
            return GPtr::NULL;
        }
        rw_image_destroy(img);
    }
    let t = new_named_texture(raster, name);
    if t.is_null() {
        return GPtr::NULL;
    }
    strncpy_checked(RwTexture::from(t).mask().ptr().cast(), if mask.is_null() { EMPTY_STRING.ptr().cast() } else { mask }, 0x20);
    t
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_MATFX_BUMP_MAP_CREATE_RASTER,
    HOOK_RW_TEXTURE_DEFAULT_READ_CALLBACK,
    HOOK_IMAGE_GROW_SCRATCH_BUFFER,
    HOOK_IMAGE_FIND_FILE_AND_CALL_PORT,
    HOOK_IMAGE_READ_FILE_CB,
    HOOK_D3D9_IMAGE_GET_RASTER,
    HOOK_D3D9_RASTER_SET_IMAGE,
    HOOK_RW_IMAGE_APPLY_MASK,
    HOOK_RW_IMAGE_READ,
    HOOK_RW_IMAGE_READ_MASKED_IMAGE,
    HOOK_RW_IMAGE_RESAMPLE,
    HOOK_IMAGE_RESAMPLE_ACCUMULATE,
    HOOK_D3D9_DECOMPRESS_DXT1,
    HOOK_RW_D3D9_DDS_TEXTURE_READ,
    HOOK_IMAGE_FIND_FILE_TYPE_CB,
    HOOK_IMAGE_FIND_FILE_TYPE,
    HOOK_IMAGES_MAKE_SHARED_PALETTE,
    HOOK_TEXTURE_IMAGE_READ_AND_MASK,
    HOOK_TEXTURE_READ_AUTO_MIPMAP,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = IMAGE2_GLOBALS;
