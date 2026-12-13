//! PORT-RW-1 module `clump`: `RpClump` and CLUMPMODULE (see docs/arch/rw-port.md). Ported from the 1.0 US
//! bytes; `docs/re/specs/RW/RpClump.md` as a reading aid.
//!
//! Lights and cameras are in a clump through their CLUMP extension (`RpClumpObjectExt`), atomics through
//! their own `inClumpLink`.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, Global, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RpAtomic, RpClump, RwFrame, RwLinkList, RwLlLink};
use sa_core::{hook, orig};

use crate::atomic::{WORLD_BOUND_DIRTY, atomic_registry, destroy_body as atomic_destroy_body};
use crate::common::{
    RwError, plugin_data, rw_error_set, rw_error1, rw_globals, rw_memory_alloc, rw_memory_free,
};
use crate::views::{RpClumpGlobals, RpClumpObjectExt, RwPluginRegistry};

/// `_rpClumpDefaultCallBack`.
const DEFAULT_CALLBACK: u32 = 0x74A260;
/// `RwObject` type of a clump (rpCLUMP).
const RP_CLUMP: u8 = 2;
/// `RpAtomic` flags: rpATOMICRENDER.
const ATOMIC_RENDER: u8 = 0x04;
/// Where an atomic's `inClumpLink` sits in it.
const ATOMIC_CLUMP_LINK: isize = 0x40;
/// Where a CLUMP extension's `inClumpLink` sits in it.
const EXT_CLUMP_LINK: isize = 4;

sa_core::globals! {
    list CLUMP_GLOBALS;
    /// The atomic freelist's in-place `RwFreeList`
    pub static ATOMIC_FREELIST_SPACE @ 0xC92484: [u32; 9] = [0; 9];
    /// CLUMPMODULE offset in `RwGlobals`
    pub static CLUMP_MODULE_OFFSET @ 0xC924AC: u32 = 0;
    /// CLUMPMODULE open-instance counter
    pub static CLUMP_OPEN_COUNT @ 0xC924B0: i32 = 0;
    /// The clump freelist's in-place `RwFreeList`
    pub static CLUMP_FREELIST_SPACE @ 0xC924B4: [u32; 9] = [0; 9];
    /// Offset of the CLUMP extension in `RwCamera`
    pub static CAMERA_EXT_OFFSET @ 0xC924D8: i32 = 0;
    /// Offset of the CLUMP extension in `RpLight`
    pub static LIGHT_EXT_OFFSET @ 0xC924DC: i32 = 0;
    /// Clump `RwPluginRegistry`
    pub static CLUMP_REGISTRY @ 0x8D6264: [u32; 6] = [0x2C, 0x2C, 0, 0, 0, 0];
    /// Atomic freelist entries per block, blocks preallocated; clump freelist the same
    pub static FREELIST_PARAMS @ 0x8D627C: [i32; 4] = [0x80, 1, 0x80, 1];
}

pub use crate::bindings::free_list_destroy;
pub use crate::bindings::object_release_frame;
pub use crate::bindings::plugin_add as registry_add_plugin;
pub use crate::bindings::plugin_add_stream as registry_add_plugin_stream;
pub use crate::bindings::plugin_deinit_object as registry_deinit_object;
pub use crate::bindings::plugin_init_object as registry_init_object;
pub use crate::bindings::registry_add_always_cb;
pub use crate::bindings::registry_copy_object;
pub use crate::bindings::registry_get_plugin_offset;
pub use crate::bindings::resources_free_res_entry;
pub use sa_core::bindings::light_destroy;
pub use sa_core::bindings::rw_camera_destroy as camera_destroy;
pub use crate::bindings::camera_register_plugin;
pub use crate::bindings::clump_for_all_cameras as for_all_cameras_call;
pub use crate::bindings::frame_destroy_hierarchy;
pub use crate::bindings::free_list_create_prealloc as free_list_create_and_preallocate_space;
pub use crate::bindings::light_register_plugin;
pub use crate::bindings::frame_clone_and_link_clones;
pub use crate::bindings::frame_get_ltm;
pub use crate::bindings::object_has_frame_set_frame as object_set_frame;
pub use crate::bindings::rp_atomic_clone as atomic_clone;
pub use crate::bindings::rp_atomic_destroy as atomic_destroy;
pub use crate::bindings::rp_atomic_set_geometry as atomic_set_geometry;
pub use crate::bindings::rp_clump_add_atomic as add_atomic_call;
pub use crate::bindings::rp_clump_create as create_call;
orig! {
    /// `atomic->renderCallBack(atomic)` (the frame pushed for `RwFrameGetLTM` is still on the stack as a
    /// second argument)
    pub fn call_render_cb(f: u32, a: GPtr<u8>, frame: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// `cb(object, data)` of the ForAll* iterators
    pub fn call_obj_cb(f: u32, obj: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
    /// `_rwFramePurgeClone` (0x7F01A0)
    pub fn frame_purge_clone(f: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F01A0 => crate::frame::purge_clone;
    /// `RpClumpRemoveLight` (0x74A520)
    pub fn remove_light_call(c: GPtr<u8>, l: GPtr<u8>) -> GPtr<u8> = cdecl 0x74A520 => remove_light;
    /// `_rpClumpRemoveAndDestroyLight` (0x74A1C0)
    pub fn remove_and_destroy_light_call(l: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl 0x74A1C0 => remove_and_destroy_light;
}

/// The clump registry (`0x8D6264`).
pub fn clump_registry() -> GPtr<u8> {
    CLUMP_REGISTRY.ptr().cast()
}

/// CLUMPMODULE's data, `G` and the offset read again on every call.
pub(crate) fn module_data() -> RpClumpGlobals {
    RpClumpGlobals::from(rw_globals().ptr().byte_add(CLUMP_MODULE_OFFSET.get() as i32 as isize))
}

/// The clump freelist, as the original reloads it.
fn clump_free_list() -> Field<GPtr<u8>> {
    Field::at(module_data().clump_free_list().ptr())
}

/// The atomic freelist's word.
fn atomic_free_list() -> Field<GPtr<u8>> {
    Field::at(module_data().atomic_free_list().ptr())
}

/// The CLUMP extension of a light or camera at the extension offset `off`.
fn ext(obj: GPtr<u8>, off: &Global<i32>) -> RpClumpObjectExt {
    RpClumpObjectExt::from(plugin_data(obj, off))
}

/// The atomic that holds `link` as its `inClumpLink`.
fn atomic_of_link(link: RwLlLink) -> RpAtomic {
    RpAtomic::from(link.ptr().byte_add(-ATOMIC_CLUMP_LINK))
}

/// The light or camera that holds `link` as its CLUMP extension's `inClumpLink` (extension offset `off`).
fn object_of_link(link: RwLlLink, off: i32) -> GPtr<u8> {
    link.ptr().byte_add(-(off as isize) - EXT_CLUMP_LINK)
}

/// The first link of a list.
fn first(list: RwLinkList) -> RwLlLink {
    list.link().next().get()
}

/// Unlink an extension's `inClumpLink` and zero the extension (prev, next, clump).
fn unlink_ext(ext: RpClumpObjectExt) {
    let link = ext.in_clump_link();
    link.prev().get().next().set_raw(link.next().get().ptr());
    link.next().get().prev().set_raw(link.prev().get().ptr());
    zero_ext(ext);
}

/// `cb_CLUMPMODULE_RwEngine_Open` (0x749760): the atomic and clump freelists in their static space; a
/// clump freelist failure destroys the atomic one.
#[hook(addr = 0x749760, conv = cdecl, name = "cb_CLUMPMODULE_RwEngine_Open", expect = "8B 44 24 08 8B 0D 80 62 8D 00")]
pub fn module_open(instance: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    let p = FREELIST_PARAMS.get();
    CLUMP_MODULE_OFFSET.set(offset as u32);
    let afl = free_list_create_and_preallocate_space(
        RwPluginRegistry::from(atomic_registry()).size_of_struct().read() as u32,
        (p[0]) as u32,
        4,
        (p[1]) as u32,
        ATOMIC_FREELIST_SPACE.ptr().cast(),
        0x40010,
    );
    atomic_free_list().write(afl);
    if !module_data().atomic_free_list().is_some() {
        return GPtr::NULL;
    }
    let p = FREELIST_PARAMS.get();
    let cfl = free_list_create_and_preallocate_space(
        RwPluginRegistry::from(clump_registry()).size_of_struct().read() as u32,
        (p[2]) as u32,
        4,
        (p[3]) as u32,
        CLUMP_FREELIST_SPACE.ptr().cast(),
        0x40014,
    );
    clump_free_list().write(cfl);
    if module_data().clump_free_list().is_some() {
        CLUMP_OPEN_COUNT.set(CLUMP_OPEN_COUNT.get().wrapping_add(1));
        return instance;
    }
    free_list_destroy(atomic_free_list().read());
    module_data().atomic_free_list().clear();
    GPtr::NULL
}

/// `_rpClumpRegisterExtensions` (0x749830): the CLUMP extensions of cameras and lights.
#[hook(addr = 0x749830, conv = cdecl, name = "_rpClumpRegisterExtensions", expect = "6A 00 68 A0 98 74 00")]
pub fn register_extensions() -> u32 {
    let c = camera_register_plugin(0xC, 0x10, 0x749880, 0x7498A0, 0);
    CAMERA_EXT_OFFSET.set(c);
    if c < 0 {
        return 0;
    }
    let l = light_register_plugin(0xC, 0x10, 0x7498B0, 0x7498D0, 0);
    LIGHT_EXT_OFFSET.set(l);
    (l >= 0) as u32
}

fn zero_ext(ext: RpClumpObjectExt) {
    ext.in_clump_link().prev().clear();
    ext.in_clump_link().next().clear();
    ext.clump().clear();
}

/// `cb_CLUMP_RwCamera_Ctor` (0x749880): zeroes the extension at the global offset; returns camera.
#[hook(addr = 0x749880, conv = cdecl, name = "cb_CLUMP_RwCamera_Ctor", expect = "8B 44 24 04 8B 0D D8 24 C9 00")]
pub fn camera_ctor(cam: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    zero_ext(ext(cam, &CAMERA_EXT_OFFSET));
    cam
}

/// `cb_CLUMP_RwCamera_Dtor` (0x7498A0): returns camera.
#[hook(addr = 0x7498A0, conv = cdecl, name = "cb_CLUMP_RwCamera_Dtor", expect = "8B 44 24 04 C3")]
pub fn camera_dtor(cam: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    cam
}

/// `cb_CLUMP_RpLight_Ctor` (0x7498B0).
#[hook(addr = 0x7498B0, conv = cdecl, name = "cb_CLUMP_RpLight_Ctor", expect = "8B 44 24 04 8B 0D DC 24 C9 00")]
pub fn light_ctor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    zero_ext(ext(light, &LIGHT_EXT_OFFSET));
    light
}

/// `cb_CLUMP_RpLight_Dtor` (0x7498D0): returns light.
#[hook(addr = 0x7498D0, conv = cdecl, name = "cb_CLUMP_RpLight_Dtor", expect = "8B 44 24 04 C3")]
pub fn light_dtor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    light
}

/// `RpClumpGetNumAtomics` (0x7498E0): counts links; stops after counting a link whose atomic is NULL.
#[hook(addr = 0x7498E0, conv = cdecl, name = "RpClumpGetNumAtomics", expect = "8B 4C 24 04 33 C0")]
pub fn get_num_atomics(c: GPtr<u8>) -> i32 {
    let list = RpClump::from(c).atomic_list();
    let head = list.link();
    let mut n: i32 = 0;
    let mut l = first(list);
    while head != l {
        n += 1;
        if atomic_of_link(l).is_null() {
            break;
        }
        l = l.next().get();
    }
    n
}

/// Shared body of `RpClumpGetNumLights` / `GetNumCameras` (the offset read once).
fn count_ext_list(list: RwLinkList, off: i32) -> i32 {
    let head = list.link();
    let mut n: i32 = 0;
    let mut l = first(list);
    while head != l {
        n += 1;
        if object_of_link(l, off).is_null() {
            break;
        }
        l = l.next().get();
    }
    n
}

/// `RpClumpGetNumLights` (0x749910).
#[hook(addr = 0x749910, conv = cdecl, name = "RpClumpGetNumLights", expect = "8B 4C 24 04 33 C0")]
pub fn get_num_lights(c: GPtr<u8>) -> i32 {
    let list = RpClump::from(c).light_list();
    if list.link() == first(list) {
        return 0;
    }
    count_ext_list(list, LIGHT_EXT_OFFSET.get())
}

/// `RpClumpGetNumCameras` (0x749940).
#[hook(addr = 0x749940, conv = cdecl, name = "RpClumpGetNumCameras", expect = "8B 4C 24 04 33 C0")]
pub fn get_num_cameras(c: GPtr<u8>) -> i32 {
    let list = RpClump::from(c).camera_list();
    if list.link() == first(list) {
        return 0;
    }
    count_ext_list(list, CAMERA_EXT_OFFSET.get())
}

/// `RpClumpRender` (0x749B20): renders every atomic with rpATOMICRENDER (LTM synced first); NULL if any
/// callback returned NULL, all atomics rendered anyway; next link read after the callback.
#[hook(addr = 0x749B20, conv = cdecl, name = "RpClumpRender", expect = "8B 44 24 04 53")]
pub fn render(c: GPtr<u8>) -> GPtr<u8> {
    let list = RpClump::from(c).atomic_list();
    let head = list.link();
    let mut result = c;
    let mut l = first(list);
    while head != l {
        let a = atomic_of_link(l);
        if a.object().object().flags().read() & ATOMIC_RENDER != 0 {
            let frame = a.object().object().parent().read();
            frame_get_ltm(frame);
            if call_render_cb(a.render_callback().read(), a.ptr(), frame).is_null() {
                result = GPtr::NULL;
            }
        }
        l = l.next().get();
    }
    result
}

/// `RpClumpForAllAtomics` (0x749B70): next read before the callback; returns clump.
#[hook(addr = 0x749B70, conv = cdecl, name = "RpClumpForAllAtomics", expect = "8B 44 24 04 53")]
pub fn for_all_atomics(c: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let list = RpClump::from(c).atomic_list();
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let n = l.next().get();
        if call_obj_cb(cb, atomic_of_link(l).ptr(), data).is_null() {
            break;
        }
        l = n;
    }
    c
}

/// Shared body of `RpClumpForAllCameras` / `ForAllLights` (offset re-read per link).
fn for_all_ext(c: GPtr<u8>, list: RwLinkList, off: &Global<i32>, cb: u32, data: u32) -> GPtr<u8> {
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let o = off.get();
        let n = l.next().get();
        if call_obj_cb(cb, object_of_link(l, o), data).is_null() {
            break;
        }
        l = n;
    }
    c
}

/// `RpClumpForAllCameras` (0x749BB0).
#[hook(addr = 0x749BB0, conv = cdecl, name = "RpClumpForAllCameras", expect = "8B 44 24 04 53")]
pub fn for_all_cameras(c: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    for_all_ext(c, RpClump::from(c).camera_list(), &CAMERA_EXT_OFFSET, cb, data)
}

/// `RpClumpForAllLights` (0x749C00).
#[hook(addr = 0x749C00, conv = cdecl, name = "RpClumpForAllLights", expect = "8B 44 24 04 53")]
pub fn for_all_lights(c: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    for_all_ext(c, RpClump::from(c).light_list(), &LIGHT_EXT_OFFSET, cb, data)
}

/// `RpLightGetClump` (0x749E40).
#[hook(addr = 0x749E40, conv = cdecl, name = "RpLightGetClump", expect = "8B 44 24 04 8B 0D DC 24 C9 00")]
pub fn light_get_clump(light: GPtr<u8>) -> GPtr<u8> {
    ext(light, &LIGHT_EXT_OFFSET).clump().read().into()
}

/// `RwCameraGetClump` (0x749E50).
#[hook(addr = 0x749E50, conv = cdecl, name = "RwCameraGetClump", expect = "8B 44 24 04 8B 0D D8 24 C9 00")]
pub fn camera_get_clump(cam: GPtr<u8>) -> GPtr<u8> {
    ext(cam, &CAMERA_EXT_OFFSET).clump().read().into()
}

/// `_rpClumpRemoveAndDestroyLight` (0x74A1C0): unlink, zero the extension, `RpLightDestroy`; returns light.
#[hook(addr = 0x74A1C0, conv = cdecl, name = "_rpClumpRemoveAndDestroyLight", expect = "A1 DC 24 C9 00")]
pub fn remove_and_destroy_light(light: GPtr<u8>, _data: u32) -> GPtr<u8> {
    unlink_ext(ext(light, &LIGHT_EXT_OFFSET));
    light_destroy(light);
    light
}

/// `_rpClumpRemoveAndDestroyCamera` (0x74A200).
#[hook(addr = 0x74A200, conv = cdecl, name = "_rpClumpRemoveAndDestroyCamera", expect = "A1 D8 24 C9 00")]
pub fn remove_and_destroy_camera(cam: GPtr<u8>, _data: u32) -> GPtr<u8> {
    unlink_ext(ext(cam, &CAMERA_EXT_OFFSET));
    camera_destroy(cam);
    cam
}

/// The clump's callback word.
fn callback(c: RpClump) -> Field<u32> {
    Field::at(c.callback().ptr())
}

/// `RpClumpSetCallBack` (0x74A240): NULL installs the default; returns EAX = clump.
#[hook(addr = 0x74A240, conv = cdecl, name = "RpClumpSetCallBack", expect = "8B 4C 24 08 8B 44 24 04")]
pub fn set_callback(c: GPtr<u8>, cb: u32) -> GPtr<u8> {
    callback(RpClump::from(c)).write(if cb != 0 { cb } else { DEFAULT_CALLBACK });
    c
}

/// `_rpClumpDefaultCallBack` (0x74A260): returns its argument. A native, not a hook: sa-hook's keycells test
/// reports 0x74A278 (`RpClumpGetCallBack`, which compares the callback with this address) as a code-key
/// reader of the patched range.
#[sa_core::native(addr = 0x74A260, conv = cdecl, name = "_rpClumpDefaultCallBack")]
pub fn default_callback(c: GPtr<u8>, _data: u32) -> GPtr<u8> {
    c
}

/// `RpClumpGetCallBack` (0x74A270): NULL for the default callback.
#[hook(addr = 0x74A270, conv = cdecl, name = "RpClumpGetCallBack", expect = "8B 44 24 04 8B 48 28")]
pub fn get_callback(c: GPtr<u8>) -> u32 {
    let cb = callback(RpClump::from(c)).read();
    if cb == DEFAULT_CALLBACK { 0 } else { cb }
}

/// `RpClumpCreate` (0x74A290): no RwError on allocation failure.
#[hook(addr = 0x74A290, conv = cdecl, name = "RpClumpCreate", expect = "A1 24 7B C9 00")]
pub fn create() -> GPtr<u8> {
    let c = rw_memory_alloc(clump_free_list().read(), 0x30010);
    if c.is_null() {
        return c;
    }
    let clump = RpClump::from(c);
    for list in [clump.atomic_list(), clump.light_list()] {
        let h = list.link();
        h.prev().set(h);
        h.next().set(h);
    }
    let object = clump.object();
    object.kind().write(RP_CLUMP);
    object.sub_type().write(0);
    object.flags().write(0);
    object.private_flags().write(0);
    object.parent().clear();
    let h = clump.camera_list().link();
    h.next().set(h);
    h.prev().set(h);
    clump.in_world_link().prev().clear();
    clump.in_world_link().next().clear();
    callback(clump).write(DEFAULT_CALLBACK);
    registry_init_object(clump_registry(), c);
    c
}

/// Lights / cameras of `RpClumpDestroy`: unlink + zero the extension, destroy; stops after a NULL
/// object pointer (offset re-read per link).
fn destroy_ext_list(list: RwLinkList, off: &Global<i32>, destroy: fn(GPtr<u8>) -> i32) {
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let o = off.get();
        let n = l.next().get();
        let obj = object_of_link(l, o);
        unlink_ext(RpClumpObjectExt::from(obj.byte_add(o as isize)));
        destroy(obj);
        if obj.is_null() {
            break;
        }
        l = n;
    }
}

/// `RpClumpDestroy` (0x74A310): plugin destructors, the atomics (inline `RpAtomicDestroy`, not
/// unlinked), lights, cameras, the frame hierarchy, the clump. Returns 1.
#[hook(addr = 0x74A310, conv = cdecl, name = "RpClumpDestroy", expect = "53 55 56 8B 74 24 10")]
pub fn destroy(c: GPtr<u8>) -> u32 {
    destroy_body(c);
    1
}

/// `_rpClumpDestructor(clump, data)` (0x749520): the `RwFreeListForAllUsed` callback the clump module's close runs
/// over the clumps still allocated: the body of `RpClumpDestroy`; returns the free's result.
#[hook(addr = 0x749520, conv = cdecl, name = "_rpClumpDestructor", expect = "53 55 56 8B 74 24 10 57 56 68 64 62 8D 00",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn destructor(c: GPtr<u8>, _data: u32) -> GPtr<u8> {
    destroy_body(c)
}

/// The body of `RpClumpDestroy` and `_rpClumpDestructor`; the free's result.
fn destroy_body(c: GPtr<u8>) -> GPtr<u8> {
    let clump = RpClump::from(c);
    registry_deinit_object(clump_registry(), c);
    let list = clump.atomic_list();
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let n = l.next().get();
        atomic_destroy_body(atomic_of_link(l).ptr());
        l = n;
    }
    destroy_ext_list(clump.light_list(), &LIGHT_EXT_OFFSET, light_destroy);
    destroy_ext_list(clump.camera_list(), &CAMERA_EXT_OFFSET, camera_destroy);
    let root = clump.object().parent().read();
    if !root.is_null() {
        frame_destroy_hierarchy(root);
    }
    rw_memory_free(clump_free_list().read(), c)
}

/// `RpAtomicDestroy` on every atomic of `c` (next read before; stops after a NULL atomic pointer).
fn destroy_atomics(c: GPtr<u8>) {
    let list = RpClump::from(c).atomic_list();
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let n = l.next().get();
        let a = atomic_of_link(l).ptr();
        atomic_destroy(a);
        if a.is_null() {
            break;
        }
        l = n;
    }
}

/// `RpClumpClone` (0x749F70). Kept from the original: an atomic without a frame is destroyed, reports
/// `{2, 5}` and ends the atomic loop with success (the clone lacks the remaining atomics); lights and
/// cameras are not cloned; the atomic order is reversed (head insertion).
#[hook(addr = 0x749F70, conv = cdecl, name = "RpClumpClone", expect = "83 EC 14 53 55")]
pub fn clone(src: GPtr<u8>) -> GPtr<u8> {
    let c = create_call();
    if c.is_null() {
        return GPtr::NULL;
    }
    let (clump, source) = (RpClump::from(c), RpClump::from(src));
    let root = frame_clone_and_link_clones(source.object().parent().read());
    clump.object().parent().write(root);
    if root.is_null() {
        // failure A
        registry_deinit_object(clump_registry(), c);
        destroy_atomics(c);
        let list = clump.light_list();
        let head = list.link();
        let mut l = first(list);
        while head != l {
            let o = LIGHT_EXT_OFFSET.get();
            let n = l.next().get();
            let owner = RpClumpObjectExt::from(l.ptr().byte_add(-EXT_CLUMP_LINK)).clump().get().ptr();
            let light = object_of_link(l, o);
            remove_light_call(owner, light);
            light_destroy(light);
            if light.is_null() {
                break;
            }
            l = n;
        }
        return clone_fail_tail(c);
    }
    let mut ok = true;
    let list = source.atomic_list();
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let n = l.next().get();
        let a = atomic_of_link(l);
        let na = atomic_clone(a.ptr());
        if na.is_null() {
            ok = false;
            break;
        }
        let frame = a.object().object().parent().read();
        if frame.is_null() {
            registry_deinit_object(atomic_registry(), na);
            let rep = RpAtomic::from(na).rep_entry().read();
            if !rep.is_null() {
                resources_free_res_entry(rep);
            }
            atomic_set_geometry(na, GPtr::NULL, 0);
            object_release_frame(na);
            rw_memory_free(atomic_free_list().read(), na);
            let mut e = RwError {
                plugin_id: 2,
                error_code: 0,
            };
            e.error_code = rw_error1(5) as i32;
            rw_error_set(GPtr::from_raw(&mut e).cast());
            break;
        }
        object_set_frame(na, RwFrame::from(frame).root().get().ptr());
        RpAtomic::from(na).object().object().private_flags().update(|v| v | WORLD_BOUND_DIRTY);
        add_atomic_call(c, na);
        l = n;
    }
    frame_purge_clone(source.object().parent().read());
    if ok {
        callback(clump).write(callback(source).read());
        registry_copy_object(clump_registry(), c, src);
        return c;
    }
    // failure B
    registry_deinit_object(clump_registry(), c);
    destroy_atomics(c);
    let list = clump.light_list();
    let head = list.link();
    let mut l = first(list);
    while head != l {
        let o = LIGHT_EXT_OFFSET.get();
        let n = l.next().get();
        if remove_and_destroy_light_call(object_of_link(l, o), 0).is_null() {
            break;
        }
        l = n;
    }
    clone_fail_tail(c)
}

/// The common failure tail of `RpClumpClone` (0x74A15D): cameras, frame hierarchy, the clump; NULL.
fn clone_fail_tail(c: GPtr<u8>) -> GPtr<u8> {
    for_all_cameras_call(c, 0x74A200, 0);
    let root = RpClump::from(c).object().parent().read();
    if !root.is_null() {
        frame_destroy_hierarchy(root);
    }
    rw_memory_free(clump_free_list().read(), c);
    GPtr::NULL
}

/// `RpClumpAddAtomic` (0x74A490): head insertion; returns clump.
#[hook(addr = 0x74A490, conv = cdecl, name = "RpClumpAddAtomic", expect = "8B 44 24 04 56")]
pub fn add_atomic(c: GPtr<u8>, a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    let list = RpClump::from(c).atomic_list().link();
    let link = atomic.in_clump_link();
    let old = list.next().get().ptr();
    link.prev().set(list);
    link.next().set_raw(old);
    list.next().get().prev().set(link);
    list.next().set(link);
    atomic.clump().set_raw(c);
    c
}

/// `RpClumpRemoveAtomic` (0x74A4C0): unlink (fields kept), `clump = NULL`; returns clump.
#[hook(addr = 0x74A4C0, conv = cdecl, name = "RpClumpRemoveAtomic", expect = "8B 44 24 08 8B 48 44")]
pub fn remove_atomic(c: GPtr<u8>, a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    let link = atomic.in_clump_link();
    link.prev().get().next().set_raw(link.next().get().ptr());
    link.next().get().prev().set_raw(link.prev().get().ptr());
    atomic.clump().clear();
    c
}

/// `RpClumpAddLight` (0x74A4F0): head insertion of the extension link; returns clump.
#[hook(addr = 0x74A4F0, conv = cdecl, name = "RpClumpAddLight", expect = "8B 44 24 08 8B 0D DC 24 C9 00")]
pub fn add_light(c: GPtr<u8>, light: GPtr<u8>) -> GPtr<u8> {
    let ext = ext(light, &LIGHT_EXT_OFFSET);
    let list = RpClump::from(c).light_list().link();
    let link = ext.in_clump_link();
    let old = list.next().get().ptr();
    link.prev().set(list);
    link.next().set_raw(old);
    list.next().get().prev().set(link);
    list.next().set(link);
    ext.clump().set_raw(c);
    c
}

/// `RpClumpRemoveLight` (0x74A520): unlink and zero the extension; returns clump.
#[hook(addr = 0x74A520, conv = cdecl, name = "RpClumpRemoveLight", expect = "8B 44 24 08 8B 0D DC 24 C9 00")]
pub fn remove_light(c: GPtr<u8>, light: GPtr<u8>) -> GPtr<u8> {
    unlink_ext(ext(light, &LIGHT_EXT_OFFSET));
    c
}

/// `RpClumpRegisterPlugin` (0x74BDD0).
#[hook(addr = 0x74BDD0, conv = cdecl, name = "RpClumpRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    registry_add_plugin(clump_registry(), size, id, ctor, dtor, copy)
}

/// `RpClumpRegisterPluginStream` (0x74BE70).
#[hook(addr = 0x74BE70, conv = cdecl, name = "RpClumpRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    registry_add_plugin_stream(clump_registry(), id, read, write, get_size)
}

/// `RpClumpSetStreamAlwaysCallBack` (0x74BEA0).
#[hook(addr = 0x74BEA0, conv = cdecl, name = "RpClumpSetStreamAlwaysCallBack", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn set_stream_always_callback(id: u32, cb: u32) -> i32 {
    registry_add_always_cb(clump_registry(), id, cb)
}

/// `RpClumpGetPluginOffset` (0x74BEE0).
#[hook(addr = 0x74BEE0, conv = cdecl, name = "RpClumpGetPluginOffset", expect = "8B 44 24 04 50")]
pub fn get_plugin_offset(id: u32) -> i32 {
    registry_get_plugin_offset(clump_registry(), id)
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_MODULE_OPEN,
    HOOK_REGISTER_EXTENSIONS,
    HOOK_CAMERA_CTOR,
    HOOK_CAMERA_DTOR,
    HOOK_LIGHT_CTOR,
    HOOK_LIGHT_DTOR,
    HOOK_GET_NUM_ATOMICS,
    HOOK_GET_NUM_LIGHTS,
    HOOK_GET_NUM_CAMERAS,
    HOOK_RENDER,
    HOOK_FOR_ALL_ATOMICS,
    HOOK_FOR_ALL_CAMERAS,
    HOOK_FOR_ALL_LIGHTS,
    HOOK_LIGHT_GET_CLUMP,
    HOOK_CAMERA_GET_CLUMP,
    HOOK_REMOVE_AND_DESTROY_LIGHT,
    HOOK_REMOVE_AND_DESTROY_CAMERA,
    HOOK_SET_CALLBACK,
    HOOK_GET_CALLBACK,
    HOOK_CLONE,
    HOOK_CREATE,
    HOOK_DESTROY,
    HOOK_DESTRUCTOR,
    HOOK_ADD_ATOMIC,
    HOOK_REMOVE_ATOMIC,
    HOOK_ADD_LIGHT,
    HOOK_REMOVE_LIGHT,
    HOOK_REGISTER_PLUGIN,
    HOOK_REGISTER_PLUGIN_STREAM,
    HOOK_SET_STREAM_ALWAYS_CALLBACK,
    HOOK_GET_PLUGIN_OFFSET,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = CLUMP_GLOBALS;
