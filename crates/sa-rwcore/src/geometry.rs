//! GEOMETRYMODULE (RpWorld): `RpGeometry` and `RpMorphTarget` (PORT-RW-1). Ported from the 1.0 US
//! bytes; `docs/re/specs/RW/RpGeometry.md` is the reading aid.
//!
//! `RpGeometry` is one malloc'd block of 0x60 bytes plus its plugins (not a freelist object).
//! RpWorld errors are `RwErrorSet({2, _rwerror(..)})`.
//!
//! Argument slots the originals reuse as locals (not reproduced): `RpGeometryCreate` keeps the low flag
//! byte in its `format` slot, `RpGeometryForAllMaterials` the material count in its `geometry` slot.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_core::view::View;
use sa_core::views::{RpGeometry, RpMaterial, RpMorphTarget, RpTriangle, RwSphere, RwTexture, RwV3d};

use crate::common::{
    RwError, f32_of, low_byte, p8, rd, rw_error_set, rw_error1, rw_error2, rw_free, rw_malloc, rw_realloc, wr, x,
};
use crate::views::RwPluginRegistry;

sa_core::globals! {
    list GEOMETRY_GLOBALS;
    /// GEOMETRYMODULE's offset in `RwGlobals` and its open count
    static GEOMETRY_MODULE_OFFSET @ 0xC924E0: u32 = 0;
    static GEOMETRY_INSTANCES @ 0xC924E4: u32 = 0;
    /// The `RpGeometry` plugin registry
    pub(crate) static GEOMETRY_REGISTRY @ 0x8D628C: [u32; 6] = [0x60, 0x60, 0, 0, 0, 0];
}

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = GEOMETRY_GLOBALS;

/// The `RpGeometry` plugin registry.
pub(crate) fn geometry_registry() -> GPtr<u8> {
    GEOMETRY_REGISTRY.ptr().cast()
}
/// 0.5f (0x858B8C), 0.0f (0x858B50), 1.001f (0x872490).
const HALF: f32 = 0.5;
const ZERO: f32 = 0.0;
const RADIUS_SCALE: f32 = f32::from_bits(0x3F80_20C5);

const FLAG_TRISTRIP: u32 = 0x1;
const FLAG_NORMALS: u32 = 0x10;
const FLAG_NATIVE: u32 = 0x0100_0000;

const E_RW_NOMEM: u32 = 0x8000_0013;
const E_RW_BADVERSION: u32 = 0x8000_0004;
/// Core error 6 (too many vertices).
const E_TOO_MANY_VERTICES: u32 = 6;

use crate::bindings::bbox_calculate as rw_bbox_calculate;
use crate::bindings::build_mesh_add_triangle as rp_build_mesh_add_triangle;
use crate::bindings::build_mesh_create as rp_build_mesh_create;
use crate::bindings::build_mesh_destroy as rp_build_mesh_destroy;
use sa_core::bindings::material_list_deinitialize as material_list_deinitialize_call;
use crate::bindings::material_list_find_call;
use crate::bindings::material_list_get_material_call;
use crate::bindings::material_list_initialize as material_list_initialize_call;
use crate::bindings::mesh_destroy as rp_mesh_destroy;
use crate::bindings::plugin_add;
use crate::bindings::plugin_add_stream;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use crate::bindings::rw_sqrt;
use crate::bindings::mesh_optimise_call as rp_mesh_optimise;
use crate::bindings::resources_free_res_entry as rw_resources_free_res_entry;
use crate::bindings::material_list_append_call;
orig! {
    /// `RpGeometryAddMorphTargets(geometry, n)` (0x74C310)
    fn add_morph_targets_call(gm: GPtr<u8>, n: i32) -> i32 = cdecl 0x74C310 => rp_geometry_add_morph_targets;
    /// A material callback `cb(material, data)` (`RpGeometryForAllMaterials`)
    fn call_material_cb(f: u32, m: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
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

/// `cb_GEOMETRYMODULE_RwEngine_Open(instance, offset, size)` (0x74BFA0).
#[hook(addr = 0x74BFA0, conv = cdecl, name = "cb_GEOMETRYMODULE_RwEngine_Open", expect = "8B 44 24 08 A3 E0 24 C9 00")]
pub fn geometry_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    GEOMETRY_MODULE_OFFSET.set(offset);
    GEOMETRY_INSTANCES.set(GEOMETRY_INSTANCES.get().wrapping_add(1));
    instance
}

/// `cb_GEOMETRYMODULE_RwEngine_Close(instance, offset, size)` (0x74BFC0).
#[hook(addr = 0x74BFC0, conv = cdecl, name = "cb_GEOMETRYMODULE_RwEngine_Close", expect = "A1 E4 24 C9 00")]
pub fn geometry_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    GEOMETRY_INSTANCES.set(GEOMETRY_INSTANCES.get().wrapping_sub(1));
    instance
}

/// `RpMorphTargetCalcBoundingSphere(mt, sphere)` (0x74C200): centre = half the bbox sum (x87, each
/// coordinate stored f32; z is stored before scaling), radius = `sqrt(max squared distance) * 1.001f`
/// (the sqrt only when the maximum is > 0; no vertices -> radius 0). Returns mt.
#[hook(addr = 0x74C200, conv = cdecl, name = "RpMorphTargetCalcBoundingSphere", expect = "83 EC 2C 56 57")]
pub fn rp_morph_target_calc_bounding_sphere(mt: GPtr<u8>, out: GPtr<u8>) -> GPtr<u8> {
    let rp_morph_target = RpMorphTarget::from(mt);
    let mut max_d2: f32 = f32::from_bits(0);
    let n = rd::<u32>(p8(rp_morph_target.parent_geom().bits().read()), 0x14);
    // RwBBox {sup, inf}
    let mut bb = [0f32; 6];
    rw_bbox_calculate(
        GPtr::from_raw(bb.as_mut_ptr()).cast(),
        p8(rp_morph_target.verts().bits().read()),
        n as i32,
    );
    let sx = x(bb[0]).fadd_m(bb[3]);
    let sy = x(bb[1]).fadd_m(bb[4]);
    let sz = x(bb[2]).fadd_m(bb[5]);
    let verts = p8(rp_morph_target.verts().bits().read());
    let cz0 = f32_of(sz);
    let cx = f32_of(sx.fmul_m(HALF));
    let cy = f32_of(sy.fmul_m(HALF));
    let cz = f32_of(x(cz0).fmul_m(HALF));
    if n != 0 {
        let mut v = verts;
        let mut k = n;
        loop {
            let vertex = RwV3d::from(v);
            let dx = x(vertex.x().read()).fsub_m(cx);
            let dy = x(vertex.y().read()).fsub_m(cy);
            let dz = x(vertex.z().read()).fsub_m(cz);
            let d2 = dy.fmul(dy).fadd(dx.fmul(dx)).fadd(dz.fmul(dz));
            if !d2.fcom(x(max_d2)).test_any(0x41) {
                max_d2 = f32_of(d2);
            }
            v = v.byte_add(0xC);
            k = k.wrapping_sub(1);
            if k == 0 {
                break;
            }
        }
        if !x(max_d2).fcom(x(ZERO)).test_any(0x41) {
            max_d2 = f32_of(X87::from_f64_exact(rw_sqrt(max_d2)));
        }
    }
    let sphere = RwSphere::from(out);
    sphere.center().x().write(cx);
    sphere.center().y().write(cy);
    sphere.center().z().write(cz);
    sphere.radius().write(f32_of(x(max_d2).fmul_m(RADIUS_SCALE)));
    mt
}

/// `RpGeometryAddMorphTargets(geometry, n)` (0x74C310): grows the morph-target block (realloc, moving
/// the old vertex data up by `n * 0x1C` bytes backwards, or malloc; hint 0x3000F; failure -> error
/// {2, E_RW_NOMEM(total)}, -1), re-points every target's verts/normals, initialises the new targets
/// (zero sphere, parent). Returns the first new index.
#[hook(addr = 0x74C310, conv = cdecl, name = "RpGeometryAddMorphTargets", expect = "83 EC 08 53 55")]
pub fn rp_geometry_add_morph_targets(gm: GPtr<u8>, n: i32) -> i32 {
    let rp_geometry = RpGeometry::from(gm);
    let flags = rp_geometry.flags().read();
    let per: u32 = if flags & FLAG_NATIVE != 0 {
        0x1C
    } else {
        let a = (rp_geometry.num_vertices().read() as u32).wrapping_mul(12);
        let mut p = a.wrapping_add(0x1C);
        if flags & FLAG_NORMALS != 0 {
            p = p.wrapping_add(a);
        }
        p
    };
    let total = (rp_geometry.num_morph_targets().read().wrapping_add(n) as u32).wrapping_mul(per);
    let old = p8(rp_geometry.morph_target().bits().read());
    let p = if !old.is_null() {
        let p = rw_realloc(old, total, 0x3000F);
        if p.is_null() {
            error2_p2(E_RW_NOMEM, total);
            return -1;
        }
        let old_num = rp_geometry.num_morph_targets().read() as u32;
        let mut src = p.byte_add((old_num.wrapping_mul(per) as i32 as isize) - 1);
        let mut dst = src.byte_add((n as u32).wrapping_mul(0x1C) as i32 as isize);
        let mut count = per.wrapping_sub(0x1C).wrapping_mul(old_num);
        while count != 0 {
            dst.write(src.read());
            dst = dst.byte_add(-1);
            src = src.byte_add(-1);
            count -= 1;
        }
        p
    } else {
        let p = rw_malloc(total, 0x3000F);
        if p.is_null() {
            error2_p2(E_RW_NOMEM, total);
            return -1;
        }
        p
    };
    let num = rp_geometry.num_morph_targets().read().wrapping_add(n);
    rp_geometry.num_morph_targets().write(num);
    rp_geometry.morph_target().bits().write(p.addr() as u32);
    let mut cur = p.byte_add((num as u32).wrapping_mul(0x1C) as i32 as isize);
    let mut i: i32 = 0;
    if num > 0 {
        loop {
            let mt = p8(rp_geometry.morph_target().bits().read()).byte_add(i as isize * 0x1C);
            RpMorphTarget::from(mt).verts().clear();
            RpMorphTarget::from(mt).normals().clear();
            if rp_geometry.flags().read() & FLAG_NATIVE == 0 && rp_geometry.num_vertices().read() as u32 != 0 {
                RpMorphTarget::from(mt).verts().bits().write(cur.addr() as u32);
                cur = cur.byte_add((rp_geometry.num_vertices().read() as u32).wrapping_mul(12) as i32 as isize);
                if low_byte(rp_geometry.flags()).read() & 0x10 != 0 {
                    RpMorphTarget::from(mt).normals().bits().write(cur.addr() as u32);
                    cur = cur.byte_add((rp_geometry.num_vertices().read() as u32).wrapping_mul(12) as i32 as isize);
                }
            }
            i += 1;
            if i >= rp_geometry.num_morph_targets().read() {
                break;
            }
        }
    }
    let mut i = rp_geometry.num_morph_targets().read().wrapping_sub(n);
    while i < rp_geometry.num_morph_targets().read() {
        let mt = p8(rp_geometry.morph_target().bits().read()).byte_add((i as u32).wrapping_mul(0x1C) as i32 as isize);
        RpMorphTarget::from(mt).bounding_sphere().center().x().write(0.0);
        RpMorphTarget::from(mt).bounding_sphere().center().y().write(0.0);
        RpMorphTarget::from(mt).bounding_sphere().center().z().write(0.0);
        RpMorphTarget::from(mt).bounding_sphere().radius().write(0.0);
        RpMorphTarget::from(mt).parent_geom().bits().write(gm.addr() as u32);
        i += 1;
    }
    rp_geometry.num_morph_targets().read().wrapping_sub(n)
}

/// `RpGeometryAddMorphTarget(geometry)` (0x74C4D0): `RpGeometryAddMorphTargets(geometry, 1)`.
#[hook(addr = 0x74C4D0, conv = cdecl, name = "RpGeometryAddMorphTarget", expect = "8B 44 24 04 6A 01")]
pub fn rp_geometry_add_morph_target(gm: GPtr<u8>) -> i32 {
    add_morph_targets_call(gm, 1)
}

/// `RpGeometryTriangleSetVertexIndices(geometry, tri, v1, v2, v3)` (0x74C690). Returns geometry.
#[hook(addr = 0x74C690, conv = cdecl, name = "RpGeometryTriangleSetVertexIndices", expect = "8B 44 24 08 66 8B 4C 24 0C")]
pub fn rp_geometry_triangle_set_vertex_indices(
    gm: GPtr<u8>,
    tri: GPtr<u8>,
    v1: u32,
    v2: u32,
    v3: u32,
) -> GPtr<u8> {
    let rp_triangle = RpTriangle::from(tri);
    rp_triangle.vert_index().at(0).write(v1 as u16);
    rp_triangle.vert_index().at(1).write(v2 as u16);
    rp_triangle.vert_index().at(2).write(v3 as u16);
    gm
}

/// `RpGeometryTriangleSetMaterial(geometry, tri, material)` (0x74C6C0): NULL -> matIndex 0xFFFF; else the
/// material's list index (appended when missing; failure -> NULL, tri unchanged). Returns geometry.
#[hook(addr = 0x74C6C0, conv = cdecl, name = "RpGeometryTriangleSetMaterial", expect = "53 8B 5C 24 08")]
pub fn rp_geometry_triangle_set_material(gm: GPtr<u8>, tri: GPtr<u8>, m: GPtr<u8>) -> GPtr<u8> {
    let rp_triangle = RpTriangle::from(tri);
    if m.is_null() {
        rp_triangle.material_index().write(0xFFFF);
        return gm;
    }
    let list = gm.byte_add(0x20);
    let mut i = material_list_find_call(list, m);
    if i < 0 {
        i = material_list_append_call(list, m);
        if i < 0 {
            return GPtr::NULL;
        }
    }
    rp_triangle.material_index().write(i as u16);
    gm
}

/// `RpGeometryTriangleGetVertexIndices(geometry, tri, v1, v2, v3)` (0x74C720): the non-NULL outputs.
#[hook(addr = 0x74C720, conv = cdecl, name = "RpGeometryTriangleGetVertexIndices", expect = "8B 44 24 0C 8B 4C 24 08")]
pub fn rp_geometry_triangle_get_vertex_indices(
    gm: GPtr<u8>,
    tri: GPtr<u8>,
    v1: GPtr<u16>,
    v2: GPtr<u16>,
    v3: GPtr<u16>,
) -> GPtr<u8> {
    let rp_triangle = RpTriangle::from(tri);
    if !v1.is_null() {
        v1.write(rp_triangle.vert_index().at(0).read());
    }
    if !v2.is_null() {
        v2.write(rp_triangle.vert_index().at(1).read());
    }
    if !v3.is_null() {
        v3.write(rp_triangle.vert_index().at(2).read());
    }
    gm
}

/// `RpGeometryTriangleGetMaterial(geometry, tri)` (0x74C760): matIndex 0xFFFF -> NULL, else
/// `materials[matIndex]` (no bounds check).
#[hook(addr = 0x74C760, conv = cdecl, name = "RpGeometryTriangleGetMaterial", expect = "8B 44 24 08 66 8B 40 06")]
pub fn rp_geometry_triangle_get_material(gm: GPtr<u8>, tri: GPtr<u8>) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    let rp_triangle = RpTriangle::from(tri);
    let mi = rp_triangle.material_index().read();
    if mi == 0xFFFF {
        return GPtr::NULL;
    }
    p8(rd::<u32>(p8(rp_geometry.material_list().materials().bits().read()), mi as isize * 4))
}

/// `RpGeometryForAllMaterials(geometry, cb, data)` (0x74C790): count read once, materials pointer
/// re-read; stops when `cb` returns NULL. Returns geometry.
#[hook(addr = 0x74C790, conv = cdecl, name = "RpGeometryForAllMaterials", expect = "53 55 56 57 8B 7C 24 14")]
pub fn rp_geometry_for_all_materials(gm: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    let n = rp_geometry.material_list().num_materials().read();
    let mut i = 0;
    while i < n {
        let m = p8(rd::<u32>(p8(rp_geometry.material_list().materials().bits().read()), i as isize * 4));
        if call_material_cb(cb, m, data).is_null() {
            break;
        }
        i += 1;
    }
    gm
}

/// `RpGeometryLock(geometry, lockMode)` (0x74C7D0): `lockedSinceLastInst |= lockMode`; polygon locks
/// destroy the mesh. Returns geometry.
#[hook(addr = 0x74C7D0, conv = cdecl, name = "RpGeometryLock", expect = "8B 44 24 08 56")]
pub fn rp_geometry_lock(gm: GPtr<u8>, mode: u32) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    rp_geometry.locked_since_last_inst().write(rp_geometry.locked_since_last_inst().read() | mode as u16);
    if mode & 1 != 0 {
        let mesh = rp_geometry.mesh().bits().read();
        if mesh != 0 {
            rp_mesh_destroy(p8(mesh));
            rp_geometry.mesh().clear();
        }
    }
    gm
}

/// Index of `v` in the first `n` (u16) entries of `arr`, appending it (and counting) when missing.
fn find_or_append(arr: GPtr<u8>, count: &mut u32, v: u32) -> u32 {
    let mut i: u32 = 0;
    while (i as u16) < (*count as u16) {
        if rd::<u32>(arr, (i & 0xFFFF) as isize * 4) == v {
            break;
        }
        i += 1;
    }
    if (i as u16) == (*count as u16) {
        wr::<u32>(arr, (i & 0xFFFF) as isize * 4, v);
        *count = count.wrapping_add(1);
    }
    i
}

/// `RpGeometryUnlock(geometry)` (0x74C800): with no mesh, builds one: every triangle (only when there
/// are materials) goes into a build mesh with its texture / raster / pipeline indices (three
/// `numMaterials * 4` scratch arrays, hints 0x10006 / 0x10503 / 0x10503, unchecked); then
/// `_rpMeshOptimise(bm, tristrip)` (NULL -> build mesh destroyed, NULL). Returns geometry.
#[hook(addr = 0x74C800, conv = cdecl, name = "RpGeometryUnlock", expect = "83 EC 24 53 8B 5C 24 2C")]
pub fn rp_geometry_unlock(gm: GPtr<u8>) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    if rp_geometry.mesh().is_some() {
        return gm;
    }
    let bm = rp_build_mesh_create(rp_geometry.num_triangles().read() as u32);
    if bm.is_null() {
        return GPtr::NULL;
    }
    let nmat = rp_geometry.material_list().num_materials().read();
    if nmat > 0 {
        let size = (nmat as u32).wrapping_mul(4);
        let texs = rw_malloc(size, 0x10006);
        let rasters = rw_malloc(size, 0x10503);
        let pipes = rw_malloc(size, 0x10503);
        let (mut n_tex, mut n_ras, mut n_pipe) = (0u32, 0u32, 0u32);
        let mut i: i32 = 0;
        if rp_geometry.num_triangles().read() > 0 {
            loop {
                let t = RpTriangle::from(p8(rp_geometry.triangles().bits().read())).offset(i as isize);
                let mat = material_list_get_material_call(rp_geometry.material_list().ptr(), t.material_index().read() as i32);
                let material = RpMaterial::from(mat);
                let tex = material.texture().bits().read();
                let ti = find_or_append(texs, &mut n_tex, tex);
                let ras = if tex != 0 { RwTexture::from(p8(tex)).raster().bits().read() } else { 0 };
                let ri = find_or_append(rasters, &mut n_ras, ras);
                let pipe = material.pipeline().bits().read();
                let pi = find_or_append(pipes, &mut n_pipe, pipe);
                rp_build_mesh_add_triangle(
                    bm,
                    mat,
                    t.vert_index().at(0).read() as u32,
                    t.vert_index().at(1).read() as u32,
                    t.vert_index().at(2).read() as u32,
                    t.material_index().read() as u32,
                    ti,
                    ri,
                    pi,
                );
                i += 1;
                if i >= rp_geometry.num_triangles().read() {
                    break;
                }
            }
        }
        rw_free(texs);
        rw_free(rasters);
        rw_free(pipes);
    }
    let strip = if low_byte(rp_geometry.flags()).read() & FLAG_TRISTRIP as u8 != 0 {
        1
    } else {
        0
    };
    let mesh = rp_mesh_optimise(bm, strip);
    if mesh.is_null() {
        rp_build_mesh_destroy(bm);
        return GPtr::NULL;
    }
    rp_geometry.mesh().bits().write(mesh.addr() as u32);
    gm
}

/// `RpGeometryForAllMeshes(geometry, cb, data)` (0x74CA60): NULL without a mesh or when
/// `_rpMeshHeaderForAllMeshes` returns NULL, else geometry.
#[hook(addr = 0x74CA60, conv = cdecl, name = "RpGeometryForAllMeshes", expect = "56 8B 74 24 08")]
pub fn rp_geometry_for_all_meshes(gm: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    let mesh = rp_geometry.mesh().bits().read();
    if mesh == 0 || mesh_header_for_all_meshes_call(p8(mesh), cb, data).is_null() {
        return GPtr::NULL;
    }
    gm
}

use crate::bindings::mesh_header_for_all_meshes as mesh_header_for_all_meshes_call;

/// `RpGeometryCreate(numVerts, numTriangles, format)` (0x74CA90): validates the counts (numVerts >=
/// 0x10000 -> error {2, 6}), derives the texture coordinate set count and the low flag byte, mallocs
/// the geometry with its vertex/triangle arrays (hint 0x3000F), initialises it (matIndex 0xFFFF), adds
/// the first morph target (failure -> list deinit, free, NULL) and inits the plugins.
/// Original bug kept: more than 8 coordinate sets overrun `texCoords[8]`.
#[hook(addr = 0x74CA90, conv = cdecl, name = "RpGeometryCreate", expect = "8B 44 24 04 83 EC 08")]
pub fn rp_geometry_create(num_verts: i32, num_tris: i32, format: u32) -> GPtr<u8> {
    if num_verts < 0 {
        return GPtr::NULL;
    }
    if num_verts >= 0x10000 {
        error1_p2(E_TOO_MANY_VERTICES);
        return GPtr::NULL;
    }
    if num_tris < 0 {
        return GPtr::NULL;
    }
    let mut size = RwPluginRegistry::from(geometry_registry()).size_of_struct().read() as u32;
    let nt: u32 = if format & 0xFF_0000 != 0 {
        (format >> 16) & 0xFF
    } else if format & 0x80 != 0 {
        2
    } else {
        (format >> 2) & 1
    };
    let bits = if nt == 1 {
        4
    } else if 1 < nt {
        0x80
    } else {
        0
    };
    let fl = (format & 0x7B) | bits;
    let native = format & FLAG_NATIVE;
    if native == 0 {
        if fl & 8 != 0 {
            size = size.wrapping_add((num_verts as u32).wrapping_mul(4));
        }
        if nt > 0 {
            size = size.wrapping_add(nt.wrapping_mul(num_verts as u32).wrapping_mul(8));
        }
        size = size.wrapping_add((num_tris as u32).wrapping_mul(8));
    }
    let gm = rw_malloc(size, 0x3000F);
    if gm.is_null() {
        return GPtr::NULL;
    }
    if material_list_initialize_call(gm.byte_add(0x20)).is_null() {
        return GPtr::NULL;
    }
    RpGeometry::from(gm).morph_target().clear();
    RpGeometry::from(gm).num_morph_targets().write(0);
    RpGeometry::from(gm).object().parent().clear();
    RpGeometry::from(gm).rep_entry().clear();
    RpGeometry::from(gm).locked_since_last_inst().write(0);
    RpGeometry::from(gm).mesh().clear();
    RpGeometry::from(gm).object().kind().write(8);
    RpGeometry::from(gm).object().sub_type().write(0);
    RpGeometry::from(gm).object().flags().write(0);
    RpGeometry::from(gm).object().private_flags().write(0);
    RpGeometry::from(gm).ref_count().write(1);
    RpGeometry::from(gm).num_tex_coord_sets().write(nt as i32);
    for k in 0..8 {
        wr::<u32>(gm, 0x34 + k * 4, 0);
    }
    RpGeometry::from(gm).pre_lit_lum().clear();
    RpGeometry::from(gm).triangles().clear();
    RpGeometry::from(gm).num_triangles().write(num_tris);
    RpGeometry::from(gm).flags().write((format & 0x0F00_0000) | fl);
    RpGeometry::from(gm).num_vertices().write(num_verts);
    if native == 0 {
        let mut p = gm.byte_add(RwPluginRegistry::from(geometry_registry()).size_of_struct().read() as u32 as i32 as isize);
        let nv = num_verts as u32;
        if fl & 8 != 0 && nv != 0 {
            RpGeometry::from(gm).pre_lit_lum().bits().write(p.addr() as u32);
            p = p.byte_add(nv.wrapping_mul(4) as isize);
        }
        if nt > 0 && nv != 0 {
            for k in 0..nt as isize {
                wr::<u32>(gm, 0x34 + k * 4, p.addr() as u32);
                p = p.byte_add(nv.wrapping_mul(8) as isize);
            }
        }
        if num_tris != 0 {
            RpGeometry::from(gm).triangles().bits().write(p.addr() as u32);
            for i in 0..num_tris as isize {
                wr::<u16>(p8(RpGeometry::from(gm).triangles().bits().read()), i * 8 + 6, 0xFFFF);
            }
        }
    }
    if add_morph_targets_call(gm, 1) < 0 {
        material_list_deinitialize_call(gm.byte_add(0x20));
        rw_free(gm);
        return GPtr::NULL;
    }
    plugin_init_object(geometry_registry(), gm);
    gm
}

/// `_rpGeometryAddRef(geometry)` (0x74CCB0): refCount++ (16-bit). EAX = geometry.
#[hook(addr = 0x74CCB0, conv = cdecl, name = "_rpGeometryAddRef", expect = "8B 44 24 04 66 FF 40 0E")]
pub fn rp_geometry_add_ref(gm: GPtr<u8>) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(gm);
    rp_geometry.ref_count().write(rp_geometry.ref_count().read().wrapping_add(1));
    gm
}

/// `RpGeometryDestroy(geometry)` (0x74CCC0): `refCount - 1 > 0` -> refCount--. Otherwise frees the
/// resource entry, locks everything (0xFFF), destroys the mesh, plugin deinit, frees the morph
/// targets, releases the materials, refCount-- and frees the geometry. Returns 1.
#[hook(addr = 0x74CCC0, conv = cdecl, name = "RpGeometryDestroy", expect = "56 8B 74 24 08")]
pub fn rp_geometry_destroy(gm: GPtr<u8>) -> u32 {
    let rp_geometry = RpGeometry::from(gm);
    let rc = rp_geometry.ref_count().read();
    if (rc as i32) - 1 > 0 {
        rp_geometry.ref_count().write(rc.wrapping_sub(1));
        return 1;
    }
    let re = rp_geometry.rep_entry().bits().read();
    if re != 0 {
        rw_resources_free_res_entry(p8(re));
    }
    let mesh = rp_geometry.mesh().bits().read();
    rp_geometry.locked_since_last_inst().write(rp_geometry.locked_since_last_inst().read() | 0xFFF);
    if mesh != 0 {
        rp_mesh_destroy(p8(mesh));
        rp_geometry.mesh().clear();
    }
    plugin_deinit_object(geometry_registry(), gm);
    let mt = rp_geometry.morph_target().bits().read();
    if mt != 0 {
        rw_free(p8(mt));
        rp_geometry.morph_target().clear();
    }
    material_list_deinitialize_call(gm.byte_add(0x20));
    rp_geometry.ref_count().write(rp_geometry.ref_count().read().wrapping_sub(1));
    rw_free(gm);
    1
}

/// `RpGeometryRegisterPlugin(size, id, ctor, dtor, copy)` (0x74CD70).
#[hook(addr = 0x74CD70, conv = cdecl, name = "RpGeometryRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rp_geometry_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(geometry_registry(), size, id, ctor, dtor, copy)
}

/// `RpGeometryRegisterPluginStream(id, read, write, getSize)` (0x74CDA0).
#[hook(addr = 0x74CDA0, conv = cdecl, name = "RpGeometryRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rp_geometry_register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    plugin_add_stream(geometry_registry(), id, read, write, get_size)
}

use crate::bindings::plugin_read_data_chunks;
use crate::bindings::read_real as rw_stream_read_real_call;
use sa_core::bindings::rw_stream_find_chunk_call;
use crate::bindings::rp_geometry_create as rp_geometry_create_call;
use crate::bindings::rp_geometry_lock as rp_geometry_lock_call;
use crate::bindings::rp_geometry_unlock as rp_geometry_unlock_call;
use crate::bindings::stream_read as rw_stream_read_call;
orig! {
    /// `_rpMaterialSetDefaultSurfaceProperties(props)` (0x74D870)
    fn set_default_surface_properties(p: GPtr<u8>) -> u32 = cdecl 0x74D870 => unported;
    /// `_rpMaterialListStreamRead(stream, list)` (0x74E600)
    fn material_list_stream_read_call(s: GPtr<u8>, l: GPtr<u8>) -> GPtr<u8> = cdecl 0x74E600 => crate::material::material_list_stream_read;
    /// `FUN_0074d6d0(geometry)`: the geometry free helper of `RpGeometryStreamRead`'s late failures
    fn geometry_free_helper(gm: GPtr<u8>) -> u32 = cdecl 0x74D6D0 => unported;
}

/// Failure path "F" of `RpGeometryStreamRead` (0x74D3AC / 0x74D522 / 0x74D600): refCount - 1 > 0 ->
/// refCount--; else resource entry freed, `RpGeometryLock(g, 0xFFF)`, plugin deinit, morph targets
/// freed, materials released, refCount--, geometry freed.
fn stream_read_fail(gm: GPtr<u8>) {
    let rp_geometry = RpGeometry::from(gm);
    let rc = rp_geometry.ref_count().read();
    if (rc as i32) - 1 > 0 {
        rp_geometry.ref_count().write(rc.wrapping_sub(1));
        return;
    }
    let re = rp_geometry.rep_entry().bits().read();
    if re != 0 {
        rw_resources_free_res_entry(p8(re));
    }
    rp_geometry_lock_call(gm, 0xFFF);
    plugin_deinit_object(geometry_registry(), gm);
    let mt = rp_geometry.morph_target().bits().read();
    if mt != 0 {
        rw_free(p8(mt));
        rp_geometry.morph_target().clear();
    }
    material_list_deinitialize_call(gm.byte_add(0x20));
    rp_geometry.ref_count().write(rp_geometry.ref_count().read().wrapping_sub(1));
    rw_free(gm);
}

/// Failure path "F2" (0x74D5B4): refCount - 1 > 0 -> refCount--; else resource entry freed,
/// refCount--, `FUN_0074d6d0(g)`.
fn stream_read_fail2(gm: GPtr<u8>) {
    let rp_geometry = RpGeometry::from(gm);
    let rc = rp_geometry.ref_count().read();
    if (rc as i32) - 1 > 0 {
        rp_geometry.ref_count().write(rc.wrapping_sub(1));
        return;
    }
    let re = rp_geometry.rep_entry().bits().read();
    if re != 0 {
        rw_resources_free_res_entry(p8(re));
    }
    rp_geometry.ref_count().write(rp_geometry.ref_count().read().wrapping_sub(1));
    geometry_free_helper(gm);
}

fn version_ok(v: u32) -> bool {
    (0x34000..=0x36003).contains(&v)
}

/// `RpGeometryStreamRead(stream)` (0x74D190): the struct chunk (version checked, error {2,
/// E_RW_BADVERSION}) gives the 16-byte header (+ 12 bytes of surface properties before 0x34001), the
/// geometry is created and gets its extra morph targets, then (non-native, with vertices) prelit
/// colours, texture coordinates (`RwStreamReadReal`), triangles (each dword's halves swapped: file
/// `[w0 w1 w2 w3]` -> `v = {w1, w0, w3}`, `matIndex = w2`), per morph target the sphere and the verts /
/// normals (one read when both), the material list (with the old surface properties as defaults
/// around it), plugin data and `RpGeometryUnlock`. Failures go through F / F2 (see the helpers).
/// Original bugs kept: a missing material-list chunk returns NULL without freeing the geometry; a
/// failed material-list read before 0x34001 leaves the header's surface properties as the defaults.
#[hook(addr = 0x74D190, conv = cdecl, name = "RpGeometryStreamRead", expect = "83 EC 3C 8D 44 24 40")]
pub fn rp_geometry_stream_read(s: GPtr<u8>) -> GPtr<u8> {
    let mut ver: u32 = 0;
    let vp = GPtr::from_raw(&mut ver);
    // {format, numTriangles, numVertices, numMorphTargets}
    let mut hdr = [0u32; 4];
    let hp: GPtr<u8> = GPtr::from_raw(hdr.as_mut_ptr()).cast();
    let mut surf = [0u32; 3];
    let sp: GPtr<u8> = GPtr::from_raw(surf.as_mut_ptr()).cast();
    if rw_stream_find_chunk_call(s, 1, GPtr::NULL, vp) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = vp.read();
    if !version_ok(v) {
        error1_p2(E_RW_BADVERSION);
        return GPtr::NULL;
    }
    if rw_stream_read_call(s, hp, 0x10) != 0x10 {
        return GPtr::NULL;
    }
    if v < 0x34001 && rw_stream_read_call(s, sp, 0xC) != 0xC {
        return GPtr::NULL;
    }
    let [format, num_triangles, num_vertices, num_morph_targets] = hdr;
    let gm = rp_geometry_create_call(num_vertices as i32, num_triangles as i32, format);
    if gm.is_null() {
        return GPtr::NULL;
    }
    let nmt = num_morph_targets as i32;
    if nmt > 1 && add_morph_targets_call(gm, nmt - 1) < 0 {
        stream_read_fail(gm);
        return GPtr::NULL;
    }
    if RpGeometry::from(gm).flags().read() & FLAG_NATIVE == 0 && RpGeometry::from(gm).num_vertices().read() as u32 != 0 {
        let nv = RpGeometry::from(gm).num_vertices().read() as u32;
        if format & 8 != 0 {
            let n = nv.wrapping_mul(4);
            if rw_stream_read_call(s, p8(RpGeometry::from(gm).pre_lit_lum().bits().read()), n) != n {
                stream_read_fail(gm);
                return GPtr::NULL;
            }
        }
        if RpGeometry::from(gm).num_tex_coord_sets().read() > 0 {
            let size = (RpGeometry::from(gm).num_vertices().read() as u32).wrapping_mul(8);
            let mut k = 0;
            while k < RpGeometry::from(gm).num_tex_coord_sets().read() {
                if rw_stream_read_real_call(s, RpGeometry::from(gm).tex_coords().at(k as usize).read(), size).is_null() {
                    stream_read_fail(gm);
                    return GPtr::NULL;
                }
                k += 1;
            }
        }
        let nt = RpGeometry::from(gm).num_triangles().read() as u32;
        if nt != 0 {
            let tri = p8(RpGeometry::from(gm).triangles().bits().read());
            let n = nt.wrapping_mul(8);
            if rw_stream_read_call(s, tri, n) != n {
                stream_read_fail(gm);
                return GPtr::NULL;
            }
            let mut t = RpTriangle::from(tri);
            let mut c = nt;
            loop {
                let (v0, v1, v2, m) = (t.vert_index().at(0), t.vert_index().at(1), t.vert_index().at(2), t.material_index());
                let w0 = v0.read();
                let w1 = v1.read();
                v0.write(w1);
                let w3 = m.read();
                v1.write(w0);
                let w2 = v2.read();
                v2.write(w3);
                m.write(w2);
                t = t.offset(1);
                c = c.wrapping_sub(1);
                if c == 0 {
                    break;
                }
            }
        }
    }
    // {RwSphere sphere; hasVerts; hasNormals}
    let mut mh = [0u32; 6];
    let mp: GPtr<u8> = GPtr::from_raw(mh.as_mut_ptr()).cast();
    let mut i: i32 = 0;
    while i < RpGeometry::from(gm).num_morph_targets().read() {
        let mt = p8(RpGeometry::from(gm).morph_target().bits().read()).byte_add(i as isize * 0x1C);
        if rw_stream_read_call(s, mp, 0x18) != 0x18 {
            stream_read_fail(gm);
            return GPtr::NULL;
        }
        let sphere = RpMorphTarget::from(mt).bounding_sphere().ptr();
        for k in 0..4 {
            wr::<u32>(sphere, k * 4, rd::<u32>(mp, k * 4));
        }
        let has_verts = mh[4] != 0;
        let has_normals = mh[5] != 0;
        let nv12 = (RpGeometry::from(gm).num_vertices().read() as u32).wrapping_mul(12);
        let ok = if has_verts && has_normals {
            !rw_stream_read_real_call(s, p8(RpMorphTarget::from(mt).verts().bits().read()), (RpGeometry::from(gm).num_vertices().read() as u32).wrapping_mul(24)).is_null()
        } else if has_verts {
            !rw_stream_read_real_call(s, p8(RpMorphTarget::from(mt).verts().bits().read()), nv12).is_null()
        } else if has_normals {
            !rw_stream_read_real_call(s, p8(RpMorphTarget::from(mt).normals().bits().read()), nv12).is_null()
        } else {
            true
        };
        if !ok {
            stream_read_fail(gm);
            return GPtr::NULL;
        }
        i += 1;
    }
    if rw_stream_find_chunk_call(s, 8, GPtr::NULL, vp) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = vp.read();
    if !version_ok(v) {
        stream_read_fail(gm);
        error1_p2(E_RW_BADVERSION);
        return GPtr::NULL;
    }
    if v < 0x34001 {
        set_default_surface_properties(sp);
    }
    if material_list_stream_read_call(s, gm.byte_add(0x20)).is_null() {
        stream_read_fail2(gm);
        return GPtr::NULL;
    }
    if vp.read() < 0x34001 {
        set_default_surface_properties(GPtr::NULL);
    }
    if plugin_read_data_chunks(geometry_registry(), s, gm).is_null() || rp_geometry_unlock_call(gm).is_null() {
        stream_read_fail2(gm);
        return GPtr::NULL;
    }
    gm
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_GEOMETRY_MODULE_OPEN,
    HOOK_GEOMETRY_MODULE_CLOSE,
    HOOK_RP_MORPH_TARGET_CALC_BOUNDING_SPHERE,
    HOOK_RP_GEOMETRY_ADD_MORPH_TARGETS,
    HOOK_RP_GEOMETRY_ADD_MORPH_TARGET,
    HOOK_RP_GEOMETRY_TRIANGLE_SET_VERTEX_INDICES,
    HOOK_RP_GEOMETRY_TRIANGLE_SET_MATERIAL,
    HOOK_RP_GEOMETRY_TRIANGLE_GET_VERTEX_INDICES,
    HOOK_RP_GEOMETRY_TRIANGLE_GET_MATERIAL,
    HOOK_RP_GEOMETRY_FOR_ALL_MATERIALS,
    HOOK_RP_GEOMETRY_LOCK,
    HOOK_RP_GEOMETRY_UNLOCK,
    HOOK_RP_GEOMETRY_FOR_ALL_MESHES,
    HOOK_RP_GEOMETRY_CREATE,
    HOOK_RP_GEOMETRY_ADD_REF,
    HOOK_RP_GEOMETRY_DESTROY,
    HOOK_RP_GEOMETRY_REGISTER_PLUGIN,
    HOOK_RP_GEOMETRY_REGISTER_PLUGIN_STREAM,
    HOOK_RP_GEOMETRY_STREAM_READ,
];
