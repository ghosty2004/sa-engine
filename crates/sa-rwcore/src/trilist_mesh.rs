//! RenderWare's triangle-list mesh generator (`_rpTriListMeshGenerate`) and its per-mesh index reordering
//! callback (batch `std8-rw-1`), ported from the 1.0 US bytes (RenderWare is not in gta-reversed). Unverified
//! (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use sa_core::view::{Field, View};
use sa_core::views::{RpMesh, RpMeshHeader};

use crate::mesh::{mesh_module, TRIANGLE_SIZE};
use crate::tristrip::MATERIAL_COMPARE;
use crate::views::{RpBuildMesh, RpBuildMeshTriangle};

use crate::common::{error2_plugin, p8, rw_free, rw_malloc};

use crate::bindings::crt_qsort;
use crate::bindings::mesh_header_for_all_meshes;
use crate::bindings::mesh_header_alloc as mesh_header_create;

/// Memory hint of both arrays.
const HINT: u32 = 0x10502;
/// [`trilist_reorder_mesh`]
const REORDER_CB: u32 = 0x75D730;

/// `RwErrorSet({2, _rwerror(0x80000013, size)})`: the out-of-memory error.
fn out_of_memory(size: u32) {
    error2_plugin(2, 0x8000_0013, size);
}

/// `_rpTriListMeshGenerate(RpBuildMesh* bm, void* data)` (0x75D530, cdecl). An array of pointers to the `n`
/// triangles (`RwMalloc(n * 4)`), `qsort`ed by material (0x759640); the material runs counted (at least 1, also for
/// `n < 2`); a mesh header of `6 * (n + 2 * runs) + 0x10` bytes (`_rpMeshHeaderCreate`): flags 0, one mesh, the
/// module's serial number (then incremented), `3n` indices, first mesh at 0. The meshes follow in run order, their
/// indices packed after the last mesh; a new mesh starts (count + 1) wherever the material changes. The loop body
/// runs once even for `n == 0`, as the original's (it reads the first pointer of the empty array). Then
/// `_rpMeshHeaderForAllMeshes(header, 0x75D730, NULL)`, the array freed, the header returned. Either allocation
/// failing: `RwErrorSet({2, _rwerror(0x80000013, size)})` and null (the array freed first in the second case).
#[hook(addr = 0x75D530, conv = cdecl, name = "_rpTriListMeshGenerate", expect = "83 EC 08 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn trilist_mesh_generate(bm: GPtr<u8>, _data: u32) -> GPtr<u8> {
    let bm = RpBuildMesh::from(bm);
    let n = bm.num_triangles().read();
    let list = rw_malloc(n << 2, HINT);
    if list.is_null() {
        out_of_memory(n << 2);
        return GPtr::NULL;
    }
    let slot = |i: u32| Field::<u32>::at(list.byte_add(i as isize * 4));
    let tri = |i: u32| RpBuildMeshTriangle::from(p8(slot(i).read()));
    for i in 0..n {
        slot(i).write(bm.mesh_triangles().bits().read().wrapping_add(i * TRIANGLE_SIZE));
    }
    crt_qsort(list, bm.num_triangles().read(), 4, MATERIAL_COMPARE);
    let n = bm.num_triangles().read();
    let mut runs = 1u32;
    if n >= 2 {
        let mut mat = tri(0).material().bits().read();
        for i in 1..n {
            let m = tri(i).material().bits().read();
            if m != mat {
                mat = m;
                runs += 1;
            }
        }
    }
    let size = (n.wrapping_add(runs * 2))
        .wrapping_mul(3)
        .wrapping_mul(2)
        .wrapping_add(RpMeshHeader::SIZE as u32);
    let h = mesh_header_create(size);
    if h.is_null() {
        rw_free(list);
        out_of_memory(size);
        return GPtr::NULL;
    }
    let header = RpMeshHeader::from(h);
    header.flags().write(0);
    header.num_meshes().write(1);
    let serial = mesh_module().next_serial_num();
    header.first_mesh_offset().write(0);
    header.serial_num().write(serial.read());
    header.total_indices_in_mesh().write(bm.num_triangles().read().wrapping_mul(3));
    mesh_module().next_serial_num().update(|n| n.wrapping_add(1));
    let mut mesh: RpMesh = header.offset(1).downcast();
    let mut idx = mesh.ptr().byte_add(runs as isize * RpMesh::SIZE as isize);
    mesh.num_indices().write(0);
    mesh.indices().write(idx);
    mesh.material().bits().write(tri(0).material().bits().read());
    let mut i = 0u32;
    loop {
        let t = tri(i);
        if t.material().bits().read() != mesh.material().bits().read() {
            mesh = mesh.offset(1);
            mesh.num_indices().write(0);
            mesh.indices().write(idx);
            mesh.material().bits().write(tri(i).material().bits().read());
            header.num_meshes().update(|c| c.wrapping_add(1));
        }
        for k in 0..3 {
            Field::<u16>::at(idx.byte_add(k as isize * 2)).write(tri(i).vert_index().at(k).read());
        }
        idx = idx.byte_add(6);
        mesh.num_indices().update(|c| c.wrapping_add(3));
        i += 1;
        if i >= bm.num_triangles().read() {
            break;
        }
    }
    mesh_header_for_all_meshes(h, REORDER_CB, 0);
    rw_free(list);
    h
}

/// The triangle-list mesh callback (0x75D730, cdecl `(RpMesh* mesh, RpMeshHeader*, void*)`, returns `mesh`):
/// reorders the mesh's triangles in passes so that no vertex repeats within a pass. A bit set over the vertex
/// indices (`((OR of all indices) + 31) >> 3` bytes) and a copy of the indices are allocated (either failing:
/// the mesh is left as it is). Each pass clears the bits and walks the copy: a triangle not yet taken (taken ones
/// are 0xFFFF ×3) whose three vertices are all clear is appended to the mesh's index array, its vertices set and its
/// copy marked taken. Passes repeat until every triangle is taken; both arrays are freed.
#[hook(addr = 0x75D730, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "83 EC 20 53 55 56 57 8B 7C 24 34",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "unnamed in the catalogue; the callback _rpTriListMeshGenerate passes to _rpMeshHeaderForAllMeshes")]
pub fn trilist_reorder_mesh(mesh: GPtr<u8>, _header: GPtr<u8>, _data: u32) -> GPtr<u8> {
    let rp_mesh = RpMesh::from(mesh);
    let out = rp_mesh.indices().read();
    let count = rp_mesh.num_indices().read();
    let tris = count / 3;
    let vertex = |p: GPtr<u8>, k: usize| Field::<u16>::at(p.byte_add(k as isize * 2));
    let mut all = 0u32;
    for i in 0..count {
        all |= vertex(out, i as usize).read() as u32;
    }
    let bytes = (all + 0x1F) >> 3;
    let bits = rw_malloc(bytes, HINT);
    if bits.is_null() {
        return mesh;
    }
    let copy = rw_malloc(rp_mesh.num_indices().read() * 2, HINT);
    if copy.is_null() {
        rw_free(bits);
        return mesh;
    }
    let len = rp_mesh.num_indices().read() * 2;
    for k in 0..len as isize {
        copy.byte_add(k).write(out.byte_add(k).read());
    }
    let mut placed = 0u32;
    let mut dst = out;
    let bit = |v: u16| -> (Field<u32>, u32) { (Field::at(bits.byte_add((v as isize >> 5) * 4)), 1u32 << (v & 0x1F)) };
    if tris != 0 {
        loop {
            for k in 0..bytes as isize {
                bits.byte_add(k).write(0);
            }
            for t in 0..tris {
                let c = copy.byte_add(t as isize * 6);
                let (v0, v1, v2) = (vertex(c, 0).read(), vertex(c, 1).read(), vertex(c, 2).read());
                if v0 & v2 & v1 == 0xFFFF {
                    continue;
                }
                let taken = |v: u16| {
                    let (w, b) = bit(v);
                    w.read() & b != 0
                };
                if taken(v0) || taken(v1) || taken(v2) {
                    continue;
                }
                for v in [v0, v1, v2] {
                    let (w, b) = bit(v);
                    w.write(w.read() | b);
                }
                vertex(dst, 0).write(v0);
                vertex(dst, 1).write(v1);
                vertex(dst, 2).write(v2);
                dst = dst.byte_add(6);
                vertex(c, 2).write(0xFFFF);
                vertex(c, 1).write(0xFFFF);
                vertex(c, 0).write(0xFFFF);
                placed += 1;
            }
            if placed >= tris {
                break;
            }
        }
    }
    rw_free(copy);
    rw_free(bits);
    mesh
}

pub const HOOKS: &[HookReg] = &[HOOK_TRILIST_MESH_GENERATE, HOOK_TRILIST_REORDER_MESH];
