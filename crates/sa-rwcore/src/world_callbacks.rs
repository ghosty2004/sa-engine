//! World callbacks RenderWare keeps as pointers: the sector render callbacks (`RpWorldSectorRender`, the default
//! sector render callback, `_rpWorldRenderSectorCB`), the world-add / world-remove callbacks of atomics, cameras and
//! lights, the bin-mesh and right-to-render sector / world stream callbacks and the geometry sort-by-material compare.
//! Ported from the 1.0 US bytes (RenderWare is not reversed in gta-reversed).

use sa_core::view::View;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{
    atomic_get_world_bounding_sphere, rw_frame_update_objects, rw_stream_write_int32, rx_pipeline_execute,
};
use crate::common::{module, p8, plugin_data, rd, rw_globals, wr};
use crate::d3d9native::world_sector_get_world;
use crate::mesh::rp_mesh_read_call;
use crate::worldplugin::{
    ATOMIC_WORLD_OFFSET, CAMERA_WORLD_OFFSET, LIGHT_WORLD_OFFSET, PIPE_MODULE, free_ties,
};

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

/// The current world (`RwGlobals` +4).
fn cur_world() -> GPtr<u8> {
    p8(rd::<u32>(rw_globals().ptr(), 4))
}

/// `stream` when `ok` is non-zero, else null (the `neg; sbb; and` of the stream callbacks).
fn stream_if(ok: bool, stream: GPtr<u8>) -> GPtr<u8> {
    if ok { stream } else { GPtr::NULL }
}

/// `RpWorldSectorRender(sector)` (0x761C50): a tail call of the current world's render callback (+0x68).
#[hook(addr = 0x761C50, conv = cdecl, name = "RpWorldSectorRender", expect = "A1 24 7B C9 00 8B 48 04 FF 61 68",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "renders a world sector")]
pub fn rp_world_sector_render(sector: GPtr<u8>) -> GPtr<u8> {
    call_sector_render_cb(rd::<u32>(cur_world(), 0x68), sector)
}

/// `_rpSectorDefaultRenderCallBack(sector)` (0x74EEC0): a sector without triangles (u16 +0x84) is returned as is;
/// else its pipeline (+0x7C), the current world's sector pipeline (+0x6C) or the default one (pipe module +0x40) is
/// executed on it (`RxPipelineExecute(pipeline, sector, TRUE)`); the sector on success, else null.
#[hook(addr = 0x74EEC0, conv = cdecl, name = "_rpSectorDefaultRenderCallBack", expect = "56 8B 74 24 08 66 83 BE 84 00 00 00 00",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "renders a world sector")]
pub fn sector_default_render_callback(sector: GPtr<u8>) -> GPtr<u8> {
    if rd::<u16>(sector, 0x84) == 0 {
        return sector;
    }
    let mut pipe = rd::<u32>(sector, 0x7C);
    if pipe == 0 {
        pipe = rd::<u32>(cur_world(), 0x6C);
        if pipe == 0 {
            pipe = rd::<u32>(module(PIPE_MODULE), 0x40);
        }
    }
    stream_if(!rx_pipeline_execute(p8(pipe), sector, 1).is_null(), sector)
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
    let head = sector.byte_add(0x38);
    let mut l = p8(rd::<u32>(sector, 0x38));
    while l != head {
        let atomic = p8(rd::<u32>(l, 8));
        if rd::<u8>(atomic, 2) & 4 != 0 && rd::<u16>(atomic, 0x60) != rd::<u16>(rw_globals().ptr(), 8) {
            let sphere = atomic_get_world_bounding_sphere(atomic);
            if camera_frustum_test_sphere(p8(rd::<u32>(rw_globals().ptr(), 0)), sphere) != 0 {
                call_atomic_render_cb(rd::<u32>(atomic, 0x48), atomic);
            }
            wr::<u16>(atomic, 0x60, rd::<u16>(rw_globals().ptr(), 8));
        }
        l = p8(rd::<u32>(l, 0));
    }
    sector
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamWrite(stream, len, sector, offset, size)` (0x750EA0): `_rpMeshWrite` of the
/// sector's mesh header (+0x78) with the material list of its world (+0x10).
#[hook(addr = 0x750EA0, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamWrite", expect = "56 8B 74 24 10 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn binmesh_sector_stream_write(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let world = world_sector_get_world(sector);
    mesh_write(p8(rd::<u32>(sector, 0x78)), world, stream, world.byte_add(0x10))
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamRead(stream, len, sector, offset, size)` (0x750ED0): the sector's mesh header
/// (+0x78) from `_rpMeshRead` with its world's material list; the stream, or null when the read failed.
#[hook(addr = 0x750ED0, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamRead", expect = "56 8B 74 24 10 57 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes", note = "reads a stream, allocates the mesh header")]
pub fn binmesh_sector_stream_read(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let world = world_sector_get_world(sector);
    let mesh = rp_mesh_read_call(stream, world, world.byte_add(0x10));
    wr::<u32>(sector, 0x78, mesh.addr() as u32);
    stream_if(!mesh.is_null(), stream)
}

/// `cb_BINMESHPLUGIN_RpWorldSector_StreamGetSize(sector, offset, size)` (0x750F00): `_rpMeshSize` of the sector's mesh
/// header with its world.
#[hook(addr = 0x750F00, conv = cdecl, name = "cb_BINMESHPLUGIN_RpWorldSector_StreamGetSize", expect = "56 8B 74 24 08 56 E8",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn binmesh_sector_stream_get_size(sector: GPtr<u8>, _offset: i32, _size: i32) -> u32 {
    let world = world_sector_get_world(sector);
    mesh_size(p8(rd::<u32>(sector, 0x78)), world)
}

/// `_rpWorldAddAtomicSetWorldCB(atomic, world)` (0x751390): the atomic's frame (+4) is updated when it has one, then
/// the atomic's world extension gets `world`; returns the atomic.
#[hook(addr = 0x751390, conv = cdecl, name = "_rpWorldAddAtomicSetWorldCB", expect = "A1 A8 25 C9 00 56 8B 74 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_add_atomic_set_world_cb(atomic: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = plugin_data(atomic, &ATOMIC_WORLD_OFFSET);
    let frame = p8(rd::<u32>(atomic, 4));
    if !frame.is_null() {
        rw_frame_update_objects(frame);
    }
    wr::<u32>(e, 0, world.addr() as u32);
    atomic
}

/// `_rpWorldAddCameraCB(camera, world)` (0x751420): as `_rpWorldAddAtomicSetWorldCB` for a camera (the world word at
/// +0xC of its world extension); returns the camera.
#[hook(addr = 0x751420, conv = cdecl, name = "_rpWorldAddCameraCB", expect = "A1 A4 25 C9 00 56 8B 74 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_add_camera_cb(camera: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = plugin_data(camera, &CAMERA_WORLD_OFFSET);
    let frame = p8(rd::<u32>(camera, 4));
    if !frame.is_null() {
        rw_frame_update_objects(frame);
    }
    wr::<u32>(e, 0xC, world.addr() as u32);
    camera
}

/// `_rpWorldRemoveAtomicCB(atomic, world)` (0x751500): an atomic in `world` frees its resource entry (+0x14) and its
/// sector ties (only those whose object and sector are set) and leaves the world; returns the atomic.
#[hook(addr = 0x751500, conv = cdecl, name = "_rpWorldRemoveAtomicCB", expect = "A1 A8 25 C9 00 53 8B 5C 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_remove_atomic_cb(atomic: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = plugin_data(atomic, &ATOMIC_WORLD_OFFSET);
    if !e.is_null() && world.addr() as u32 == rd::<u32>(e, 0) {
        let res = p8(rd::<u32>(atomic, 0x14));
        if !res.is_null() {
            crate::bindings::resources_free_res_entry(res);
        }
        free_ties(atomic, 0x64, 0, true);
        wr::<u32>(e, 0, 0);
    }
    atomic
}

/// `_rpWorldRemoveLightCB(light, world)` (0x7515A0): a light in `world` leaves it, frees every sector tie (ring
/// +0x2C) to the light-tie freelist and unlinks its own world link (+0x34); returns the light.
#[hook(addr = 0x7515A0, conv = cdecl, name = "_rpWorldRemoveLightCB", expect = "A1 B0 25 C9 00 53 8B 5C 24 08",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn world_remove_light_cb(light: GPtr<u8>, world: GPtr<u8>) -> GPtr<u8> {
    let e = plugin_data(light, &LIGHT_WORLD_OFFSET);
    if !e.is_null() && world.addr() as u32 == rd::<u32>(e, 0) {
        wr::<u32>(e, 0, 0);
        free_ties(light, 0x2C, 4, false);
        let (n, p) = (rd::<u32>(light, 0x34), rd::<u32>(light, 0x38));
        wr::<u32>(p8(p), 0, n);
        let (n, p) = (rd::<u32>(light, 0x34), rd::<u32>(light, 0x38));
        wr::<u32>(p8(n), 4, p);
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
    write_pipeline_rights(stream, p8(rd::<u32>(world, 0x6C)))
}

/// `cb_RIGHTTORENDER_RpWorldSector_StreamWrite(stream, len, sector, offset, size)` (0x761E40): the plugin id and data
/// of the sector's pipeline (+0x7C).
#[hook(addr = 0x761E40, conv = cdecl, name = "cb_RIGHTTORENDER_RpWorldSector_StreamWrite", expect = "56 8B 74 24 08 57 8B 7C 24 14 6A 04 8B 47 7C",
       unverified = "frontier2-rw1", route = "L2", hazards = "none")]
pub fn rights_sector_stream_write(stream: GPtr<u8>, _len: i32, sector: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    write_pipeline_rights(stream, p8(rd::<u32>(sector, 0x7C)))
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
