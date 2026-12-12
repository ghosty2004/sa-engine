//! RpMatFX material stream read (STD-6, batch `std6-rw-1`). Ported from the 1.0 US bytes (0x811410,
//! 0x816280). Layouts as in `matfx.rs`: `MatFXData` (0x34) has two 0x18-byte effect slots (type at
//! slot +0x14).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{RwError, f32_of, g, p8, rd, rw_memory_alloc, wr, x};

use crate::bindings::read_int32;
use crate::bindings::read_real;
use sa_core::bindings::rw_stream_find_chunk_call as find_chunk;
use crate::bindings::rw_texture_stream_read_call as texture_stream_read;
use crate::bindings::matfx_setup_dual_state as setup_dual_state;
use crate::bindings::set_bump_map_texture;
use crate::bindings::rp_mat_fx_material_set_effects as set_effects;
use crate::bindings::rw_texture_destroy as texture_destroy;
use crate::bindings::rw_stream_write_int32 as write_int32;
use crate::stream::rw_stream_write_real as write_real;
use sa_core::bindings::rw_error_set as error_set;
use crate::bindings::texture_stream_get_size;
use crate::bindings::texture_stream_write;
orig! {
    /// `RwErrorGet(out)` (0x808880)
    fn error_get(out: GPtr<RwError>) -> GPtr<RwError> = cdecl 0x808880 => crate::engine::rw_error_get;
    /// `_rpMatFXMaterialFindEffect(material, type)` (0x811150)
    fn find_effect(m: GPtr<u8>, ty: u32) -> GPtr<u8> = cdecl 0x811150 => crate::matfx::rp_matfx_material_find_effect;
    /// `RpMatFXMaterialSetDualBlendModes(material, src, dst)` (0x8128C0)
    fn set_dual_blend_modes(m: GPtr<u8>, src: u32, dst: u32) -> GPtr<u8> = cdecl 0x8128C0 => crate::matfx::rp_matfx_material_set_dual_blend_modes;
}

/// Material plugin offset (`[0xC9AB74]`) and the `MatFXData` freelist (`[0xC9AB80]`).
const MATFX_MATERIAL_OFFSET: usize = 0xC9AB74;
const MATFX_FREELIST: usize = 0xC9AB80;

fn data_of(m: GPtr<u8>) -> GPtr<u8> {
    p8(rd::<u32>(m, g::<i32>(MATFX_MATERIAL_OFFSET).read() as isize))
}

/// The first of the two slots (0, then 1) whose type is `ty`, NULL when none (the callers write
/// through it anyway, as the original does).
fn slot_of_type(m: GPtr<u8>, ty: u32) -> GPtr<u8> {
    let d = data_of(m);
    for i in 0..2 {
        if rd::<u32>(d, i * 0x18 + 0x14) == ty {
            return d.byte_add(i * 0x18);
        }
    }
    GPtr::NULL
}

/// The texture chunk of an effect: `RwStreamFindChunk(stream, rwID_TEXTURE, NULL, NULL)`, then
/// `RwTextureStreamRead`; a NULL texture whose `RwErrorGet` code is neither 0x80000000 nor 0x16 sets
/// the error again and fails. `Err(())` = the original returns NULL.
fn read_texture(s: GPtr<u8>) -> Result<GPtr<u8>, ()> {
    if find_chunk(s, 6, GPtr::NULL, GPtr::NULL) as u32 == 0 {
        return Err(());
    }
    let mut e = RwError::default();
    error_get(GPtr::from_raw(&mut e));
    let t = texture_stream_read(s);
    if !t.is_null() {
        return Ok(t);
    }
    error_get(GPtr::from_raw(&mut e));
    if e.error_code as u32 != 0x8000_0000 && e.error_code != 0x16 {
        error_set(GPtr::from_raw(&mut e).cast());
        return Err(());
    }
    Ok(GPtr::NULL)
}

fn read_i32(s: GPtr<u8>) -> Option<i32> {
    let mut v = 0i32;
    if read_int32(s, GPtr::from_raw(&mut v as *mut i32).cast(), 4).is_null() { None } else { Some(v) }
}

fn read_f32(s: GPtr<u8>) -> Option<f32> {
    let mut v = 0f32;
    if read_real(s, GPtr::from_raw(&mut v as *mut f32).cast(), 4).is_null() { None } else { Some(v) }
}

/// `_rpMatFXSetupDualRenderState(slot, state)` (0x816280): returns 1 (the D3D9 build does nothing).
#[hook(addr = 0x816280, conv = cdecl, name = "FUN_00816280", expect = "B8 01 00 00 00 C3",
       route = "L1-pure", hazards = "none")]
pub fn matfx_setup_dual_render_state(_slot: GPtr<u8>, _state: u32) -> u32 {
    1
}

/// `cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamRead(stream, length, material, offset, size)` (0x811410):
/// creates the material's `MatFXData` when missing (freelist, hint 0x30120, 13 words zeroed; NULL
/// returns NULL), reads the effect flags and applies them (`RpMatFXMaterialSetEffects`), then for each of
/// the two slots an effect type: bump map (1): coefficient (real), a texture flag and texture, a bumped
/// texture flag and texture; with a texture the slot (this iteration's) keeps texture +4, bumped texture
/// +8 and `1 / raster width` +0x10, else a bumped texture alone goes through
/// `RpMatFXMaterialSetBumpMapTexture` (then released), else +4 = +8 = 0; the bump slot's +0xC =
/// -coefficient. Environment map (2): coefficient, frame-buffer alpha, texture flag and texture; the
/// texture replaces the env slot's +4 (one reference added, the stream's dropped); the env slot's +8 /
/// +0xC = coefficient / alpha. Dual (4): src and dst blend (8 bytes), texture flag and texture; the
/// texture replaces the dual slot's +0 (`_rpMatFXSetupDualRenderState` 2 and 1), then
/// `RpMatFXMaterialSetDualBlendModes`. Any other type is skipped. Every failed read returns NULL; a
/// NULL stream after a texture read also returns NULL (the original's check).
#[hook(addr = 0x811410, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamRead", expect = "83 EC 60 A1 74 AB C9 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn matfx_material_stream_read(s: GPtr<u8>, _len: i32, m: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let mut d = data_of(m);
    if d.is_null() {
        d = rw_memory_alloc(p8(g::<u32>(MATFX_FREELIST).read()), 0x30120);
        if d.is_null() {
            return GPtr::NULL;
        }
        for i in 0..13 {
            wr::<u32>(d, i * 4, 0);
        }
        wr::<u32>(m, g::<i32>(MATFX_MATERIAL_OFFSET).read() as isize, d.addr() as u32);
    }
    let Some(flags) = read_i32(s) else {
        return GPtr::NULL;
    };
    set_effects(m, flags as u32);
    for i in 0..2isize {
        let Some(ty) = read_i32(s) else {
            return GPtr::NULL;
        };
        match ty {
            1 => {
                let slot = d.byte_add(i * 0x18);
                let Some(coef) = read_f32(s) else {
                    return GPtr::NULL;
                };
                let Some(has_tex) = read_i32(s) else {
                    return GPtr::NULL;
                };
                let tex = if has_tex != 0 {
                    match read_texture(s) {
                        Ok(t) => t,
                        Err(()) => return GPtr::NULL,
                    }
                } else {
                    GPtr::NULL
                };
                if s.is_null() {
                    return GPtr::NULL;
                }
                let release = |t: GPtr<u8>| {
                    if !t.is_null() {
                        texture_destroy(t);
                    }
                };
                let Some(has_bumped) = read_i32(s) else {
                    release(tex);
                    return GPtr::NULL;
                };
                let bumped = if has_bumped != 0 {
                    match read_texture(s) {
                        Ok(t) => t,
                        Err(()) => {
                            release(tex);
                            return GPtr::NULL;
                        }
                    }
                } else {
                    GPtr::NULL
                };
                if !tex.is_null() {
                    wr::<u32>(slot, 4, tex.addr() as u32);
                    wr::<u32>(slot, 8, bumped.addr() as u32);
                    let w = rd::<i32>(p8(rd::<u32>(tex, 0)), 0xC);
                    // fild; fdivr 1.0 (0x858624); fstp dword
                    wr::<f32>(slot, 0x10, f32_of(x(1.0).fdiv(X87::from_i32(w))));
                } else if !bumped.is_null() {
                    set_bump_map_texture(m, bumped);
                    texture_destroy(bumped);
                } else {
                    wr::<u32>(slot, 4, 0);
                    wr::<u32>(slot, 8, 0);
                }
                wr::<f32>(slot_of_type(m, 1), 0xC, -coef);
            }
            2 => {
                let Some(coef) = read_f32(s) else {
                    return GPtr::NULL;
                };
                let Some(fb_alpha) = read_i32(s) else {
                    return GPtr::NULL;
                };
                let Some(has_tex) = read_i32(s) else {
                    return GPtr::NULL;
                };
                let tex = if has_tex != 0 {
                    match read_texture(s) {
                        Ok(t) => t,
                        Err(()) => return GPtr::NULL,
                    }
                } else {
                    GPtr::NULL
                };
                if s.is_null() {
                    return GPtr::NULL;
                }
                if !tex.is_null() {
                    let e = find_effect(m, 2);
                    wr::<i32>(tex, 0x54, rd::<i32>(tex, 0x54).wrapping_add(1));
                    let old = p8(rd::<u32>(e, 4));
                    if !old.is_null() {
                        texture_destroy(old);
                        wr::<u32>(e, 4, 0);
                    }
                    wr::<u32>(e, 4, tex.addr() as u32);
                    texture_destroy(tex);
                }
                wr::<f32>(slot_of_type(m, 2), 8, coef);
                wr::<i32>(slot_of_type(m, 2), 0xC, fb_alpha);
            }
            4 => {
                let mut blend = [0i32; 2];
                if read_int32(s, GPtr::from_raw(blend.as_mut_ptr()).cast(), 8).is_null() {
                    return GPtr::NULL;
                }
                let Some(has_tex) = read_i32(s) else {
                    return GPtr::NULL;
                };
                let tex = if has_tex != 0 {
                    match read_texture(s) {
                        Ok(t) => t,
                        Err(()) => return GPtr::NULL,
                    }
                } else {
                    GPtr::NULL
                };
                if s.is_null() {
                    return GPtr::NULL;
                }
                if !tex.is_null() {
                    let e = find_effect(m, 4);
                    wr::<i32>(tex, 0x54, rd::<i32>(tex, 0x54).wrapping_add(1));
                    let old = p8(rd::<u32>(e, 0));
                    if !old.is_null() {
                        texture_destroy(old);
                        wr::<u32>(e, 0, 0);
                    }
                    wr::<u32>(e, 0, tex.addr() as u32);
                    setup_dual_state(e, 2);
                    setup_dual_state(e, 1);
                    texture_destroy(tex);
                }
                set_dual_blend_modes(m, blend[0] as u32, blend[1] as u32);
            }
            _ => {}
        }
    }
    s
}

fn write_i32(s: GPtr<u8>, mut v: u32) -> bool {
    !write_int32(s, GPtr::from_raw(&mut v as *mut u32).cast(), 4).is_null()
}

/// A texture's presence flag, then the texture itself when there is one.
fn write_effect_texture(s: GPtr<u8>, t: GPtr<u8>) -> bool {
    write_i32(s, u32::from(!t.is_null())) && (t.is_null() || !texture_stream_write(t, s).is_null())
}

/// `cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamWrite(stream, len, material, offset, size)` (0x8111F0): the effect
/// flags, then per slot its type and data: bump map (1) the negated coefficient and both textures (+4, +8),
/// environment map (2) the coefficient (+8), frame-buffer alpha (+0xC) and texture (+4), dual (4) the blend
/// modes (+4, +8) and texture (+0). The stream, or null on a failed write.
#[hook(addr = 0x8111F0, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamWrite", expect = "83 EC 0C 8B 44 24 18",
       unverified = "frontier2-rw2", route = "L2", hazards = "none", note = "writes a stream")]
pub fn matfx_material_stream_write(s: GPtr<u8>, _len: i32, m: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let d = data_of(m);
    if !write_i32(s, rd::<u32>(d, 0x30)) {
        return GPtr::NULL;
    }
    for i in 0..2 {
        let slot = d.byte_add(i * 0x18);
        let ty = rd::<u32>(slot, 0x14);
        if !write_i32(s, ty) {
            return GPtr::NULL;
        }
        let ok = match ty {
            1 => {
                let mut coef = x(rd::<f32>(slot, 0xC)).fchs().to_f32();
                !write_real(s, GPtr::from_raw(&mut coef as *mut f32).cast(), 4).is_null()
                    && write_effect_texture(s, p8(rd::<u32>(slot, 4)))
                    && write_effect_texture(s, p8(rd::<u32>(slot, 8)))
            }
            2 => {
                !write_real(s, slot.byte_add(8), 4).is_null()
                    && write_i32(s, rd::<u32>(slot, 0xC))
                    && write_effect_texture(s, p8(rd::<u32>(slot, 4)))
            }
            4 => {
                write_i32(s, rd::<u32>(slot, 4)) && write_i32(s, rd::<u32>(slot, 8)) && write_effect_texture(s, p8(rd::<u32>(slot, 0)))
            }
            _ => true,
        };
        if !ok {
            return GPtr::NULL;
        }
    }
    s
}

/// A texture's stream size with its flag (4 without a texture, its size + 0x10 with one).
fn effect_texture_size(t: GPtr<u8>) -> u32 {
    if t.is_null() { 4 } else { texture_stream_get_size(t).wrapping_add(0x10) }
}

/// `cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamGetSize(material, offset, size)` (0x811970): 0 without effects,
/// else the size [`matfx_material_stream_write`] writes.
#[hook(addr = 0x811970, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpMaterial_StreamGetSize", expect = "8B 44 24 04 8B 0D 74 AB C9 00 8B 04 01",
       unverified = "frontier2-rw2", route = "L2", hazards = "none")]
pub fn matfx_material_stream_get_size(m: GPtr<u8>, _offset: i32, _size: i32) -> u32 {
    let d = data_of(m);
    if d.is_null() || rd::<u32>(d, 0x30) == 0 {
        return 0;
    }
    let mut n = 4u32;
    for i in 0..2 {
        let slot = d.byte_add(i * 0x18);
        n += 4;
        match rd::<u32>(slot, 0x14) {
            1 => n += 4 + effect_texture_size(p8(rd::<u32>(slot, 4))) + effect_texture_size(p8(rd::<u32>(slot, 8))),
            2 => n += 8 + effect_texture_size(p8(rd::<u32>(slot, 4))),
            4 => n += 8 + effect_texture_size(p8(rd::<u32>(slot, 0))),
            _ => {}
        }
    }
    n
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_MATFX_SETUP_DUAL_RENDER_STATE, HOOK_MATFX_MATERIAL_STREAM_READ];
