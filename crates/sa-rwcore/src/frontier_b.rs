//! FRONTIER-2 lane B (batches `frontier2-b2`, `frontier2-b4`) and lane C (`frontier2-c17`: the RtDict stream read): RenderWare functions on the phase B frontier: world-sector teardown and
//! lookup (`_rpWorldSectorDeinstanceAll`, `_rpWorldSectorDestroyRecurse`, `RpWorldSectorGetWorld`,
//! `RwCameraForAllSectorsInFrustum`, `RpWorldAddClump`, the D3D9 geometry-list close), geometry / atomic helpers
//! (`_rpGeometryStructGetSize`, the geometry free helper, `RpAtomicInstance`), the UV-animation material plugin,
//! string streams, free lists and resources (`_rwSListGetNewEntry`, `RwFreeListForAllUsed`, `_rwResourcesClose`),
//! the image / format helpers (`_rwFileNameIsAbsolute`, the RGBA-to-pixel converter lookup, the same-depth image
//! copy, the MatFX bumped-texture check) and `_rwMatrixIdentityError`. Ported from the 1.0 US bytes (RenderWare is
//! not reversed in gta-reversed).

use sa_core::abi::{HookReg, NativeReg};
use sa_core::field::addr32 as a32;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::views::{RpClump, RwFrame, RwLlLink};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use sa_core::rdata::{FIFTY_SEVEN_POINT_295776, MINUS_PI, ONE, PI, TWO_PI};
use sa_core::views::{RpAtomic, RpGeometry, RwMatrix, RwTexture};

use crate::engine::pipe_globals;
use crate::geometry::geometry_registry;
use crate::plugin::{REGISTRY_ARRAY, REGISTRY_COUNT, REG_ENTRY_FREELIST};
use crate::views::{
    RpPlaneSector, RtDict, RtDictSchema, RwFreeList, RwFreeListBlock, RwImage, RwPluginRegEntry, RwPluginRegistry, RwSList, RpSector, RpTie, RpUVAnimCustomData, RpUVAnimKeyFrame, RpUVAnimMaterialExt, RpUVAnimParamKeyFrameData,
    RpWorld, RpWorldSector, RtAnimInterpolator,
};
use crate::worldcreate::{WORLD_SINGLE_MALLOC, world_entry_of_link};
use crate::worldplugin::{SECTOR_REGISTRY, camera_ext, clump_ext, world_globals, world_obj_globals};

use crate::bindings::{
    clump_for_all_cameras, free_list_destroy, mesh_destroy, plugin_deinit_object, resources_free_res_entry,
    rp_clump_for_all_atomics, rw_frame_update_objects, stream_write_chunk_header,
    atomic_set_default_pipeline,
};
use sa_core::bindings::rw_stream_write;
use crate::common::{llink, p8, rd, rw_error2, rw_free, rw_globals, rw_malloc, rw_memory_free, rw_realloc, wr};
use sa_core::bindings::{material_list_deinitialize, rw_error_set, rw_matrix_rotate, rw_matrix_translate, rx_pipeline_destroy};

orig! {
    /// `G->rwstrlen(s)` (`RwGlobals` +0x120)
    fn rw_strlen(s: GPtr<u8>) -> u32 = cdecl table 0xC97B24 0x120 => unported;
    /// A `RwCameraForAllSectorsInFrustum` / `RwFreeListForAllUsed` callback `(object, data)`
    fn call_cb2(f: u32, obj: u32, data: u32) -> u32 = cdecl dyn => unported;
    /// `RpAtomic::renderCallBack(atomic)` (+0x48) as `RpAtomicInstance` calls it
    fn call_render_cb(f: u32, atomic: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// `RtAnimInterpolatorAddAnimTime(interp, time)` (0x7CD8D0)
    fn anim_interpolator_add_anim_time(interp: GPtr<u8>, t: u32) -> u32 = cdecl 0x7CD8D0 => unported;
    /// An interpolator's key frame apply callback `(result, keyFrame)` (+0x3C)
    fn call_key_frame_apply(f: u32, result: GPtr<u8>, kf: GPtr<u8>) = cdecl dyn => unported;
    /// `_rpWorldSectorLightTieDestroy(tie)` (0x74FFF0)
    fn sector_light_tie_destroy(tie: GPtr<u8>) -> u32 = cdecl 0x74FFF0 => rp_world_sector_light_tie_destroy;
    /// `_rpWorldSectorTieDestroy(tie)` (0x74FFA0)
    fn sector_tie_destroy(tie: GPtr<u8>) -> u32 = cdecl 0x74FFA0 => rp_world_sector_tie_destroy;
    /// `_rpD3D9VertexShaderCachePurge()` (0x75EE60)
    fn vertex_shader_cache_purge() = cdecl 0x75EE60 => crate::d3d9misc::vertex_shader_cache_purge;
    /// `_rwD3D9LightsClose()` (0x755FE0)
    fn d3d9_lights_close() = cdecl 0x755FE0 => crate::d3d9light::rw_d3d9_lights_close;
    /// `RwD3D9RasterIsCompressed(raster)` (0x820C90)
    fn raster_is_compressed(r: GPtr<u8>) -> u32 = cdecl 0x820C90 => crate::raster::d3d9_raster_is_compressed;
    /// The MatFX bumped-texture builder's worker (0x810830): `(base, bump)`
    fn matfx_build_bumped_texture(base: GPtr<u8>, bump: GPtr<u8>) -> GPtr<u8> = cdecl 0x810830 => crate::image2::matfx_bump_map_create_raster;
}

/// A sector's `kind`: an empty sector, a world sector (leaf).
const SECTOR_EMPTY: i32 = -2;
const SECTOR_LEAF: i32 = -1;
sa_core::globals! {
    list FRONTIER_B_GLOBALS;
    /// The D3D9 geometry list and the free list of its entries
    static GEOMETRY_LIST @ 0xC92520: u32 = 0;
    static GEOMETRY_LIST_FREE_LIST @ 0xC92524: u32 = 0;
    /// The UV matrix pivot and its inverse, `(-0.5, -0.5, 0)` / `(0.5, 0.5, 0)`
    static UV_PIVOT_INVERSE @ 0x882ED4: [f32; 3] = [-0.5, -0.5, 0.0];
    static UV_PIVOT @ 0x882EE0: [f32; 3] = [0.5, 0.5, 0.0];
    /// `-180 / pi`, the UV decomposition's radians-to-degrees factor
    static MINUS_DEGREES_PER_RADIAN @ 0x882F2C: f32 = f32::from_bits(0xC265_2EE0);
    /// The empty string `""`
    static EMPTY_STRING @ 0x884F6A: u8 = 0;
}

/// Globals owned by this module.
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = FRONTIER_B_GLOBALS;

/// The UV-animation extension of a material.
fn uv_ext_of(m: GPtr<u8>) -> RpUVAnimMaterialExt {
    RpUVAnimMaterialExt::from(crate::anim::uv_ext(m))
}

// ---------------------------------------------------------------------------------------------------------------
// World sectors

/// The sector teardown both recursions share for a leaf (type -1): the resource entry (+0x34) freed, the light ties
/// (ring +0x38) and the object ties (ring +0x40) destroyed, the plugin data deinitialised.
fn sector_leaf_untie(s: GPtr<u8>) {
    let sector = RpWorldSector::from(s);
    let res = sector.rep_entry().read();
    if !res.is_null() {
        resources_free_res_entry(res);
    }
    let lists = [
        (sector.coll_atomics_in_world_sector(), sector_light_tie_destroy as fn(GPtr<u8>) -> u32),
        (sector.lights_in_world_sector(), sector_tie_destroy),
    ];
    for (list, f) in lists {
        let head = list.link().ptr();
        let mut n = list.link().next().get().ptr();
        while n != head {
            let next = RwLlLink::from(n).next().get().ptr();
            f(n);
            n = next;
        }
    }
    plugin_deinit_object(SECTOR_REGISTRY.ptr().cast(), s);
}

/// `_rpWorldSectorDeinstanceAll(RpSector*)` (0x74ECA0): walks the sector tree (type +0: -2 empty, -1 a world sector,
/// else a plane with its children +8 / +0xC; the left child recursively, the right one iteratively); each world
/// sector is untied and its mesh header (+0x78) destroyed.
#[hook(addr = 0x74ECA0, conv = cdecl, name = "_rpWorldSectorDeinstanceAll", expect = "56 8B 74 24 08",
       route = "L2", hazards = "heap-writes")]
pub fn rp_world_sector_deinstance_all(sector: GPtr<u8>) {
    let mut s = sector;
    loop {
        let t = RpSector::from(s).kind().read();
        if t == SECTOR_EMPTY {
            return;
        }
        if t == SECTOR_LEAF {
            sector_leaf_untie(s);
            let mesh = RpWorldSector::from(s).mesh();
            if let Some(m) = mesh.read() {
                mesh_destroy(m.ptr());
                mesh.clear();
            }
            return;
        }
        let plane = RpPlaneSector::from(s);
        if let Some(left) = plane.left_sub_tree().read() {
            rp_world_sector_deinstance_all_call(left.ptr());
        }
        s = plane.right_sub_tree().get().ptr();
        if s.is_null() {
            return;
        }
    }
}

use crate::worldcreate::{sector_deinstance_all as rp_world_sector_deinstance_all_call, sector_destroy_recurse as rp_world_sector_destroy_recurse_call};

/// `_rpWorldSectorDestroyRecurse(RpSector*)` (0x74ED50): an empty sector (-2) is freed; a plane's children are
/// destroyed recursively (each pointer cleared after), then the plane freed; a world sector is untied, its arrays
/// (+8, +0xC, +0x30, +4 and the eight +0x10..+0x2C) freed and cleared, its mesh header (+0x78) destroyed, the sector
/// freed.
#[hook(addr = 0x74ED50, conv = cdecl, name = "_rpWorldSectorDestroyRecurse", expect = "55 56 8B 74 24 0C",
       route = "L2", hazards = "heap-writes")]
pub fn rp_world_sector_destroy_recurse(s: GPtr<u8>) {
    let t = RpSector::from(s).kind().read();
    if t == SECTOR_EMPTY {
        rw_free(s);
        return;
    }
    if t != SECTOR_LEAF {
        let plane = RpPlaneSector::from(s);
        if let Some(left) = plane.left_sub_tree().read() {
            rp_world_sector_destroy_recurse_call(left.ptr());
        }
        let right = plane.right_sub_tree().read();
        plane.left_sub_tree().clear();
        if let Some(right) = right {
            rp_world_sector_destroy_recurse_call(right.ptr());
        }
        plane.right_sub_tree().clear();
        rw_free(s);
        return;
    }
    sector_leaf_untie(s);
    for o in [8isize, 0xC, 0x30, 4, 0x10, 0x14, 0x18, 0x1C, 0x20, 0x24, 0x28, 0x2C] {
        let p: GPtr<u8> = rd(s, o);
        if !p.is_null() {
            rw_free(p);
            wr::<u32>(s, o, 0);
        }
    }
    let mesh = RpWorldSector::from(s).mesh();
    if let Some(m) = mesh.read() {
        mesh_destroy(m.ptr());
        mesh.clear();
    }
    rw_free(s);
}

/// `RpWorldSectorGetWorld(const RpWorldSector*)` (0x74F4E0): over the world module's world list (`G + [0xC9254C] +
/// 4`, a ring whose links sit 8 bytes into each entry: +0 world, +4 size): a world with the flag bit 0 of byte +3
/// owns the sector when it lies inside `[world, world + size)`; otherwise the world's sector tree (root +0x1C) is
/// searched depth first (left +8 followed, right +0xC pushed on a 64-entry stack) for the sector. Null when no world
/// has it.
#[hook(addr = 0x74F4E0, conv = cdecl, name = "RpWorldSectorGetWorld", expect = "A1 24 7B C9 00",
       route = "L2", hazards = "none")]
pub fn rp_world_sector_get_world(sector: GPtr<u8>) -> GPtr<u8> {
    let head = world_globals().world_list().link().ptr();
    let target = sector.addr() as u32;
    let mut stack = [0u32; 64];
    let mut n = RwLlLink::from(head).next().get().ptr();
    while n != head {
        let entry = world_entry_of_link(n);
        let world = a32(entry.world().get().ptr());
        if RpWorld::from(p8(world)).object().private_flags().read() & WORLD_SINGLE_MALLOC != 0 {
            if target >= world && target < world.wrapping_add(entry.size().read()) {
                return p8(world);
            }
        } else {
            let mut e = a32(RpWorld::from(p8(world)).root_sector().get().ptr());
            let mut i = 0i32;
            loop {
                if RpSector::from(p8(e)).kind().read() < 0 {
                    if target == e {
                        return entry.world().get().ptr();
                    }
                    e = stack[(i & 63) as usize];
                    i -= 1;
                } else {
                    let node = RpPlaneSector::from(p8(e));
                    e = a32(node.left_sub_tree().get().ptr());
                    i += 1;
                    stack[(i & 63) as usize] = a32(node.right_sub_tree().get().ptr());
                }
                if i < 0 {
                    break;
                }
            }
        }
        n = RwLlLink::from(n).next().get().ptr();
    }
    GPtr::NULL
}

/// `RwCameraForAllSectorsInFrustum(RwCamera*, callback, data)` (0x751660): the camera's frustum sector list (`camera +
/// [0xC925A4]`: +0 the array, +8 the count) is walked; a callback returning null stops it. Returns the camera.
#[hook(addr = 0x751660, conv = cdecl, name = "RwCameraForAllSectorsInFrustum", expect = "A1 A4 25 C9 00",
       route = "L2", hazards = "none")]
pub fn rw_camera_for_all_sectors_in_frustum(camera: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let ext = camera_ext(camera);
    let mut p = ext.sectors().read();
    let mut n = ext.count().read();
    while n != 0 {
        if call_cb2(cb, Field::<u32>::at(p).read(), data) == 0 {
            return camera;
        }
        p = p.byte_add(4);
        n -= 1;
    }
    camera
}

use crate::camera::matrix_optimize;
use crate::clumpstream::clump_for_all_lights;

/// `RpWorldAddClump(RpWorld*, RpClump*)` (0x751300): the clump is linked at the head of the world's clump ring
/// (+0x2C; the clump's link +0x20), the world's clump count (+0x24) incremented, the clump's world extension (`clump
/// + [0xC925AC]`) set to the world; its atomics (0x751390), lights (0x7513D0) and cameras (0x751420) are added; its
/// frame (+4), when present, gets `RwMatrixOptimize(ltm, NULL)` and `RwFrameUpdateObjects`; the extension's +4 = the
/// world module's +8 (`G + [0xC9259C]`). Returns the world.
#[hook(addr = 0x751300, conv = cdecl, name = "RpWorldAddClump", expect = "A1 AC 25 C9 00",
       route = "L2", hazards = "heap-writes")]
pub fn rp_world_add_clump(world: GPtr<u8>, clump: GPtr<u8>) -> GPtr<u8> {
    let ext = clump_ext(clump);
    let c = RpClump::from(clump);
    let w = RpWorld::from(world);
    let frame = c.object().parent().read();
    let head = w.clump_list().link();
    let old = head.next().read();
    let link = c.in_world_link();
    link.prev().set(head);
    link.next().write(old);
    head.next().get().prev().set(link);
    head.next().set(link);
    w.num_clumps_in_world().update(|n| n.wrapping_add(1));
    ext.world().set(w);
    let w = world.addr() as u32;
    rp_clump_for_all_atomics(clump, 0x75_1390, w);
    clump_for_all_lights(clump, 0x75_13D0, w);
    clump_for_all_cameras(clump, 0x75_1420, w);
    if !frame.is_null() {
        matrix_optimize(RwFrame::from(frame).modelling().ptr(), GPtr::NULL);
        rw_frame_update_objects(frame);
    }
    ext.clump_world().write(world_obj_globals().clump_world().read());
    world
}

/// `_rpD3D9GeometryListDestroy()` (0x74EC00): every entry of the geometry list (0xC92520, next +4) is cleared (+0)
/// and returned to its free list (0xC92524) through `G->memoryFree`; the list head = 0; the free list destroyed and
/// cleared; the vertex-shader cache purged, the D3D9 lights closed, the default atomic pipeline reset; the world
/// module's pipeline (+0x54 of `G + [0xC9BC60]`) destroyed and cleared. EAX: 0 without a pipeline, else
/// `_rxPipelineDestroy`'s (its `G->memoryFree` result); the only consumer (`_rpWorldPipeClose`'s caller) ignores it,
/// so the port returns the module address there.
#[hook(addr = 0x74EC00, conv = cdecl, name = "FUN_0074ec00", expect = "56 8B 35 20 25 C9 00",
       route = "L2", hazards = "heap-writes")]
pub fn rp_d3d9_geometry_list_destroy() -> u32 {
    let mut e = p8(GEOMETRY_LIST.get());
    if !e.is_null() {
        while !e.is_null() {
            wr::<u32>(e, 0, 0);
            rw_memory_free(p8(GEOMETRY_LIST_FREE_LIST.get()), e);
            e = rd(e, 4);
        }
        GEOMETRY_LIST.set(a32(e));
    }
    if GEOMETRY_LIST_FREE_LIST.get() != 0 {
        free_list_destroy(p8(GEOMETRY_LIST_FREE_LIST.get()));
        GEOMETRY_LIST_FREE_LIST.set(0);
    }
    vertex_shader_cache_purge();
    d3d9_lights_close();
    atomic_set_default_pipeline(GPtr::NULL);
    let pipe = pipe_globals().platform_atomic_pipeline().read();
    if pipe.is_null() {
        return 0;
    }
    rx_pipeline_destroy(pipe);
    let m = pipe_globals();
    m.platform_atomic_pipeline().write(GPtr::NULL);
    m.ptr().addr() as u32
}

// ---------------------------------------------------------------------------------------------------------------
// Geometry / atomics

/// `_rpGeometryStructGetSize(const RpGeometry*)` (0x74CE60): 0x28 for a native geometry (flag 0x1000000 in +8); else
/// 0x10, with vertices (+0x14) `4 * verts + 0x10` for prelit (flag 8), plus `8 * (texCoordSets (+0x1C) * verts +
/// triangles (+0x10))`; per morph target (+0x18 of them, 0x1C bytes from +0x5C) 0x18 plus `12 * verts` for points
/// (+0x14 of the target) and for normals (+0x18).
#[hook(addr = 0x74CE60, conv = cdecl, name = "_rpGeometryStructGetSize", expect = "8B 4C 24 04 56",
       route = "L2", hazards = "none")]
pub fn rp_geometry_struct_get_size(geo: GPtr<u8>) -> u32 {
    let geo = RpGeometry::from(geo);
    let flags = geo.flags().read();
    if flags & 0x100_0000 != 0 {
        return 0x28;
    }
    let mut size = 0x10u32;
    let verts = geo.num_vertices().read() as u32;
    if verts != 0 {
        if flags & 8 != 0 {
            size = verts.wrapping_mul(4).wrapping_add(0x10);
        }
        let n = (geo.num_tex_coord_sets().read() as u32).wrapping_mul(verts).wrapping_add(geo.num_triangles().read() as u32);
        size = size.wrapping_add(n.wrapping_mul(8));
    }
    let mut targets = geo.num_morph_targets().read();
    if targets <= 0 {
        return size;
    }
    let mut t = geo.morph_target().get();
    while targets != 0 {
        size = size.wrapping_add(0x18);
        if t.verts().bits().read() != 0 {
            size = size.wrapping_add(verts.wrapping_mul(12));
        }
        if t.normals().bits().read() != 0 {
            size = size.wrapping_add(verts.wrapping_mul(12));
        }
        t = t.offset(1);
        targets -= 1;
    }
    size
}

/// The geometry free helper (0x74D6D0, cdecl): the geometry's lock word +0xE is raised while it runs and its flags
/// +0xC get 0xFFF; the mesh header (+0x54) destroyed and cleared, the plugin data deinitialised, the pre-light /
/// texture-coordinate block (+0x5C) freed and cleared, the material list (+0x20) deinitialised, the lock dropped,
/// the geometry freed. Returns 1.
#[hook(addr = 0x74D6D0, conv = cdecl, name = "FUN_0074d6d0", expect = "56 8B 74 24 08",
       route = "L2", hazards = "heap-writes")]
pub fn rp_geometry_free(geo: GPtr<u8>) -> u32 {
    let g = RpGeometry::from(geo);
    let mesh = p8(g.mesh().bits().read());
    g.ref_count().update(|c| c.wrapping_add(1));
    g.locked_since_last_inst().update(|l| l | 0xFFF);
    if !mesh.is_null() {
        mesh_destroy(mesh);
        g.mesh().clear();
    }
    plugin_deinit_object(geometry_registry(), geo);
    let mt = p8(g.morph_target().bits().read());
    if !mt.is_null() {
        rw_free(mt);
        g.morph_target().clear();
    }
    material_list_deinitialize(g.material_list().ptr());
    g.ref_count().update(|c| c.wrapping_sub(1));
    rw_free(geo);
    1
}

/// `RpAtomicInstance(RpAtomic*)` (0x74BF40): 0 unless the geometry (+0x18) has one morph target (+0x18 == 1); when
/// it is not native yet (flag 0x1000000 of +8): its resource entry (+0x58) freed, the flag 0x2000000 set while the
/// atomic's render callback (+0x48) runs, then 0x2000000 cleared and 0x1000000 set. Returns 1.
#[hook(addr = 0x74BF40, conv = cdecl, name = "RpAtomicInstance", expect = "56 57 8B 7C 24 0C",
       route = "L2", hazards = "heap-writes")]
pub fn rp_atomic_instance(atomic: GPtr<u8>) -> u32 {
    let rp_atomic = RpAtomic::from(atomic);
    let geo = rp_atomic.geometry().get();
    if geo.num_morph_targets().read() != 1 {
        return 0;
    }
    if geo.flags().read() & 0x100_0000 == 0 {
        let res = geo.rep_entry().read();
        if !res.is_null() {
            resources_free_res_entry(res);
        }
        geo.flags().write(geo.flags().read() | 0x200_0000);
        call_render_cb(rp_atomic.render_callback().read(), atomic);
        geo.flags().write((geo.flags().read() & 0xFDFF_FFFF) | 0x100_0000);
    }
    1
}

// ---------------------------------------------------------------------------------------------------------------
// UV-animation materials

/// `RpMaterialUVAnimExists(const RpMaterial*)` (0x7CC530): 1 when any of the eight slots is set.
#[hook(addr = 0x7CC530, conv = cdecl, name = "RpMaterialUVAnimExists", expect = "8B 4C 24 04 8B 15 D0 B8 C9 00",
       route = "L2", hazards = "none")]
pub fn rp_material_uv_anim_exists(m: GPtr<u8>) -> u32 {
    let s = uv_ext_of(m).interpolators();
    u32::from((0..8).any(|i| s.at(i).read() != 0))
}

/// `RpMaterialUVAnimAddAnimTime(RpMaterial*, float)` (0x7CC4B0): `RtAnimInterpolatorAddAnimTime(slot, t)` for every
/// set slot. Returns the material.
#[hook(addr = 0x7CC4B0, conv = cdecl, name = "RpMaterialUVAnimAddAnimTime", expect = "A1 D0 B8 C9 00",
       route = "L2", hazards = "none")]
pub fn rp_material_uv_anim_add_anim_time(m: GPtr<u8>, t: u32) -> GPtr<u8> {
    let s = uv_ext_of(m).interpolators();
    for i in 0..8 {
        let interp = p8(s.at(i).read());
        if !interp.is_null() {
            anim_interpolator_add_anim_time(interp, t);
        }
    }
    m
}

/// The UV-animation keyframe size (0x7C8D40, cdecl): `0xC` without frames (+0x28 == 0), else `+0 + 2 * (+0x2C +
/// +0x28) + 0xC`.
#[hook(addr = 0x7C8D40, conv = cdecl, name = "FUN_007c8d40", expect = "8B 4C 24 04 B8 0C 00 00 00",
       route = "L2", hazards = "none")]
pub fn uv_anim_stream_get_size(a: GPtr<u8>) -> u32 {
    let n: u32 = rd(a, 0x28);
    if n == 0 {
        return 0xC;
    }
    rd::<u32>(a, 0).wrapping_add(rd::<u32>(a, 0x2C).wrapping_add(n).wrapping_mul(2)).wrapping_add(0xC)
}

/// `FUN_007c8830` (0x7C8830, cdecl): returns 0 (`xor eax, eax; ret`; 3 bytes, not hookable).
#[sa_core::native(addr = 0x7C8830, conv = cdecl, name = "FUN_007c8830")]
pub fn uv_anim_return_zero(_a: u32) -> u32 {
    0
}

/// `cb_SKINPLUGIN_RpAtomic_StreamGetSize` (0x7C7510, cdecl): the skin plugin writes no atomic extension (`xor
/// eax, eax; ret`).
#[sa_core::native(addr = 0x7C7510, conv = cdecl, name = "cb_SKINPLUGIN_RpAtomic_StreamGetSize")]
pub fn skin_atomic_stream_get_size(_atomic: u32, _offset: u32, _size: u32) -> u32 {
    0
}

/// The UV-animation matrix decomposition (0x7CC760, cdecl `(float out[6], const RwMatrix* m)`): a copy of `*m`;
/// `out[0] = atan2(-m.up.x, m.right.x)` (`FPATAN`); the copy translated by 0x882ED4, rotated about z (0, 0, 1) by
/// `out[0] * [0x882F2C]` and translated by 0x882EE0 (all post-concatenated); `out[1..5] = (right.x, up.y, right.y,
/// pos.x, pos.y)` of the copy. Returns `out`.
#[hook(addr = 0x7CC760, conv = cdecl, name = "FUN_007cc760", expect = "83 EC 4C 56 8B 74 24 58",
       route = "L2", hazards = "x87-transcendental")]
pub fn uv_anim_matrix_decompose(out: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let mut l = [0u32; 16];
    let lp: GPtr<u8> = GPtr::from_raw(l.as_mut_ptr()).cast();
    for i in 0..16isize {
        wr::<u32>(lp, 4 * i, rd(m, 4 * i));
    }
    let local = RwMatrix::from(lp);
    let a = X87::from_f32(local.up().x().read()).fchs();
    let angle = a.fpatan(X87::from_f32(local.right().x().read()));
    let mut axis = [0u32, 0, 0x3F80_0000];
    let params = RpUVAnimParamKeyFrameData::from(out);
    params.theta().write(angle.to_f32());
    rw_matrix_translate(lp, UV_PIVOT_INVERSE.ptr().cast(), 2);
    let r = X87::from_f32(params.theta().read()).fmul_m(MINUS_DEGREES_PER_RADIAN.get()).to_f32();
    rw_matrix_rotate(lp, GPtr::from_raw(axis.as_mut_ptr()).cast(), r, 2);
    rw_matrix_translate(lp, UV_PIVOT.ptr().cast(), 2);
    params.s0().bits().write(local.right().x().bits().read());
    params.skew().bits().write(local.right().y().bits().read());
    params.s1().bits().write(local.up().y().bits().read());
    params.x().bits().write(local.pos().x().bits().read());
    params.y().bits().write(local.pos().y().bits().read());
    out
}

/// The UV key frame interpolation shared by the two schemes: `r = (time - a.t) / (b.t - a.t)` (+4, kept in ST0),
/// then for each of the six values (+8 .. +0x1C) `out = (b - a) * r + a`, stored as f32; `wrap` first brings the
/// +8 angle difference into range (below -pi (0x858CC0): + 2pi (0x858CBC); above pi (0x858CB8): - 2pi). The
/// output's time (+4) is not written.
fn uv_key_frame_lerp(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, time: f32, wrap: bool) {
    let (ka, kb) = (RpUVAnimKeyFrame::from(a), RpUVAnimKeyFrame::from(b));
    let r = X87::from_f32(time)
        .fsub_m(ka.time().read())
        .fdiv(X87::from_f32(kb.time().read()).fsub_m(ka.time().read()));
    for o in (8..0x20isize).step_by(4) {
        let mut d = X87::from_f32(rd(b, o)).fsub_m(rd(a, o));
        if wrap && o == 8 {
            if !d.fcom(X87::from_f32(MINUS_PI.get())).test_parity(5) {
                d = d.fadd_m(TWO_PI.get());
            } else if !d.fcom(X87::from_f32(PI.get())).test_any(0x41) {
                d = d.fsub_m(TWO_PI.get());
            }
        }
        wr(out, o, d.fmul(r).fadd_m(rd(a, o)).to_f32());
    }
}

/// `RpUVAnimParamKeyFrameInterpolate(out, a, b, time, customData)` (0x7CC600): [`uv_key_frame_lerp`] with the
/// angle wrap.
#[hook(addr = 0x7CC600, conv = cdecl, name = "RpUVAnimParamKeyFrameInterpolate", expect = "8B 4C 24 08 8B 54 24 0C",
       route = "L2", hazards = "none")]
pub fn uv_anim_param_key_frame_interpolate(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, time: f32, _custom: u32) {
    uv_key_frame_lerp(out, a, b, time, true);
}

/// `RpUVAnimLinearKeyFrameInterpolate(out, a, b, time, customData)` (0x7CCA40): [`uv_key_frame_lerp`].
#[hook(addr = 0x7CCA40, conv = cdecl, name = "RpUVAnimLinearKeyFrameInterpolate", expect = "8B 44 24 08 8B 4C 24 0C",
       route = "L2", hazards = "none")]
pub fn uv_anim_linear_key_frame_interpolate(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, time: f32, _custom: u32) {
    uv_key_frame_lerp(out, a, b, time, false);
}

/// `RpUVAnimParamKeyFrameApply(RwMatrix* m, const RpUVAnimParamKeyFrameData* kf)` (0x7CC560): right = (kf +0xC,
/// +0x14, 0), up = (0, kf +0x10, 0), at = 0, pos = (kf +0x18, +0x1C, 0) (flags and pads untouched),
/// `RwMatrixUpdate`, then translated by 0x882ED4, rotated about z (0, 0, 1) by `kf +8 * [0x859878]` (degrees)
/// and translated by 0x882EE0 (all post-concatenated): the inverse of [`uv_anim_matrix_decompose`].
#[hook(addr = 0x7CC560, conv = cdecl, name = "RpUVAnimParamKeyFrameApply", expect = "83 EC 0C 56 8B 74 24 14",
       route = "L2", hazards = "none")]
pub fn uv_anim_param_key_frame_apply(m: GPtr<u8>, kf: GPtr<u8>) {
    let mut axis = [0u32, 0, 0];
    let (mx, key) = (RwMatrix::from(m), RpUVAnimKeyFrame::from(kf).data());
    mx.right().x().bits().write(key.s0().bits().read());
    mx.right().y().bits().write(key.skew().bits().read());
    for v in [mx.right().z(), mx.up().x(), mx.up().z()] {
        v.bits().write(0);
    }
    mx.up().y().bits().write(key.s1().bits().read());
    for v in [mx.forward().x(), mx.forward().y(), mx.forward().z()] {
        v.bits().write(0);
    }
    axis[2] = 0x3F80_0000;
    mx.pos().x().bits().write(key.x().bits().read());
    mx.pos().y().bits().write(key.y().bits().read());
    mx.pos().z().bits().write(0);
    sa_core::bindings::rw_matrix_update(m);
    rw_matrix_translate(m, UV_PIVOT_INVERSE.ptr().cast(), 2);
    let angle = X87::from_f32(key.theta().read()).fmul_m(FIFTY_SEVEN_POINT_295776.get()).to_f32();
    rw_matrix_rotate(m, GPtr::from_raw(axis.as_mut_ptr()).cast(), angle, 2);
    rw_matrix_translate(m, UV_PIVOT.ptr().cast(), 2);
}

/// `RpUVAnimLinearKeyFrameApply` (0x7CC9F0), compared by address.
const UV_LINEAR_APPLY: u32 = 0x7CC9F0;
/// `RpUVAnimParamKeyFrameApply` (0x7CC560), compared by address.
const UV_PARAM_APPLY: u32 = 0x7CC560;
/// The flags word of `RpMaterialUVAnimApplyUpdate`'s local matrix when no original frame is below it (phases
/// B/C, a direct Rust call): see [`rp_material_uv_anim_apply_update`] and the ROADMAP divergence ledger.
const UV_LOCAL_FLAGS: u32 = 8;

/// `RpMaterialUVAnimApplyUpdate(RpMaterial*)` (0x7CC110): the material extension's (`+[0xC9B8D0]`) two UV matrices
/// (+0, +4) reset to the identity (`flags |= 0x20003`, pads kept); then, for each of the eight interpolators (+8),
/// each node `n < +0x2C` (re-read) whose channel (the current animation's custom data +0x20 + 4n) is 0 or 1 and
/// whose matrix exists: the node's key frame (interpolator +0x4C, advancing by the stride +0x24 only on applied
/// nodes) into one local matrix by the key frame apply callback (+0x3C; the linear (0x7CC9F0) and param (0x7CC560)
/// ones inlined: the same stores, then `RwMatrixUpdate` / the param transforms; any other is called), then
/// `RwMatrixTransform(matrix, &local, PRECONCAT)`. Last `RpMatFXMaterialSetUVTransformMatrices(material, +0, +4)`.
/// Returns the material.
///
/// The local matrix is never initialised: its flags word (and pads) are stack residue that `RwMatrixUpdate` /
/// `RwMatrixTransform` carry into the material's matrix (the first transform onto a reset matrix copies the local
/// whole). On the game's call path (CEntity::PreRender → MaterialUpdateUVAnimCB 0x532D70) the word is the EDI
/// that `RtAnimInterpolatorAddAnimTime` saved for `RpMaterialUVAnimAddAnimTime` just before. Phase A reads the
/// 16 words as they were at entry (`peek`); without them the port starts from zeros with `UV_LOCAL_FLAGS`.
#[hook(addr = 0x7CC110, conv = cdecl, name = "RpMaterialUVAnimApplyUpdate", expect = "83 EC 68 A1 D0 B8 C9 00", peek = 0x40,
       route = "L2", hazards = "stack-residue,heap-writes",
       note = "local RwMatrix (entry ESP - 0x40) never initialised: read with peek; ledger FRONTIER-2 0x7CC110")]
pub fn rp_material_uv_anim_apply_update(material: GPtr<u8>) -> GPtr<u8> {
    let ext = uv_ext_of(material);
    for i in 0..2 {
        let m = p8(ext.uv_matrices().at(i).read());
        if m.is_null() {
            continue;
        }
        let mx = RwMatrix::from(m);
        let flags = mx.flags().read();
        for v in [mx.forward().z(), mx.up().y(), mx.right().x()] {
            v.bits().write(0x3F80_0000);
        }
        for v in [mx.up().x(), mx.right().z(), mx.right().y(), mx.forward().y(), mx.forward().x(), mx.up().z(), mx.pos().z(), mx.pos().y(), mx.pos().x()] {
            v.bits().write(0);
        }
        mx.flags().write(flags | 0x20003);
    }
    let mut local = [0u32; 16];
    local[3] = UV_LOCAL_FLAGS;
    if sa_core::abi::peek_entry_esp(0x7CC110).is_some() {
        for (k, w) in local.iter_mut().enumerate() {
            *w = sa_core::abi::peek_stack(0x7CC110, -0x40 + 4 * k as i32).unwrap_or(0);
        }
    }
    let lp: GPtr<u8> = GPtr::from_raw(local.as_mut_ptr()).cast();
    for slot in 0..8 {
        let interp = p8(ext.interpolators().at(slot).read());
        if interp.is_null() {
            continue;
        }
        let it = RtAnimInterpolator::from(interp);
        let stride = it.current_interp_key_frame_size().read() as u32;
        let apply = it.key_frame_apply_cb().read();
        let custom = RpUVAnimCustomData::from(it.current_anim().get().custom_data().read());
        let channels = custom.node_to_uv_channel_map();
        let mut kf = it.offset(1).ptr();
        let mut node = 0i32;
        while node < it.num_nodes().read() {
            let ch = channels.at(node as usize).read();
            let m = if ch < 2 { p8(ext.uv_matrices().at(ch as usize).read()) } else { GPtr::NULL };
            if !m.is_null() {
                match apply {
                    UV_LINEAR_APPLY => {
                        crate::generated::generated_small::g_rp_uvanim_linear_key_frame_apply_7cc9f0(lp.addr() as u32, kf.addr() as u32);
                    }
                    UV_PARAM_APPLY => uv_anim_param_key_frame_apply(lp, kf),
                    f => call_key_frame_apply(f, lp, kf),
                }
                crate::matrix::rw_matrix_transform(m, lp, 1);
                kf = kf.byte_add(stride as i32 as isize);
            }
            node += 1;
        }
    }
    crate::matfx::rp_matfx_material_set_uv_transform_matrices(material, ext.uv_matrices().at(0).read(), ext.uv_matrices().at(1).read());
    material
}

// ---------------------------------------------------------------------------------------------------------------
// Strings, lists, resources

/// The stream size of a string (`""` for null): `(strlen + 4) & ~3` (only AL is masked; the same value).
fn string_size(s: GPtr<u8>) -> u32 {
    let s = if s.is_null() { EMPTY_STRING.ptr().cast() } else { s };
    rw_strlen(s).wrapping_add(4) & !3
}

/// `_rwStringStreamGetSize(const RwChar*)` (0x80A470).
#[hook(addr = 0x80A470, conv = cdecl, name = "_rwStringStreamGetSize", expect = "8B 44 24 04 85 C0",
       route = "L2", hazards = "none")]
pub fn rw_string_stream_get_size(s: GPtr<u8>) -> u32 {
    string_size(s)
}

/// `_rwStringStreamWrite(const RwChar*, RwStream*)` (0x80A4A0): a string chunk header (type 2, the padded size,
/// version 0x36003, build 0xFFFF), then the padded size of bytes from the string (`""` for null). Returns the string
/// (`""` for null) or null when a write fails.
#[hook(addr = 0x80A4A0, conv = cdecl, name = "_rwStringStreamWrite", expect = "53 56 57 8B 7C 24 10",
       route = "L2", hazards = "none")]
pub fn rw_string_stream_write(s: GPtr<u8>, stream: GPtr<u8>) -> GPtr<u8> {
    let s = if s.is_null() { EMPTY_STRING.ptr().cast() } else { s };
    let size = (rw_strlen(s).wrapping_add(4)) & !3;
    if stream_write_chunk_header(stream, 2, size, 0x36003, 0xFFFF).is_null() {
        return GPtr::NULL;
    }
    if rw_stream_write(stream, s, size).is_null() {
        GPtr::NULL
    } else {
        s
    }
}

/// `_rwSListGetNewEntry(RwSList*, hint)` (0x809240): `{+0 entries, +4 count, +8 capacity, +0xC entry size}`; a full
/// list grows by a quarter (`cap + cap / 4`, signed) with `G->rwrealloc` (failure: `_rwerror(0x80000013, bytes)`
/// set as a plugin-1 error, null); returns `entries + count++ * size`.
#[hook(addr = 0x809240, conv = cdecl, name = "_rwSListGetNewEntry", expect = "83 EC 08 56 8B 74 24 10",
       route = "L2", hazards = "none")]
pub fn rw_slist_get_new_entry(sl: GPtr<u8>, hint: u32) -> GPtr<u8> {
    let sl = RwSList::from(sl);
    let cap = sl.num_entries_allocated().read();
    if sl.num_entries().read() >= cap {
        let grown = (cap / 4).wrapping_add(cap);
        let p = rw_realloc(sl.entries().read(), (grown.wrapping_mul(sl.entry_size().read())) as u32, hint);
        let cap = sl.num_entries_allocated().read();
        if p.is_null() {
            let grown = (cap / 4).wrapping_add(cap);
            let mut err = [1u32, 0];
            err[1] = rw_error2(0x8000_0013, grown.wrapping_mul(sl.entry_size().read()) as u32);
            rw_error_set(GPtr::from_raw(err.as_mut_ptr()).cast());
            return GPtr::NULL;
        }
        sl.entries().write(p);
        sl.num_entries_allocated().write((cap / 4).wrapping_add(cap));
    }
    let n = sl.num_entries().read();
    let e = (sl.entry_size().read() as u32).wrapping_mul(n as u32).wrapping_add(sl.entries().bits().read());
    sl.num_entries().write(n.wrapping_add(1));
    p8(e)
}

/// `RwFreeListForAllUsed(RwFreeList*, callback, data)` (0x801E90): for each block of the ring +0x10 (next +0) a copy
/// of its used-bitmap (`+8` bytes from block +8, `G->rwmalloc(n, 0x10000)`; failure → null) is scanned, each set bit
/// (MSB first) giving the entry `align_up(block + align (+0xC) + n + 7, align) + index * entry size (+0)` to the
/// callback; the copy freed. Returns the free list. The original keeps the current block in its first argument's
/// slot.
#[hook(addr = 0x801E90, conv = cdecl, name = "RwFreeListForAllUsed", expect = "83 EC 0C 53 55",
       route = "L2", hazards = "heap-writes,stack-residue",
       note = "the current block is kept in its own first argument slot")]
pub fn rw_free_list_for_all_used(fl: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let list = RwFreeList::from(fl);
    let head = list.block_list().ptr();
    let n = list.heap_size().read();
    let mut block = list.block_list().link().next().bits().read();
    while p8(block) != head {
        let bits = rw_malloc(n, 0x1_0000);
        if bits.is_null() {
            return GPtr::NULL;
        }
        let used = RwFreeListBlock::from(p8(block)).bitmap().ptr();
        for i in 0..n as isize {
            wr::<u8>(bits, i, rd(used, i));
        }
        let next = RwFreeListBlock::from(p8(block)).link().next().bits().read();
        for i in 0..n {
            let byte = u32::from(rd::<u8>(bits, i as isize));
            if byte == 0 {
                continue;
            }
            for j in 0..8u32 {
                if byte & (0x80 >> j) != 0 {
                    let align = list.alignment().read();
                    let base = (align.wrapping_add(block).wrapping_add(n).wrapping_add(7)) & !align.wrapping_sub(1);
                    let e = base.wrapping_add(j.wrapping_add(i.wrapping_mul(8)).wrapping_mul(list.entry_size().read()));
                    call_cb2(cb, e, data);
                }
            }
        }
        rw_free(bits);
        block = next;
    }
    fl
}

/// `_rwResourcesClose()` (0x808320): with a resources free list (0xC9A6E4): `RwFreeListForAllUsed(list, 0x8083F0,
/// list)`; unless `G->memoryAlloc` is the default (0x801C30), every arena (array 0xC9A6E8, count 0xC9A6EC) has its
/// chain of entries (+0x10, next +0x30) given back through `G->memoryFree(NULL, entry)` and the arena's last-entry
/// record (+0x38 of the first entry) reset (+0x10 = 0, +0 = +4, +0x14 = 0); the array freed and cleared; the free
/// list destroyed and cleared. Returns 1.
#[hook(addr = 0x808320, conv = cdecl, name = "FUN_00808320", expect = "A1 E4 A6 C9 00",
       route = "L2", hazards = "heap-writes")]
pub fn rw_resources_close() -> u32 {
    if REG_ENTRY_FREELIST.get() == 0 {
        return 1;
    }
    crate::bindings::free_list_for_all_used(p8(REG_ENTRY_FREELIST.get()), 0x80_83F0, REG_ENTRY_FREELIST.get());
    if rw_globals().memory_alloc().read() != 0x80_1C30 {
        let mut i = 0u32;
        while i < REGISTRY_COUNT.get() {
            let a = RwPluginRegistry::from(p8(Field::<u32>::at(p8(REGISTRY_ARRAY.get()).byte_add(4 * i as isize)).read()));
            let mut e = a.first_reg_entry().bits().read();
            if e != 0 {
                let last = RwPluginRegEntry::from(p8(e)).parent_registry().bits().read();
                loop {
                    let next = RwPluginRegEntry::from(p8(e)).next_reg_entry().bits().read();
                    rw_memory_free(GPtr::NULL, p8(e));
                    e = next;
                    if e == 0 {
                        break;
                    }
                }
                let reg = RwPluginRegistry::from(p8(last));
                if last != 0 && reg.first_reg_entry().bits().read() != 0 {
                    reg.first_reg_entry().clear();
                    reg.size_of_struct().write(reg.orig_size_of_struct().read());
                    reg.last_reg_entry().clear();
                }
            }
            i += 1;
        }
        if REGISTRY_ARRAY.get() != 0 {
            rw_free(p8(REGISTRY_ARRAY.get()));
            REGISTRY_ARRAY.set(0);
        }
    }
    free_list_destroy(p8(REG_ENTRY_FREELIST.get()));
    REG_ENTRY_FREELIST.set(0);
    1
}

/// The per-entry callback of `_rwResourcesClose` (0x8083F0, cdecl `(entry, list)`): the arena's last-entry record
/// (+0x38) is reset when it holds one (+0x10 = 0, +0 = +4, +0x14 = 0), then the entry goes back through
/// `G->memoryFree(list, entry)`, whose result is returned.
#[hook(addr = 0x8083F0, conv = cdecl, name = "FUN_008083f0", expect = "8B 4C 24 04 56 33 D2 8B 41 38",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn rw_resources_close_entry(entry: GPtr<u8>, list: GPtr<u8>) -> GPtr<u8> {
    let reg = RwPluginRegEntry::from(entry).parent_registry().get();
    if reg.first_reg_entry().bits().read() != 0 {
        reg.size_of_struct().write(reg.orig_size_of_struct().read());
        reg.first_reg_entry().clear();
        reg.last_reg_entry().clear();
    }
    rw_memory_free(list, entry)
}

// ---------------------------------------------------------------------------------------------------------------
// Files, images, MatFX

/// `_rwFileNameIsAbsolute(const RwChar*)` (0x80E9B0): 1 for a leading `\` or a drive letter (`A`-`Z` / `a`-`z`,
/// signed byte compares) followed by `:`.
#[hook(addr = 0x80E9B0, conv = cdecl, name = "_rwFileNameIsAbsolute", expect = "8B 4C 24 04 8A 01",
       route = "L2", hazards = "none")]
pub fn rw_file_name_is_absolute(name: GPtr<u8>) -> u32 {
    let c = Field::<i8>::at(name).read();
    if c == 0x5C {
        return 1;
    }
    let letter = (0x41..=0x5A).contains(&c) || (0x61..=0x7A).contains(&c);
    u32::from(letter && Field::<u8>::at(name.byte_add(1)).read() == 0x3A)
}

/// `FUN_00800810(D3DFORMAT)` (0x800810): the RGBA-to-pixel converter of a D3D format (the original's byte / jump
/// tables 0x8008C8 / 0x800888 decoded); 0 for a format without one.
#[hook(addr = 0x800810, conv = cdecl, name = "FUN_00800810", expect = "8B 4C 24 04 33 C0",
       route = "L2", hazards = "none")]
pub fn rgba_to_pixel_converter(fmt: u32) -> u32 {
    match fmt {
        0x15 => 0x80_0B00,
        0x16 => 0x80_0AA0,
        0x17 => 0x80_0960,
        0x18 => 0x80_0930,
        0x19 => 0x80_0990,
        0x1A => 0x80_09D0,
        0x1D => 0x80_0A10,
        0x1E => 0x80_0A40,
        0x20 | 0x3F => 0x80_0B30,
        0x21 | 0x3E => 0x80_0AD0,
        0x32 => 0x80_0B70,
        0x33 => 0x80_0BD0,
        0x3C | 0x75 => 0x80_0B60,
        0x3D => 0x80_0A70,
        0x51 => 0x80_0C20,
        _ => 0,
    }
}

/// The same-depth image copy (0x803790, cdecl `(RwImage* dst, const RwImage* src)`): the palette (+0x18, `4 << depth`
/// bytes, only for depth <= 8 and both palettes present), then `height` (+8, re-read) rows of `((depth (+0xC) + 7) >>
/// 3) * width (+4)` bytes with each image's stride (+0x10) from the pixels (+0x14). The row counter lives in the
/// original's first argument slot. Returns 1.
#[hook(addr = 0x803790, conv = cdecl, name = "FUN_00803790", expect = "51 8B 44 24 08",
       route = "L2", hazards = "stack-residue",
       note = "the row counter is kept in its own first argument slot")]
pub fn image_copy_same_depth(dst: GPtr<u8>, src: GPtr<u8>) -> u32 {
    let (dst, src) = (RwImage::from(dst), RwImage::from(src));
    let dp = p8(dst.palette().bits().read());
    let sp = p8(src.palette().bits().read());
    if !dp.is_null() && !sp.is_null() {
        let depth = src.depth().read();
        if depth <= 8 {
            let n = (1u32 << (depth as u32 & 31)) << 2;
            for i in 0..n as isize {
                wr::<u8>(dp, i, rd(sp, i));
            }
        }
    }
    let row = ((dst.depth().read().wrapping_add(7)) >> 3).wrapping_mul(dst.width().read()) as u32;
    let mut s = src.cp_pixels().read();
    let mut d = dst.cp_pixels().read();
    let mut y = 0i32;
    while y < dst.height().read() {
        for i in 0..row as isize {
            wr::<u8>(d, i, rd(s, i));
        }
        d = d.byte_add(dst.stride().read() as isize);
        s = s.byte_add(src.stride().read() as isize);
        y += 1;
    }
    1
}

/// The MatFX bumped-texture check (0x816290, cdecl `(base, bump)`): without a bump texture the base is returned;
/// a compressed raster on either texture (the base only when present) gives null; else the worker 0x810830.
#[hook(addr = 0x816290, conv = cdecl, name = "FUN_00816290", expect = "53 56 8B 74 24 10",
       route = "L2", hazards = "none")]
pub fn matfx_create_bumped_texture(base: GPtr<u8>, bump: GPtr<u8>) -> GPtr<u8> {
    if bump.is_null() {
        return base;
    }
    if !base.is_null() && raster_is_compressed(p8(RwTexture::from(base).raster().bits().read())) != 0 {
        return GPtr::NULL;
    }
    if raster_is_compressed(p8(RwTexture::from(bump).raster().bits().read())) != 0 {
        return GPtr::NULL;
    }
    matfx_build_bumped_texture(base, bump)
}

// ---------------------------------------------------------------------------------------------------------------
// Matrices

/// `_rwMatrixIdentityError(const RwMatrix*)` (0x7F1590, ST0): the squared distance from the identity, summed on the
/// x87 stack in the original's order: `(m4² + m8² + (m0-1)²) + ((m30² + m34²) + m38²)`, then `+ ((m20² + m24²) +
/// (m28-1)²)`, then `+ ((m10² + m18²) + (m14-1)²)`.
#[hook(addr = 0x7F1590, conv = cdecl, name = "_rwMatrixIdentityError", expect = "83 EC 18 8B 44 24 1C",
       route = "L2", hazards = "none")]
pub fn rw_matrix_identity_error(m: GPtr<u8>) -> X87 {
    let m = RwMatrix::from(m);
    let sq = |f: Field<f32>| X87::from_f32(f.read()).fmul_m(f.read());
    let one = ONE.get();
    let a = X87::from_f32(m.right().x().read()).fsub_m(one);
    let b = X87::from_f32(m.up().y().read()).fsub_m(one);
    let c = X87::from_f32(m.forward().z().read()).fsub_m(one);
    let d = X87::from_f32(m.pos().z().read());
    let e = X87::from_f32(m.pos().y().read());
    let s = sq(m.right().y()).fadd(sq(m.right().z())).fadd(a.fmul(a));
    let t = sq(m.pos().x()).fadd(e.fmul(e)).fadd(d.fmul(d));
    let u = s.fadd(t);
    let v = sq(m.forward().x()).fadd(sq(m.forward().y())).fadd(c.fmul(c));
    let w = u.fadd(v);
    let y = sq(m.up().x()).fadd(sq(m.up().z())).fadd(b.fmul(b));
    w.fadd(y)
}

// ---------------------------------------------------------------------------------------------------------------
// Sector ties, dictionaries (batch frontier2-b4)

/// Unlinks a world-sector tie from both of its rings (the object's, then the sector's).
fn tie_unlink(tie: GPtr<u8>) {
    let tie = RpTie::from(tie);
    llink::remove_reread(tie.world_sector_in_atomic());
    llink::remove_reread(tie.atomic_in_world_sector());
}

/// `_rpWorldSectorTieDestroy(RpTie*)` (0x74FFA0): the tie unlinked from both rings and given back to the world
/// module's tie free list (`G + [0xC9259C]` +4) through `G->memoryFree`. Returns 1.
#[hook(addr = 0x74FFA0, conv = cdecl, name = "_rpWorldSectorTieDestroy", expect = "8B 44 24 04 50",
       route = "L2", hazards = "heap-writes")]
pub fn rp_world_sector_tie_destroy(tie: GPtr<u8>) -> u32 {
    tie_unlink(tie);
    rw_memory_free(world_obj_globals().light_tie_free_list().get().ptr(), tie);
    1
}

/// `_rpWorldSectorLightTieDestroy(RpLightTie*)` (0x74FFF0): only a tie with both its light (+8) and sector (+0x14)
/// set is unlinked and given back to the light-tie free list (`G + [0xC9259C]` +0). Returns 1.
#[hook(addr = 0x74FFF0, conv = cdecl, name = "_rpWorldSectorLightTieDestroy", expect = "8B 44 24 04 8B 48 08",
       route = "L2", hazards = "heap-writes")]
pub fn rp_world_sector_light_tie_destroy(tie: GPtr<u8>) -> u32 {
    let t = RpTie::from(tie);
    if t.atomic().is_some() && t.world_sector().is_some() {
        tie_unlink(tie);
        rw_memory_free(world_obj_globals().atomic_tie_free_list().get().ptr(), tie);
    }
    1
}

use crate::bindings::dict_destroy;
orig! {
    /// `_rwSListGetBegin(sl)` (0x809530)
    fn slist_get_begin(sl: GPtr<u8>) -> GPtr<u8> = cdecl 0x809530 => unported;
    /// `_rwSListGetEnd(sl)` (0x809540)
    fn slist_get_end(sl: GPtr<u8>) -> GPtr<u8> = cdecl 0x809540 => unported;
    /// `_rwSListGetNumEntries(sl)` (0x8094B0)
    fn slist_get_num_entries(sl: GPtr<u8>) -> i32 = cdecl 0x8094B0 => unported;
    /// `_rwSListGetEntry(sl, i)` (0x809510)
    fn slist_get_entry(sl: GPtr<u8>, i: i32) -> GPtr<u8> = cdecl 0x809510 => unported;
    /// `_rwSListDestroyEndEntries(sl, n)` (0x809400)
    fn slist_destroy_end_entries(sl: GPtr<u8>, n: i32) -> GPtr<u8> = cdecl 0x809400 => unported;
    /// A dictionary schema callback with one argument: the entry add-ref (+0x18) / destructor (+0x1C) and the
    /// stream read (+0x28) / compatibility read (+0x2C) callbacks
    fn call_dict_cb(f: u32, a: u32) -> u32 = cdecl dyn => unported;
    /// `RtDictSchemaCreateDict(schema)` (0x7CED90)
    fn schema_create_dict(schema: GPtr<u8>) -> GPtr<u8> = cdecl 0x7CED90 => rt_dict_schema_create_dict;
    /// `_rwSListGetNewEntry(sl, hint)` (0x809240)
    fn slist_get_new_entry(sl: GPtr<u8>, hint: u32) -> GPtr<u8> = cdecl 0x809240 => rw_slist_get_new_entry;
}

/// `RtDictDestroy(RtDict*)` (0x7CF130): the schema (+0) forgets it as its current dictionary (+0x14); it is
/// removed from the schema's dictionary list (+0x10; the last entry moved into its slot, the list shortened by one);
/// every entry of its own list (+4) goes to the schema's entry destructor (+0x1C); its list destroyed, the dictionary
/// freed. Returns 1.
#[hook(addr = 0x7CF130, conv = cdecl, name = "RtDictDestroy", expect = "53 56 57 8B 7C 24 10",
       route = "L2", hazards = "heap-writes")]
pub fn rt_dict_destroy(dict: GPtr<u8>) -> u32 {
    let d = RtDict::from(dict);
    let schema = d.schema().get();
    if schema.current().read() == dict.addr() as u32 {
        schema.current().write(0);
    }
    let schema = d.schema().get();
    let dicts = || p8(schema.dictionaries().bits().read());
    let mut p = slist_get_begin(dicts());
    let end = slist_get_end(dicts());
    while p != end {
        let slot = Field::<u32>::at(p);
        if slot.read() == dict.addr() as u32 {
            let n = slist_get_num_entries(dicts());
            let last = slist_get_entry(dicts(), n.wrapping_sub(1));
            slot.write(Field::<u32>::at(last).read());
            slist_destroy_end_entries(dicts(), 1);
            break;
        }
        p = p.byte_add(4);
    }
    let entries = || p8(d.entries().bits().read());
    let end = slist_get_end(entries());
    let mut p = slist_get_begin(entries());
    while p != end {
        let e = Field::<u32>::at(p).read();
        p = p.byte_add(4);
        call_dict_cb(d.schema().get().destroy_cb().read(), e);
    }
    crate::anim::slist_destroy(entries());
    rw_free(dict);
    1
}

/// `RtDictFindNamedEntry(RtDict*, const RwChar*)` (0x7CEFE0): the first entry of the dictionary's list (+4)
/// whose name (the schema's +0x20 callback, `(entry)`) compares equal (`G->rwstrcmp(entryName, name)`); null when
/// none does.
#[hook(addr = 0x7CEFE0, conv = cdecl, name = "RtDictFindNamedEntry", expect = "83 EC 08 53 55 56",
       route = "L2", hazards = "none")]
pub fn rt_dict_find_named_entry(dict: GPtr<u8>, name: GPtr<u8>) -> u32 {
    let d = RtDict::from(dict);
    let get_name = d.schema().get().get_name_cb().read();
    let end = slist_get_end(p8(d.entries().bits().read()));
    let mut p = slist_get_begin(p8(d.entries().bits().read()));
    while p != end {
        let e = Field::<u32>::at(p).read();
        if crate::image2::rw_strcmp(p8(call_dict_cb(get_name, e)), name) == 0 {
            return e;
        }
        p = p.byte_add(4);
    }
    0
}

/// The memory hint of a schema's allocations: its dictionary chunk type (+4) | `rwMEMHINTDUR_EVENT`.
fn dict_hint(schema: GPtr<u8>) -> u32 {
    RtDictSchema::from(schema).dict_chunk_type().read() | 0x30000
}

/// `RtDictSchemaCreateDict(RtDictSchema*)` (0x7CED90): an 8-byte dictionary (`G->rwmalloc`; failure:
/// `RwErrorSet({0x1BF, _rwerror(0x80000013, 8)})`, null) with its entry list (+4, `_rwSListCreate(4, hint)`),
/// schema +0; then added to the schema's dictionary list (+0x10). Either list step failing frees what was made
/// (the entry list destroyed first when the second fails) and returns null. The hint is the schema's +4 | 0x30000.
#[hook(addr = 0x7CED90, conv = cdecl, name = "RtDictSchemaCreateDict", expect = "83 EC 08 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes")]
pub fn rt_dict_schema_create_dict(schema: GPtr<u8>) -> GPtr<u8> {
    let dict = rw_malloc(8, dict_hint(schema));
    if dict.is_null() {
        crate::common::error2_plugin(0x1BF, 0x8000_0013, 8);
        return GPtr::NULL;
    }
    let d = RtDict::from(dict);
    let list = crate::anim::slist_create(4, dict_hint(schema));
    d.entries().bits().write(list.addr() as u32);
    if !list.is_null() {
        d.schema().bits().write(schema.addr() as u32);
        let slot = slist_get_new_entry(p8(RtDictSchema::from(schema).dictionaries().bits().read()), dict_hint(schema));
        if !slot.is_null() {
            Field::<u32>::at(slot).write(dict.addr() as u32);
            return dict;
        }
        crate::anim::slist_destroy(p8(d.entries().bits().read()));
    }
    rw_free(dict);
    GPtr::NULL
}

/// The entry-count read of [`rt_dict_schema_stream_read_dict`]: `RwStreamRead(stream, &count, len)`. A struct
/// chunk of at most 4 bytes is the original's single read; a longer one (the original overwrites its caller's
/// frame past the count) is read as the count's 4 bytes and the rest into a discarded buffer, in pieces. Returns
/// the bytes read (0 when the first read gives 0).
fn read_count(stream: GPtr<u8>, count: &mut u32, len: u32) -> u32 {
    if len <= 4 {
        return crate::bindings::stream_read(stream, GPtr::from_raw(count).cast(), len);
    }
    let mut got = crate::bindings::stream_read(stream, GPtr::from_raw(count).cast(), 4);
    let mut scratch = [0u8; 0x40];
    let mut left = len - 4;
    while got != 0 && left != 0 {
        let n = left.min(scratch.len() as u32);
        got += crate::bindings::stream_read(stream, GPtr::from_raw(scratch.as_mut_ptr()), n);
        left -= n;
    }
    got
}

/// `RtDictSchemaStreamReadDict(RtDictSchema*, RwStream*)` (0x7CF240): finds the struct chunk (type 1); a version
/// below the schema's compatibility version (+0xC, unsigned) is read by the schema's compatibility callback
/// (+0x2C, `(stream)`, its result returned). Else the entry count is read (`RwStreamRead` of the chunk's length;
/// the original reads it into its own argument slot: see [`read_count`] for chunks longer than 4 bytes), a
/// dictionary created (`RtDictSchemaCreateDict`, inlined in the original) and, per entry, the entry chunk (+8)
/// found and read by the schema's read callback (+0x28); the entry is appended to the dictionary's list (the new
/// slot is not checked), then add-ref'd (+0x18) and released (+0x1C). A missing chunk or a null entry destroys
/// the dictionary (`RtDictDestroy`, inlined) and returns null.
#[hook(addr = 0x7CF240, conv = cdecl, name = "RtDictSchemaStreamReadDict", expect = "83 EC 10 8D 44 24 00",
       route = "L2", hazards = "heap-writes")]
pub fn rt_dict_schema_stream_read_dict(schema: GPtr<u8>, stream: GPtr<u8>) -> GPtr<u8> {
    let mut version = 0u32;
    let mut len = 0u32;
    if sa_core::bindings::rw_stream_find_chunk_call(stream, 1, GPtr::from_raw(&mut len), GPtr::from_raw(&mut version))
        == 0
    {
        return GPtr::NULL;
    }
    let sc = RtDictSchema::from(schema);
    if version < sc.compatibility_version().read() {
        return p8(call_dict_cb(sc.stream_read_compat_cb().read(), stream.addr() as u32));
    }
    let mut count = 0u32;
    if read_count(stream, &mut count, len) == 0 {
        return GPtr::NULL;
    }
    let dict = schema_create_dict(schema);
    if dict.is_null() {
        return GPtr::NULL;
    }
    while count != 0 {
        count -= 1;
        if sa_core::bindings::rw_stream_find_chunk_call(
            stream,
            sc.entry_chunk_type().read(),
            GPtr::from_raw(&mut len),
            GPtr::from_raw(&mut version),
        ) == 0
        {
            dict_destroy(dict);
            return GPtr::NULL;
        }
        let entry = call_dict_cb(sc.stream_read_cb().read(), stream.addr() as u32);
        if entry == 0 {
            dict_destroy(dict);
            return GPtr::NULL;
        }
        let d = RtDict::from(dict);
        let own = d.schema().bits().read();
        let slot = slist_get_new_entry(p8(d.entries().bits().read()), dict_hint(p8(own)));
        Field::<u32>::at(slot).write(entry);
        call_dict_cb(d.schema().get().add_ref_cb().read(), entry);
        call_dict_cb(sc.destroy_cb().read(), entry);
    }
    dict
}

pub const HOOKS: &[HookReg] = &[
    HOOK_RW_RESOURCES_CLOSE_ENTRY,
    HOOK_RP_WORLD_SECTOR_DEINSTANCE_ALL,
    HOOK_RP_WORLD_SECTOR_DESTROY_RECURSE,
    HOOK_RP_WORLD_SECTOR_GET_WORLD,
    HOOK_RW_CAMERA_FOR_ALL_SECTORS_IN_FRUSTUM,
    HOOK_RP_WORLD_ADD_CLUMP,
    HOOK_RP_D3D9_GEOMETRY_LIST_DESTROY,
    HOOK_RP_GEOMETRY_STRUCT_GET_SIZE,
    HOOK_RP_GEOMETRY_FREE,
    HOOK_RP_ATOMIC_INSTANCE,
    HOOK_RP_MATERIAL_UV_ANIM_EXISTS,
    HOOK_RP_MATERIAL_UV_ANIM_ADD_ANIM_TIME,
    HOOK_UV_ANIM_STREAM_GET_SIZE,
    HOOK_UV_ANIM_MATRIX_DECOMPOSE,
    HOOK_UV_ANIM_PARAM_KEY_FRAME_INTERPOLATE,
    HOOK_UV_ANIM_LINEAR_KEY_FRAME_INTERPOLATE,
    HOOK_UV_ANIM_PARAM_KEY_FRAME_APPLY,
    HOOK_RP_MATERIAL_UV_ANIM_APPLY_UPDATE,
    HOOK_RW_STRING_STREAM_GET_SIZE,
    HOOK_RW_STRING_STREAM_WRITE,
    HOOK_RW_SLIST_GET_NEW_ENTRY,
    HOOK_RW_FREE_LIST_FOR_ALL_USED,
    HOOK_RW_RESOURCES_CLOSE,
    HOOK_RW_FILE_NAME_IS_ABSOLUTE,
    HOOK_RGBA_TO_PIXEL_CONVERTER,
    HOOK_IMAGE_COPY_SAME_DEPTH,
    HOOK_MATFX_CREATE_BUMPED_TEXTURE,
    HOOK_RW_MATRIX_IDENTITY_ERROR,
    HOOK_RP_WORLD_SECTOR_TIE_DESTROY,
    HOOK_RP_WORLD_SECTOR_LIGHT_TIE_DESTROY,
    HOOK_RT_DICT_DESTROY,
    HOOK_RT_DICT_SCHEMA_CREATE_DICT,
    HOOK_RT_DICT_FIND_NAMED_ENTRY,
    HOOK_RT_DICT_SCHEMA_STREAM_READ_DICT,
];

/// This module's phase B natives (entries shorter than the 5-byte patch).
pub const NATIVES: &[NativeReg] =
    &[NATIVE_UV_ANIM_RETURN_ZERO, NATIVE_SKIN_ATOMIC_STREAM_GET_SIZE, crate::clump::NATIVE_DEFAULT_CALLBACK];
