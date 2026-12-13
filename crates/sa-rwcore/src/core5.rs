//! PORT-RW-5 module `core5`: RenderWare core leftovers (stream sizes and small stream readers /
//! writers of atomics, clumps, geometry, material lists, texture dictionaries and frame lists, the
//! versioned chunk header writer, rights-to-render stream writers, string helpers; see
//! docs/arch/rw-port.md, PORT-RW-5). Ported from the 1.0 US bytes.

use sa_core::view::{Field, View};
use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{p8, rd, rw_free, rw_malloc, word, wr, x};
use crate::atomic::atomic_registry;
use crate::camera::{CAMERA_OPEN_COUNT, camera_freelist_slot, camera_registry};
use crate::frame::frame_registry;
use crate::geometry::GEOMETRY_REGISTRY;
use crate::im3d::{self, IM3D_OPEN_COUNT};
use crate::matfx::{
    MATFX_FREELIST, MATFX_OPEN_COUNT, atomic_effects, material_data, sector_effects,
};
use crate::material::MATERIAL_REGISTRY;
use crate::matrix::{MATRIX_OPEN_COUNT, matrix_module};
use crate::texture::{DICT_REGISTRY, TEXTURE_REGISTRY};
use crate::views::{RpGeometryList, RpLight, RpPlaneSector, RpTie, RpWorld, RwCamera, RwFrameList};
use sa_core::views::{RpAtomic, RpGeometry, RpMaterial, RpMaterialList, RpMeshHeader, RwFrame, RwLlLink, RwObject};

use sa_core::bindings::rw_stream_find_chunk_call as stream_find_chunk;
use sa_core::bindings::rp_geometry_destroy as geometry_destroy;
use sa_core::bindings::rw_tex_dictionary_for_all_textures as tex_dictionary_for_all_textures;
use crate::bindings::atomic_stream_read_call as clump_atomic_stream_read;
use crate::bindings::plugin_get_size;
use crate::bindings::rw_stream_write_int32 as stream_write_int32;
use sa_core::bindings::rw_stream_write as stream_write;
use crate::bindings::stream_read;
use crate::bindings::stream_write_chunk_header as write_chunk_header;
use crate::raster::plugin_write_data_chunks;
use crate::bindings::texture_stream_get_size;
use crate::bindings::texture_stream_write;
orig! {
    /// `RwGlobals` standard function `rwSTANDARDRGBTOPIXEL` (+0x50): `(&pixel, rgba, format)`
    fn std_rgb_to_pixel(out: GPtr<u32>, rgba: GPtr<u8>, format: u32) -> u32 = cdecl table 0xC97B24 0x50 => unported;
    /// `RpGeometryStreamGetSize(geometry)` (0x74CE20)
    fn geometry_stream_get_size(g: GPtr<u8>) -> u32 = cdecl 0x74CE20 => geometry_stream_get_size_port;
    /// The geometry struct-chunk size (0x74CE60)
    fn geometry_struct_get_size(g: GPtr<u8>) -> u32 = cdecl 0x74CE60 => unported;
    /// `_rpMaterialListStreamGetSize(list)` (0x74E450)
    fn material_list_stream_get_size(l: GPtr<u8>) -> u32 = cdecl 0x74E450 => material_list_stream_get_size_port;
    /// `RpMaterialStreamGetSize(material)` (0x74E010)
    fn material_stream_get_size(m: GPtr<u8>) -> u32 = cdecl 0x74E010 => unported;
    /// `_rpAtomicStreamWrite(atomic, info)` (0x74A880)
    fn atomic_stream_write_internal(a: GPtr<u8>, info: GPtr<u8>) -> GPtr<u8> = cdecl 0x74A880 => clump_atomic_stream_write;
    /// `_rwFrameListFindFrame(list, frame, indexOut)` (0x8076E0)
    fn frame_list_find_frame_call(l: GPtr<u8>, f: GPtr<u8>, out: GPtr<i32>) -> u32 = cdecl 0x8076E0 => frame_list_find_frame;
    /// `RpGeometryStreamWrite(geometry, stream)` (0x74CED0)
    fn geometry_stream_write_call(g: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = cdecl 0x74CED0 => geometry_stream_write;
    /// `_rpMaterialListStreamWrite(list, stream)` (0x74E4B0)
    fn material_list_stream_write_call(l: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = cdecl 0x74E4B0 => material_list_stream_write;
    /// `RpMaterialStreamWrite(material, stream)` (0x74E050)
    fn material_stream_write_call(m: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = cdecl 0x74E050 => material_stream_write;
    /// `RwStreamWriteReal(stream, data, size)` (0x7ED3D0)
    fn stream_write_real(s: GPtr<u8>, data: GPtr<u8>, size: u32) -> GPtr<u8> = cdecl 0x7ED3D0 => crate::stream::rw_stream_write_real;
    /// `RpLightStreamGetSize(light)` (0x751E10)
    fn light_stream_get_size(l: GPtr<u8>) -> u32 = cdecl 0x751E10 => unported;
    /// `RwCameraStreamGetSize(camera)` (0x808CE0)
    fn camera_stream_get_size(c: GPtr<u8>) -> u32 = cdecl 0x808CE0 => unported;
    /// The native texture size query through `RwGlobals` +0xAC `(out, texture, 0)`
    fn native_texture_get_size(out: GPtr<u32>, t: GPtr<u8>, z: u32) -> u32 = cdecl table 0xC97B24 0xAC => unported;
    /// The native texture write through `RwGlobals` +0xB4 `(stream, texture, size)`
    fn native_texture_write(s: GPtr<u8>, t: GPtr<u8>, size: u32) -> u32 = cdecl table 0xC97B24 0xB4 => unported;
    /// `_rwFrameListFlattenRecurse(cursor, frame)` (0x8076A0)
    fn frame_list_flatten_recurse_call(cursor: GPtr<u32>, f: GPtr<u8>) -> u32 = cdecl 0x8076A0 => frame_list_flatten_recurse;
}

/// `_rwStreamWriteVersionedChunkHeader(stream, type, size, version, build)` (0x7ED270): writes the
/// 12-byte header `{type, size, libraryID}` with `libraryID = (((version + 0x10000) << 14) &
/// 0xFFC00000) | ((version & 0x3F) << 16) | (build & 0xFFFF)`; returns `RwStreamWrite`'s result.
#[hook(addr = 0x7ED270, conv = cdecl, name = "_rwStreamWriteVersionedChunkHeader", expect = "83 EC 0C 8B 44 24 14",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream write (file effects)")]
pub fn stream_write_versioned_chunk_header(s: GPtr<u8>, ty: u32, size: u32, version: u32, build: u32) -> GPtr<u8> {
    let lib = ((version.wrapping_add(0x10000) << 14) & 0xFFC0_0000) | ((version & 0x3F) << 16) | (build & 0xFFFF);
    let mut h = [ty, size, lib];
    stream_write(s, GPtr::from_raw(h.as_mut_ptr()).cast(), 0xC)
}

/// `RpAtomicStreamGetSize(atomic)` (0x74A5B0): `RpGeometryStreamGetSize(geometry) + 0x28 +
/// pluginSize + 0xC`.
#[hook(addr = 0x74A5B0, conv = cdecl, name = "RpAtomicStreamGetSize", expect = "56 57 8B 7C 24 0C",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn atomic_stream_get_size(a: GPtr<u8>) -> u32 {
    let rp_atomic = RpAtomic::from(a);
    let s = geometry_stream_get_size(p8(rp_atomic.geometry().bits().read())).wrapping_add(0x28);
    ((plugin_get_size(atomic_registry(), a) as i32) as u32).wrapping_add(s).wrapping_add(0xC)
}

/// `RpAtomicStreamWrite(atomic, stream)` (0x74A850): `_rpAtomicStreamWrite(atomic, &info)` with the
/// stack info `{stream, ?, 0, ?, 0, 1}`; the original leaves the words at +4 and +0xC uninitialised
/// (port: 0).
#[hook(addr = 0x74A850, conv = cdecl, name = "RpAtomicStreamWrite", expect = "83 EC 18 8B 44 24 20",
       route = "split", hazards = "uninit-locals", recs = "grove-walk",
       note = "stream write (file effects); info +4 / +0xC uninitialised in the original")]
pub fn atomic_stream_write(a: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let mut info = [s.addr() as u32, 0, 0, 0, 0, 1];
    atomic_stream_write_internal(a, GPtr::from_raw(info.as_mut_ptr()).cast())
}

/// `_rpClumpGeometryListDestroy(list)` (0x74AE50): `RpGeometryDestroy` of each of `count` (+4, signed,
/// re-read) geometries, then frees the array (+0) when set and clears it. Returns the list.
#[hook(addr = 0x74AE50, conv = cdecl, name = "_rpClumpGeometryListDestroy", expect = "56 8B 74 24 08 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn clump_geometry_list_destroy(l: GPtr<u8>) -> GPtr<u8> {
    let rp_geometry_list = RpGeometryList::from(l);
    let mut i: i32 = 0;
    while i < rp_geometry_list.num_geoms().read() {
        geometry_destroy(p8(rd::<u32>(p8(rp_geometry_list.geometries().bits().read()), (i * 4) as isize)));
        i += 1;
    }
    let arr = rp_geometry_list.geometries().bits().read();
    if arr != 0 {
        rw_free(p8(arr));
        rp_geometry_list.geometries().clear();
    }
    l
}

/// `_rpClumpLightStreamGetSizeCB(light, size)` (0x74AFA0): `*size += 0x10`, then `*size +=
/// RpLightStreamGetSize(light) + 0xC`; returns the light.
#[hook(addr = 0x74AFA0, conv = cdecl, name = "_rpClumpLightStreamGetSizeCB", expect = "56 8B 74 24 0C 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "adds to the caller's size (stack)")]
pub fn clump_light_stream_get_size_cb(light: GPtr<u8>, size: GPtr<u32>) -> GPtr<u8> {
    size.write(size.read().wrapping_add(0x10));
    let n = light_stream_get_size(light).wrapping_add(0xC);
    size.write(size.read().wrapping_add(n));
    light
}

/// `_rpClumpCameraStreamGetSizeCB(camera, size)` (0x74AFD0): `*size += 0x10`, then `*size +=
/// RwCameraStreamGetSize(camera) + 0xC`; returns the camera.
#[hook(addr = 0x74AFD0, conv = cdecl, name = "_rpClumpCameraStreamGetSizeCB", expect = "56 8B 74 24 0C 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "adds to the caller's size (stack)")]
pub fn clump_camera_stream_get_size_cb(camera: GPtr<u8>, size: GPtr<u32>) -> GPtr<u8> {
    size.write(size.read().wrapping_add(0x10));
    let n = camera_stream_get_size(camera).wrapping_add(0xC);
    size.write(size.read().wrapping_add(n));
    camera
}

/// `_rpClumpAtomicStreamGetSizeCB(atomic, size)` (0x74B000): `*size += 0x28`, then `*size +=
/// pluginSize(atomic) + 0xC`; returns the atomic.
#[hook(addr = 0x74B000, conv = cdecl, name = "_rpClumpAtomicStreamGetSizeCB", expect = "56 8B 74 24 0C 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "adds to the caller's size (stack)")]
pub fn clump_atomic_stream_get_size_cb(a: GPtr<u8>, size: GPtr<u32>) -> GPtr<u8> {
    size.write(size.read().wrapping_add(0x28));
    let n = ((plugin_get_size(atomic_registry(), a) as i32) as u32).wrapping_add(0xC);
    size.write(size.read().wrapping_add(n));
    a
}

/// `RpAtomicStreamRead(stream)` (0x74B030): `_rpClumpAtomicStreamRead(stream, &geometryList,
/// &frameList)` with two stack lists whose counts (+4) are 0 and whose array words the original leaves
/// uninitialised (port: 0).
#[hook(addr = 0x74B030, conv = cdecl, name = "RpAtomicStreamRead", expect = "83 EC 10 8B 54 24 14",
       route = "split", hazards = "uninit-locals", recs = "grove-walk",
       note = "stream read (file effects)")]
pub fn atomic_stream_read(s: GPtr<u8>) -> GPtr<u8> {
    let mut lists = [0u32; 4];
    let frames: GPtr<u8> = GPtr::from_raw(lists.as_mut_ptr()).cast();
    clump_atomic_stream_read(s, frames.byte_add(8), frames)
}

/// `_rpClumpChunkInfoRead(stream, info, lengthOut)` (0x74BD40): `RwStreamFindChunk(STRUCT)` (the length
/// goes to the original's `stream` argument slot; a local here), then 12 bytes into `info`; on success
/// `*lengthOut = length + 0xC` and returns `info`; 0 when the chunk is not found or the read is short.
#[hook(addr = 0x74BD40, conv = cdecl, name = "_rpClumpChunkInfoRead", expect = "51 56 8D 44 24 04",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream read (file effects)")]
pub fn clump_chunk_info_read(s: GPtr<u8>, info: GPtr<u8>, len_out: GPtr<u32>) -> GPtr<u8> {
    let mut len: u32 = s.addr() as u32;
    let mut ver: u32 = 0;
    if stream_find_chunk(s, 1, GPtr::from_raw(&mut len), GPtr::from_raw(&mut ver)) as u32 == 0 {
        return GPtr::NULL;
    }
    if stream_read(s, info, 0xC) != 0xC {
        return GPtr::NULL;
    }
    len_out.write(len.wrapping_add(0xC));
    info
}

/// `RpGeometryStreamGetSize(geometry)` (0x74CE20): struct size (0x74CE60) + 0xC, material list size +
/// 0xC, plugin size + 0xC.
#[hook(addr = 0x74CE20, conv = cdecl, name = "RpGeometryStreamGetSize", expect = "56 57 8B 7C 24 0C",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn geometry_stream_get_size_port(g: GPtr<u8>) -> u32 {
    let s = geometry_struct_get_size(g).wrapping_add(0xC);
    let s = material_list_stream_get_size(g.byte_add(0x20)).wrapping_add(s).wrapping_add(0xC);
    ((plugin_get_size(p8(GEOMETRY_REGISTRY), g) as i32) as u32).wrapping_add(s).wrapping_add(0xC)
}

/// `cb_RIGHTTORENDER_RpAtomic_StreamWrite(stream, length, atomic, offset, size)` (0x749160): the two
/// dwords at `[atomic + 0x6C] + 0x2C` / `+ 0x30` (the pointer is re-read for the second).
#[hook(addr = 0x749160, conv = cdecl, name = "cb_RIGHTTORENDER_RpAtomic_StreamWrite", expect = "56 8B 74 24 08 57",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream write (file effects)")]
pub fn right_to_render_atomic_stream_write(s: GPtr<u8>, _len: u32, a: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(a);
    if stream_write_int32(s, p8(rp_atomic.pipeline().bits().read().wrapping_add(0x2C)), 4).is_null() {
        return GPtr::NULL;
    }
    rights_to_render_tail(s, rp_atomic.pipeline().bits().read())
}

/// The second rights-to-render write: the dword at `data + 0x30`; the stream, or 0 when it fails.
fn rights_to_render_tail(s: GPtr<u8>, data: u32) -> GPtr<u8> {
    if stream_write_int32(s, p8(data.wrapping_add(0x30)), 4).is_null() { GPtr::NULL } else { s }
}

/// `cb_RIGHTTORENDER_RpMaterial_StreamWrite(stream, length, material, offset, size)` (0x74D810): the
/// two dwords at `[material + 8] + 0x2C` / `+ 0x30` (the pointer is re-read for the second).
#[hook(addr = 0x74D810, conv = cdecl, name = "cb_RIGHTTORENDER_RpMaterial_StreamWrite", expect = "56 8B 74 24 08 57",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream write (file effects)")]
pub fn right_to_render_material_stream_write(s: GPtr<u8>, _len: u32, m: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    let rp_material = RpMaterial::from(m);
    if stream_write_int32(s, p8(rp_material.pipeline().bits().read().wrapping_add(0x2C)), 4).is_null() {
        return GPtr::NULL;
    }
    rights_to_render_tail(s, rp_material.pipeline().bits().read())
}

/// `_rpMaterialListAlloc(count)` (0x74E1C0): `rwmalloc(4 * count, 0x1030008)`.
#[hook(addr = 0x74E1C0, conv = cdecl, name = "_rpMaterialListAlloc", expect = "8B 44 24 04 8B 15 24 7B C9 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn material_list_alloc(count: u32) -> GPtr<u8> {
    rw_malloc(count.wrapping_mul(4), 0x103_0008)
}

/// `_rpMaterialListStreamGetSize(list)` (0x74E450): `4 * count + 0x10`, plus `RpMaterialStreamGetSize +
/// 0xC` for every material that does not appear earlier in the list (count +4 re-read).
#[hook(addr = 0x74E450, conv = cdecl, name = "_rpMaterialListStreamGetSize", expect = "53 56 57 8B 7C 24 10",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn material_list_stream_get_size_port(l: GPtr<u8>) -> u32 {
    let rp_material_list = RpMaterialList::from(l);
    let mut size = (rp_material_list.num_materials().read() as u32).wrapping_mul(4).wrapping_add(0x10);
    let mut i: i32 = 0;
    while i < rp_material_list.num_materials().read() {
        let arr = p8(rp_material_list.materials().bits().read());
        let m = rd::<u32>(arr, (i * 4) as isize);
        let seen = (0..i).rev().any(|j| rd::<u32>(arr, (j * 4) as isize) == m);
        if !seen {
            size = size.wrapping_add(material_stream_get_size(p8(m))).wrapping_add(0xC);
        }
        i += 1;
    }
    size
}

/// `RwTexDictionaryStreamGetSize(dict)` (0x804930): `{size = 0x10, ok = 1}` filled by
/// `RwTexDictionaryForAllTextures(dict, _rwTexDictionaryTextureGetSizeCB)`; 0 when a texture failed,
/// else `size + pluginSize + 0xC`.
#[hook(addr = 0x804930, conv = cdecl, name = "RwTexDictionaryStreamGetSize", expect = "83 EC 08 8D 44 24 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn tex_dictionary_stream_get_size(d: GPtr<u8>) -> u32 {
    let mut acc = [0x10u32, 1];
    tex_dictionary_for_all_textures(d, 0x80_4990, GPtr::from_raw(acc.as_mut_ptr()).cast());
    if acc[1] == 0 {
        return 0;
    }
    acc[0].wrapping_add((plugin_get_size(DICT_REGISTRY.ptr().cast(), d) as i32) as u32).wrapping_add(0xC)
}

/// `RwRGBAToPixel(rgba, format)` (0x803740): the standard function's pixel (written to the original's `rgba`
/// argument slot, a local here).
#[hook(addr = 0x803740, conv = cdecl, name = "FUN_00803740", expect = "8B 44 24 08 8B 4C 24 04",
       unverified = "frontier-rest-5", route = "L2", hazards = "none")]
pub fn rgba_to_pixel(rgba: GPtr<u8>, format: u32) -> u32 {
    let mut pixel = rgba.addr() as u32;
    std_rgb_to_pixel(GPtr::from_raw(&mut pixel), rgba, format);
    pixel
}

/// `RwTexDictionaryStreamWrite(dict, stream)` (0x8049F0): the size as `RwTexDictionaryStreamGetSize` (inlined;
/// 0 fails), the dictionary chunk (0x16) and its struct chunk (4 bytes); more than 0xFFFF textures fail; the
/// struct `{u16 count, u16 device id}` (the device's `rwDEVICESYSTEMGETID` answer, its high byte cleared),
/// every texture through `_rwTexDictionaryTextureWriteCB`, then the plugin chunks. The dictionary, or null.
#[hook(addr = 0x8049F0, conv = cdecl, name = "RwTexDictionaryStreamWrite", expect = "83 EC 14 A1 24 7B C9 00",
       unverified = "frontier-rest-5", route = "L2", hazards = "heap-writes", note = "writes a stream")]
pub fn tex_dictionary_stream_write(d: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let size = tex_dictionary_stream_get_size(d);
    if size == 0 {
        return GPtr::NULL;
    }
    if write_chunk_header(s, 0x16, size, 0x36003, 0xFFFF).is_null()
        || write_chunk_header(s, 1, 4, 0x36003, 0xFFFF).is_null()
    {
        return GPtr::NULL;
    }
    let mut count = 0u32;
    tex_dictionary_for_all_textures(d, 0x80_4B60, GPtr::from_raw(&mut count).cast());
    if count >= 0x1_0000 {
        return GPtr::NULL;
    }
    // Room past the struct: the request may store a whole dword at the device id (the original's lands in its
    // argument slots).
    let mut header = [0u8; 8];
    header[..2].copy_from_slice(&(count as u16).to_le_bytes());
    device_system_request(crate::common::rw_globals().open_device().ptr(), 0x16,
                          GPtr::from_raw(&mut header[2]), GPtr::NULL, 0);
    header[3] = 0;
    if stream_write(s, GPtr::from_raw(&mut header[0]), 4).is_null() {
        return GPtr::NULL;
    }
    let mut ctx = [s.addr() as u32, 1];
    tex_dictionary_for_all_textures(d, 0x80_4B70, GPtr::from_raw(ctx.as_mut_ptr()).cast());
    if plugin_write_data_chunks(DICT_REGISTRY.ptr().cast(), s, d).is_null() || ctx[1] == 0 {
        return GPtr::NULL;
    }
    d
}

/// `RwCameraStreamWrite(camera, stream)` (0x808D00): the camera chunk (5; the plugin size + 0x38) and its
/// struct chunk (0x20): view window (+0x68), view offset (+0x78), near / far / fog planes (+0x80.., through
/// the x87) and the projection (+0x14); then the plugin chunks. The camera, or null.
#[hook(addr = 0x808D00, conv = cdecl, name = "RwCameraStreamWrite", expect = "83 EC 20 56 8B 74 24 28",
       unverified = "frontier-rest-5", route = "L2", hazards = "heap-writes", note = "writes a stream")]
pub fn camera_stream_write(c: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let rw_camera = RwCamera::from(c);
    let size = (plugin_get_size(camera_registry(), c) as i32 as u32).wrapping_add(0x38);
    if write_chunk_header(s, 5, size, 0x36003, 0xFFFF).is_null()
        || write_chunk_header(s, 1, 0x20, 0x36003, 0xFFFF).is_null()
    {
        return GPtr::NULL;
    }
    let plane = |f: Field<f32>| sa_math::x87::X87::from_f32(f32::from_bits(f.bits().read())).to_f32().to_bits();
    let mut data = [
        rw_camera.view_window().x().bits().read(),
        rw_camera.view_window().y().bits().read(),
        rw_camera.view_offset().x().bits().read(),
        rw_camera.view_offset().y().bits().read(),
        plane(rw_camera.near_plane()),
        plane(rw_camera.far_plane()),
        plane(rw_camera.fog_plane()),
        word(rw_camera.projection_type()).read(),
    ];
    if stream_write(s, GPtr::from_raw(data.as_mut_ptr()).cast(), 0x20).is_null()
        || plugin_write_data_chunks(camera_registry(), s, c).is_null()
    {
        return GPtr::NULL;
    }
    c
}

/// `_rwTexDictionaryTextureGetSizeCB(texture, acc)` (0x804990): the native texture size (`RwGlobals`
/// +0xAC `(&size, texture, 0)`; the size goes to the original's `texture` argument slot, a local here);
/// failure clears `acc.ok` (+4) and returns 0; otherwise `acc.size += size + 0xC`, then `+= pluginSize
/// + 0xC`, and returns the texture.
#[hook(addr = 0x804990, conv = cdecl, name = "_rwTexDictionaryTextureGetSizeCB", expect = "8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the caller's accumulator (stack)")]
pub fn tex_dictionary_texture_get_size_cb(t: GPtr<u8>, acc: GPtr<u32>) -> GPtr<u8> {
    let mut size: u32 = t.addr() as u32;
    let r = native_texture_get_size(GPtr::from_raw(&mut size), t, 0);
    if r == 0 {
        wr::<u32>(p8(acc.addr() as u32), 4, r);
        return GPtr::NULL;
    }
    acc.write(acc.read().wrapping_add(size.wrapping_add(0xC)));
    let n = ((plugin_get_size(TEXTURE_REGISTRY.ptr().cast(), t) as i32) as u32).wrapping_add(0xC);
    acc.write(acc.read().wrapping_add(n));
    t
}

/// `_rwTexDictionaryTextureWriteCB(texture, ctx)` (0x804B70; ctx: +0 stream, +4 ok): a native-texture chunk
/// (0x15) of the native size + the plugin size + 0xC, the native data (written with that chunk size, as the
/// original passes it) and the plugin chunks. A failure clears `ctx.ok` and returns null; else the texture.
#[hook(addr = 0x804B70, conv = cdecl, name = "_rwTexDictionaryTextureWriteCB", expect = "8B 0D 24 7B C9 00 53 56 57",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes", note = "writes a stream")]
pub fn tex_dictionary_texture_write_cb(t: GPtr<u8>, ctx: GPtr<u8>) -> GPtr<u8> {
    let mut size: u32 = t.addr() as u32;
    if native_texture_get_size(GPtr::from_raw(&mut size), t, 0) == 0 {
        wr::<u32>(ctx, 4, 0);
        return GPtr::NULL;
    }
    let plugins = plugin_get_size(TEXTURE_REGISTRY.ptr().cast(), t) as i32 as u32;
    let total = size.wrapping_add(plugins).wrapping_add(0xC);
    let s = p8(rd::<u32>(ctx, 0));
    if crate::bindings::stream_write_chunk_header(s, 0x15, total, 0x36003, 0xFFFF).is_null()
        || native_texture_write(s, t, total) == 0
        || crate::raster::plugin_write_data_chunks(TEXTURE_REGISTRY.ptr().cast(), s, t).is_null()
    {
        wr::<u32>(ctx, 4, 0);
        return GPtr::NULL;
    }
    t
}

/// `_rwFrameListFlattenRecurse(cursor, frame)` (0x8076A0): for a non-NULL frame stores it at `*cursor`,
/// advances the cursor by 4, then recurses into the child (+0x9C) and the next sibling (+0x98). Returns 1.
#[hook(addr = 0x8076A0, conv = cdecl, name = "_rwFrameListFlattenRecurse", expect = "57 8B 7C 24 0C",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn frame_list_flatten_recurse(cursor: GPtr<u32>, f: GPtr<u8>) -> u32 {
    if !f.is_null() {
        wr::<u32>(p8(cursor.read()), 0, f.addr() as u32);
        cursor.write(cursor.read().wrapping_add(4));
        frame_list_flatten_recurse_call(cursor, p8(RwFrame::from(f).next().bits().read()));
        frame_list_flatten_recurse_call(cursor, p8(RwFrame::from(f).child().bits().read()));
    }
    1
}

/// `_rwFrameListFindFrame(list, frame, indexOut)` (0x8076E0): the first index (of `count` +4, signed)
/// whose entry equals `frame`: stores it and returns 1; else 0.
#[hook(addr = 0x8076E0, conv = cdecl, name = "_rwFrameListFindFrame", expect = "8B 4C 24 04 33 C0",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn frame_list_find_frame(l: GPtr<u8>, f: GPtr<u8>, out: GPtr<i32>) -> u32 {
    let rw_frame_list = RwFrameList::from(l);
    let n = rw_frame_list.num_frames().read();
    let arr = p8(rw_frame_list.frames().bits().read());
    let mut i: i32 = 0;
    while i < n {
        if rd::<u32>(arr, (i * 4) as isize) == f.addr() as u32 {
            out.write(i);
            return 1;
        }
        i += 1;
    }
    0
}

/// `_rwFrameListStreamGetSize(list)` (0x807750): `0x38 * count + 0x10` plus `pluginSize + 0xC` per frame
/// (count +4 re-read).
#[hook(addr = 0x807750, conv = cdecl, name = "_rwFrameListStreamGetSize", expect = "53 8B 5C 24 08",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn frame_list_stream_get_size(l: GPtr<u8>) -> u32 {
    let rw_frame_list = RwFrameList::from(l);
    let mut size = (rw_frame_list.num_frames().read() as u32).wrapping_mul(0x38).wrapping_add(0x10);
    let mut i: i32 = 0;
    while i < rw_frame_list.num_frames().read() {
        let f = p8(rd::<u32>(p8(rw_frame_list.frames().bits().read()), (i * 4) as isize));
        size = size.wrapping_add((plugin_get_size(frame_registry(), f) as i32) as u32).wrapping_add(0xC);
        i += 1;
    }
    size
}

/// ASCII lower-casing of the string helpers (signed byte compares: only 'A'..='Z').
fn lower(c: u8) -> u8 {
    if (0x41..=0x5A).contains(&c) { c + 0x20 } else { c }
}

/// `_rwStringCompareNoCase(a, b)` (0x80A350): 0 when either is NULL; otherwise compares lower-cased
/// bytes up to the first difference (returns `(i8)a - (i8)b` of the lower-cased bytes) or the end (0).
#[hook(addr = 0x80A350, conv = cdecl, name = "_rwStringCompareNoCase", expect = "56 8B 74 24 08",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn string_compare_no_case(a: GPtr<u8>, b: GPtr<u8>) -> i32 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    let mut k: isize = 0;
    loop {
        let x = lower(rd::<u8>(a, k));
        let y = lower(rd::<u8>(b, k));
        if x != y {
            return (x as i8 as i32) - (y as i8 as i32);
        }
        if x == 0 {
            return 0;
        }
        k += 1;
    }
}

/// `_rwStringToUpper(s)` (0x80A3A0): 'a'..='z' minus 0x20 in place (NULL / empty untouched); returns `s`.
#[hook(addr = 0x80A3A0, conv = cdecl, name = "_rwStringToUpper", expect = "8B 44 24 04 85 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn string_to_upper(s: GPtr<u8>) -> GPtr<u8> {
    if s.is_null() {
        return s;
    }
    let mut k: isize = 0;
    while rd::<u8>(s, k) != 0 {
        let c = rd::<u8>(s, k);
        if (0x61..=0x7A).contains(&c) {
            wr::<u8>(s, k, c - 0x20);
        }
        k += 1;
    }
    s
}

/// `_rwStringToLower(s)` (0x80A3D0): 'A'..='Z' plus 0x20 in place (NULL / empty untouched); returns `s`.
#[hook(addr = 0x80A3D0, conv = cdecl, name = "_rwStringToLower", expect = "8B 44 24 04 85 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn string_to_lower(s: GPtr<u8>) -> GPtr<u8> {
    if s.is_null() {
        return s;
    }
    let mut k: isize = 0;
    while rd::<u8>(s, k) != 0 {
        let c = rd::<u8>(s, k);
        if (0x41..=0x5A).contains(&c) {
            wr::<u8>(s, k, c + 0x20);
        }
        k += 1;
    }
    s
}

/// `_rwStringFindChar(s, c)` (0x80A400): the first byte equal to `c` (the terminator matches `c` = 0),
/// else NULL.
#[hook(addr = 0x80A400, conv = cdecl, name = "_rwStringFindChar", expect = "8A 54 24 08 8B 44 24 04",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn string_find_char(s: GPtr<u8>, c: u32) -> GPtr<u8> {
    let c = c as u8;
    let mut k: isize = 0;
    loop {
        let b = rd::<u8>(s, k);
        if b == c {
            return s.byte_add(k);
        }
        if b == 0 {
            return GPtr::NULL;
        }
        k += 1;
    }
}

/// `_rwStringFindCharReverse(s, c)` (0x80A420): the last byte equal to `c` up to and including the
/// terminator, else NULL.
#[hook(addr = 0x80A420, conv = cdecl, name = "_rwStringFindCharReverse", expect = "8B 4C 24 04 53",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn string_find_char_reverse(s: GPtr<u8>, c: u32) -> GPtr<u8> {
    let c = c as u8;
    let mut found = GPtr::NULL;
    let mut k: isize = 0;
    loop {
        let b = rd::<u8>(s, k);
        if b == c {
            found = s.byte_add(k);
        }
        if b == 0 {
            return found;
        }
        k += 1;
    }
}

/// `_rwStringDestroy(s)` (0x80A450): `rwfree(s)`; returns 1.
#[hook(addr = 0x80A450, conv = cdecl, name = "_rwStringDestroy", expect = "8B 44 24 04 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn string_destroy(s: GPtr<u8>) -> u32 {
    rw_free(s);
    1
}


use crate::bindings::free_list_destroy;
use crate::bindings::atomic_set_pipeline_call as matfx_atomic_set_pipeline;
use crate::bindings::destroy_effects_call as matfx_material_data_destroy_effects;
use crate::bindings::matfx_world_sector_set_pipeline;
use crate::bindings::read_int32 as stream_read_int32;
orig! {
    /// `_rpMatFXPipelinesDestroy()` (0x816190)
    fn matfx_pipelines_destroy() -> u32 = cdecl 0x816190 => unported;
}

/// `cb_MATERIALEFFECTSPLUGIN_RwEngine_Close(instance, offset, size)` (0x810BB0): decrements the open
/// count and destroys the MatFX pipelines when it reaches 0; destroys the effects freelist when set and
/// clears it. Returns the instance.
#[hook(addr = 0x810BB0, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RwEngine_Close", expect = "A1 7C AB C9 00",
       route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "engine shutdown only (one-time)")]
pub fn matfx_engine_close(instance: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    let n = MATFX_OPEN_COUNT.get().wrapping_sub(1);
    MATFX_OPEN_COUNT.set(n);
    if n == 0 {
        matfx_pipelines_destroy();
    }
    let fl = MATFX_FREELIST.get();
    if fl != 0 {
        free_list_destroy(p8(fl));
        MATFX_FREELIST.set(0);
    }
    instance
}

/// `cb_MATERIALEFFECTSPLUGIN_RpMaterial_Dtor(material, offset, size)` (0x810C60): with effect data in
/// the material's extension: `MaterialDataDestroyEffects(data)`, the data freed to the effects
/// freelist (`RwGlobals` +0x148) and the extension cleared (offset re-read). Returns the material.
#[hook(addr = 0x810C60, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpMaterial_Dtor", expect = "A1 74 AB C9 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn matfx_material_dtor(m: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    let d = material_data(m).read();
    if d != 0 {
        matfx_material_data_destroy_effects(p8(d));
        crate::common::rw_memory_free(p8(MATFX_FREELIST.get()), p8(d));
        material_data(m).write(0);
    }
    m
}

/// The MatFX "effects enabled" flag stream writer: the flag at `object + [offset]` as one int32 (the
/// original stores it in its own argument slot).
fn matfx_flag_write(s: GPtr<u8>, obj: GPtr<u8>, effects: fn(GPtr<u8>) -> Field<u32>) -> GPtr<u8> {
    let mut v = effects(obj).read();
    stream_write_int32(s, GPtr::from_raw(&mut v).cast(), 4)
}

/// The MatFX flag stream reader: one int32 (into the original's `length` argument slot); NULL when
/// the read fails; a non-zero value on an object whose flag is clear sets the MatFX pipeline and, when
/// that succeeds, the flag. Returns the stream.
fn matfx_flag_read(
    s: GPtr<u8>,
    len: u32,
    obj: GPtr<u8>,
    effects: fn(GPtr<u8>) -> Field<u32>,
    set: fn(GPtr<u8>) -> GPtr<u8>,
) -> GPtr<u8> {
    let mut v = len;
    if stream_read_int32(s, GPtr::from_raw(&mut v).cast(), 4).is_null() {
        return GPtr::NULL;
    }
    if v != 0 {
        let f = effects(obj);
        if f.read() == 0 && !set(obj).is_null() {
            f.write(1);
        }
    }
    s
}

/// `cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamWrite(stream, length, atomic, offset, size)` (0x811A60): the
/// atomic's MatFX flag as an int32; returns `RwStreamWriteInt32`'s result.
#[hook(addr = 0x811A60, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamWrite", expect = "8B 44 24 0C 8B 0D 84 AB C9 00",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream write (file effects)")]
pub fn matfx_atomic_stream_write(s: GPtr<u8>, _len: u32, a: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    matfx_flag_write(s, a, atomic_effects)
}

/// `cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamRead(stream, length, atomic, offset, size)` (0x811A90): the
/// flag; non-zero enables the MatFX atomic pipeline (`_rpMatFXAtomicSetPipeline`, 0x816260).
#[hook(addr = 0x811A90, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamRead", expect = "57 8B 7C 24 08",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream read (file effects)")]
pub fn matfx_atomic_stream_read(s: GPtr<u8>, len: u32, a: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    matfx_flag_read(s, len, a, atomic_effects, matfx_atomic_set_pipeline)
}

/// `cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamGetSize(atomic, offset, size)` (0x811AE0): 4 when the
/// atomic's MatFX flag is set, else 0.
#[hook(addr = 0x811AE0, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpAtomic_StreamGetSize", expect = "8B 44 24 04 8B 0D 84 AB C9 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn matfx_atomic_stream_get_size(a: GPtr<u8>, _off: u32, _size: u32) -> u32 {
    if atomic_effects(a).read() != 0 { 4 } else { 0 }
}

/// `cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamWrite(stream, length, sector, offset, size)` (0x811B60):
/// the sector's MatFX flag as an int32.
#[hook(addr = 0x811B60, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamWrite", expect = "8B 44 24 0C 8B 0D 88 AB C9 00",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream write (file effects)")]
pub fn matfx_sector_stream_write(s: GPtr<u8>, _len: u32, sector: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    matfx_flag_write(s, sector, sector_effects)
}

/// `cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamRead(stream, length, sector, offset, size)` (0x811B90):
/// the flag; non-zero enables the MatFX sector pipeline (`_rpMatFXWorldSectorSetPipeline`, 0x816270).
#[hook(addr = 0x811B90, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamRead", expect = "57 8B 7C 24 08",
       route = "split", hazards = "none", recs = "grove-walk",
       note = "stream read (file effects)")]
pub fn matfx_sector_stream_read(s: GPtr<u8>, len: u32, sector: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    matfx_flag_read(s, len, sector, sector_effects, matfx_world_sector_set_pipeline)
}

/// `cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamGetSize(sector, offset, size)` (0x811BE0): 4 when the
/// sector's MatFX flag is set, else 0.
#[hook(addr = 0x811BE0, conv = cdecl, name = "cb_MATERIALEFFECTSPLUGIN_RpWorldSector_StreamGetSize", expect = "8B 44 24 04 8B 0D 88 AB C9 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn matfx_sector_stream_get_size(sector: GPtr<u8>, _off: u32, _size: u32) -> u32 {
    if sector_effects(sector).read() != 0 { 4 } else { 0 }
}

orig! {
    /// An iterator callback `(object, data)` through its pointer
    fn call_iter_cb(f: u32, obj: u32, data: u32) -> u32 = cdecl dyn => unported;
}

/// `RpWorldForAllClumps(world, callback, data)` (0x74FB80): the world's clump list (+0x2C, links at
/// clump +0x20); the next link is read before each call; stops when the callback returns NULL.
/// Returns the world.
#[hook(addr = 0x74FB80, conv = cdecl, name = "RpWorldForAllClumps", expect = "8B 44 24 04 53 55",
       unverified = "rw5-core-2", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn world_for_all_clumps(w: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_world = RpWorld::from(w);
    let head = w.addr() as u32 + 0x2C;
    let mut l = rp_world.clump_list().link().next().bits().read();
    while l != head {
        let next = RwLlLink::from(p8(l)).next().bits().read();
        if call_iter_cb(cb, l.wrapping_sub(0x20), data) == 0 {
            break;
        }
        l = next;
    }
    w
}

/// `RpWorldForAllMaterials(world, callback, data)` (0x74FBC0): the world's material list (array +0x10,
/// count +0x14 read once); stops when the callback returns NULL. Returns the world.
#[hook(addr = 0x74FBC0, conv = cdecl, name = "RpWorldForAllMaterials", expect = "53 55 56 57 8B 7C 24 14",
       unverified = "rw5-core-2", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn world_for_all_materials(w: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_world = RpWorld::from(w);
    let n = rp_world.material_list().num_materials().read();
    let mut i: i32 = 0;
    while i < n {
        let m = rd::<u32>(p8(rp_world.material_list().materials().bits().read()), (i * 4) as isize);
        if call_iter_cb(cb, m, data) == 0 {
            break;
        }
        i += 1;
    }
    w
}

/// `RpWorldForAllWorldSectors(world, callback, data)` (0x74FC70): depth-first over the BSP from the root
/// sector (+0x1C) with a 64-entry stack: a plane sector (type +0 >= 0) pushes its right subtree (+0xC)
/// and descends left (+8); an atomic sector is passed to the callback (NULL stops) and the next one is
/// popped. The original reads the never-written stack slot 0 after the last sector (unused). Returns the
/// world.
#[hook(addr = 0x74FC70, conv = cdecl, name = "RpWorldForAllWorldSectors", expect = "81 EC 00 01 00 00",
       unverified = "rw5-core-2", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn world_for_all_world_sectors(w: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_world = RpWorld::from(w);
    let mut stack = [0u32; 64];
    let mut sp: i32 = 0;
    let mut s = rp_world.root_sector().bits().read();
    loop {
        let sector = RpPlaneSector::from(p8(s));
        if sector.kind().read() < 0 {
            if call_iter_cb(cb, s, data) == 0 {
                break;
            }
            s = stack[sp as usize];
            sp -= 1;
        } else {
            let left = sector.left_sub_tree().bits().read();
            sp += 1;
            stack[sp as usize] = sector.right_sub_tree().bits().read();
            s = left;
        }
        if sp < 0 {
            break;
        }
    }
    w
}

/// `RpAtomicForAllWorldSectors(atomic, callback, data)` (0x751060): the atomic's sector ties (+0x64,
/// sector at tie +8); the next link is read before each call; stops when the callback returns NULL.
/// Returns the atomic.
#[hook(addr = 0x751060, conv = cdecl, name = "RpAtomicForAllWorldSectors", expect = "8B 44 24 04 53 55",
       unverified = "rw5-core-2", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn atomic_for_all_world_sectors(a: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(a);
    let head = a.addr() as u32 + 0x64;
    let mut l = rp_atomic.ll_world_sectors_in_atomic().link().next().bits().read();
    while l != head {
        let tie = RpTie::from(p8(l).byte_add(-0xC));
        let next = tie.world_sector_in_atomic().next().bits().read();
        if call_iter_cb(cb, tie.world_sector().bits().read(), data) == 0 {
            break;
        }
        l = next;
    }
    a
}

/// `RpLightSetConeAngle(light, angle)` (0x751D20): only for `angle >= 0` (or unordered) and `angle <=`
/// the f32 at 0x858FE4 (or unordered): `light.minusCosAngle (+0x28) = -fcos(angle)` and returns the
/// light; otherwise 0.
#[hook(addr = 0x751D20, conv = cdecl, name = "RpLightSetConeAngle", expect = "D9 44 24 08 D8 1D 50 8B 85 00",
       unverified = "rw5-core-2", route = "L2", hazards = "x87-transcendental", recs = "grove-walk")]
pub fn light_set_cone_angle(l: GPtr<u8>, angle: f32) -> GPtr<u8> {
    let rp_light = RpLight::from(l);
    let a = x(angle);
    if !a.fcom(x(crate::common::g::<f32>(0x858B50).read())).test_parity(0x05) {
        return GPtr::NULL;
    }
    let c = a.fcom(x(crate::common::g::<f32>(0x858FE4).read()));
    if c.ah() & 0x41 == 0 {
        return GPtr::NULL;
    }
    rp_light.minus_cos_angle().write(a.fcos().fchs().to_f32());
    l
}

/// `_rpMeshHeaderDestroy(header)` (0x758910): a tail jump to `rwfree(header)`.
#[hook(addr = 0x758910, conv = cdecl, name = "_rpMeshHeaderDestroy", expect = "8B 0D 24 7B C9 00",
       unverified = "rw5-core-2", route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn mesh_header_destroy(h: GPtr<u8>) {
    rw_free(h);
}

/// `_rpMeshSize(header, object)` (0x759090): for a native geometry (type byte 8 with flags +8 &
/// 0x1000000) or a native world (type 7, same flag) `8 * numMeshes + 0xC`, otherwise `4 * (2 *
/// numMeshes + totalIndices) + 0xC` (numMeshes u16 +4, totalIndices +8 of the header).
#[hook(addr = 0x759090, conv = cdecl, name = "_rpMeshSize", expect = "8B 44 24 08 BA 00 00 00 01",
       unverified = "rw5-core-2", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn mesh_size(h: GPtr<u8>, obj: GPtr<u8>) -> u32 {
    let ty = RwObject::from(obj).kind().read();
    let native = (ty == 8 || ty == 7) && rd::<u32>(obj, 8) & 0x100_0000 != 0;
    let header = RpMeshHeader::from(h);
    let n = header.num_meshes().read() as u32;
    if native {
        n * 8 + 0xC
    } else {
        header.total_indices_in_mesh().read().wrapping_add(n * 2).wrapping_mul(4).wrapping_add(0xC)
    }
}

use crate::bindings::destroy_render_pipelines_call as immediate_close_a;
use crate::bindings::destroy_transform_pipeline_call as immediate_close_b;
use crate::bindings::device_system_request;
use sa_core::bindings::calloc as crt_calloc;
use sa_core::bindings::crt_realloc;
use sa_core::bindings::crt_malloc;
orig! {
    /// The device's camera clear through `RwGlobals` +0x9C `(camera, color, mode)`
    fn device_camera_clear(c: GPtr<u8>, color: u32, mode: u32) -> u32 = cdecl table 0xC97B24 0x9C => unported;
}

/// A module close callback's freelist step: the freelist at `RwGlobals + [offset_global]` destroyed and
/// cleared when set (both re-read), then the open count at `count` decremented.
fn module_close_free_list(slot: impl Fn() -> Field<u32>, count: Field<u32>) {
    let fl = slot().read();
    if fl != 0 {
        free_list_destroy(p8(fl));
        slot().write(0);
    }
    count.write(count.read().wrapping_sub(1));
}

/// `cb_CAMERAMODULE_RwEngine_Close(instance, offset, size)` (0x7EE0B0): destroys the camera freelist
/// (`RwGlobals + [0xC97960]`) and decrements the open count 0xC97964. Returns the instance.
#[hook(addr = 0x7EE0B0, conv = cdecl, name = "cb_CAMERAMODULE_RwEngine_Close", expect = "A1 24 7B C9 00",
       unverified = "rw5-core-2", route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "engine shutdown only (one-time)")]
pub fn camera_module_close(instance: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    module_close_free_list(camera_freelist_slot, Field::at(CAMERA_OPEN_COUNT.ptr().cast()));
    instance
}

/// `cb_MATRIXMODULE_RwEngine_Close(instance, offset, size)` (0x7F1660): destroys the matrix freelist
/// (`RwGlobals + [0xC979BC]`) and decrements the open count 0xC979C0. Returns the instance.
#[hook(addr = 0x7F1660, conv = cdecl, name = "cb_MATRIXMODULE_RwEngine_Close", expect = "A1 24 7B C9 00",
       unverified = "rw5-core-2", route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "engine shutdown only (one-time)")]
pub fn matrix_module_close(instance: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    module_close_free_list(|| matrix_module().free_list().bits(), Field::at(MATRIX_OPEN_COUNT.ptr().cast()));
    instance
}

/// `cb_IMMEDIATEMODULE_RwEngine_Close(instance, offset, size)` (0x7EFDE0): the teardown helpers
/// 0x80A140 (module +0x20) and 0x80A110 (module +0x1C) on the module data at `RwGlobals +
/// [0xC9C078]`, then the open count 0xC9C07C decremented. Returns the instance.
#[hook(addr = 0x7EFDE0, conv = cdecl, name = "cb_IMMEDIATEMODULE_RwEngine_Close", expect = "A1 24 7B C9 00",
       unverified = "rw5-core-2", route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "engine shutdown only (one-time)")]
pub fn immediate_module_close(instance: GPtr<u8>, _off: u32, _size: u32) -> GPtr<u8> {
    immediate_close_a(im3d::module().byte_add(0x20));
    immediate_close_b(im3d::module().byte_add(0x1C));
    IM3D_OPEN_COUNT.set(IM3D_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

/// `RwCameraClear(camera, color, mode)` (0x7EE340): the device's clear (`RwGlobals` +0x9C); the camera
/// when it succeeded, else NULL.
#[hook(addr = 0x7EE340, conv = cdecl, name = "RwCore::RwCameraClear", expect = "8B 4C 24 0C A1 24 7B C9 00",
       route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "D3D clear (device effects)")]
pub fn camera_clear(c: GPtr<u8>, color: u32, mode: u32) -> GPtr<u8> {
    if device_camera_clear(c, color, mode) != 0 { c } else { GPtr::NULL }
}

/// The engine query shared by the two getters below: `_rwDeviceSystemRequest(&RwGlobals.device
/// (+0x10), request, &value, 0, 0)`; the value, or -1 when the request fails. The original's value
/// slot is uninitialised before the request (port: 0).
fn engine_query(req: u32) -> i32 {
    let mut v: u32 = 0;
    if device_system_request(crate::common::rw_globals().open_device().ptr(), req as i32, GPtr::<u32>::cast::<u8>(GPtr::from_raw(&mut v)), GPtr::NULL, 0) as u32 != 0 {
        v as i32
    } else {
        -1
    }
}

/// `RwEngineGetTextureMemorySize()` (0x7F2D80): device request 0xC.
#[hook(addr = 0x7F2D80, conv = cdecl, name = "RwEngineGetTextureMemorySize", expect = "51 8B 0D 24 7B C9 00",
       unverified = "rw5-core-2", route = "L2", hazards = "uninit-locals", recs = "grove-walk")]
pub fn engine_get_texture_memory_size() -> i32 {
    engine_query(0xC)
}

/// `RwEngineGetMaxTextureSize()` (0x7F2DB0): device request 0x13.
#[hook(addr = 0x7F2DB0, conv = cdecl, name = "RwEngineGetMaxTextureSize", expect = "51 8B 0D 24 7B C9 00",
       unverified = "rw5-core-2", route = "L2", hazards = "uninit-locals", recs = "grove-walk")]
pub fn engine_get_max_texture_size() -> i32 {
    engine_query(0x13)
}

/// `RwEngineSetFocus(enable)` (0x7F2DE0): device request 8 `(NULL, NULL, enable)`; 1 when it succeeded.
#[hook(addr = 0x7F2DE0, conv = cdecl, name = "RwEngineSetFocus", expect = "8B 44 24 04 8B 0D 24 7B C9 00",
       unverified = "rw5-core-2", route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "device focus change (OS effects)")]
pub fn engine_set_focus(enable: u32) -> u32 {
    (device_system_request(crate::common::rw_globals().open_device().ptr(), 8, GPtr::<u32>::cast::<u8>(GPtr::NULL), GPtr::NULL, enable as i32) as u32 != 0) as u32
}

/// `_rwMemoryDefaultMalloc(size)` (0x8020A0): CRT `malloc`.
#[hook(addr = 0x8020A0, conv = cdecl, name = "_rwMemoryDefaultMalloc", expect = "8B 44 24 04 50",
       unverified = "rw5-core-2", route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "CRT heap allocation (addresses differ per run)")]
pub fn memory_default_malloc(size: u32) -> u32 {
    GPtr::<u8>::addr(crt_malloc(size)) as u32
}

/// `_rwMemoryDefaultRealloc(p, size)` (0x8020B0): CRT `realloc`.
#[hook(addr = 0x8020B0, conv = cdecl, name = "_rwMemoryDefaultRealloc", expect = "8B 44 24 08 8B 4C 24 04",
       unverified = "rw5-core-2", route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "CRT heap allocation (addresses differ per run)")]
pub fn memory_default_realloc(p: u32, size: u32) -> u32 {
    GPtr::<u8>::addr(crt_realloc(GPtr::from_addr(p as usize), size)) as u32
}

/// `_rwMemoryDefaultCalloc(n, size)` (0x8020D0): CRT `calloc`.
#[hook(addr = 0x8020D0, conv = cdecl, name = "_rwMemoryDefaultCalloc", expect = "8B 44 24 08 8B 4C 24 04",
       unverified = "rw5-core-2", route = "L3-only", hazards = "none", recs = "grove-walk",
       note = "CRT heap allocation (addresses differ per run)")]
pub fn memory_default_calloc(n: u32, size: u32) -> u32 {
    GPtr::<u8>::addr(crt_calloc(n, size)) as u32
}

/// `_rpClumpAtomicStreamWrite(atomic, info)` (0x74A880; info: stream, frame list (+4 frames, +8 count), +0xC
/// geometries, +0x10 geometry count, +0x14 status cleared on most failures): the atomic chunk (0x14; size
/// `RpGeometryStreamGetSize + 0x28 + plugins + 0xC` when the info lists no geometries, else `plugins + 0x28`), its
/// struct (1, 0x10): frame index, geometry index, the atomic's flags byte (+2), 0; the geometry chunk itself when no
/// geometries are listed; the plugin chunks. A frame not in a non-empty frame list or a geometry not in the list
/// fails. Returns the atomic, or NULL.
#[hook(addr = 0x74A880, conv = cdecl, name = "_rpClumpAtomicStreamWrite", expect = "83 EC 10 53 55 8B 5C 24 1C",
       peek = 0x10, route = "split", hazards = "uninit-locals",
       note = "stream write (file effects); with an empty frame / geometry list the written index is stack residue")]
pub fn clump_atomic_stream_write(a: GPtr<u8>, info: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(a);
    let residue = |off: i32| sa_core::abi::peek_stack(0x74A880, off).unwrap_or(0);
    let fail = || {
        wr::<u32>(info, 0x14, 0);
        GPtr::NULL
    };
    let s = p8(rd::<u32>(info, 0));
    let tk = atomic_registry();
    let size = if rd::<u32>(info, 0x10) == 0 {
        let g = geometry_stream_get_size(p8(rp_atomic.geometry().bits().read())).wrapping_add(0x28);
        plugin_get_size(tk, a).wrapping_add(g).wrapping_add(0xC)
    } else {
        plugin_get_size(tk, a).wrapping_add(0x28)
    };
    if write_chunk_header(s, 0x14, size, 0x36003, 0xFFFF).is_null() {
        return fail();
    }
    if write_chunk_header(s, 1, 0x10, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    let mut data = [residue(-0x10), residue(-0xC), u32::from(rp_atomic.object().object().flags().read()), 0];
    if rd::<u32>(info, 8) != 0
        && frame_list_find_frame_call(info.byte_add(4), p8(rp_atomic.object().object().parent().bits().read()), GPtr::from_raw(&mut data[0]).cast()) == 0
    {
        return fail();
    }
    let n = rd::<i32>(info, 0x10);
    if n != 0 {
        let list = p8(rd::<u32>(info, 0xC));
        let geo = rp_atomic.geometry().bits().read();
        match (0..n).find(|&i| rd::<u32>(list, i as isize * 4) == geo) {
            Some(i) => data[1] = i as u32,
            None => return fail(),
        }
    }
    if stream_write(s, GPtr::from_raw(data.as_mut_ptr()).cast(), 0x10).is_null() {
        return fail();
    }
    if rd::<u32>(info, 0x10) == 0 && geometry_stream_write_call(p8(rp_atomic.geometry().bits().read()), s).is_null() {
        return fail();
    }
    if plugin_write_data_chunks(tk, s, a).is_null() {
        return fail();
    }
    a
}

/// `RpGeometryStreamWrite(geometry, stream)` (0x74CED0): the geometry chunk (0xF; size struct + material list +
/// plugins, each + 0xC), its struct (1, `_rpGeometryStructGetSize`): `flags | (texCoordSets & 0xFF) << 16`,
/// triangle, vertex and morph target counts; unless native (flag 0x1000000) or vertex-less: the prelit colours
/// (flag 8), each texture coordinate set (`RwStreamWriteReal`, 8 bytes per vertex), the triangles as two dwords
/// `w0 << 16 | w1`, `w2 << 16 | w3`; per morph target its bounding sphere and has-vertices / has-normals flags (0
/// when native), then those arrays (12 bytes per vertex); the material list; the plugin chunks. Returns the
/// geometry, or NULL.
#[hook(addr = 0x74CED0, conv = cdecl, name = "RpGeometryStreamWrite", expect = "83 EC 30 53 55 56 8B 74 24 40",
       route = "split", hazards = "none",
       note = "stream write (file effects); keeps the texture coordinate byte count in its own geometry argument slot")]
pub fn geometry_stream_write(g: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(g);
    let st = geometry_struct_get_size(g).wrapping_add(0xC);
    let ml = material_list_stream_get_size(g.byte_add(0x20)).wrapping_add(0xC).wrapping_add(st);
    let size = plugin_get_size(p8(GEOMETRY_REGISTRY), g).wrapping_add(0xC).wrapping_add(ml);
    if write_chunk_header(s, 0xF, size, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    if write_chunk_header(s, 1, geometry_struct_get_size(g), 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    let mut head = [
        ((rp_geometry.num_tex_coord_sets().read() as u32 & 0xFF) << 16) | rp_geometry.flags().read(),
        rp_geometry.num_triangles().read() as u32,
        rp_geometry.num_vertices().read() as u32,
        rp_geometry.num_morph_targets().read() as u32,
    ];
    if stream_write(s, GPtr::from_raw(head.as_mut_ptr()).cast(), 0x10).is_null() {
        return GPtr::NULL;
    }
    let flags = rp_geometry.flags().read();
    if flags & 0x0100_0000 == 0 && rp_geometry.num_vertices().read() as u32 != 0 {
        if flags & 8 != 0 && stream_write(s, p8(rp_geometry.pre_lit_lum().bits().read()), (rp_geometry.num_vertices().read() as u32).wrapping_mul(4)).is_null() {
            return GPtr::NULL;
        }
        if rp_geometry.num_tex_coord_sets().read() > 0 {
            let bytes = (rp_geometry.num_vertices().read() as u32) << 3;
            let mut i = 0;
            while i < rp_geometry.num_tex_coord_sets().read() {
                if stream_write_real(s, rp_geometry.tex_coords().at(i as usize).read(), bytes).is_null() {
                    return GPtr::NULL;
                }
                i += 1;
            }
        }
        let mut left = rp_geometry.num_triangles().read() as u32;
        let mut tri = p8(rp_geometry.triangles().bits().read());
        while left != 0 {
            let w = |o: isize| u32::from(rd::<u16>(tri, o));
            let mut v = [w(0) << 16 | w(2), w(4) << 16 | w(6)];
            left -= 1;
            tri = tri.byte_add(8);
            if stream_write(s, GPtr::from_raw(v.as_mut_ptr()).cast(), 8).is_null() {
                return GPtr::NULL;
            }
        }
    }
    let mut i = 0;
    while i < rp_geometry.num_morph_targets().read() {
        let morph_target = |i: i32| rp_geometry.morph_target().get().offset(i as isize);
        let mt = morph_target(i);
        let (verts, normals) = if rp_geometry.flags().read() & 0x0100_0000 != 0 {
            (0, 0)
        } else {
            (u32::from(mt.verts().is_some()), u32::from(mt.normals().is_some()))
        };
        let sphere = mt.bounding_sphere();
        let center = sphere.center();
        let mut m = [
            center.x().bits().read(),
            center.y().bits().read(),
            center.z().bits().read(),
            sphere.radius().bits().read(),
            verts,
            normals,
        ];
        if stream_write(s, GPtr::from_raw(m.as_mut_ptr()).cast(), 0x18).is_null() {
            return GPtr::NULL;
        }
        for (has, is_normals) in [(verts, false), (normals, true)] {
            if has != 0 {
                let mt = morph_target(i);
                let arr = if is_normals { mt.normals() } else { mt.verts() };
                let arr = p8(arr.bits().read());
                if stream_write_real(s, arr, (rp_geometry.num_vertices().read() as u32).wrapping_mul(12)).is_null() {
                    return GPtr::NULL;
                }
            }
        }
        i += 1;
    }
    if material_list_stream_write_call(rp_geometry.material_list().ptr(), s).is_null() {
        return GPtr::NULL;
    }
    if plugin_write_data_chunks(p8(GEOMETRY_REGISTRY), s, g).is_null() { GPtr::NULL } else { g }
}

/// The index of the last earlier entry of a material list holding the same material as entry `i`, or -1.
fn material_list_first_use(l: GPtr<u8>, i: i32) -> i32 {
    let rp_material_list = RpMaterialList::from(l);
    let mats = p8(rp_material_list.materials().bits().read());
    let m = rd::<u32>(mats, i as isize * 4);
    (0..i).rev().find(|&j| rd::<u32>(mats, j as isize * 4) == m).unwrap_or(-1)
}

/// `_rpMaterialListStreamWrite(list, stream)` (0x74E4B0): the material list chunk (8; size `4 * count + 0x10` plus
/// `RpMaterialStreamGetSize + 0xC` per first use of a material), its struct (1, `4 * count + 4`): the count, per
/// entry the index of an earlier entry with the same material (or -1); then each material at its first use.
/// Returns the list, or NULL.
#[hook(addr = 0x74E4B0, conv = cdecl, name = "_rpMaterialListStreamWrite", expect = "53 8B 5C 24 08 55 56",
       route = "split", hazards = "none",
       note = "stream write (file effects); keeps each written index in its own list argument slot")]
pub fn material_list_stream_write(l: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let rp_material_list = RpMaterialList::from(l);
    let mat = |i: i32| p8(rd::<u32>(p8(rp_material_list.materials().bits().read()), i as isize * 4));
    let mut size = (rp_material_list.num_materials().read() as u32).wrapping_mul(4).wrapping_add(0x10);
    let mut i = 0;
    while i < rp_material_list.num_materials().read() {
        if material_list_first_use(l, i) < 0 {
            size = size.wrapping_add(material_stream_get_size(mat(i))).wrapping_add(0xC);
        }
        i += 1;
    }
    if write_chunk_header(s, 8, size, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    if write_chunk_header(s, 1, (rp_material_list.num_materials().read() as u32).wrapping_mul(4).wrapping_add(4), 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    if stream_write_int32(s, rp_material_list.num_materials().ptr(), 4).is_null() {
        return GPtr::NULL;
    }
    let mut i = 0;
    while i < rp_material_list.num_materials().read() {
        let mut index = material_list_first_use(l, i);
        if stream_write_int32(s, GPtr::from_raw(&mut index).cast(), 4).is_null() {
            return GPtr::NULL;
        }
        i += 1;
    }
    let mut i = 0;
    while i < rp_material_list.num_materials().read() {
        if material_list_first_use(l, i) < 0 && material_stream_write_call(mat(i), s).is_null() {
            return GPtr::NULL;
        }
        i += 1;
    }
    l
}

/// `RpMaterialStreamWrite(material, stream)` (0x74E050): the material chunk (7; size `RwTextureStreamGetSize +
/// 0x34` with a texture, else 0x28, plus plugins + 0xC), its struct (1, 0x1C): flags 0, colour, an unused word,
/// textured, ambient, specular, diffuse; the texture; the plugin chunks. Returns the material, or NULL.
#[hook(addr = 0x74E050, conv = cdecl, name = "RpMaterialStreamWrite", expect = "83 EC 1C 56 8B 74 24 24",
       peek = 0x14, route = "split", hazards = "uninit-locals",
       note = "stream write (file effects); the struct's unused word is stack residue")]
pub fn material_stream_write(m: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> {
    let rp_material = RpMaterial::from(m);
    let tex = p8(rp_material.texture().bits().read());
    let base = if tex.is_null() { 0x28 } else { texture_stream_get_size(tex).wrapping_add(0x34) };
    let size = plugin_get_size(p8(MATERIAL_REGISTRY), m).wrapping_add(base).wrapping_add(0xC);
    if write_chunk_header(s, 7, size, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    if write_chunk_header(s, 1, 0x1C, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    let unused = sa_core::abi::peek_stack(0x74E050, -0x14).unwrap_or(0);
    let textured = u32::from(rp_material.texture().is_some());
    let mut d = [0, rd::<u32>(m, 4), unused, textured, rp_material.surface_props().ambient().bits().read(), rp_material.surface_props().specular().bits().read(), rp_material.surface_props().diffuse().bits().read()];
    if stream_write(s, GPtr::from_raw(d.as_mut_ptr()).cast(), 0x1C).is_null() {
        return GPtr::NULL;
    }
    let tex = p8(rp_material.texture().bits().read());
    if !tex.is_null() && texture_stream_write(tex, s).is_null() {
        return GPtr::NULL;
    }
    if plugin_write_data_chunks(p8(MATERIAL_REGISTRY), s, m).is_null() { GPtr::NULL } else { m }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RGBA_TO_PIXEL,
    HOOK_TEX_DICTIONARY_STREAM_WRITE,
    HOOK_CAMERA_STREAM_WRITE,
    HOOK_TEX_DICTIONARY_TEXTURE_WRITE_CB,
    HOOK_CLUMP_ATOMIC_STREAM_WRITE,
    HOOK_GEOMETRY_STREAM_WRITE,
    HOOK_MATERIAL_LIST_STREAM_WRITE,
    HOOK_MATERIAL_STREAM_WRITE,
    HOOK_STREAM_WRITE_VERSIONED_CHUNK_HEADER,
    HOOK_ATOMIC_STREAM_GET_SIZE,
    HOOK_ATOMIC_STREAM_WRITE,
    HOOK_CLUMP_GEOMETRY_LIST_DESTROY,
    HOOK_CLUMP_LIGHT_STREAM_GET_SIZE_CB,
    HOOK_CLUMP_CAMERA_STREAM_GET_SIZE_CB,
    HOOK_CLUMP_ATOMIC_STREAM_GET_SIZE_CB,
    HOOK_ATOMIC_STREAM_READ,
    HOOK_CLUMP_CHUNK_INFO_READ,
    HOOK_GEOMETRY_STREAM_GET_SIZE_PORT,
    HOOK_RIGHT_TO_RENDER_ATOMIC_STREAM_WRITE,
    HOOK_RIGHT_TO_RENDER_MATERIAL_STREAM_WRITE,
    HOOK_MATERIAL_LIST_ALLOC,
    HOOK_MATERIAL_LIST_STREAM_GET_SIZE_PORT,
    HOOK_TEX_DICTIONARY_STREAM_GET_SIZE,
    HOOK_TEX_DICTIONARY_TEXTURE_GET_SIZE_CB,
    HOOK_FRAME_LIST_FLATTEN_RECURSE,
    HOOK_FRAME_LIST_FIND_FRAME,
    HOOK_FRAME_LIST_STREAM_GET_SIZE,
    HOOK_STRING_COMPARE_NO_CASE,
    HOOK_STRING_TO_UPPER,
    HOOK_STRING_TO_LOWER,
    HOOK_STRING_FIND_CHAR,
    HOOK_STRING_FIND_CHAR_REVERSE,
    HOOK_STRING_DESTROY,
    HOOK_MATFX_ENGINE_CLOSE,
    HOOK_MATFX_MATERIAL_DTOR,
    HOOK_MATFX_ATOMIC_STREAM_WRITE,
    HOOK_MATFX_ATOMIC_STREAM_READ,
    HOOK_MATFX_ATOMIC_STREAM_GET_SIZE,
    HOOK_MATFX_SECTOR_STREAM_WRITE,
    HOOK_MATFX_SECTOR_STREAM_READ,
    HOOK_MATFX_SECTOR_STREAM_GET_SIZE,
    HOOK_WORLD_FOR_ALL_CLUMPS,
    HOOK_WORLD_FOR_ALL_MATERIALS,
    HOOK_WORLD_FOR_ALL_WORLD_SECTORS,
    HOOK_ATOMIC_FOR_ALL_WORLD_SECTORS,
    HOOK_LIGHT_SET_CONE_ANGLE,
    HOOK_MESH_HEADER_DESTROY,
    HOOK_MESH_SIZE,
    HOOK_CAMERA_MODULE_CLOSE,
    HOOK_MATRIX_MODULE_CLOSE,
    HOOK_IMMEDIATE_MODULE_CLOSE,
    HOOK_CAMERA_CLEAR,
    HOOK_ENGINE_GET_TEXTURE_MEMORY_SIZE,
    HOOK_ENGINE_GET_MAX_TEXTURE_SIZE,
    HOOK_ENGINE_SET_FOCUS,
    HOOK_MEMORY_DEFAULT_MALLOC,
    HOOK_MEMORY_DEFAULT_REALLOC,
    HOOK_MEMORY_DEFAULT_CALLOC,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = &[];
