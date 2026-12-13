//! `RpWorldPluginAttach` and what it registers (PORT-RW-1 follow-up, written for the native boot):
//! the world / sector / bin-world / world-object / world-device engine modules, the world-object
//! plugin callbacks of cameras, atomics, clumps and lights, the world and sector plugin-registry
//! wrappers, and `_rpWorldPipeOpen` / `Close`. Ported from the 1.0 US bytes.
//!
//! WORLDMODULE `W = G + [0xC9254C]`: +0 world freelist (0x10-byte entries), +4 RwLinkList.
//! WORLDOBJMODULE `O = G + [0xC9259C]`: +0 atomic-tie freelist, +4 light-tie freelist (0x18-byte
//! entries), +8 the world new clumps are added to. Plugin offsets: camera `[0xC925A4]` (0x1C: +0 sector
//! array, +4 capacity, +8 count, +0xC world, +0x10/+0x14/+0x18 the camera's saved callbacks), atomic
//! `[0xC925A8]` (+0 world, +4 saved sync callback), clump `[0xC925AC]` (+0 world, +4 link), light
//! `[0xC925B0]` (+0 world, +4 saved sync callback). A tie (0x18): +0/+4 link in the sector, +8 object,
//! +0xC/+0x10 link in the object's tie list, +0x14 sector.

use sa_core::abi::HookReg;
use sa_core::field::addr32 as a32;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RpAtomic, RwLinkList, RwLlLink};
use sa_core::{hook, orig};

use crate::atomic_world_sync::tie_of_atomic_link;
use crate::clump::{CLUMP_OPEN_COUNT, module_data as clump_globals};
use crate::common::{
    llink, module, p8, plugin_data, rd, rw_free, rw_globals, rw_malloc, rw_memory_free, rw_realloc,
    sync_callback, wr,
};
use crate::engine::pipe_globals;
use crate::views::{
    RpCameraWorldExt, RpClumpWorldExt, RpLight, RpPlaneSector, RpSector, RpWorldGlobals, RpWorldObjExt,
    RpWorldObjGlobals, RpWorldSector, RwBBox, RwCamera,
};
use crate::worldcreate::world_error2;

/// The render-order hint among the standard functions (rwSTANDARDHINTRENDERF2B).
const STD_HINT_RENDER_F2B: usize = 22;

sa_core::globals! {
    list WORLDPLUGIN_GLOBALS;
    /// WORLDMODULE's offset in `RwGlobals`
    pub static WORLD_MODULE_OFFSET @ 0xC9254C: u32 = 0;
    /// `RpWorld` plugin registry
    pub static WORLD_REGISTRY @ 0x8D62D0: [u32; 6] = [0x70, 0x70, 0, 0, 0, 0];
    /// `RpWorldSector` plugin registry
    pub static SECTOR_REGISTRY @ 0x8D736C: [u32; 6] = [0x88, 0x88, 0, 0, 0, 0];
    /// WORLDOBJMODULE's offset in `RwGlobals`
    pub static WORLDOBJ_MODULE_OFFSET @ 0xC9259C: u32 = 0;
    /// The world-object plugin offsets of cameras, atomics, clumps and lights (`_rpWorldObjRegisterPlugins`)
    pub static CAMERA_WORLD_OFFSET @ 0xC925A4: i32 = 0;
    pub static ATOMIC_WORLD_OFFSET @ 0xC925A8: i32 = 0;
    pub static CLUMP_WORLD_OFFSET @ 0xC925AC: i32 = 0;
    pub static LIGHT_WORLD_OFFSET @ 0xC925B0: i32 = 0;
    /// WORLDMODULE open-instance counter
    pub static WORLD_INSTANCES @ 0xC92550: i32 = 0;
    /// Static space of the world freelist (0x24 bytes)
    pub static WORLD_FL_SPACE @ 0xC92528: [u32; 9] = [0; 9];
    /// SECTORMODULE open-instance counter
    pub static SECTOR_INSTANCES @ 0xC94C0C: i32 = 0;
    /// BINWORLDMODULE open-instance counter
    pub static BINWORLD_INSTANCES @ 0xC94C24: i32 = 0;
    /// WORLDOBJMODULE open-instance counter
    pub static WORLDOBJ_INSTANCES @ 0xC925A0: i32 = 0;
    /// Static space of the atomic-tie freelist (0x24 bytes)
    pub static ATOMIC_TIE_FL_SPACE @ 0xC92578: [u32; 9] = [0; 9];
    /// Static space of the light-tie freelist (0x24 bytes)
    pub static LIGHT_TIE_FL_SPACE @ 0xC92554: [u32; 9] = [0; 9];
    /// Atomic-tie freelist entries per block (0x100)
    pub static ATOMIC_TIE_FL_PER_BLOCK @ 0x8D62E8: u32 = 0x100;
    /// Atomic-tie freelist preallocated blocks (1)
    pub static ATOMIC_TIE_FL_PREALLOC @ 0x8D62EC: u32 = 1;
    /// Light-tie freelist entries per block (0x20)
    pub static LIGHT_TIE_FL_PER_BLOCK @ 0x8D62F0: u32 = 0x20;
    /// Light-tie freelist preallocated blocks (1)
    pub static LIGHT_TIE_FL_PREALLOC @ 0x8D62F4: u32 = 1;
    /// The restore callback that was installed before `_rpWorldDeviceRegisterPlugins` replaced it
    pub static PREV_RESTORE_CALLBACK @ 0xC9251C: u32 = 0;
    /// RpLight plugin offset of the D3D9 light data (`_rpD3D9LightRegisterPlugin`)
    pub static D3D9_LIGHT_OFFSET @ 0xC926B0: i32 = 0;
    /// RXWORLDDEVICEMODULE open-instance counter
    pub static WORLD_DEVICE_INSTANCES @ 0xC926E4: i32 = 0;
    /// RpGeometry plugin offset of the world-device data
    pub static WORLD_DEVICE_GEOMETRY_OFFSET @ 0xC926E8: i32 = 0;
    /// RpWorldSector plugin offset of the world-device data
    pub static WORLD_DEVICE_SECTOR_OFFSET @ 0xC926EC: i32 = 0;
}

use crate::bindings::free_list_create_prealloc;
use crate::bindings::free_list_for_all_used;
use crate::bindings::light_register_plugin;
use crate::bindings::plugin_add;
use crate::bindings::plugin_add_stream;
use sa_core::bindings::d3d9_device_get_restore_callback;
use sa_core::bindings::d3d9_device_set_restore_callback;
use crate::bindings::camera_register_plugin;
use crate::bindings::free_list_destroy;
use crate::bindings::rp_world_sector_register_plugin as sector_register_plugin_call;
use crate::bindings::rp_world_sector_register_plugin_stream as sector_register_plugin_stream_call;
use crate::bindings::rw_engine_register_plugin as engine_register_plugin;
use crate::bindings::clump_register_plugin;
use crate::bindings::rp_atomic_register_plugin as atomic_register_plugin;
use crate::bindings::rp_atomic_register_plugin_stream as atomic_register_plugin_stream;
use crate::bindings::rp_geometry_register_plugin as geometry_register_plugin;
use crate::bindings::rp_geometry_register_plugin_stream as geometry_register_plugin_stream;
use crate::bindings::rp_material_register_plugin as material_register_plugin;
use crate::bindings::rp_material_register_plugin_stream as material_register_plugin_stream;
use crate::bindings::rw_frame_update_objects as frame_update_objects;
orig! {
    /// `RpWorldRegisterPlugin` (0x74FCD0)
    fn world_register_plugin_call(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 = cdecl 0x74FCD0 => rp_world_register_plugin;
    /// `RpWorldRegisterPluginStream` (0x74FD00)
    fn world_register_plugin_stream_call(id: u32, read: u32, write: u32, get_size: u32) -> i32 = cdecl 0x74FD00 => rp_world_register_plugin_stream;

    /// `_rpWorldObjRegisterPlugins()` (0x750050)
    fn world_obj_register_plugins_call() -> i32 = cdecl 0x750050 => rp_world_obj_register_plugins;
    /// `_rpClumpRegisterExtensions()` (0x749830)
    fn clump_register_extensions() -> u32 = cdecl 0x749830 => crate::clump::register_extensions;
    /// `_rpWorldDeviceRegisterPlugins()` (0x74EA40)
    fn world_device_register_plugins_call() -> i32 = cdecl 0x74EA40 => rp_world_device_register_plugins;
    /// `_rpWorldObjDummyTrue()` (0x75E3E0)
    fn world_obj_dummy_true_call() -> i32 = cdecl 0x75E3E0 => rp_world_obj_dummy_true;
    /// `_rpD3D9LightRegisterPlugin()` (0x755B90)
    fn d3d9_light_register_plugin_call() -> i32 = cdecl 0x755B90 => unported;
    /// `_rpWorldDeviceRegisterPlugins2()` (0x7587D0)
    fn world_device_register_plugins2_call() -> i32 = cdecl 0x7587D0 => rp_world_device_register_plugins2;

    /// `_rpWorldPipeOpen()` (0x75E310)
    fn world_pipe_open_call() -> i32 = cdecl 0x75E310 => rp_world_pipe_open;
    /// `_rpWorldPipeClose()` (0x75E300)
    fn world_pipe_close_call() -> u32 = cdecl 0x75E300 => rp_world_pipe_close;
    /// `_rpWorldPipeDummyTrue()` (0x74EAB0)
    fn pipe_dummy_true_call() -> i32 = cdecl 0x74EAB0 => rp_world_pipe_dummy_true;
    /// `_rpWorldPipeDummyVoid()` (0x74EAC0)
    fn pipe_dummy_void_call() = cdecl 0x74EAC0 => rp_world_pipe_dummy_void;
    /// `_rpCreateD3D9AtomicAllInOnePipe()` (0x74EB80, D3D9 pipeline)
    fn create_d3d9_atomic_pipe() -> i32 = cdecl 0x74EB80 => unported;
    /// `_rpCreateD3D9WorldSectorAllInOnePipe()` (0x74EAD0, D3D9 pipeline)
    fn create_d3d9_sector_pipe() -> i32 = cdecl 0x74EAD0 => unported;
    /// `_rpDestroyD3D9WorldSectorPipe()` (0x74EB40, D3D9 pipeline; EAX not used)
    fn destroy_d3d9_sector_pipe() = cdecl 0x74EB40 => unported;
    /// `_rpD3D9GeometryListDestroy()` (0x74EC00, D3D9; its EAX is `_rpWorldPipeClose`'s)
    fn d3d9_geometry_list_destroy() -> u32 = cdecl 0x74EC00 => unported;
    /// `RpWorldAddClump(world, clump)` (0x751300)
    fn world_add_clump(w: GPtr<u8>, c: GPtr<u8>) -> GPtr<u8> = cdecl 0x751300 => unported;
}

/// WORLDOBJMODULE's data, `G` and the offset read again on every call.
pub(crate) fn world_obj_globals() -> RpWorldObjGlobals {
    RpWorldObjGlobals::from(module(&WORLDOBJ_MODULE_OFFSET))
}

/// WORLDMODULE's data, `G` and the offset read again on every call.
pub(crate) fn world_globals() -> RpWorldGlobals {
    RpWorldGlobals::from(module(&WORLD_MODULE_OFFSET))
}

/// The world-object plugin data of a camera.
pub(crate) fn camera_ext(camera: GPtr<u8>) -> RpCameraWorldExt {
    RpCameraWorldExt::from(plugin_data(camera, &CAMERA_WORLD_OFFSET))
}

/// The world-object plugin data of an atomic or a light.
pub(crate) fn object_ext(object: GPtr<u8>, offset_global: &sa_core::mem::Global<i32>) -> RpWorldObjExt {
    RpWorldObjExt::from(plugin_data(object, offset_global))
}

/// The world-object plugin data of a clump.
pub(crate) fn clump_ext(clump: GPtr<u8>) -> RpClumpWorldExt {
    RpClumpWorldExt::from(plugin_data(clump, &CLUMP_WORLD_OFFSET))
}

/// `RpWorldPluginAttach()` (0x74FDA0): registers the material (0x501), mesh (0x502), geometry
/// (0x503), clump (0x504), light (0x505), sector (0x50A), world (0x507) and bin-world (0x50B) engine
/// modules; a negative OR of the eight offsets returns FALSE. Then `_rpWorldObjRegisterPlugins`,
/// `_rpClumpRegisterExtensions` (each failure returns its 0) and `_rpWorldDeviceRegisterPlugins`,
/// whose result is normalised to 0/1.
#[hook(addr = 0x74FDA0, conv = cdecl, name = "RpWorldPluginAttach", expect = "56 68 50 D9 74 00")]
pub fn rp_world_plugin_attach() -> i32 {
    let mut r = engine_register_plugin(4, 0x501, 0x74D8E0, 0x74D950);
    r |= engine_register_plugin(0x30, 0x502, 0x758970, 0x758940);
    r |= engine_register_plugin(4, 0x503, 0x74BFA0, 0x74BFC0);
    r |= engine_register_plugin(8, 0x504, 0x749760, 0x749480);
    r |= engine_register_plugin(4, 0x505, 0x752270, 0x7521B0);
    r |= engine_register_plugin(0, 0x50A, 0x761C30, 0x761C40);
    r |= engine_register_plugin(0xC, 0x507, 0x74FEE0, 0x74FE90);
    r |= engine_register_plugin(0, 0x50B, 0x7637E0, 0x7637D0);
    if r < 0 {
        return 0;
    }
    let e = world_obj_register_plugins_call();
    if e == 0 {
        return e;
    }
    let e = clump_register_extensions();
    if e == 0 {
        return 0;
    }
    (world_device_register_plugins_call() != 0) as i32
}

/// `cb_WORLDMODULE_RwEngine_Open(instance, offset, size)` (0x74FEE0): stores the offset, opens the
/// world pipelines (`_rpWorldPipeOpen`; failure returns its 0), creates the world freelist (0x10-byte
/// entries, 8 per block, 1 block, static space 0xC92528, hint 0x4000B; failure returns NULL without
/// closing the pipelines), empties the world list, counts the instance. Returns `instance`.
#[hook(addr = 0x74FEE0, conv = cdecl, name = "cb_WORLDMODULE_RwEngine_Open", expect = "8B 44 24 08 A3 4C 25 C9 00")]
pub fn world_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    WORLD_MODULE_OFFSET.set(offset);
    if world_pipe_open_call() == 0 {
        return GPtr::NULL;
    }
    let fl = free_list_create_prealloc(0x10, 8, 4, 1, WORLD_FL_SPACE.ptr().cast(), 0x4000B);
    world_globals().world_free_list().set_raw(fl);
    if !world_globals().world_free_list().is_some() {
        return GPtr::NULL;
    }
    let head = world_globals().world_list().link();
    head.next().set(head);
    let head = world_globals().world_list().link();
    head.prev().set(head);
    WORLD_INSTANCES.set(WORLD_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_WORLDMODULE_RwEngine_Close(instance, offset, size)` (0x74FE90): destroys the world freelist when
/// present (and clears it), closes the world pipelines, decrements the count. Returns `instance`.
#[hook(addr = 0x74FE90, conv = cdecl, name = "cb_WORLDMODULE_RwEngine_Close", expect = "A1 24 7B C9 00")]
pub fn world_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    if let Some(fl) = world_globals().world_free_list().read() {
        free_list_destroy(fl.ptr());
        world_globals().world_free_list().clear();
    }
    world_pipe_close_call();
    WORLD_INSTANCES.set(WORLD_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `cb_SECTORMODULE_RwEngine_Open` (0x761C30): counts the instance, returns `instance`.
#[hook(addr = 0x761C30, conv = cdecl, name = "cb_SECTORMODULE_RwEngine_Open", expect = "A1 0C 4C C9 00")]
pub fn sector_module_open(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    SECTOR_INSTANCES.set(SECTOR_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_SECTORMODULE_RwEngine_Close` (0x761C40): decrements the count, returns `instance`.
#[hook(addr = 0x761C40, conv = cdecl, name = "cb_SECTORMODULE_RwEngine_Close", expect = "A1 0C 4C C9 00")]
pub fn sector_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    SECTOR_INSTANCES.set(SECTOR_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `cb_BINWORLDMODULE_RwEngine_Open` (0x7637E0): counts the instance, returns `instance`.
#[hook(addr = 0x7637E0, conv = cdecl, name = "cb_BINWORLDMODULE_RwEngine_Open", expect = "A1 24 4C C9 00")]
pub fn binworld_module_open(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    BINWORLD_INSTANCES.set(BINWORLD_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_BINWORLDMODULE_RwEngine_Close` (0x7637D0): decrements the count, returns `instance`.
#[hook(addr = 0x7637D0, conv = cdecl, name = "cb_BINWORLDMODULE_RwEngine_Close", expect = "A1 24 4C C9 00")]
pub fn binworld_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    BINWORLD_INSTANCES.set(BINWORLD_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `_rpWorldObjRegisterPlugins()` (0x750050): the WORLDOBJMODULE engine module (0x509, 0xC bytes), the
/// world-object extensions of cameras (0x1C), atomics, clumps and lights (8 each; offsets stored in
/// 0xC925A4..0xC925B0), the geometry / sector / material / atomic / world registrations of the
/// plugin ids 0x50E, 0x510 and 0x1F (sizes 0, stream callbacks as in the bytes). Any negative result
/// in the OR returns FALSE; else `_rpWorldObjDummyTrue()` normalised to 0/1.
#[hook(addr = 0x750050, conv = cdecl, name = "_rpWorldObjRegisterPlugins", expect = "56 68 70 03 75 00")]
pub fn rp_world_obj_register_plugins() -> i32 {
    let mut r = engine_register_plugin(0xC, 0x509, 0x750280, 0x750370);
    let o = camera_register_plugin(0x1C, 0x509, 0x7503E0, 0x750760, 0x750710);
    CAMERA_WORLD_OFFSET.set(o);
    r |= o;
    let o = atomic_register_plugin(8, 0x509, 0x7507B0, 0x7509B0, 0x7509A0);
    ATOMIC_WORLD_OFFSET.set(o);
    r |= o;
    let o = clump_register_plugin(8, 0x509, 0x750A30, 0x750A90, 0x750A60);
    CLUMP_WORLD_OFFSET.set(o);
    r |= o;
    let o = light_register_plugin(8, 0x509, 0x750AA0, 0x750D30, 0x750CD0);
    LIGHT_WORLD_OFFSET.set(o);
    r |= o;
    r |= geometry_register_plugin(0, 0x50E, 0, 0, 0);
    r |= sector_register_plugin_call(0, 0x50E, 0, 0, 0);
    r |= geometry_register_plugin_stream(0x50E, 0x750DB0, 0x750D90, 0x750DE0);
    r |= sector_register_plugin_stream_call(0x50E, 0x750ED0, 0x750EA0, 0x750F00);
    r |= geometry_register_plugin(0, 0x510, 0, 0, 0);
    r |= sector_register_plugin_call(0, 0x510, 0, 0, 0);
    r |= geometry_register_plugin_stream(0x510, 0x750E20, 0x750E00, 0x750E40);
    r |= sector_register_plugin_stream_call(0x510, 0x750E70, 0x750E50, 0x750E90);
    r |= atomic_register_plugin(0, 0x1F, 0, 0, 0);
    r |= atomic_register_plugin_stream(0x1F, 0x749120, 0x749160, 0x7491A0);
    r |= world_register_plugin_call(0, 0x1F, 0, 0, 0);
    r |= world_register_plugin_stream_call(0x1F, 0x761D60, 0x761DA0, 0x761DE0);
    r |= sector_register_plugin_call(0, 0x1F, 0, 0, 0);
    r |= sector_register_plugin_stream_call(0x1F, 0x761E00, 0x761E40, 0x761E80);
    r |= material_register_plugin(0, 0x1F, 0, 0, 0);
    r |= material_register_plugin_stream(0x1F, 0x74D7D0, 0x74D810, 0x74D850);
    if r < 0 {
        return 0;
    }
    (world_obj_dummy_true_call() != 0) as i32
}

/// `_rpWorldObjDummyTrue()` (0x75E3E0, catalogue `FUN_0075e3e0`): returns TRUE.
#[hook(addr = 0x75E3E0, conv = cdecl, name = "FUN_0075e3e0", expect = "B8 01 00 00 00")]
pub fn rp_world_obj_dummy_true() -> i32 {
    1
}

/// `cb_WORLDOBJMODULE_RwEngine_Open(instance, offset, size)` (0x750280): the atomic-tie freelist
/// (0x18-byte entries, hint 0x40507, space 0xC92578) and the light-tie freelist (space 0xC92554;
/// failure destroys the first). Quirk kept: it then writes the u16 at `G+8` (not in the module) = 1;
/// `O+8` (world for new clumps) = NULL; counts the instance. Returns `instance` or NULL.
#[hook(addr = 0x750280, conv = cdecl, name = "cb_WORLDOBJMODULE_RwEngine_Open", expect = "8B 0D EC 62 8D 00")]
pub fn world_obj_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    let prealloc = ATOMIC_TIE_FL_PREALLOC.get();
    let per_block = ATOMIC_TIE_FL_PER_BLOCK.get();
    WORLDOBJ_MODULE_OFFSET.set(offset);
    let fl = free_list_create_prealloc(0x18, per_block, 4, prealloc, ATOMIC_TIE_FL_SPACE.ptr().cast(), 0x40507);
    world_obj_globals().atomic_tie_free_list().set_raw(fl);
    if !world_obj_globals().atomic_tie_free_list().is_some() {
        return GPtr::NULL;
    }
    let prealloc = LIGHT_TIE_FL_PREALLOC.get();
    let per_block = LIGHT_TIE_FL_PER_BLOCK.get();
    let fl = free_list_create_prealloc(0x18, per_block, 4, prealloc, LIGHT_TIE_FL_SPACE.ptr().cast(), 0x40507);
    world_obj_globals().light_tie_free_list().set_raw(fl);
    let gl = rw_globals();
    let m = world_obj_globals();
    if !m.light_tie_free_list().is_some() {
        free_list_destroy(m.atomic_tie_free_list().get().ptr());
        world_obj_globals().atomic_tie_free_list().clear();
        return GPtr::NULL;
    }
    gl.render_frame().write(1);
    world_obj_globals().clump_world().clear();
    WORLDOBJ_INSTANCES.set(WORLDOBJ_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_WORLDOBJMODULE_RwEngine_Close(instance, offset, size)` (0x750370): destroys the light-tie, then
/// the atomic-tie freelist when present (each cleared), decrements the count. Returns `instance`.
#[hook(addr = 0x750370, conv = cdecl, name = "cb_WORLDOBJMODULE_RwEngine_Close", expect = "A1 9C 25 C9 00")]
pub fn world_obj_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    if let Some(fl) = world_obj_globals().light_tie_free_list().read() {
        free_list_destroy(fl.ptr());
        world_obj_globals().light_tie_free_list().clear();
    }
    if let Some(fl) = world_obj_globals().atomic_tie_free_list().read() {
        free_list_destroy(fl.ptr());
        world_obj_globals().atomic_tie_free_list().clear();
    }
    WORLDOBJ_INSTANCES.set(WORLDOBJ_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `RpWorldSectorRegisterPlugin(size, id, ctor, dtor, copy)` (0x761C90).
#[hook(addr = 0x761C90, conv = cdecl, name = "RpWorldSectorRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rp_world_sector_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(SECTOR_REGISTRY.ptr().cast(), size, id, ctor, dtor, copy)
}

/// `RpWorldSectorRegisterPluginStream(id, read, write, getSize)` (0x761CC0).
#[hook(addr = 0x761CC0, conv = cdecl, name = "RpWorldSectorRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rp_world_sector_register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    plugin_add_stream(SECTOR_REGISTRY.ptr().cast(), id, read, write, get_size)
}

/// `RpWorldRegisterPlugin(size, id, ctor, dtor, copy)` (0x74FCD0).
#[hook(addr = 0x74FCD0, conv = cdecl, name = "RpWorldRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rp_world_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(WORLD_REGISTRY.ptr().cast(), size, id, ctor, dtor, copy)
}

/// `RpWorldRegisterPluginStream(id, read, write, getSize)` (0x74FD00).
#[hook(addr = 0x74FD00, conv = cdecl, name = "RpWorldRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rp_world_register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    plugin_add_stream(WORLD_REGISTRY.ptr().cast(), id, read, write, get_size)
}

/// `_rpWorldPipeOpen()` (0x75E310): clears the nine words `P+0x3C..P+0x5C` of the pipeline module,
/// then `_rpWorldPipeDummyTrue`, `_rpCreateD3D9AtomicAllInOnePipe`,
/// `_rpCreateD3D9WorldSectorAllInOnePipe`; the first failure runs the close sequence (sector-pipe
/// destroy, geometry-list destroy, dummy) and returns FALSE.
#[hook(addr = 0x75E310, conv = cdecl, name = "_rpWorldPipeOpen", expect = "A1 60 BC C9 00")]
pub fn rp_world_pipe_open() -> i32 {
    pipe_globals().current_atomic_pipeline().clear();
    pipe_globals().current_world_sector_pipeline().clear();
    pipe_globals().current_material_pipeline().clear();
    pipe_globals().generic_atomic_pipeline().clear();
    pipe_globals().generic_world_sector_pipeline().clear();
    pipe_globals().generic_material_pipeline().clear();
    pipe_globals().platform_atomic_pipeline().clear();
    pipe_globals().platform_world_sector_pipeline().clear();
    pipe_globals().platform_material_pipeline().clear();
    if pipe_dummy_true_call() != 0 && create_d3d9_atomic_pipe() != 0 && create_d3d9_sector_pipe() != 0 {
        return 1;
    }
    destroy_d3d9_sector_pipe();
    d3d9_geometry_list_destroy();
    pipe_dummy_void_call();
    0
}

/// `_rpWorldPipeClose()` (0x75E300): sector-pipe destroy, geometry-list destroy, then a tail jump to
/// `_rpWorldPipeDummyVoid`; EAX is the geometry-list destroy's (returned here).
#[hook(addr = 0x75E300, conv = cdecl, name = "_rpWorldPipeClose", expect = "E8 3B 08 FF FF")]
pub fn rp_world_pipe_close() -> u32 {
    destroy_d3d9_sector_pipe();
    let r = d3d9_geometry_list_destroy();
    pipe_dummy_void_call();
    r
}

/// `_rpWorldPipeDummyTrue()` (0x74EAB0, catalogue `FUN_0074eab0`): returns TRUE.
#[hook(addr = 0x74EAB0, conv = cdecl, name = "FUN_0074eab0", expect = "B8 01 00 00 00")]
pub fn rp_world_pipe_dummy_true() -> i32 {
    1
}

/// `_rpWorldPipeDummyVoid()` (0x74EAC0, catalogue `FUN_0074eac0`): a lone `ret` (not hookable).
#[sa_core::native(addr = 0x74EAC0, conv = cdecl, name = "FUN_0074eac0")]
pub fn rp_world_pipe_dummy_void() {}

/// `_rpWorldDeviceRegisterPlugins()` (0x74EA40, catalogue `FUN_0074ea40`): result = TRUE when
/// `_rpD3D9LightRegisterPlugin` and `_rpWorldDeviceRegisterPlugins2` both succeed (the second is
/// skipped after a failure); then saves the device's restore callback in 0xC9251C and installs
/// `_rpD3D9WorldRestoreCallback` (0x74EA80) in its place, whatever the result.
#[hook(addr = 0x74EA40, conv = cdecl, name = "FUN_0074ea40", expect = "56 E8 4A 71 00 00")]
pub fn rp_world_device_register_plugins() -> i32 {
    let ok = (d3d9_light_register_plugin_call() != 0 && world_device_register_plugins2_call() != 0) as i32;
    PREV_RESTORE_CALLBACK.set(d3d9_device_get_restore_callback());
    d3d9_device_set_restore_callback(0x74EA80);
    ok
}

/// `_rpWorldDeviceRegisterPlugins2()` (0x7587D0): the RXWORLDDEVICEMODULE engine module (0x50F,
/// size 0; negative returns FALSE), a 4-byte RpGeometry plugin (offset in 0xC926E8; negative returns
/// FALSE) and a 4-byte RpWorldSector plugin (offset in 0xC926EC) with the same three callbacks.
/// Returns `sector offset >= 0`.
#[hook(addr = 0x7587D0, conv = cdecl, name = "_rpWorldDeviceRegisterPlugins2", expect = "68 A0 88 75 00")]
pub fn rp_world_device_register_plugins2() -> i32 {
    if engine_register_plugin(0, 0x50F, 0x758890, 0x7588A0) < 0 {
        return 0;
    }
    let o = geometry_register_plugin(4, 0x50F, 0x758850, 0x758860, 0x758870);
    WORLD_DEVICE_GEOMETRY_OFFSET.set(o);
    if o < 0 {
        return 0;
    }
    let o = sector_register_plugin_call(4, 0x50F, 0x758850, 0x758860, 0x758870);
    WORLD_DEVICE_SECTOR_OFFSET.set(o);
    (o >= 0) as i32
}

/// `cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Ctor(obj, offset, size)` (0x758850): clears the
/// plugin word; returns `obj`.
#[hook(addr = 0x758850, conv = cdecl, name = "cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Ctor", expect = "8B 44 24 04 8B 4C 24 08")]
pub fn world_device_obj_ctor(obj: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    wr::<u32>(obj, offset as isize, 0);
    obj
}

/// `cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Dtor(obj, offset, size)` (0x758860): clears the
/// plugin word; returns `obj`.
#[hook(addr = 0x758860, conv = cdecl, name = "cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Dtor", expect = "8B 44 24 04 8B 4C 24 08")]
pub fn world_device_obj_dtor(obj: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    wr::<u32>(obj, offset as isize, 0);
    obj
}

/// `cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Copy(dst, src, offset, size)` (0x758870): copies
/// the plugin word; returns `dst`.
#[hook(addr = 0x758870, conv = cdecl, name = "cb_RXWORLDDEVICEMODULE_RpGeometry_RpWorldSector_Copy", expect = "8B 4C 24 0C 8B 44 24 08")]
pub fn world_device_obj_copy(dst: GPtr<u8>, src: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    wr::<u32>(dst, offset as isize, rd::<u32>(src, offset as isize));
    dst
}

/// `cb_RXWORLDDEVICEMODULE_RwEngine_Open` (0x758890): counts the instance, returns `instance`.
#[hook(addr = 0x758890, conv = cdecl, name = "cb_RXWORLDDEVICEMODULE_RwEngine_Open", expect = "A1 E4 26 C9 00")]
pub fn world_device_module_open(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    WORLD_DEVICE_INSTANCES.set(WORLD_DEVICE_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_RXWORLDDEVICEMODULE_RwEngine_Close` (0x7588A0): decrements the count, returns `instance`.
#[hook(addr = 0x7588A0, conv = cdecl, name = "cb_RXWORLDDEVICEMODULE_RwEngine_Close", expect = "A1 E4 26 C9 00")]
pub fn world_device_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    WORLD_DEVICE_INSTANCES.set(WORLD_DEVICE_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `cb_WORLDOBJMODULE_RwCamera_Ctor(camera, offset, size)` (0x7503E0): sector array, capacity, count
/// cleared; saves the camera's callbacks +0x18, +0x1C, +0x10 in ext +0x10, +0x14, +0x18 and installs
/// 0x750480 (+0x10), 0x750430 (+0x18), 0x750460 (+0x1C); world (+0xC) NULL. Returns `camera`.
#[hook(addr = 0x7503E0, conv = cdecl, name = "cb_WORLDOBJMODULE_RwCamera_Ctor", expect = "8B 44 24 04 8B 0D A4 25 C9 00")]
pub fn world_obj_camera_ctor(camera: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let c = camera_ext(camera);
    let cam = RwCamera::from(camera);
    c.sectors().clear();
    c.capacity().write(0);
    c.count().write(0);
    c.saved_begin_update().write(cam.begin_update().read());
    c.saved_end_update().write(cam.end_update().read());
    c.saved_sync().write(sync_callback(cam.object()).read());
    sync_callback(cam.object()).write(0x750480);
    cam.begin_update().write(0x750430);
    cam.end_update().write(0x750460);
    c.world().clear();
    camera
}

/// `cb_WORLDOBJMODULE_RwCamera_Dtor(camera, offset, size)` (0x750760): frees the sector array when
/// present, clears array / capacity / count, restores the three saved camera callbacks. Returns
/// `camera`.
#[hook(addr = 0x750760, conv = cdecl, name = "cb_WORLDOBJMODULE_RwCamera_Dtor", expect = "A1 A4 25 C9 00")]
pub fn world_obj_camera_dtor(camera: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let c = camera_ext(camera);
    let cam = RwCamera::from(camera);
    let sectors = c.sectors().read();
    if !sectors.is_null() {
        rw_free(sectors);
    }
    let begin_update = c.saved_begin_update().read();
    c.sectors().clear();
    c.capacity().write(0);
    c.count().write(0);
    cam.begin_update().write(begin_update);
    cam.end_update().write(c.saved_end_update().read());
    sync_callback(cam.object()).write(c.saved_sync().read());
    camera
}

/// `cb_WORLDOBJMODULE_RwCamera_Copy(dst, src, offset, size)` (0x750710): clears the copy's sector
/// array / capacity / count; when the source is in a world, updates the copy's frame objects (if it
/// has a frame) and stores the world. Returns `dst`.
#[hook(addr = 0x750710, conv = cdecl, name = "cb_WORLDOBJMODULE_RwCamera_Copy", expect = "8B 0D A4 25 C9 00")]
pub fn world_obj_camera_copy(dst: GPtr<u8>, src: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let d = camera_ext(dst);
    let s = camera_ext(src);
    d.sectors().clear();
    d.capacity().write(0);
    d.count().write(0);
    if let Some(world) = s.world().read() {
        let d = camera_ext(dst);
        let frame = RwCamera::from(dst).object().object().parent().read();
        if !frame.is_null() {
            frame_update_objects(frame);
        }
        d.world().set(world);
    }
    dst
}

/// `cb_WORLDOBJMODULE_RpAtomic_Ctor(atomic, offset, size)` (0x7507B0): world NULL, the atomic's
/// render frame (u16 +0x60) = `u16 [G+8] - 1`, saves the frame-sync callback (+0x10) and installs
/// 0x7507E0. Returns `atomic`.
#[hook(addr = 0x7507B0, conv = cdecl, name = "cb_WORLDOBJMODULE_RpAtomic_Ctor", expect = "8B 44 24 04 8B 0D A8 25 C9 00")]
pub fn world_obj_atomic_ctor(atomic: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let a = object_ext(atomic, &ATOMIC_WORLD_OFFSET);
    a.world().clear();
    let render_frame = rw_globals().render_frame().read().wrapping_sub(1);
    let atom = RpAtomic::from(atomic);
    atom.render_frame().write(render_frame);
    a.saved_sync().write(sync_callback(atom.object()).read());
    sync_callback(atom.object()).write(0x7507E0);
    atomic
}

/// Unlinks every tie of an atomic's (`light` false) or a light's tie list from both lists and returns
/// it to the atomic-tie or the light-tie freelist. An atomic's ties whose object or sector is NULL stay
/// linked. A light tie is laid out as an atomic tie.
pub(crate) fn free_ties(list: RwLinkList, light: bool) {
    let head = list.link();
    let mut l = head.next().get().ptr();
    while a32(l) != a32(head.ptr()) {
        let tie = tie_of_atomic_link(l);
        let next = RwLlLink::from(l).next().get().ptr();
        if light || (tie.atomic().is_some() && tie.world_sector().is_some()) {
            llink::remove_reread(tie.world_sector_in_atomic());
            llink::remove_reread(tie.atomic_in_world_sector());
            let m = world_obj_globals();
            let free_list = if light { m.light_tie_free_list() } else { m.atomic_tie_free_list() };
            rw_memory_free(free_list.get().ptr(), tie.ptr());
        }
        l = next;
    }
}

/// `cb_WORLDOBJMODULE_RpAtomic_Dtor(atomic, offset, size)` (0x7509B0): frees the atomic's ties (list
/// at +0x64; only ties whose object and sector are set) to the atomic-tie freelist, restores the saved
/// frame-sync callback. Returns `atomic`.
#[hook(addr = 0x7509B0, conv = cdecl, name = "cb_WORLDOBJMODULE_RpAtomic_Dtor", expect = "A1 A8 25 C9 00")]
pub fn world_obj_atomic_dtor(atomic: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let a = object_ext(atomic, &ATOMIC_WORLD_OFFSET);
    let atom = RpAtomic::from(atomic);
    free_ties(atom.ll_world_sectors_in_atomic(), false);
    sync_callback(atom.object()).write(a.saved_sync().read());
    atomic
}

/// `cb_WORLDOBJMODULE_RpAtomic_Copy(dst, src, offset, size)` (0x7509A0): returns `dst`.
#[hook(addr = 0x7509A0, conv = cdecl, name = "cb_WORLDOBJMODULE_RpAtomic_Copy", expect = "8B 44 24 04 C3")]
pub fn world_obj_atomic_copy(dst: GPtr<u8>, _src: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    dst
}

/// `cb_WORLDOBJMODULE_RpClump_Ctor(clump, offset, size)` (0x750A30): world NULL, +4 = `O+8`. Returns
/// `clump`.
#[hook(addr = 0x750A30, conv = cdecl, name = "cb_WORLDOBJMODULE_RpClump_Ctor", expect = "8B 44 24 04 8B 0D AC 25 C9 00")]
pub fn world_obj_clump_ctor(clump: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let c = clump_ext(clump);
    c.world().clear();
    c.clump_world().write(world_obj_globals().clump_world().read());
    clump
}

/// `cb_WORLDOBJMODULE_RpClump_Copy(dst, src, offset, size)` (0x750A60): when the source clump is in a
/// world, `RpWorldAddClump(world, dst)`. Returns `dst`.
#[hook(addr = 0x750A60, conv = cdecl, name = "cb_WORLDOBJMODULE_RpClump_Copy", expect = "8B 44 24 08 8B 0D AC 25 C9 00")]
pub fn world_obj_clump_copy(dst: GPtr<u8>, src: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    if let Some(world) = clump_ext(src).world().read() {
        world_add_clump(world.ptr(), dst);
    }
    dst
}

/// `cb_WORLDOBJMODULE_RpClump_Dtor(clump, offset, size)` (0x750A90): returns `clump`.
#[hook(addr = 0x750A90, conv = cdecl, name = "cb_WORLDOBJMODULE_RpClump_Dtor", expect = "8B 44 24 04 C3")]
pub fn world_obj_clump_dtor(clump: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    clump
}

/// `cb_WORLDOBJMODULE_RpLight_Ctor(light, offset, size)` (0x750AA0): world NULL, saves the light's
/// frame-sync callback (+0x10) and installs 0x750AC0. Returns `light`.
#[hook(addr = 0x750AA0, conv = cdecl, name = "cb_WORLDOBJMODULE_RpLight_Ctor", expect = "8B 44 24 04 8B 0D B0 25 C9 00")]
pub fn world_obj_light_ctor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let l = object_ext(light, &LIGHT_WORLD_OFFSET);
    let object = RpLight::from(light).object();
    l.world().clear();
    l.saved_sync().write(sync_callback(object).read());
    sync_callback(object).write(0x750AC0);
    light
}

/// `cb_WORLDOBJMODULE_RpLight_Dtor(light, offset, size)` (0x750D30): unlinks every tie of the light's
/// tie list (+0x2C; no object/sector check) and returns it to the light-tie freelist (`O+4`). The
/// saved frame-sync callback is not restored. Returns `light`.
#[hook(addr = 0x750D30, conv = cdecl, name = "cb_WORLDOBJMODULE_RpLight_Dtor", expect = "53 8B 5C 24 08")]
pub fn world_obj_light_dtor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    free_ties(RpLight::from(light).world_sectors_in_light(), true);
    light
}

/// `cb_WORLDOBJMODULE_RpLight_Copy(dst, src, offset, size)` (0x750CD0): when the source light is in a
/// world, the copy gets the world and is linked (link at +0x34) at the head of the world's directional
/// list (`world+0x3C`, subtype < 0x80) or, after `RwFrameUpdateObjects` of its frame when it has one,
/// of the local list (`world+0x34`). Returns `dst`.
#[hook(addr = 0x750CD0, conv = cdecl, name = "cb_WORLDOBJMODULE_RpLight_Copy", expect = "A1 B0 25 C9 00")]
pub fn world_obj_light_copy(dst: GPtr<u8>, src: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let Some(world) = object_ext(src, &LIGHT_WORLD_OFFSET).world().read() else {
        return dst;
    };
    object_ext(dst, &LIGHT_WORLD_OFFSET).world().set(world);
    let light = RpLight::from(dst);
    let list = if light.object().object().sub_type().read() < 0x80 {
        world.directional_light_list()
    } else {
        let frame = light.object().object().parent().read();
        if !frame.is_null() {
            frame_update_objects(frame);
        }
        world.light_list()
    };
    let head = list.link();
    let link = light.in_world();
    let first = head.next().read();
    link.prev().set(head);
    link.next().write(first);
    head.next().get().prev().set(link);
    head.next().set(link);
    dst
}

/// `cb_CLUMPMODULE_RwEngine_Close(instance, offset, size)` (0x749480): destroys every used clump
/// (`RwFreeListForAllUsed(clump freelist, _rpClumpDestructor 0x749520, NULL)`) and atomic
/// (`.., 0x7496A0, NULL`), then destroys the atomic freelist and the clump freelist, clears both and
/// decrements the clump module count. Returns `instance`.
#[hook(addr = 0x749480, conv = cdecl, name = "cb_CLUMPMODULE_RwEngine_Close", expect = "A1 AC 24 C9 00")]
pub fn clump_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    free_list_for_all_used(clump_globals().clump_free_list().get().ptr(), 0x749520, 0);
    free_list_for_all_used(clump_globals().atomic_free_list().get().ptr(), 0x7496A0, 0);
    free_list_destroy(clump_globals().atomic_free_list().get().ptr());
    free_list_destroy(clump_globals().clump_free_list().get().ptr());
    clump_globals().atomic_free_list().clear();
    clump_globals().clump_free_list().clear();
    CLUMP_OPEN_COUNT.set(CLUMP_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

orig! {
    /// The camera's previous begin/end update callback (stored in its world extension)
    fn call_camera_update(f: u32, camera: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
}

use crate::bindings::frame_get_ltm;
orig! {
    /// The camera's previous frame-sync callback (world extension +0x18)
    fn call_camera_sync(f: u32, camera: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// A standard function `(out, inout, n)` called through its stored pointer
    fn call_std(f: u32, out: u32, inout: u32, n: i32) -> i32 = cdecl dyn => unported;
}

/// A float the original loads as a dword.
fn float_bits(f: Field<f32>) -> f32 {
    f32::from_bits(f.bits().read())
}

/// The corner of `bbox` a frustum plane's closest-corner index picks (0 `sup`, 1 `inf`).
fn bbox_corner(bbox: RwBBox, index: Field<u8>) -> sa_core::views::RwV3d {
    bbox.sup().offset(index.read() as isize)
}

/// `_rpWorldObjCameraSync(camera)` (0x750480, the world-object camera frame-sync callback): the
/// previous sync first (0 → 0). With a world, the camera's sector list (extension +0 array, +4
/// capacity, +8 count) is rebuilt by walking the world's sector tree: a leaf (type < 0) is listed
/// when no frustum plane (camera +0x94, 0x14 each: normal, distance, closest-corner indices) has
/// its closest bounding-box corner in front (`n·c - d` as a float whose bits are > 0); a plane
/// sector (type = axis offset) is descended by the camera frustum's box (camera +0x10C sup, +0x118
/// inf) against the sector's left/right values, both sides when the box straddles them (the near
/// side first: the side holding the camera position, reversed for back-to-front worlds). The list
/// grows by 50 (`(capacity + 50) * 4`, hint 0x1030507; failure reports `{2, E_RW_NOMEM}` and keeps
/// what was listed). Finally the stored `RENDERF2B` hint standard function (`G + 0xA0`, read
/// before the walk) gets `(0, 0, renderOrder == 1)`. Returns the camera. The arithmetic is f32 (the
/// x87 runs at 24-bit precision here). Written by STD-3, unverified.
#[hook(addr = 0x750480, conv = cdecl, name = "_rpWorldObjCameraSync", expect = "A1 A4 25 C9 00 81 EC 44 01 00 00")]
pub fn world_camera_sync(camera: GPtr<u8>) -> GPtr<u8> {
    let ext = camera_ext(camera);
    if call_camera_sync(ext.saved_sync().read(), camera).is_null() {
        return GPtr::NULL;
    }
    let Some(world) = ext.world().read() else {
        return camera;
    };
    let hint = rw_globals().std_func().at(STD_HINT_RENDER_F2B).read();
    let cam = RwCamera::from(camera);
    let ltm = sa_core::views::RwMatrix::from(frame_get_ltm(cam.object().object().parent().read()));
    let v3 = |v: sa_core::views::RwV3d| [float_bits(v.x()), float_bits(v.y()), float_bits(v.z())];
    let pos = v3(ltm.pos());
    let inf = v3(cam.frustum_bound_box().inf());
    let sup = v3(cam.frustum_bound_box().sup());
    let b2f = world.render_order().read() == 2;
    let mut count: u32 = 0;
    // the original keeps the pending sectors in a frame array (index 0 never written)
    let mut stack = [0u32; 64];
    let mut top: usize = 0;
    let mut sector = world.root_sector().get().ptr();
    let mut failed = false;
    loop {
        let ty = RpSector::from(sector).kind().read();
        if ty < 0 {
            let bbox = RpWorldSector::from(sector).bounding_box();
            let mut inside = true;
            for i in 0..6 {
                let pl = cam.frustum_planes().at(i);
                let x = float_bits(bbox_corner(bbox, pl.closest_x()).x());
                let y = float_bits(bbox_corner(bbox, pl.closest_y()).y());
                let z = float_bits(bbox_corner(bbox, pl.closest_z()).z());
                let n = pl.plane().normal();
                let v = float_bits(n.y()) * y + float_bits(n.x()) * x + float_bits(n.z()) * z
                    - float_bits(pl.plane().distance());
                if (v.to_bits() as i32) > 0 {
                    inside = false;
                    break;
                }
            }
            if inside {
                if count >= ext.capacity().read() {
                    let size = ext.capacity().read().wrapping_mul(4).wrapping_add(0xC8);
                    let old = ext.sectors().read();
                    let n = if old.is_null() { rw_malloc(size, 0x103_0507) } else { rw_realloc(old, size, 0x103_0507) };
                    if n.is_null() {
                        world_error2(0x8000_0013, size);
                        failed = true;
                    } else {
                        ext.sectors().write(n);
                        ext.capacity().write(ext.capacity().read().wrapping_add(0x32));
                    }
                }
                if failed {
                    break;
                }
                Field::<u32>::at(ext.sectors().read().byte_add(4 * count as isize)).write(a32(sector));
                count += 1;
            }
            sector = p8(stack[top]);
            if top == 0 {
                break;
            }
            top -= 1;
            continue;
        }
        let a = (ty / 4) as usize;
        let plane = RpPlaneSector::from(sector);
        let t1 = inf[a] - float_bits(plane.left_value());
        let t2 = float_bits(plane.right_value()) - sup[a];
        if (t1.to_bits() as i32) < 0 && (t2.to_bits() as i32) < 0 {
            let beyond = pos[a] > float_bits(plane.value());
            if beyond != b2f {
                top += 1;
                stack[top] = a32(plane.left_sub_tree().get().ptr());
                sector = plane.right_sub_tree().get().ptr();
            } else {
                top += 1;
                stack[top] = a32(plane.right_sub_tree().get().ptr());
                sector = plane.left_sub_tree().get().ptr();
            }
        } else if (t1.to_bits() as i32) >= 0 {
            sector = plane.right_sub_tree().get().ptr();
        } else {
            sector = plane.left_sub_tree().get().ptr();
        }
    }
    ext.count().write(count);
    call_std(hint, 0, 0, (world.render_order().read() == 1) as i32);
    camera
}

/// The world camera begin update (0x750430, installed by the world-object camera constructor):
/// `G->curWorld` (+4) = the camera's world (extension +0xC), `G->renderFrame` (u16 +8) += 1, then
/// a tail jump to the previous begin update (extension +0x10). Written by STD-3, unverified.
#[hook(addr = 0x750430, conv = cdecl, name = "_rpWorldObjCameraBeginUpdate", expect = "8B 4C 24 04 A1 A4 25 C9 00")]
pub fn world_camera_begin_update(camera: GPtr<u8>) -> GPtr<u8> {
    let ext = camera_ext(camera);
    rw_globals().cur_world().write(ext.world().read());
    rw_globals().render_frame().update(|f| f.wrapping_add(1));
    call_camera_update(ext.saved_begin_update().read(), camera)
}

/// The world camera end update (0x750460): `G->curWorld = NULL`, then a tail jump to the previous
/// end update (extension +0x14). Written by STD-3, unverified.
#[hook(addr = 0x750460, conv = cdecl, name = "_rpWorldObjCameraEndUpdate", expect = "8B 15 24 7B C9 00")]
pub fn world_camera_end_update(camera: GPtr<u8>) -> GPtr<u8> {
    let ext = camera_ext(camera);
    rw_globals().cur_world().clear();
    call_camera_update(ext.saved_end_update().read(), camera)
}

/// `RpWorldSetDefaultSectorPipeline(pipeline)` (0x75E270): the pipe module's current sector
/// pipeline becomes `pipeline`, or the platform one for NULL; returns it (STD-3,
/// written, unverified).
#[hook(addr = 0x75E270, conv = cdecl, name = "RpWorldSetDefaultSectorPipeline", expect = "8B 44 24 04 85 C0")]
pub fn world_set_default_sector_pipeline(p: GPtr<u8>) -> GPtr<u8> {
    let m = pipe_globals();
    let v = if p.is_null() { m.platform_world_sector_pipeline().read() } else { p };
    m.current_world_sector_pipeline().write(v);
    v
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_WORLD_SET_DEFAULT_SECTOR_PIPELINE,
    HOOK_WORLD_CAMERA_SYNC,
    HOOK_WORLD_CAMERA_BEGIN_UPDATE,
    HOOK_WORLD_CAMERA_END_UPDATE,
    HOOK_RP_WORLD_PLUGIN_ATTACH,
    HOOK_WORLD_MODULE_OPEN,
    HOOK_WORLD_MODULE_CLOSE,
    HOOK_SECTOR_MODULE_OPEN,
    HOOK_SECTOR_MODULE_CLOSE,
    HOOK_BINWORLD_MODULE_OPEN,
    HOOK_BINWORLD_MODULE_CLOSE,
    HOOK_RP_WORLD_OBJ_REGISTER_PLUGINS,
    HOOK_RP_WORLD_OBJ_DUMMY_TRUE,
    HOOK_WORLD_OBJ_MODULE_OPEN,
    HOOK_WORLD_OBJ_MODULE_CLOSE,
    HOOK_RP_WORLD_SECTOR_REGISTER_PLUGIN,
    HOOK_RP_WORLD_SECTOR_REGISTER_PLUGIN_STREAM,
    HOOK_RP_WORLD_REGISTER_PLUGIN,
    HOOK_RP_WORLD_REGISTER_PLUGIN_STREAM,
    HOOK_RP_WORLD_PIPE_OPEN,
    HOOK_RP_WORLD_PIPE_CLOSE,
    HOOK_RP_WORLD_PIPE_DUMMY_TRUE,
    HOOK_RP_WORLD_DEVICE_REGISTER_PLUGINS,
    HOOK_RP_WORLD_DEVICE_REGISTER_PLUGINS2,
    HOOK_WORLD_DEVICE_OBJ_CTOR,
    HOOK_WORLD_DEVICE_OBJ_DTOR,
    HOOK_WORLD_DEVICE_OBJ_COPY,
    HOOK_WORLD_DEVICE_MODULE_OPEN,
    HOOK_WORLD_DEVICE_MODULE_CLOSE,
    HOOK_WORLD_OBJ_CAMERA_CTOR,
    HOOK_WORLD_OBJ_CAMERA_DTOR,
    HOOK_WORLD_OBJ_CAMERA_COPY,
    HOOK_WORLD_OBJ_ATOMIC_CTOR,
    HOOK_WORLD_OBJ_ATOMIC_DTOR,
    HOOK_WORLD_OBJ_ATOMIC_COPY,
    HOOK_WORLD_OBJ_CLUMP_CTOR,
    HOOK_WORLD_OBJ_CLUMP_COPY,
    HOOK_WORLD_OBJ_CLUMP_DTOR,
    HOOK_WORLD_OBJ_LIGHT_CTOR,
    HOOK_WORLD_OBJ_LIGHT_DTOR,
    HOOK_WORLD_OBJ_LIGHT_COPY,
    HOOK_CLUMP_MODULE_CLOSE,
];

/// Every `#[native]` of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_RP_WORLD_PIPE_DUMMY_VOID];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = WORLDPLUGIN_GLOBALS;
