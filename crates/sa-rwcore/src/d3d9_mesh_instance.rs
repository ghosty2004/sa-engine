//! `_rxD3D9Instance` (0x756960) with its index helpers (batch `std9-rw-2`): the D3D9 all-in-one nodes' mesh
//! instancing (resource entry, index buffer, per-mesh `RxD3D9InstanceData`, the instance callback). Ported from the
//! 1.0 US bytes (RW has no gta-reversed source). Unverified (docs/verify/HOWTO.md).
//!
//! Resource entry: 0x18-byte `RwResEntry` header, then `RxD3D9ResEntryHeader` (0x40): +0 serial number, +4 mesh
//! count, +8 index buffer, +0xC primitive type, +0x10 two vertex streams (0x10 each), +0x34 vertex declaration, +0x38
//! total index count; then one 0x24-byte `RxD3D9InstanceData` per mesh: +0 index count, +4 min vertex, +8 material,
//! +0xC vertex alpha, +0x10 vertex shader, +0x14 base index, +0x18 vertex count, +0x1C start index, +0x20 primitive
//! count. `RpMesh` (0xC): +0 indices, +4 index count, +8 material; they follow the 0x10-byte `RpMeshHeader` (+0
//! flags, +4 u16 mesh count, +6 u16 serial number).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Array, Field, View};
use sa_core::views::{RpAtomic, RpMesh, RpMeshHeader};
use sa_core::{hook, orig};

use crate::common::p8;
use crate::d3d9_skin_node::{DESTROY_NOTIFY, TRIANGLE_COMPARE, header_of, instances, primitive_count};
use crate::mesh::mesh_module;
use crate::views::{RpWorldSector, RwResEntry, RxD3D9InstanceData, RxD3D9ResEntryHeader};

sa_core::globals! {
    list MESH_INSTANCE_GLOBALS;
    /// The RW primitive type -> `D3DPRIMITIVETYPE` table
    static PRIM_TYPE_TABLE @ 0x874FEC: [u32; 7] = [0, 2, 3, 4, 5, 6, 1];
}

use crate::bindings::allocate_res_entry;
use crate::bindings::crt_qsort as qsort;
use crate::bindings::index_buffer_create;
use crate::bindings::resources_free_res_entry as free_res_entry;
orig! {
    /// `G->memoryFuncs.rwmalloc(size, hint)` (+0x134)
    fn rw_malloc(size: u32, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x134 => unported;
    /// `G->memoryFuncs.rwfree(p)` (+0x138)
    fn rw_free(p: GPtr<u8>) = cdecl table 0xC97B24 0x138 => unported;
    /// `IDirect3DIndexBuffer9::Lock` / `Unlock`
    fn ib_lock(ib: GPtr<u8>, offset: u32, size: u32, data: GPtr<u32>, flags: u32) -> i32 = stdcall vslot 0x2C => unported;
    fn ib_unlock(ib: GPtr<u8>) -> i32 = stdcall vslot 0x30 => unported;
    /// The strip-to-list rebuild (0x756830)
    fn strip_to_list_call(dst: GPtr<u8>, src: GPtr<u8>, n: u32, min_vert: u32) -> u32 = cdecl 0x756830 => d3d9_strip_to_list;
    /// The instance callback (`RwBool (*)(void* object, RxD3D9ResEntryHeader*, RwBool reinstance)`)
    fn instance_cb(f: u32, object: GPtr<u8>, header: GPtr<u8>, reinstance: u32) -> u32 = cdecl dyn => unported;
}

/// The three u16s of a triangle in ascending order (the original's three compare-and-swaps).
fn sorted3(t: GPtr<u8>) -> (u32, u32, u32) {
    let t = t.cast::<u16>();
    let (mut a, mut b, mut c) = (u32::from(t.read()), u32::from(t.wrapping_index(1).read()), u32::from(t.wrapping_index(2).read()));
    if a > b {
        core::mem::swap(&mut a, &mut b);
    }
    if b > c {
        core::mem::swap(&mut b, &mut c);
        if a > b {
            core::mem::swap(&mut a, &mut b);
        }
    }
    (a, b, c)
}

/// The `qsort` comparator of triangle lists (0x7567A0, cdecl): both triangles' indices sorted; the first differing
/// of (min, mid, max) decides (`a - b`, 32-bit).
#[hook(addr = 0x7567A0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 4C 24 04 33 C0 33 D2 55",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn d3d9_triangle_compare(a: GPtr<u8>, b: GPtr<u8>) -> i32 {
    let (a0, a1, a2) = sorted3(a);
    let (b0, b1, b2) = sorted3(b);
    let d = if a0 != b0 {
        a0.wrapping_sub(b0)
    } else if a1 != b1 {
        a1.wrapping_sub(b1)
    } else {
        a2.wrapping_sub(b2)
    };
    d as i32
}

/// The strip-to-list rebuild (0x756830, cdecl): for each of the `n - 2` strip triangles `(s[i], s[i+1], s[i+2])` that
/// is not degenerate, three indices minus `minVert` (u16 arithmetic; reversed on odd `i`); returns the number written.
#[hook(addr = 0x756830, conv = cdecl, name = "FUN_00756830", expect = "51 8B 44 24 10 53 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "n < 2 wraps the unsigned triangle count as the original does")]
pub fn d3d9_strip_to_list(dst: GPtr<u8>, src: GPtr<u8>, n: u32, min_vert: u32) -> u32 {
    let tris = n.wrapping_sub(2);
    let mv = min_vert as u16;
    let mut out = 0u32;
    let mut d = dst.cast::<u16>();
    let mut i = 0u32;
    while i < tris {
        let s = src.cast::<u16>().wrapping_index(i as i32);
        let (a, b, c) = (s.read(), s.wrapping_index(1).read(), s.wrapping_index(2).read());
        if a != b && a != c && b != c {
            let (a, b, c) = (a.wrapping_sub(mv), b.wrapping_sub(mv), c.wrapping_sub(mv));
            if i & 1 != 0 {
                d.wrapping_index(2).write(a);
                d.wrapping_index(1).write(b);
                d.write(c);
            } else {
                d.write(a);
                d.wrapping_index(1).write(b);
                d.wrapping_index(2).write(c);
            }
            d = d.wrapping_index(3);
            out = out.wrapping_add(3);
        }
        i += 1;
    }
    out
}

/// The RW primitive type's D3D table index.
fn prim_index(flags: u32) -> u8 {
    mesh_module().mesh_flag_to_prim_type().at((flags & 0xFF) as usize).read()
}

/// `_rxD3D9Instance(object, owner, type, RwResEntry** entry, RpMeshHeader* meshes, instanceCallback,
/// allocateNative)` (0x756960, cdecl). The entry (`0x40 + 0x24 * meshCount` bytes after the 0x18-byte header) comes
/// from `rwmalloc(+0x18, 0x3050D)` (native: owner fields cleared, notify 0x4C9990) or `RwResourcesAllocateResEntry`,
/// and is zeroed. Indexed meshes: the total index count; a triangle list with more indices than three per triangle
/// of the object (`type` 1: the atomic's geometry +0x10; 0xFF: the sector's u16 +0x84; else 0x55555555) is rebuilt
/// from strips (count capped to 3 * triangles, primitive type 4). The index buffer is created and locked. Per mesh:
/// min vertex and vertex count (from the index range, or consecutive for unindexed meshes), the material, the start
/// index; the indices copied (rebased by the min vertex, or rebuilt) and, for triangle lists, sorted (`qsort`, 6-byte
/// elements); the primitive count by type (2: n/2, 3: n-1, 4: n/3, 5/6: n-2, else 0). The buffer is unlocked; a
/// failing instance callback frees the entry (NULL). Returns the entry.
#[hook(addr = 0x756960, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "83 EC 1C 53 55 8B 6C 24 38",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
#[allow(clippy::too_many_arguments)]
pub fn d3d9_instance(
    object: GPtr<u8>,
    owner: u32,
    ty: u32,
    entry_ref: GPtr<u32>,
    meshes: GPtr<u8>,
    callback: u32,
    allocate_native: u32,
) -> GPtr<u8> {
    let header = RpMeshHeader::from(meshes);
    let num_meshes = u32::from(header.num_meshes().read());
    let size = num_meshes * RxD3D9InstanceData::SIZE as u32 + RxD3D9ResEntryHeader::SIZE as u32;
    let entry = if allocate_native != 0 {
        let e = rw_malloc(size + RwResEntry::SIZE as u32, 0x3050D);
        entry_ref.write(e.addr() as u32);
        let res = RwResEntry::from(e);
        res.link().next().bits().write(0);
        res.link().prev().bits().write(0);
        res.size().write(size as i32);
        res.owner().write(0);
        res.owner_ref().write(0);
        res.destroy_notify().write(DESTROY_NOTIFY);
        e
    } else {
        allocate_res_entry(owner, entry_ref, size, DESTROY_NOTIFY)
    };
    let h = header_of(entry);
    for i in 0..size as isize {
        h.ptr().byte_add(i).write(0u8);
    }
    h.serial_number().write(u32::from(header.serial_num().read()));
    h.num_meshes().write(num_meshes);
    let mut locked = 0u32;
    h.index_buffer().write(0);
    h.total_num_index().write(0);
    let mut rebuild = false;
    let flags = header.flags().read();
    let mut prim_set = false;
    let mesh_at = |m: isize| RpMesh::from(meshes.byte_add(RpMeshHeader::SIZE as isize)).offset(m);
    if flags & 0x100 == 0 {
        for m in 0..num_meshes as isize {
            let n = mesh_at(m).num_indices().read();
            h.total_num_index().write(h.total_num_index().read().wrapping_add(n));
        }
        let total = h.total_num_index().read();
        if total != 0 {
            if prim_index(header.flags().read()) == 4 {
                let tris = match ty as u8 {
                    0xFF => u32::from(RpWorldSector::from(object).num_triangles().read()),
                    1 => RpAtomic::from(object).geometry().get().num_triangles().read() as u32,
                    _ => 0x5555_5555,
                };
                let cap = tris.wrapping_mul(3);
                if total > cap {
                    rebuild = true;
                    h.total_num_index().write(cap);
                }
            }
            if index_buffer_create(h.total_num_index().read(), h.index_buffer().ptr().addr() as u32) != 0 {
                ib_lock(p8(h.index_buffer().read()), 0, 0, GPtr::from_raw(&raw mut locked), 0);
            }
            if rebuild {
                h.prim_type().write(4);
                prim_set = true;
            }
        }
    }
    if !prim_set {
        let i = prim_index(header.flags().read());
        h.prim_type().write(PRIM_TYPE_TABLE.place::<Array<Field<u32>, 7>>().at(usize::from(i)).read());
    }
    for k in 0..2 {
        let s = h.vertex_stream().at(k);
        s.vertex_buffer().write(0);
        s.offset().write(0);
        s.stride().write(0);
        s.geometry_flags().write(0);
        s.managed().write(0);
        s.dynamic_lock().write(0);
    }
    let mut vert_base = 0u32;
    let mut index_off = 0u32;
    h.vertex_declaration().write(0);
    for m in 0..num_meshes as isize {
        let mesh = mesh_at(m);
        let inst = instances(h).offset(m);
        let mut n = mesh.num_indices().read();
        if header.flags().read() & 0x100 != 0 {
            inst.num_vertices().write(n as i32);
            inst.min_vert().write(vert_base);
            vert_base = vert_base.wrapping_add(n);
        } else if n != 0 {
            let idx = mesh.indices().read().cast::<u16>();
            let (mut lo, mut hi) = (u32::MAX, 0u32);
            for i in 0..n as i32 {
                let v = u32::from(idx.wrapping_index(i).read());
                if v < lo {
                    lo = v;
                }
                if v > hi {
                    hi = v;
                }
            }
            inst.num_vertices().write(hi.wrapping_sub(lo).wrapping_add(1) as i32);
            inst.min_vert().write(lo);
        } else {
            inst.num_vertices().write(0);
            inst.min_vert().write(0);
        }
        inst.vertex_shader().write(0);
        inst.material().write(mesh.material().bits().read());
        inst.vertex_alpha().write(0);
        if locked != 0 {
            inst.start_index().write(index_off);
            let dst = p8(locked);
            let src = mesh.indices().read();
            let mv = inst.min_vert().read();
            if rebuild {
                n = strip_to_list_call(dst, src, n, mv);
            } else if mv != 0 {
                let (d, s) = (dst.cast::<u16>(), src.cast::<u16>());
                for i in 0..n as i32 {
                    d.wrapping_index(i).write(s.wrapping_index(i).read().wrapping_sub(mv as u16));
                }
            } else {
                for i in 0..(2 * n) as isize {
                    dst.byte_add(i).write(src.byte_add(i).read());
                }
            }
            inst.num_index().write(n);
            if header_of(entry).prim_type().read() == 4 {
                qsort(dst, n / 3, 6, TRIANGLE_COMPARE);
            }
            locked = locked.wrapping_add(2 * n);
            index_off = index_off.wrapping_add(n);
        } else {
            inst.start_index().write(0);
            inst.num_index().write(0);
        }
        inst.num_primitives().write(primitive_count(header_of(entry).prim_type().read(), n));
        inst.base_index().write(0);
    }
    if locked != 0 {
        ib_unlock(p8(h.index_buffer().read()));
    }
    if callback != 0 && instance_cb(callback, object, h.ptr(), 0) == 0 {
        if allocate_native != 0 {
            rw_free(entry);
        } else {
            free_res_entry(entry);
        }
        return GPtr::NULL;
    }
    entry
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_D3D9_TRIANGLE_COMPARE, HOOK_D3D9_STRIP_TO_LIST, HOOK_D3D9_INSTANCE];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = MESH_INSTANCE_GLOBALS;
