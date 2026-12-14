//! MATERIALMODULE (RpWorld): `RpMaterial` and `RpMaterialList` (PORT-RW-1). Ported from the 1.0 US
//! bytes; `docs/re/specs/RW/RpMaterial.md` is the reading aid.
//!
//! `RpMaterial` (0x1C + plugins, registry 0x8D62A4): +0 texture, +4 RwRGBA color, +8 pipeline, +0xC
//! surfaceProps {ambient, specular, diffuse}, +0x18 i16 refCount. `RpMaterialList`: +0 materials, +4
//! numMaterials, +8 space. Module `G + [0xC92514]` +0 = material freelist. RpWorld errors are
//! `RwErrorSet({2, _rwerror(..)})`.
//!
//! `RpMaterialCreate` and its inlined copies build the white colour in a stack dword; the inlined copy
//! in `RpMaterialStreamRead` uses its own `stream` argument slot for it (not reproduced).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use sa_core::view::{Array, Field, View};
use sa_core::views::{RpMaterial, RpMaterialList, RwSurfaceProperties, RwTexture};

use crate::common::{
    RwError, module, p8, rw_error_set, rw_error1, rw_error2, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free,
    rw_realloc,
};
use crate::stream::rw_free_list_create_and_preallocate;
use crate::views::RpMaterialChunkInfo;

sa_core::globals! {
    list MATERIAL_GLOBALS;
    /// The material module's offset in `RwGlobals` (its first word is the material freelist)
    static MATERIAL_MODULE_OFFSET @ 0xC92514: u32 = 0;
    /// The material module's open-instance count
    static MATERIAL_INSTANCES @ 0xC92518: u32 = 0;
    /// The material freelist's in-place `RwFreeList`
    static MATERIAL_FREELIST_SPACE @ 0xC924EC: [u32; 9] = [0; 9];
    /// The material `RwPluginRegistry`
    static MATERIAL_REGISTRY @ 0x8D62A4: [u32; 6] = [0x1C, 0x1C, 0, 0, 0, 0];
    /// A new material's surface properties (ambient, specular, diffuse 1.0)
    static DEFAULT_SURFACE_PROPERTIES @ 0x8D62BC: [u32; 3] = [0x3F80_0000; 3];
    /// Material freelist entries per block, blocks preallocated
    static MATERIAL_FL_PER_BLOCK @ 0x8D62C8: u32 = 0x100;
    static MATERIAL_FL_PREALLOC @ 0x8D62CC: u32 = 1;
    /// The rights plugin id and extra data of the material being read
    static RIGHTS_PLUGIN_ID @ 0xC92510: u32 = 0;
    static RIGHTS_EXTRA_DATA @ 0xC924E8: u32 = 0;
}

/// The material `RwPluginRegistry`.
pub(crate) fn material_registry() -> GPtr<u8> {
    MATERIAL_REGISTRY.ptr().cast()
}

fn mat(m: GPtr<u8>) -> RpMaterial {
    RpMaterial::from(m)
}

/// A material's RwRGBA colour as one dword.
fn colour(m: GPtr<u8>) -> Field<u32> {
    Field::at(mat(m).color().ptr())
}

/// `refCount++` of a texture.
fn texture_add_ref(t: GPtr<u8>) {
    let count = RwTexture::from(t).ref_count();
    count.write(count.read().wrapping_add(1));
}

/// `refCount++` of a material.
fn material_add_ref(m: GPtr<u8>) {
    let count = mat(m).ref_count();
    count.write(count.read().wrapping_add(1));
}

/// Copies the bits of the surface properties `src` into `dst`.
fn copy_surface_properties(dst: RwSurfaceProperties, src: RwSurfaceProperties) {
    dst.ambient().bits().write(src.ambient().bits().read());
    dst.specular().bits().write(src.specular().bits().read());
    dst.diffuse().bits().write(src.diffuse().bits().read());
}

const E_RW_BADVERSION: u32 = 0x8000_0004;
const E_RW_NOMEM: u32 = 0x8000_0013;

use crate::bindings::free_list_destroy as rw_free_list_destroy;
use crate::bindings::plugin_add;
use crate::bindings::plugin_add_stream;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use crate::bindings::plugin_read_data_chunks;
use crate::bindings::read_int32 as rw_stream_read_int32_call;
use crate::bindings::registry_copy_object as plugin_copy_object;
use sa_core::bindings::rw_stream_find_chunk_call;
use crate::bindings::rw_texture_stream_read_call;
use crate::bindings::plugin_invoke_rights;
use crate::bindings::material_list_append_call;
use crate::bindings::rp_material_destroy as rp_material_destroy_call;
use crate::bindings::rw_texture_destroy as rw_texture_destroy_call;
use crate::bindings::stream_read as rw_stream_read_call;
orig! {
    /// `RpMaterialStreamRead(stream)` (0x74DD30)
    fn rp_material_stream_read_call(s: GPtr<u8>) -> GPtr<u8> = cdecl 0x74DD30 => rp_material_stream_read;
}

/// `RwErrorSet({2, _rwerror(code)})`.
fn error1_p2(code: u32) {
    let mut e = RwError {
        plugin_id: 2,
        error_code: 0,
    };
    e.error_code = rw_error1(code) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// `RwErrorSet({2, _rwerror(code, a)})`.
fn error2_p2(code: u32, a: u32) {
    let mut e = RwError {
        plugin_id: 2,
        error_code: 0,
    };
    e.error_code = rw_error2(code, a) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// The material freelist `G + [0xC92514]` +0.
/// The material freelist (the module's first word).
fn free_list_field() -> Field<u32> {
    Field::at(module(&MATERIAL_MODULE_OFFSET))
}

fn material_free_list() -> GPtr<u8> {
    p8(free_list_field().read())
}

/// `cb_MATERIALMODULE_RwEngine_Open(instance, offset, size)` (0x74D8E0): the material freelist (entry
/// size from the registry, hint 0x40007); NULL -> NULL, else counts the instance and returns it.
#[hook(addr = 0x74D8E0, conv = cdecl, name = "cb_MATERIALMODULE_RwEngine_Open", expect = "8B 44 24 08 8B 0D CC 62 8D 00")]
pub fn material_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    let prealloc = MATERIAL_FL_PREALLOC.get();
    let per_block = MATERIAL_FL_PER_BLOCK.get();
    MATERIAL_MODULE_OFFSET.set(offset);
    let size = MATERIAL_REGISTRY.place::<Array<Field<u32>, 6>>().at(0).read();
    let fl = rw_free_list_create_and_preallocate(
        size,
        per_block,
        4,
        prealloc,
        MATERIAL_FREELIST_SPACE.ptr().cast(),
        0x40007,
    );
    free_list_field().write(fl.addr() as u32);
    if free_list_field().read() == 0 {
        return GPtr::NULL;
    }
    MATERIAL_INSTANCES.set(MATERIAL_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_MATERIALMODULE_RwEngine_Close(instance, offset, size)` (0x74D950): destroys and clears the
/// freelist when set, decrements the open count, returns instance.
#[hook(addr = 0x74D950, conv = cdecl, name = "cb_MATERIALMODULE_RwEngine_Close", expect = "A1 24 7B C9 00")]
pub fn material_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    let fl = material_free_list();
    if !fl.is_null() {
        rw_free_list_destroy(fl);
        free_list_field().write(0);
    }
    MATERIAL_INSTANCES.set(MATERIAL_INSTANCES.get().wrapping_sub(1));
    instance
}

/// The inlined `RpMaterialCreate` body: refCount 1, white, no texture / pipeline, the default surface
/// properties (raw dwords), plugin init. NULL when the freelist is exhausted.
fn material_create() -> GPtr<u8> {
    let m = rw_memory_alloc(material_free_list(), 0x30007);
    if m.is_null() {
        return GPtr::NULL;
    }
    mat(m).ref_count().write(1);
    mat(m).texture().bits().write(0);
    colour(m).write(0xFFFF_FFFF);
    mat(m).pipeline().bits().write(0);
    copy_surface_properties(mat(m).surface_props(), RwSurfaceProperties::from(DEFAULT_SURFACE_PROPERTIES.ptr().cast::<u8>()));
    plugin_init_object(material_registry(), m);
    m
}

/// The inlined `RpMaterialDestroy` body.
fn material_destroy(m: GPtr<u8>) {
    let rc = mat(m).ref_count().read();
    if rc == 1 {
        plugin_deinit_object(material_registry(), m);
        let t = mat(m).texture().bits().read();
        if t != 0 {
            rw_texture_destroy_call(p8(t));
        }
        mat(m).texture().bits().write(0);
        rw_memory_free(material_free_list(), m);
    } else {
        mat(m).ref_count().write(rc.wrapping_sub(1));
    }
}

/// `RpMaterialCreate()` (0x74D990).
#[hook(addr = 0x74D990, conv = cdecl, name = "RpMaterialCreate", expect = "51 A1 24 7B C9 00")]
pub fn rp_material_create() -> GPtr<u8> {
    material_create()
}

/// `RpMaterialDestroy(material)` (0x74DA20): refCount == 1 (16-bit) -> plugin deinit, texture destroyed
/// and cleared, freed; otherwise refCount-- (also at 0 or below). Returns 1.
#[hook(addr = 0x74DA20, conv = cdecl, name = "RpMaterialDestroy", expect = "56 8B 74 24 08")]
pub fn rp_material_destroy(m: GPtr<u8>) -> u32 {
    material_destroy(m);
    1
}

/// `RpMaterialClone(material)` (0x74DA80): a new material taking a texture reference, color, pipeline,
/// surface properties and the plugin data of `src`. The original's `&src->surfaceProps == NULL` branch
/// (destroy the clone, NULL) is kept.
#[hook(addr = 0x74DA80, conv = cdecl, name = "RpMaterialClone", expect = "51 A1 24 7B C9 00")]
pub fn rp_material_clone(src: GPtr<u8>) -> GPtr<u8> {
    let m = material_create();
    if m.is_null() {
        return GPtr::NULL;
    }
    let t = mat(src).texture().bits().read();
    if t != 0 {
        texture_add_ref(p8(t));
        let old = mat(m).texture().bits().read();
        if old != 0 {
            rw_texture_destroy_call(p8(old));
        }
        mat(m).texture().bits().write(t);
    }
    colour(m).write(colour(src).read());
    mat(m).pipeline().bits().write(mat(src).pipeline().bits().read());
    if mat(src).surface_props().ptr().addr() as u32 == 0 {
        material_destroy(m);
        return GPtr::NULL;
    }
    copy_surface_properties(mat(m).surface_props(), mat(src).surface_props());
    plugin_copy_object(material_registry(), m, src);
    m
}

/// `RpMaterialSetTexture(material, texture)` (0x74DBC0): the new texture's refCount++ first, then the
/// old one destroyed. Returns material.
#[hook(addr = 0x74DBC0, conv = cdecl, name = "RpMaterialSetTexture", expect = "56 57 8B 7C 24 10")]
pub fn rp_material_set_texture(m: GPtr<u8>, t: GPtr<u8>) -> GPtr<u8> {
    if !t.is_null() {
        texture_add_ref(t);
    }
    let old = mat(m).texture().bits().read();
    if old != 0 {
        rw_texture_destroy_call(p8(old));
    }
    mat(m).texture().bits().write(t.addr() as u32);
    m
}

/// `RpMaterialRegisterPlugin(size, id, ctor, dtor, copy)` (0x74DBF0).
#[hook(addr = 0x74DBF0, conv = cdecl, name = "RpMaterialRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rp_material_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(material_registry(), size, id, ctor, dtor, copy)
}

/// `RpMaterialRegisterPluginStream(id, read, write, getSize)` (0x74DC20).
#[hook(addr = 0x74DC20, conv = cdecl, name = "RpMaterialRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rp_material_register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    plugin_add_stream(material_registry(), id, read, write, get_size)
}

/// The 0x2C-byte local frame of `RpMaterialStreamRead`, in the original's order, so the unclamped
/// struct-chunk read (`len` bytes into `s`) lands as in the original within the frame.
#[repr(C)]
struct MaterialReadFrame {
    version: u32,
    len: u32,
    /// the `RwError` of the version error
    err: [u32; 2],
    /// {flags, color, unused, textured, ambient, specular, diffuse}
    s: [u32; 7],
}

/// `RpMaterialStreamRead(stream)` (0x74DD30): the struct chunk (version in [0x34000, 0x36003], else
/// error {2, E_RW_BADVERSION}) read unclamped into a zeroed 0x1C-byte struct; a new material takes its
/// colour and surface properties. A textured material needs a texture chunk (missing -> destroyed,
/// NULL; bad version -> destroyed, error, NULL); a NULL `RwTextureStreamRead` is accepted. Then the
/// plugin data chunks (failure -> destroyed, NULL) and the rights callback when one was read.
/// Original bug kept: `len` > 0x1C overruns the struct (past the frame the original overwrites its
/// return address, the port its own stack).
#[hook(addr = 0x74DD30, conv = cdecl, name = "RpMaterialStreamRead", expect = "83 EC 2C 8D 44 24 00")]
pub fn rp_material_stream_read(stream: GPtr<u8>) -> GPtr<u8> {
    let mut f = MaterialReadFrame {
        version: 0,
        len: 0,
        err: [0; 2],
        s: [0; 7],
    };
    let ver_p = GPtr::from_raw(&mut f.version);
    let len_p = GPtr::from_raw(&mut f.len);
    let sp = GPtr::from_raw(&mut f.s).cast::<u8>();
    if rw_stream_find_chunk_call(stream, 1, len_p, ver_p) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = ver_p.read();
    if !(0x34000..=0x36003).contains(&v) {
        error1_p2(E_RW_BADVERSION);
        return GPtr::NULL;
    }
    for i in 0..7 {
        sp.cast::<u32>().wrapping_index(i).write(0);
    }
    if rw_stream_read_call(stream, sp, len_p.read()) != len_p.read() {
        return GPtr::NULL;
    }
    let m = material_create();
    if m.is_null() {
        return GPtr::NULL;
    }
    let chunk = RpMaterialChunkInfo::from(sp);
    colour(m).write(Field::<u32>::at(chunk.color().ptr()).read());
    copy_surface_properties(mat(m).surface_props(), chunk.surface_props());
    mat(m).texture().bits().write(0);
    if chunk.textured().read() != 0 {
        if rw_stream_find_chunk_call(stream, 6, GPtr::NULL, ver_p) as u32 == 0 {
            material_destroy(m);
            return GPtr::NULL;
        }
        let v = ver_p.read();
        if !(0x34000..=0x36003).contains(&v) {
            material_destroy(m);
            error1_p2(E_RW_BADVERSION);
            return GPtr::NULL;
        }
        let t = rw_texture_stream_read_call(stream);
        mat(m).texture().bits().write(t.addr() as u32);
    }
    RIGHTS_PLUGIN_ID.set(0);
    RIGHTS_EXTRA_DATA.set(0);
    if plugin_read_data_chunks(material_registry(), stream, m).is_null() {
        material_destroy(m);
        return GPtr::NULL;
    }
    let id = RIGHTS_PLUGIN_ID.get();
    if id != 0 {
        plugin_invoke_rights(material_registry(), id, m, RIGHTS_EXTRA_DATA.get());
    }
    m
}

/// `_rpMaterialListDeinitialize(list)` (0x74E150): destroys and clears every material (count read
/// once), frees the array; count and space 0. Returns list.
#[hook(addr = 0x74E150, conv = cdecl, name = "_rpMaterialListDeinitialize", expect = "55 8B 6C 24 08")]
pub fn material_list_deinitialize(l: GPtr<u8>) -> GPtr<u8> {
    let list = RpMaterialList::from(l);
    let mats = list.materials().read();
    if !mats.is_null() {
        let n = list.num_materials().read();
        let mut i = 0;
        while i < n {
            let slot = mats.cast::<u32>().wrapping_index(i);
            rp_material_destroy_call(p8(slot.read()));
            slot.write(0);
            i += 1;
        }
        rw_free(mats);
        list.materials().write(GPtr::NULL);
    }
    list.num_materials().write(0);
    list.space().write(0);
    l
}

/// `_rpMaterialListInitialize(list)` (0x74E1B0).
#[hook(addr = 0x74E1B0, conv = cdecl, name = "_rpMaterialListInitialize", expect = "8B 44 24 04 33 C9")]
pub fn material_list_initialize(l: GPtr<u8>) -> GPtr<u8> {
    let list = RpMaterialList::from(l);
    list.space().write(0);
    list.materials().write(GPtr::NULL);
    list.num_materials().write(0);
    l
}

/// `_rpMaterialListGetMaterial(list, index)` (0x74E2B0): no bounds check.
#[hook(addr = 0x74E2B0, conv = cdecl, name = "_rpMaterialListGetMaterial", expect = "8B 44 24 04 8B 54 24 08")]
pub fn material_list_get_material(l: GPtr<u8>, index: i32) -> GPtr<u8> {
    p8(RpMaterialList::from(l).materials().read().cast::<u32>().wrapping_index(index).read())
}

/// `_rpMaterialListAppendMaterial(list, material)` (0x74E350): grows by 20 entries when full
/// (`space*4 + 0x50` bytes, hint 0x1030008; failure -> error {2, E_RW_NOMEM(size)}, -1), stores the
/// material, refCount++ (16-bit), returns its index.
#[hook(addr = 0x74E350, conv = cdecl, name = "_rpMaterialListAppendMaterial", expect = "83 EC 08 56 8B 74 24 10")]
pub fn material_list_append_material(l: GPtr<u8>, m: GPtr<u8>) -> i32 {
    let list = RpMaterialList::from(l);
    let space = list.space().read();
    let num = list.num_materials().read();
    if space <= num {
        let size = (space as u32).wrapping_mul(4).wrapping_add(0x50);
        let old = list.materials().read();
        let p = if old.is_null() {
            rw_malloc(size, 0x0103_0008)
        } else {
            rw_realloc(old, size, 0x0103_0008)
        };
        if p.is_null() {
            error2_p2(E_RW_NOMEM, size);
            return -1;
        }
        let space = list.space().read();
        list.materials().write(p);
        list.space().write(space.wrapping_add(0x14));
    }
    let num = list.num_materials().read();
    list.materials().read()
        .cast::<u32>()
        .wrapping_index(num)
        .write(m.addr() as u32);
    material_add_ref(m);
    let num = list.num_materials().read().wrapping_add(1);
    list.num_materials().write(num);
    num.wrapping_sub(1)
}

/// `_rpMaterialListFindMaterialIndex(list, material)` (0x74E420): the highest index holding `material`,
/// else -1 (`numMaterials - 1` when the count is negative).
#[hook(addr = 0x74E420, conv = cdecl, name = "_rpMaterialListFindMaterialIndex", expect = "8B 4C 24 04 56")]
pub fn material_list_find_material_index(l: GPtr<u8>, m: GPtr<u8>) -> i32 {
    let list = RpMaterialList::from(l);
    let mut i = list.num_materials().read();
    if i > 0 {
        let mats = list.materials().read().cast::<u32>();
        loop {
            i -= 1;
            if mats.wrapping_index(i).read() == m.addr() as u32 {
                return i;
            }
            if i <= 0 {
                break;
            }
        }
    }
    i.wrapping_sub(1)
}

/// Cleanup "C" of `_rpMaterialListStreamRead`: destroys every listed material (count read once) and
/// frees the array when there is one; count and space 0.
fn list_cleanup(l: GPtr<u8>) {
    let list = RpMaterialList::from(l);
    let mats = list.materials().read();
    if !mats.is_null() {
        let n = list.num_materials().read();
        let mut i = 0;
        while i < n {
            let slot = mats.cast::<u32>().wrapping_index(i);
            rp_material_destroy_call(p8(slot.read()));
            slot.write(0);
            i += 1;
        }
        rw_free(mats);
        list.materials().write(GPtr::NULL);
    }
    list.num_materials().write(0);
    list.space().write(0);
}

/// `_rpMaterialListStreamRead(stream, list)` (0x74E600): the struct chunk (version checked, error
/// {2, E_RW_BADVERSION}) gives the count `n` and `n` indices (array allocated with hint 0x10501, NOT
/// checked). Index >= 0 shares an earlier material (refCount++, unchecked index); otherwise a material
/// chunk is read. Each material is appended and its extra reference dropped. Any failure frees the
/// index array, destroys the list and returns NULL.
#[hook(addr = 0x74E600, conv = cdecl, name = "_rpMaterialListStreamRead", expect = "83 EC 14 8D 44 24 04")]
pub fn material_list_stream_read(stream: GPtr<u8>, l: GPtr<u8>) -> GPtr<u8> {
    let (mut n, mut ver, mut len) = (0i32, 0u32, 0u32);
    let (np, vp, lp) = (
        GPtr::from_raw(&mut n),
        GPtr::from_raw(&mut ver),
        GPtr::from_raw(&mut len),
    );
    if rw_stream_find_chunk_call(stream, 1, lp, vp) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = vp.read();
    if !(0x34000..=0x36003).contains(&v) {
        error1_p2(E_RW_BADVERSION);
        return GPtr::NULL;
    }
    if rw_stream_read_int32_call(stream, np.cast(), 4).is_null() {
        return GPtr::NULL;
    }
    let list = RpMaterialList::from(l);
    list.space().write(0);
    list.materials().write(GPtr::NULL);
    list.num_materials().write(0);
    let count = np.read();
    if count == 0 {
        return l;
    }
    if count > 0 {
        let size = (count as u32).wrapping_mul(4);
        let p = rw_malloc(size, 0x0103_0008);
        if p.is_null() {
            error2_p2(E_RW_NOMEM, size);
            list_cleanup(l);
            return GPtr::NULL;
        }
        list.materials().write(p);
        list.space().write(count);
    }
    let idx = rw_malloc((np.read() as u32).wrapping_mul(4), 0x10501);
    if rw_stream_read_int32_call(stream, idx, (np.read() as u32).wrapping_mul(4)).is_null() {
        rw_free(idx);
        list_cleanup(l);
        return GPtr::NULL;
    }
    let mut i: i32 = 0;
    if np.read() > 0 {
        loop {
            let k = idx.cast::<i32>().wrapping_index(i).read();
            let m = if k >= 0 {
                let m = p8(list.materials().read().cast::<u32>().wrapping_index(k).read());
                material_add_ref(m);
                m
            } else {
                if rw_stream_find_chunk_call(stream, 7, GPtr::NULL, vp) as u32 == 0 {
                    rw_free(idx);
                    list_cleanup(l);
                    return GPtr::NULL;
                }
                let v = vp.read();
                if !(0x34000..=0x36003).contains(&v) {
                    error1_p2(E_RW_BADVERSION);
                    rw_free(idx);
                    list_cleanup(l);
                    return GPtr::NULL;
                }
                let m = rp_material_stream_read_call(stream);
                if m.is_null() {
                    rw_free(idx);
                    list_cleanup(l);
                    return GPtr::NULL;
                }
                m
            };
            material_list_append_call(l, m);
            rp_material_destroy_call(m);
            i += 1;
            if i >= np.read() {
                break;
            }
        }
    }
    rw_free(idx);
    l
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_MATERIAL_MODULE_OPEN,
    HOOK_MATERIAL_MODULE_CLOSE,
    HOOK_RP_MATERIAL_CREATE,
    HOOK_RP_MATERIAL_DESTROY,
    HOOK_RP_MATERIAL_CLONE,
    HOOK_RP_MATERIAL_SET_TEXTURE,
    HOOK_RP_MATERIAL_REGISTER_PLUGIN,
    HOOK_RP_MATERIAL_REGISTER_PLUGIN_STREAM,
    HOOK_RP_MATERIAL_STREAM_READ,
    HOOK_MATERIAL_LIST_DEINITIALIZE,
    HOOK_MATERIAL_LIST_INITIALIZE,
    HOOK_MATERIAL_LIST_GET_MATERIAL,
    HOOK_MATERIAL_LIST_APPEND_MATERIAL,
    HOOK_MATERIAL_LIST_FIND_MATERIAL_INDEX,
    HOOK_MATERIAL_LIST_STREAM_READ,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = MATERIAL_GLOBALS;
