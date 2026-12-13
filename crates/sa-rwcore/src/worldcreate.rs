//! RpWorld creation as `CGame::InitialiseRenderWare` (0x5BD600) runs it: `RpWorldCreate` with the
//! bounding box (-10000..10000 on each axis), `RpWorldUnlock` and `_rpMeshOptimise` for its single
//! empty sector, `RpWorldAddCamera` / `RpWorldRemoveCamera`, and the light world-sync callback the
//! world-object light extension installs (`RpWorldAddLight` of `Light::LightsCreate` runs it through
//! the frame). PORT-RW-1 follow-up, written for the native boot; ported from the 1.0 US bytes.
//!
//! `RpWorld` (0x70 + plugins, registry 0x8D62D0): +0 RwObject (type 7), +8 flags, +0xC render order,
//! +0x10 RpMaterialList (+0 array, +4 count, +8 space), +0x1C root sector, +0x20 numTexCoordSets,
//! +0x24 numClumpsIn..., +0x28 current clump link, +0x2C clump list, +0x34 / +0x3C light lists (local /
//! directional), +0x44..+0x4C, +0x50 bbox sup, +0x5C bbox inf, +0x68 sector render callback,
//! +0x6C. `RpWorldSector` (0x88 + plugins, registry 0x8D736C): +0 type (-1 = leaf), +4 triangles
//! (8 bytes: u16 v0, v1, v2, matIndex), +8..+0x30, +0x34, +0x38 / +0x40 atomic / light tie lists,
//! +0x48 bbox sup, +0x54 bbox inf, +0x60 / +0x6C tight bbox, +0x78 mesh header, +0x7C, u16 +0x80
//! material-list window base, u16 +0x82 numVertices, u16 +0x84 numTriangles. Plane node: +0 type
//! (byte offset of the axis: 0, 4, 8), +8 left, +0xC right, +0x10 left value, +0x14 right value.

use sa_core::abi::HookReg;
use sa_core::field::addr32 as a32;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RpMaterial, RwMatrix, RwTexture, RwV3d};
use sa_core::{hook, orig};
use sa_math::x87::{Cmp, X87};

use crate::common::{
    RwError, f32_of, llink, p8, rd, rw_error1, rw_error2, rw_error_set, rw_free, rw_malloc, rw_memory_alloc,
    rw_memory_free, wr, x,
};
use crate::views::{
    RpLight, RpLightTie, RpPlaneSector, RpSector, RpWorld, RpWorldListEntry, RpWorldSector, RwBBox, RwCamera,
    RwPluginRegistry,
};
use crate::worldplugin::{
    LIGHT_WORLD_OFFSET, SECTOR_REGISTRY, WORLD_REGISTRY, camera_ext, free_ties, object_ext, world_globals,
    world_obj_globals,
};

/// `RwObject` type of a world (rpWORLD).
const RP_WORLD: u8 = 7;
/// The world's private flag: allocated in one block with its sectors (rpWORLDSINGLEMALLOC).
pub(crate) const WORLD_SINGLE_MALLOC: u8 = 0x01;
/// `RpWorld` flags: build tri-strip meshes (rpWORLDTRISTRIP).
const WORLD_TRISTRIP: u8 = 0x01;
/// Where an entry of the world list keeps its link.
const WORLD_ENTRY_LINK: isize = 8;
/// `_rpSectorDefaultRenderCallBack`.
const DEFAULT_SECTOR_RENDER_CB: u32 = 0x74EEC0;
/// `_rpTriListMeshGenerate`.
const TRILIST_GENERATE: u32 = 0x75D530;

sa_core::globals! {
    list WORLDCREATE_GLOBALS;
    /// The static empty `RpMeshHeader` `_rpMeshOptimise` returns for a build mesh without triangles
    pub static EMPTY_MESH_HEADER @ 0x8D6378: [u32; 4] = [0; 4];
    /// The tri-strip mesh generator (`RpMeshSetTriStripMethod`)
    pub static TRI_STRIP_METHOD @ 0x8D6388: u32 = 0x7591B0;
    /// The tri-strip mesh generator's data
    pub static TRI_STRIP_DATA @ 0x8D638C: u32 = 0;
}

use crate::bindings::build_mesh_add_triangle;
use crate::bindings::build_mesh_create;
use crate::bindings::build_mesh_destroy;
use sa_core::bindings::material_list_deinitialize;
use crate::bindings::material_list_initialize;
use crate::bindings::mesh_destroy;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use crate::bindings::mesh_optimise_call;
use crate::bindings::frame_get_ltm;
use crate::bindings::rw_frame_update_objects as frame_update_objects;
orig! {
    /// `RpWorldUnlock(world)` (0x74F210)
    fn world_unlock_call(w: GPtr<u8>) -> GPtr<u8> = cdecl 0x74F210 => rp_world_unlock;
    /// `_rpWorldSectorDeinstanceAll(sector)` (0x74ECA0)
    pub fn sector_deinstance_all(s: GPtr<u8>) = cdecl 0x74ECA0 => crate::frontier_b::rp_world_sector_deinstance_all;
    /// `_rpWorldSectorDestroyRecurse(sector)` (0x74ED50)
    pub fn sector_destroy_recurse(s: GPtr<u8>) = cdecl 0x74ED50 => crate::frontier_b::rp_world_sector_destroy_recurse;
    /// A mesh generator `gen(buildMesh, data)` (`_rpTriListMeshGenerate` or the tri-strip method)
    fn call_mesh_generator(f: u32, bm: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
    /// A light's saved frame-sync callback `cb(light)`
    fn call_light_sync(f: u32, light: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
}

/// `RwErrorSet({2, _rwerror(code, a)})` (RpWorld's plugin id).
pub(crate) fn world_error2(code: u32, a: u32) {
    let mut e = RwError {
        plugin_id: 2,
        error_code: 0,
    };
    e.error_code = rw_error2(code, a) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// `RwErrorSet({2, _rwerror(code)})`.
fn world_error1(code: u32) {
    let mut e = RwError {
        plugin_id: 2,
        error_code: 0,
    };
    e.error_code = rw_error1(code) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// Copies a vector as three dwords.
fn copy_v3(dst: RwV3d, src: RwV3d) {
    dst.x().bits().write(src.x().bits().read());
    dst.y().bits().write(src.y().bits().read());
    dst.z().bits().write(src.z().bits().read());
}

/// A plugin registry's object size.
fn registry_size(registry: &sa_core::mem::Global<[u32; 6]>) -> u32 {
    registry.place::<RwPluginRegistry>().size_of_struct().read() as u32
}

/// The world list entry that holds `link`.
pub(crate) fn world_entry_of_link(link: GPtr<u8>) -> RpWorldListEntry {
    RpWorldListEntry::from(link.byte_add(-WORLD_ENTRY_LINK))
}

/// `RpWorldCreate(boundingBox)` (0x74F760): the world (`rwmalloc(registry size, 0x3000B)`; failure
/// reports `{2, E_RW_NOMEM(size)}`) with an empty material list, flags 0, render order 2; one leaf
/// sector (`rwmalloc(sector registry size, 0x3000B)`; failure reports `{2, E_RW_NOMEM(4)}` (sic) and
/// frees the world) with empty tie lists, no geometry and both its boxes = the box; the world's box =
/// the box, empty clump and light lists, the default sector render callback. The world is linked into
/// the WORLDMODULE list (a 0x10-byte link {world, the world registry's size, RwLLLink}; an allocation
/// failure only skips the link), both plugin registries' constructors run, then `RpWorldUnlock`.
/// When that fails: the link is removed and freed, every leaf's mesh destroyed (sector-stack walk),
/// the material list deinitialised, the sectors deinstanced (flag bit 0 of `world+3`) or destroyed,
/// the world's plugin destructors run, the world freed, NULL returned.
#[hook(addr = 0x74F760, conv = cdecl, name = "RpWorldCreate", expect = "A1 D0 62 8D 00")]
pub fn rp_world_create(bbox: GPtr<u8>) -> GPtr<u8> {
    let w = rw_malloc(registry_size(&WORLD_REGISTRY), 0x3000B);
    if w.is_null() {
        world_error2(0x8000_0013, registry_size(&WORLD_REGISTRY));
        return GPtr::NULL;
    }
    let world = RpWorld::from(w);
    let bbox = RwBBox::from(bbox);
    let object = world.object();
    object.kind().write(RP_WORLD);
    object.sub_type().write(0);
    object.flags().write(0);
    object.private_flags().write(0);
    object.parent().clear();
    material_list_initialize(world.material_list().ptr());
    world.flags().write(0);
    world.render_order().write(2);
    let s = rw_malloc(registry_size(&SECTOR_REGISTRY), 0x3000B);
    if s.is_null() {
        world_error2(0x8000_0013, 4);
        rw_free(w);
        return GPtr::NULL;
    }
    let sector = RpWorldSector::from(s);
    let l = sector.coll_atomics_in_world_sector().link();
    l.prev().set(l);
    l.next().set(l);
    let l = sector.lights_in_world_sector().link();
    l.prev().set(l);
    sector.kind().write(-1);
    l.next().set(l);
    sector.rep_entry().clear();
    sector.mesh().clear();
    sector.num_vertices().write(0);
    sector.num_triangles().write(0);
    sector.vertices().clear();
    sector.triangles().clear();
    sector.normals().clear();
    for k in 0..8 {
        sector.tex_coords().at(k).clear();
    }
    sector.pre_lit_lum().clear();
    copy_v3(sector.bounding_box().inf(), bbox.inf());
    copy_v3(sector.bounding_box().sup(), bbox.sup());
    copy_v3(sector.tight_bounding_box().inf(), bbox.inf());
    let tight_sup = sector.tight_bounding_box().sup();
    tight_sup.x().bits().write(bbox.sup().x().bits().read());
    tight_sup.y().bits().write(bbox.sup().y().bits().read());
    sector.pipeline().clear();
    tight_sup.z().bits().write(bbox.sup().z().bits().read());
    world.root_sector().set_raw(s);
    world.num_tex_coord_sets().write(0);
    let origin = world.world_origin();
    origin.z().bits().write(0);
    origin.y().bits().write(0);
    origin.x().bits().write(0);
    copy_v3(world.bounding_box().inf(), bbox.inf());
    let sup = world.bounding_box().sup();
    sup.x().bits().write(bbox.sup().x().bits().read());
    sup.y().bits().write(bbox.sup().y().bits().read());
    world.num_clumps_in_world().write(0);
    sup.z().bits().write(bbox.sup().z().bits().read());
    let l = world.clump_list().link();
    l.prev().set(l);
    world.current_clump_link().set(l);
    l.next().set(l);
    let l = world.light_list().link();
    l.prev().set(l);
    l.next().set(l);
    let l = world.directional_light_list().link();
    l.next().set(l);
    l.prev().set(l);
    world.render_call_back().write(DEFAULT_SECTOR_RENDER_CB);
    world.pipeline().clear();
    let wsize = registry_size(&WORLD_REGISTRY);
    let link = rw_memory_alloc(world_globals().world_free_list().get().ptr(), 0x40507);
    if !link.is_null() {
        let entry = RpWorldListEntry::from(link);
        entry.world().set(world);
        entry.size().write(wsize);
        let ll = entry.link();
        ll.next().write(world_globals().world_list().link().next().read());
        ll.prev().set(world_globals().world_list().link());
        world_globals().world_list().link().next().get().prev().set(ll);
        world_globals().world_list().link().next().set(ll);
    }
    plugin_init_object(WORLD_REGISTRY.ptr().cast(), w);
    plugin_init_object(SECTOR_REGISTRY.ptr().cast(), s);
    if !world_unlock_call(w).is_null() {
        return w;
    }
    world_destroy(w);
    GPtr::NULL
}

/// The body `RpWorldDestroy` (0x74F610) and `RpWorldCreate`'s failure path share: the world's link is unlinked from
/// the WORLDMODULE list and freed, every leaf's mesh destroyed (sector-stack walk; the original's 64-entry frame
/// array), the material list deinitialised, the sectors deinstanced (flag bit 0 of `world+3`) or destroyed, the
/// world's plugin destructors run and the world freed.
fn world_destroy(w: GPtr<u8>) {
    let head = a32(world_globals().world_list().link().ptr());
    let mut e = llink::next(world_globals().world_list().link());
    while a32(e) != head {
        let entry = world_entry_of_link(e);
        if entry.world().read() == w {
            llink::remove_reread(entry.link());
            rw_memory_free(world_globals().world_free_list().get().ptr(), entry.ptr());
            break;
        }
        e = llink::next(e);
    }
    // Destroy every leaf's mesh (sector-stack walk).
    let mut stack = [0u32; 64];
    let mut sp: i32 = 0;
    let world = RpWorld::from(w);
    let mut sec = world.root_sector().get().ptr();
    if !sec.is_null() {
        loop {
            if RpSector::from(sec).kind().read() < 0 {
                let mesh = RpWorldSector::from(sec).mesh();
                if let Some(m) = mesh.read() {
                    mesh_destroy(m.ptr());
                    mesh.clear();
                }
                sec = p8(stack[sp as usize]);
                sp -= 1;
            } else {
                let plane = RpPlaneSector::from(sec);
                sp += 1;
                stack[sp as usize] = a32(plane.right_sub_tree().get().ptr());
                sec = plane.left_sub_tree().get().ptr();
            }
            if sp < 0 {
                break;
            }
        }
    }
    material_list_deinitialize(world.material_list().ptr());
    let root = world.root_sector().read();
    if world.object().private_flags().read() & WORLD_SINGLE_MALLOC != 0 {
        if let Some(root) = root {
            sector_deinstance_all(root.ptr());
        }
    } else if let Some(root) = root {
        sector_destroy_recurse(root.ptr());
    }
    plugin_deinit_object(WORLD_REGISTRY.ptr().cast(), w);
    rw_free(w);
}

/// `RpWorldDestroy(RpWorld*)` (0x74F610, cdecl): [`world_destroy`]; returns 1.
#[hook(addr = 0x74F610, conv = cdecl, name = "RpWorldDestroy", expect = "A1 24 7B C9 00 8B 0D 4C 25 C9 00",
       route = "L2", hazards = "heap-writes",
       note = "CGame::ShutdownRenderWare (game exit)")]
pub fn rp_world_destroy(w: GPtr<u8>) -> u32 {
    world_destroy(w);
    1
}

/// Linear search of `arr[0..count)` (u16 index and count, as the bytes compare 16-bit halves); when
/// not found the value is appended and the count (a full dword) incremented. Returns the index.
fn find_or_add(arr: GPtr<u8>, count: &mut u32, v: u32) -> u32 {
    let mut i: u32 = 0;
    if (*count as u16) > 0 {
        loop {
            if rd::<u32>(arr, ((i & 0xFFFF) * 4) as isize) == v {
                break;
            }
            i = i.wrapping_add(1);
            if (i as u16) >= (*count as u16) {
                break;
            }
        }
    }
    if (i as u16) == (*count as u16) {
        wr::<u32>(arr, ((i & 0xFFFF) * 4) as isize, v);
        *count = count.wrapping_add(1);
    }
    i
}

/// `RpWorldUnlock(world)` (0x74F210): NULL root returns NULL. Walks the sector tree (explicit stack of
/// right children, 60 entries in the original's frame); for every leaf without a mesh: a build mesh
/// for its triangles (failure returns NULL); when the world has materials, three scratch arrays of
/// `numMaterials` words (hints 0x10006 / 0x10507 / 0x10507, not NULL-checked) collect the distinct
/// textures, rasters and pipelines (u16 linear searches) and every triangle is added with its
/// material (`window[matIndex]`, window = materials + u16 sector+0x80) and the three indices; then
/// `_rpMeshOptimise(buildMesh, world flags & 1)` becomes the sector's mesh (failure destroys the
/// build mesh and returns NULL). Returns the world.
#[hook(addr = 0x74F210, conv = cdecl, name = "RpWorldUnlock", expect = "81 EC 30 01 00 00")]
pub fn rp_world_unlock(w: GPtr<u8>) -> GPtr<u8> {
    let world = RpWorld::from(w);
    let mut sec = world.root_sector().get().ptr();
    if sec.is_null() {
        return GPtr::NULL;
    }
    let mut stack = [0u32; 64];
    let mut sp: i32 = 0;
    loop {
        if RpSector::from(sec).kind().read() < 0 {
            let s = RpWorldSector::from(sec);
            let materials = a32(world.material_list().materials().read());
            let window = p8(materials.wrapping_add(u32::from(s.material_list_window_base().read()) * 4));
            if !s.mesh().is_some() {
                let bm = build_mesh_create(u32::from(s.num_triangles().read()));
                if bm.is_null() {
                    return GPtr::NULL;
                }
                let nmat = world.material_list().num_materials().read() as u32;
                if nmat != 0 {
                    let size = nmat.wrapping_mul(4);
                    let tex_arr = rw_malloc(size, 0x10006);
                    let ras_arr = rw_malloc(size, 0x10507);
                    let pipe_arr = rw_malloc(size, 0x10507);
                    let (mut ntex, mut nras, mut npipe) = (0u32, 0u32, 0u32);
                    let mut i: i32 = 0;
                    if s.num_triangles().read() > 0 {
                        loop {
                            let tri = s.triangles().get().offset(i as isize);
                            let mi = tri.material_index().read();
                            let mat = RpMaterial::from(p8(rd::<u32>(window, (mi as isize) * 4)));
                            let tex = a32(mat.texture().read().into());
                            let ti = find_or_add(tex_arr, &mut ntex, tex);
                            let ras = if tex != 0 { a32(RwTexture::from(p8(tex)).raster().read().into()) } else { 0 };
                            let ri = find_or_add(ras_arr, &mut nras, ras);
                            let pi = find_or_add(pipe_arr, &mut npipe, a32(mat.pipeline().read()));
                            let v = tri.vert_index();
                            build_mesh_add_triangle(
                                bm,
                                mat.ptr(),
                                u32::from(v.at(0).read()),
                                u32::from(v.at(1).read()),
                                u32::from(v.at(2).read()),
                                u32::from(tri.material_index().read()),
                                ti,
                                ri,
                                pi,
                            );
                            i += 1;
                            if i >= i32::from(s.num_triangles().read()) {
                                break;
                            }
                        }
                    }
                    rw_free(tex_arr);
                    rw_free(ras_arr);
                    rw_free(pipe_arr);
                }
                let tri_strip = Field::<u8>::at(world.flags().ptr()).read() & WORLD_TRISTRIP != 0;
                let flags = if tri_strip { 1 } else { 0 };
                let m = mesh_optimise_call(bm, flags);
                if m.is_null() {
                    build_mesh_destroy(bm);
                    return GPtr::NULL;
                }
                s.mesh().set_raw(m);
            }
            sec = p8(stack[sp as usize]);
            sp -= 1;
        } else {
            let plane = RpPlaneSector::from(sec);
            sp += 1;
            stack[sp as usize] = a32(plane.right_sub_tree().get().ptr());
            sec = plane.left_sub_tree().get().ptr();
        }
        if sp < 0 {
            break;
        }
    }
    w
}

/// `_rpMeshOptimise(buildMesh, flags)` (0x75D970): NULL returns NULL; a build mesh without triangles
/// is destroyed and the static empty mesh header 0x8D6378 returned; otherwise the generator (flag bit
/// 0: the tri-strip method and its data from 0x8D6388 / 0x8D638C, else `_rpTriListMeshGenerate` with
/// data 0) builds the mesh, and on success the build mesh is destroyed. On failure the build mesh is
/// kept (the caller destroys it) and NULL returned.
#[hook(addr = 0x75D970, conv = cdecl, name = "_rpMeshOptimise", expect = "56 57 8B 7C 24 0C")]
pub fn rp_mesh_optimise(bm: GPtr<u8>, flags: u32) -> GPtr<u8> {
    if bm.is_null() {
        return GPtr::NULL;
    }
    if rd::<u32>(bm, 4) == 0 {
        build_mesh_destroy(bm);
        return EMPTY_MESH_HEADER.ptr().cast();
    }
    let (f, data) = if flags & 1 != 0 {
        (TRI_STRIP_METHOD.get(), TRI_STRIP_DATA.get())
    } else {
        (TRILIST_GENERATE, 0)
    };
    let m = call_mesh_generator(f, bm, data);
    if m.is_null() {
        return GPtr::NULL;
    }
    build_mesh_destroy(bm);
    m
}

/// `RpWorldAddCamera(world, camera)` (0x750F20): updates the camera's frame objects when it has a
/// frame, then stores the world in the camera's world extension (+0xC). Returns `world`.
#[hook(addr = 0x750F20, conv = cdecl, name = "RpWorldAddCamera", expect = "8B 44 24 08 8B 0D A4 25 C9 00")]
pub fn rp_world_add_camera(world: GPtr<u8>, camera: GPtr<u8>) -> GPtr<u8> {
    let c = camera_ext(camera);
    let frame = RwCamera::from(camera).object().object().parent().read();
    if !frame.is_null() {
        frame_update_objects(frame);
    }
    c.world().set_raw(world);
    world
}

/// `RpWorldRemoveCamera(world, camera)` (0x750F50): when the camera is in a world, clears its world
/// and its visible-sector count (+8) and returns `world` (not checked against the camera's world);
/// else NULL.
#[hook(addr = 0x750F50, conv = cdecl, name = "RpWorldRemoveCamera", expect = "8B 44 24 08 8B 0D A4 25 C9 00")]
pub fn rp_world_remove_camera(world: GPtr<u8>, camera: GPtr<u8>) -> GPtr<u8> {
    let c = camera_ext(camera);
    if !c.world().is_some() {
        return GPtr::NULL;
    }
    c.world().clear();
    c.count().write(0);
    world
}

/// `_rpWorldObjLightSync(light)` (0x750AC0), the frame-sync callback the world-object light
/// constructor installs: calls the saved sync callback (FALSE reports `{2, E_RW_NULLP}` and returns
/// the light). Directional/ambient lights (subtype < 0x80) and lights without world or frame stop
/// there. Otherwise every tie of the light is unlinked and freed, the light's box `pos ± radius`
/// (x87 single adds stored as f32: sup x, y, z, then inf x, y, z) is pushed down the world's sector
/// tree (plane node: inf < left value goes left, and also right when sup > right value; else right
/// when sup > right value; unordered compares take the "not less" / "not greater" side as the bytes
/// test them), and each reached leaf gets a new tie (`O+4` freelist, hint 0x30507, not NULL-checked)
/// linked at the head of the sector's light list (+0x40) and of the light's tie list (+0x2C).
/// Returns the light.
#[hook(addr = 0x750AC0, conv = cdecl, name = "_rpWorldObjLightSync", expect = "A1 B0 25 C9 00")]
pub fn rp_world_obj_light_sync(light: GPtr<u8>) -> GPtr<u8> {
    let e = object_ext(light, &LIGHT_WORLD_OFFSET);
    if call_light_sync(e.saved_sync().read(), light).is_null() {
        world_error1(0x8000_0016);
        return light;
    }
    let l = RpLight::from(light);
    if l.object().object().sub_type().read() < 0x80 {
        return light;
    }
    let world = e.world().read();
    let frame = l.object().object().parent().read();
    let Some(world) = world else {
        return light;
    };
    if frame.is_null() {
        return light;
    }
    let radius = l.radius().read();
    free_ties(l.world_sectors_in_light(), true);
    let pos = RwMatrix::from(frame_get_ltm(frame)).pos();
    let (px, py, pz) = (pos.x().read(), pos.y().read(), pos.z().read());
    // sup at [0..3), inf at [3..6) (the original's locals +0x14.. and +0x20..)
    let b = [
        f32_of(x(px).fadd_m(radius)),
        f32_of(x(py).fadd_m(radius)),
        f32_of(x(pz).fadd_m(radius)),
        f32_of(x(px).fsub_m(radius)),
        f32_of(x(py).fsub_m(radius)),
        f32_of(x(pz).fsub_m(radius)),
    ];
    let sup = |ty: u32| b[(ty / 4) as usize];
    let inf = |ty: u32| b[3 + (ty / 4) as usize];
    let ties_head = l.world_sectors_in_light().link();
    let mut stack = [0u32; 64];
    let mut sp: i32 = 0;
    let mut sec = world.root_sector().get().ptr();
    loop {
        let ty = RpSector::from(sec).kind().read();
        if ty < 0 {
            let free_list = world_obj_globals().light_tie_free_list().get();
            let tie = RpLightTie::from(rw_memory_alloc(free_list.ptr(), 0x30507));
            tie.sect().set_raw(sec);
            tie.light().set(l);
            llink::add_head_prev_first(
                RpWorldSector::from(sec).lights_in_world_sector().link(),
                tie.light_in_world_sector(),
            );
            llink::add_head_prev_first(ties_head, tie.world_sector_in_light());
            sec = p8(stack[sp as usize]);
            sp -= 1;
        } else {
            let t = ty as u32;
            let plane = RpPlaneSector::from(sec);
            let lv = plane.left_value().read();
            let rv = plane.right_value().read();
            // fcomp inf, left; test ah, 5; jp -> not (inf < left)
            if X87::from_f32(inf(t)).fcom(X87::from_f32(lv)) == Cmp::Less {
                sec = plane.left_sub_tree().get().ptr();
                // fcomp sup, right; and 0x4100; jne -> sup <= right or unordered
                if X87::from_f32(sup(t)).fcom(X87::from_f32(rv)) == Cmp::Greater {
                    sp += 1;
                    stack[sp as usize] = a32(plane.right_sub_tree().get().ptr());
                }
            } else if X87::from_f32(sup(t)).fcom(X87::from_f32(rv)) == Cmp::Greater {
                sec = plane.right_sub_tree().get().ptr();
            } else {
                sec = p8(stack[sp as usize]);
                sp -= 1;
            }
        }
        if sp < 0 {
            break;
        }
    }
    light
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RP_WORLD_CREATE,
    HOOK_RP_WORLD_DESTROY,
    HOOK_RP_WORLD_UNLOCK,
    HOOK_RP_MESH_OPTIMISE,
    HOOK_RP_WORLD_ADD_CAMERA,
    HOOK_RP_WORLD_REMOVE_CAMERA,
    HOOK_RP_WORLD_OBJ_LIGHT_SYNC,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = WORLDCREATE_GLOBALS;
