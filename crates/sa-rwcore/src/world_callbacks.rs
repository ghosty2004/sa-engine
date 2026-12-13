//! World callbacks RenderWare keeps as pointers: the sector render callbacks (`RpWorldSectorRender`, the default
//! sector render callback, `_rpWorldRenderSectorCB`), the world-add / world-remove callbacks of atomics, cameras and
//! lights, the bin-mesh and right-to-render sector / world stream callbacks and the geometry sort-by-material compare.
//! Ported from the 1.0 US bytes (RenderWare is not reversed in gta-reversed).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::{RpAtomic, RwLlLink};
use sa_core::{hook, orig};

use crate::atomic::ATOMIC_RENDER;
use crate::bindings::{
    atomic_get_world_bounding_sphere, rw_frame_update_objects, rw_stream_write_int32, rx_pipeline_execute,
};
use crate::common::{llink, rd, rw_globals};
use crate::d3d9native::world_sector_get_world;
use crate::engine::pipe_globals;
use crate::mesh::rp_mesh_read_call;
use crate::views::{RpLight, RpTie, RpWorld, RpWorldSector, RwCamera};
use crate::worldplugin::{ATOMIC_WORLD_OFFSET, LIGHT_WORLD_OFFSET, camera_ext, free_ties, object_ext};

use crate::bindings::camera_frustum_test_sphere;
orig! {
    /// A world's sector render callback `(sector)` (`RpWorld` +0x68)
    fn call_sector_render_cb(f: u32, sector: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// An atomic's render callback `(atomic)` (+0x48)
    fn call_atomic_render_cb(f: u32, atomic: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// `_rpMeshWrite(header, object, stream, matList)` (0x758D70)
    fn mesh_write(h: GPtr<u8>, obj: GPtr<u8>, s: GPtr<u8>, ml: GPtr<u8>) -> GPtr<u8> = cdecl 0x758D70 => crate::mesh::rp_mesh_write;
    /// `_rpMeshSize(header, object)` (0x759090)
    fn mesh_size(h: GPtr<u8>, obj: GPtr<u8>) -> u32 = cdecl 0x759090 => crate::core5::mesh_size;
}

fn cur_world() -> RpWorld {
    rw_globals().cur_world().get()
}

/// The world a sector belongs to.
fn sector_world(sector: GPtr<u8>) -> RpWorld {
    RpWorld::from(world_sector_get_world(sector))
}

/// `stream` when `ok` is non-zero, else null (the `neg; sbb; and` of the stream callbacks).
fn stream_if(ok: bool, stream: GPtr<u8>) -> GPtr<u8> {
    if ok { stream } else { GPtr::NULL }
}

/// `RpWorldSectorRender(sector)` (0x761C50): a tail call of the current world's render callback (+0x68).
#[hook(addr = 0x761C50, conv = cdecl, name = "RpWorldSectorRender", expect = "A1 24 7B C9 00 8B 48 04 FF 61 68",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "renders a world sector")]
pub fn rp_world_sector_render(sector: GPtr<u8>) -> GPtr<u8> {
    call_sector_render_cb(cur_world().render_call_back().read(), sector)
}

/// `_rpSectorDefaultRenderCallBack(sector)` (0x74EEC0): a sector without triangles (u16 +0x84) is returned as is;
/// else its pipeline (+0x7C), the current world's sector pipeline (+0x6C) or the default one (pipe module +0x40) is
/// executed on it (`RxPipelineExecute(pipeline, sector, TRUE)`); the sector on success, else null.
#[hook(addr = 0x74EEC0, conv = cdecl, name = "_rpSectorDefaultRenderCallBack", expect = "56 8B 74 24 08 66 83 BE 84 00 00 00 00",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "renders a world sector")]
pub fn sector_default_render_callback(sector: GPtr<u8>) -> GPtr<u8> {
    let s = RpWorldSector::from(sector);
    if s.num_triangles().read() == 0 {
        return sector;
    }
    let mut pipe = s.pipeline().read();
    if pipe.is_null() {
        pipe = cur_world().pipeline().read();
        if pipe.is_null() {
            pipe = pipe_globals().current_world_sector_pipeline().read();
        }
    }
    stream_if(!rx_pipeline_execute(pipe, sector, 1).is_null(), sector)
}

/// `_rpWorldRenderSectorCB(sector, data)` (0x74F590): `RpWorldSectorRender`; when it succeeds, every atomic tied to
/// the sector (ties ring +0x38, atomic at tie +8) with the render flag (byte +2 bit 2) not yet rendered this frame
/// (u16 +0x60 against `RwGlobals` +8) is rendered through its callback (+0x48) when its world bounding sphere is in
/// the current camera's frustum, and marked rendered either way. Returns the sector.
#[hook(addr = 0x74F590, conv = cdecl, name = "_rpWorldRenderSectorCB", expect = "53 8B 5C 24 08 55 57 53",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "renders a world sector and its atomics")]
pub fn world_render_sector_cb(sector: GPtr<u8>, _data: u32) -> GPtr<u8> {
    if rp_world_sector_render(sector).is_null() {
        return sector;
    }
    let head = RpWorldSector::from(sector).coll_atomics_in_world_sector().link().ptr();
    let mut l = llink::next(head);
    while l != head {
        let atomic = RpTie::from(l).atomic().get();
        if atomic.object().object().flags().read() & ATOMIC_RENDER != 0
            && atomic.render_frame().read() != rw_globals().render_frame().read()
        {
            let sphere = atomic_get_world_bounding_sphere(atomic.ptr());
            if camera_frustum_test_sphere(rw_globals().cur_camera().get().ptr(), sphere) != 0 {
                call_atomic_render_cb(atomic.render_callback().read(), atomic.ptr());
            }
            atomic.render_frame().write(rw_globals().render_frame().read());
        }
        l = RwLlLink::from(l).next().get().ptr();
    }
    sector
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamWrite(stream, len, sector, offset, size)` (0x750EA0): `_rpMeshWrite` of the
/// sector's mesh header (+0x78) with the material list of its world (+0x10).
#[hook(addr = 0x750EA0, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamWrite", expect = "56 8B 74 24 10 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn binmesh_sector_stream_write(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let world = sector_world(sector);
    let mesh = RpWorldSector::from(sector).mesh().read();
    mesh_write(mesh.into(), world.ptr(), stream, world.material_list().ptr())
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamRead(stream, len, sector, offset, size)` (0x750ED0): the sector's mesh header
/// (+0x78) from `_rpMeshRead` with its world's material list; the stream, or null when the read failed.
#[hook(addr = 0x750ED0, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamRead", expect = "56 8B 74 24 10 57 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "reads a stream, allocates the mesh header")]
pub fn binmesh_sector_stream_read(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let world = sector_world(sector);
    let mesh = rp_mesh_read_call(stream, world.ptr(), world.material_list().ptr());
    RpWorldSector::from(sector).mesh().set_raw(mesh);
    stream_if(!mesh.is_null(), stream)
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamGetSize(sector, offset, size)` (0x750F00): `_rpMeshSize` of the sector's mesh
/// header with its world.
#[hook(addr = 0x750F00, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamGetSize", expect = "56 8B 74 24 08 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn binmesh_sector_stream_get_size(sector: GPtr<u8>, _offset: i32, _size: i32) -> u32 {
    let world = world_sector_get_world(sector);
    mesh_size(RpWorldSector::from(sector).mesh().read().into(), world)
}

/// `_rpWorldAddAtomicSetWorldCB(atomic, world)` (0x751390): the atomic's frame (+4) is updated when it has one, then
/// the atomic's world extension gets `world`; returns the atomic.
#[hook(addr = 0x751390, conv = cdecl, name = "_rpWorldAddAtomicSetWorldCB", expect = "A1 A8 25 C9 00 56 8B 74 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_add_atomic_set_world_cb(atomic: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = object_ext(atomic, &ATOMIC_WORLD_OFFSET);
    let frame = RpAtomic::from(atomic).object().object().parent().read();
    if !frame.is_null() {
        rw_frame_update_objects(frame);
    }
    e.world().set_raw(world);
    atomic
}

/// `_rpWorldAddCameraCB(camera, world)` (0x751420): as `_rpWorldAddAtomicSetWorldCB` for a camera (the world word at
/// +0xC of its world extension); returns the camera.
#[hook(addr = 0x751420, conv = cdecl, name = "_rpWorldAddCameraCB", expect = "A1 A4 25 C9 00 56 8B 74 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_add_camera_cb(camera: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = camera_ext(camera);
    let frame = RwCamera::from(camera).object().object().parent().read();
    if !frame.is_null() {
        rw_frame_update_objects(frame);
    }
    e.world().set_raw(world);
    camera
}

/// `_rpWorldRemoveAtomicCB(atomic, world)` (0x751500): an atomic in `world` frees its resource entry (+0x14) and its
/// sector ties (only those whose object and sector are set) and leaves the world; returns the atomic.
#[hook(addr = 0x751500, conv = cdecl, name = "_rpWorldRemoveAtomicCB", expect = "A1 A8 25 C9 00 53 8B 5C 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_remove_atomic_cb(atomic: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = object_ext(atomic, &ATOMIC_WORLD_OFFSET);
    if !e.ptr().is_null() && world == e.world().read() {
        let a = RpAtomic::from(atomic);
        let res = a.rep_entry().read();
        if !res.is_null() {
            crate::bindings::resources_free_res_entry(res);
        }
        free_ties(a.ll_world_sectors_in_atomic(), false);
        e.world().clear();
    }
    atomic
}

/// `_rpWorldRemoveLightCB(light, world)` (0x7515A0): a light in `world` leaves it, frees every sector tie (ring
/// +0x2C) to the light-tie freelist and unlinks its own world link (+0x34); returns the light.
#[hook(addr = 0x7515A0, conv = cdecl, name = "_rpWorldRemoveLightCB", expect = "A1 B0 25 C9 00 53 8B 5C 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_remove_light_cb(light: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = object_ext(light, &LIGHT_WORLD_OFFSET);
    if !e.ptr().is_null() && world == e.world().read() {
        e.world().clear();
        let l = RpLight::from(light);
        free_ties(l.world_sectors_in_light(), true);
        llink::remove_reread(l.in_world());
    }
    light
}

/// `_rpGeometrySortByMaterialCompare(a, b)` (0x75E230): by the signed word +4, then the unsigned word +6; 1, -1 or 0.
#[hook(addr = 0x75E230, conv = cdecl, name = "_rpGeometrySortByMaterialCompare", expect = "8B 54 24 04 56 8B 74 24 0C",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn geometry_sort_by_material_compare(a: GPtr<u8>, b: GPtr<u8>) -> i32 {
    let (x, y) = (rd::<i16>(a, 4), rd::<i16>(b, 4));
    if x != y {
        return if x > y { 1 } else { -1 };
    }
    let (x, y) = (rd::<u16>(a, 6), rd::<u16>(b, 6));
    if x > y {
        1
    } else if x < y {
        -1
    } else {
        0
    }
}

/// The two plugin words (+0x2C, +0x30) of `pipe`, written with `RwStreamWriteInt32`; the stream, or null when a write
/// failed (the second is not written then).
fn write_pipeline_rights(stream: GPtr<u8>, pipe: GPtr<u8>) -> GPtr<u8> {
    if rw_stream_write_int32(stream, pipe.byte_add(0x2C), 4).is_null() {
        return GPtr::NULL;
    }
    stream_if(!rw_stream_write_int32(stream, pipe.byte_add(0x30), 4).is_null(), stream)
}

/// `cb_RIGHTTORENDER_RpWorld_StreamWrite(stream, len, world, offset, size)` (0x761DA0): the plugin id and data of the
/// world's sector pipeline (+0x6C).
#[hook(addr = 0x761DA0, conv = cdecl, name = "cb_RIGHTTORENDER_RpWorld_StreamWrite", expect = "56 8B 74 24 08 57 8B 7C 24 14 6A 04 8B 47 6C",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn rights_world_stream_write(stream: GPtr<u8>, _len: i32, world: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    write_pipeline_rights(stream, RpWorld::from(world).pipeline().read())
}

/// `cb_RIGHTTORENDER_RpWorldSector_StreamWrite(stream, len, sector, offset, size)` (0x761E40): the plugin id and data
/// of the sector's pipeline (+0x7C).
#[hook(addr = 0x761E40, conv = cdecl, name = "cb_RIGHTTORENDER_RpWorldSector_StreamWrite", expect = "56 8B 74 24 08 57 8B 7C 24 14 6A 04 8B 47 7C",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn rights_sector_stream_write(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    write_pipeline_rights(stream, RpWorldSector::from(sector).pipeline().read())
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RP_WORLD_SECTOR_RENDER,
    HOOK_SECTOR_DEFAULT_RENDER_CALLBACK,
    HOOK_WORLD_RENDER_SECTOR_CB,
    HOOK_BINMESH_SECTOR_STREAM_WRITE,
    HOOK_BINMESH_SECTOR_STREAM_READ,
    HOOK_BINMESH_SECTOR_STREAM_GET_SIZE,
    HOOK_WORLD_ADD_ATOMIC_SET_WORLD_CB,
    HOOK_WORLD_ADD_CAMERA_CB,
    HOOK_WORLD_REMOVE_ATOMIC_CB,
    HOOK_WORLD_REMOVE_LIGHT_CB,
    HOOK_GEOMETRY_SORT_BY_MATERIAL_COMPARE,
    HOOK_RIGHTS_WORLD_STREAM_WRITE,
    HOOK_RIGHTS_SECTOR_STREAM_WRITE,
];
