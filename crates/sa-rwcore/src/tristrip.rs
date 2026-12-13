//! RpMesh tri-strip generation (STD-5): `RpBuildMeshGenerateDefaultTriStrip` (0x7591B0) and the
//! generator behind it (0x7591D0) with its helpers, ported from the 1.0 US bytes (no gta-reversed
//! counterpart: RenderWare). Reached whenever a geometry built at run time is unlocked
//! (`_rpMeshOptimise`): plant models, road signs, the clothes builder's player model.
//!
//! The working data (`RpTriStrip`, `RpTriStripNode`, `RpTriStripEdge`, `RpTriStripGroup`) is the
//! generator's own, from the bytes; the build mesh and its triangles are `mesh.rs`'s.
//!
//! Every call between these functions goes through `orig!` (each keeps its own hook); the CRT `qsort`
//! (0x8247E0) sorts the triangles with the comparator 0x759640.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::mesh::{mesh_module, TRIANGLE_SIZE};

use sa_core::view::{Field, View};
use sa_core::views::{RpMaterial, RpMesh, RpMeshHeader, RwTexture};

use crate::common::{copy_bytes, p8, rd, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free, wr};
use crate::views::{RpBuildMesh, RpBuildMeshTriangle, RpTriStrip, RpTriStripEdge, RpTriStripGroup, RpTriStripNode};

/// Memory hints.
const HINT_MESH: u32 = 0x10502;
const HINT_MESH_ARRAY: u32 = 0x0101_0502;
const HINT_STRIP: u32 = 0x30502;
/// The triangle comparator (`qsort` callback).
pub(crate) const MATERIAL_COMPARE: u32 = 0x759640;

use crate::bindings::crt_qsort;
use crate::bindings::free_list_create;
use crate::bindings::free_list_destroy;
use crate::bindings::mesh_header_alloc;
orig! {
    /// The generator `(buildMesh, winding, joinParity)` (0x7591D0)
    fn generate_tristrip_call(bm: GPtr<u8>, winding: u32, join_parity: u32) -> GPtr<u8> = cdecl 0x7591D0 => generate_tristrip;
    /// One material's strips `(tris, n, &list, winding)` (0x759790)
    fn strip_material_call(tris: GPtr<u8>, n: u32, list: GPtr<u8>, winding: u32) -> u32 = cdecl 0x759790 => strip_material;
    /// The adjacency build `(n, freelists[2], &edgeList, tris)` (0x75A090)
    fn build_adjacency_call(n: u32, fls: GPtr<u8>, edges: GPtr<u8>, tris: GPtr<u8>) -> GPtr<u8> = cdecl 0x75A090 => build_adjacency;
    /// Edge lookup / creation `(edgeFreeList, &edgeList, va, vb, triIndex, nodes)` (0x75A1B0)
    fn add_edge_call(fl: GPtr<u8>, edges: GPtr<u8>, va: u16, vb: u16, index: u32, nodes: GPtr<u8>) -> GPtr<u8> = cdecl 0x75A1B0 => add_edge;
    /// Marks a triangle used `(node, buckets, pass)` (0x75A250)
    fn mark_used_call(t: GPtr<u8>, buckets: GPtr<u8>, pass: u32) = cdecl 0x75A250 => mark_used;
    /// Extends a strip across an edge `(strip, edge, buckets, tris, pass)` (0x75A370)
    fn extend_strip_call(s: GPtr<u8>, edge: GPtr<u8>, buckets: GPtr<u8>, tris: GPtr<u8>, pass: u32) -> u32 = cdecl 0x75A370 => extend_strip;
    /// Joins a strip list into one strip `(&list, joinParity)` (0x75A660)
    fn join_strips_call(list: GPtr<u8>, join_parity: u32) -> u32 = cdecl 0x75A660 => join_strips;
}

/// The `i`th dword of a pointer array (or of the bucket heads).
fn slot(base: GPtr<u8>, i: u32) -> Field<u32> {
    Field::at(base.byte_add(4 * i as isize))
}

/// The `i`th index of a strip or mesh index buffer.
fn index(buf: GPtr<u8>, i: u32) -> Field<u16> {
    Field::at(buf.byte_add(2 * i as isize))
}

/// The `i`th build-mesh triangle of an array.
fn triangle(tris: GPtr<u8>, i: u32) -> RpBuildMeshTriangle {
    RpBuildMeshTriangle::from(tris).offset(i as isize)
}

fn tri_node(p: u32) -> RpTriStripNode {
    RpTriStripNode::from(p8(p))
}

fn tri_edge(p: u32) -> RpTriStripEdge {
    RpTriStripEdge::from(p8(p))
}

fn tri_strip(p: u32) -> RpTriStrip {
    RpTriStrip::from(p8(p))
}

use sa_core::field::addr32 as addr;

/// The temporary strip freelist (MESHMODULE +4), re-read at every use as the original does.
fn strip_free_list() -> GPtr<u8> {
    mesh_module().tri_strip_list_entry_free_list().read()
}

/// `t != NULL && t->flag == 0` as 0/1 (the original's per-neighbour test).
fn free_tri(t: GPtr<u8>, flag: isize) -> u32 {
    u32::from(!t.is_null() && rd::<u32>(t, flag) == 0)
}

/// Unused triangles on both sides of an edge (the triangle itself counts when unused).
fn free_on(e: GPtr<u8>, flag: isize) -> u32 {
    let e = RpTriStripEdge::from(e);
    free_tri(p8(e.tri0().read()), flag) + free_tri(p8(e.tri1().read()), flag)
}

/// The node's final and trial used flags as offsets, for the code that picks one per pass.
const USED: isize = 0x18;
const TRIAL_USED: isize = 0x1C;

/// The used flag a pass tests: the trial one in the trial passes (< 4), else the final one.
fn flag_of(pass: u32) -> isize {
    if (pass as i32) < 4 { TRIAL_USED } else { USED }
}

/// `RpBuildMeshGenerateDefaultTriStrip(buildMesh, data)` (0x7591B0): the generator with winding 0
/// (one pass with the start rotation chosen from the neighbours) and parity-preserving joins.
#[hook(addr = 0x7591B0, conv = cdecl, name = "RpBuildMeshGenerateDefaultTriStrip", expect = "8B 44 24 04 6A 01 6A 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn generate_default_tristrip(bm: GPtr<u8>, _data: u32) -> GPtr<u8> {
    generate_tristrip_call(bm, 0, 1)
}

/// The tri-strip generator (0x7591D0, cdecl `(buildMesh, winding, joinParity)`): the strips of each
/// material through 0x759790.
#[hook(addr = 0x7591D0, conv = cdecl, name = "FUN_007591d0", expect = "83 EC 1C 55 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn generate_tristrip(bm: GPtr<u8>, winding: u32, join_parity: u32) -> GPtr<u8> {
    generate_strips(bm, HINT_MESH, join_parity, &|tris, n, list| {
        strip_material_call(tris, n, list, winding);
    })
}

/// The exhaustive tri-strip generator (0x75A960, cdecl `(buildMesh, data, joinParity)`): every
/// strip starts from the best-scoring triangle and rotation (see [`strip_material_exhaustive`]).
#[hook(addr = 0x75A960, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "83 EC 6C 53 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes",
       note = "keeps the strip list in its buildMesh argument slot (not reproduced)")]
pub fn generate_tristrip_exhaustive(bm: GPtr<u8>, _data: u32, join_parity: u32) -> GPtr<u8> {
    generate_strips(bm, HINT_STRIP, join_parity, &|tris, n, list| strip_material_exhaustive(tris, n, list))
}

/// The generators' common part: sorts pointers to the build mesh's triangles with `qsort`
/// (comparator 0x759640), splits them into runs of one material (`groups`: 12-byte entries {0,
/// count, material}), creates the strip freelist (0x10 bytes, `n / 10 + 5` per block) at MESHMODULE
/// +4, and per run copies its triangles, strips them (`strip_group(tris, n, &list)`), joins the
/// strips (0x75A660) and keeps each resulting strip as a mesh piece (`count * 2 + 0xC` bytes:
/// indices pointer, count, material). Then the header (`0x10 + Σ(0xC + 2 count)` bytes, flags 1 =
/// tri-strip, the module's serial number, post-incremented) with the meshes and their indices; the
/// temporaries are freed. NULL when the pointer array cannot be allocated. `hint` is the memory hint
/// of the pointer array and the mesh pieces.
fn generate_strips(bm: GPtr<u8>, hint: u32, join_parity: u32, strip_group: &dyn Fn(GPtr<u8>, u32, GPtr<u8>)) -> GPtr<u8> {
    let bm = RpBuildMesh::from(bm);
    let sorted = rw_malloc(bm.num_triangles().read() << 2, hint);
    if sorted.is_null() {
        return GPtr::NULL;
    }
    let mut i = 0u32;
    while i < bm.num_triangles().read() {
        slot(sorted, i).write(bm.mesh_triangles().bits().read().wrapping_add(TRIANGLE_SIZE * i));
        i += 1;
    }
    crt_qsort(sorted, bm.num_triangles().read(), 4, MATERIAL_COMPARE);
    let material_at = |i: u32| RpBuildMeshTriangle::from(p8(slot(sorted, i).read())).material().bits().read();
    let n = bm.num_triangles().read();
    let mut ngroups = 1u32;
    if n >= 2 {
        let mut m = material_at(0);
        for i in 1..n {
            let mi = material_at(i);
            if mi != m {
                ngroups += 1;
                m = mi;
            }
        }
    }
    let out = rw_malloc(ngroups * 4, HINT_MESH_ARRAY);
    let groups = rw_malloc(ngroups * 12, HINT_MESH);
    let group = |k: u32| RpTriStripGroup::from(groups).offset(k as isize);
    group(0).material().write(material_at(0));
    group(0).unused().write(0);
    group(0).count().write(0);
    let mut ng = 1u32;
    if bm.num_triangles().read() >= 2 {
        let mut cur = group(0);
        let mut i = 0u32;
        while i < bm.num_triangles().read() - 1 {
            let next = material_at(i + 1);
            if material_at(i) != next {
                let following = cur.offset(1);
                following.material().write(next);
                following.unused().write(0);
                following.count().write(i + 1);
                cur.count().write(i.wrapping_sub(cur.count().read()) + 1);
                ng += 1;
                cur = following;
            }
            i += 1;
        }
    }
    let last = group(ng - 1).count();
    last.write(bm.num_triangles().read().wrapping_sub(last.read()));
    let fl = free_list_create(RpTriStrip::SIZE as u32, bm.num_triangles().read() / 10 + 5, 4, HINT_MESH);
    mesh_module().tri_strip_list_entry_free_list().write(fl);

    let mut list = 0u32;
    let list_p: GPtr<u8> = GPtr::from_raw(&mut list as *mut u32).cast();
    let mut cursor = 0u32;
    let mut nout = 0u32;
    for k in 0..ng {
        let entry = group(k);
        let tris = rw_malloc(entry.count().read() * TRIANGLE_SIZE, HINT_MESH);
        let mut j = 0u32;
        while j < entry.count().read() {
            let src = p8(slot(sorted, cursor).read());
            let dst = triangle(tris, j).ptr();
            for w in 0..5 {
                wr::<u32>(dst, 4 * w as isize, rd::<u32>(src, 4 * w as isize));
            }
            cursor += 1;
            j += 1;
        }
        strip_group(tris, entry.count().read(), list_p);
        join_strips_call(list_p, join_parity);
        let mut s = p8(list);
        while !s.is_null() {
            let st = RpTriStrip::from(s);
            let m = rw_malloc(st.count().read() * 2 + RpMesh::SIZE as u32, hint);
            let mesh = RpMesh::from(m);
            mesh.material().bits().write(entry.material().read());
            mesh.num_indices().write(st.count().read());
            mesh.indices().bits().write(addr(m) + RpMesh::SIZE as u32);
            let mut j = 0u32;
            while j < mesh.num_indices().read() {
                index(mesh.indices().read(), j).write(index(st.indices().read(), j).read());
                j += 1;
            }
            slot(out, nout & 0xFFFF).write(addr(m));
            nout += 1;
            s = p8(st.next().read());
        }
        while list != 0 {
            let s = RpTriStrip::from(p8(list));
            list = s.next().read();
            rw_free(s.indices().read());
            s.indices().bits().write(0);
            rw_memory_free(strip_free_list(), s.ptr());
        }
        rw_free(tris);
    }
    free_list_destroy(strip_free_list());
    let count = nout & 0xFFFF;
    mesh_module().tri_strip_list_entry_free_list().write(GPtr::NULL);
    let piece_at = |i: u32| RpMesh::from(p8(slot(out, i).read()));
    let mut total = 0u32;
    let mut size = RpMeshHeader::SIZE as u32;
    for i in 0..count {
        let c = piece_at(i).num_indices().read();
        total = total.wrapping_add(c);
        size = size.wrapping_add(RpMesh::SIZE as u32 + 2 * c);
    }
    let h = mesh_header_alloc(size);
    let header = RpMeshHeader::from(h);
    header.flags().write(1);
    header.num_meshes().write(nout as u16);
    let serial = mesh_module().next_serial_num().read();
    header.first_mesh_offset().write(0);
    header.serial_num().write(serial);
    header.total_indices_in_mesh().write(total);
    mesh_module().next_serial_num().update(|n| n.wrapping_add(1));
    let mut mesh: RpMesh = header.offset(1).downcast();
    let mut idx = addr(h) + RpMeshHeader::SIZE as u32 + RpMesh::SIZE as u32 * count;
    for i in 0..count {
        let piece = piece_at(i);
        mesh.indices().bits().write(idx);
        mesh.num_indices().write(piece.num_indices().read());
        mesh.material().bits().write(piece.material().bits().read());
        let bytes = piece.num_indices().read().wrapping_mul(2);
        let src = piece.indices().read();
        for b in 0..bytes {
            wr::<u8>(p8(idx), b as isize, rd::<u8>(src, b as isize));
        }
        idx = idx.wrapping_add(bytes);
        rw_free(piece.ptr());
        slot(out, i).write(0);
        mesh = mesh.offset(1);
    }
    rw_free(sorted);
    rw_free(out);
    rw_free(groups);
    h
}

/// The material's transparency bits for the comparator: 0x10 when its texture's raster format
/// (`raster +0x23` low nibble << 8) is 0x100 / 0x300 / 0x500 (1555, 4444, 8888), or'ed with 0x10 when
/// the colour's alpha (+7) is not 0xFF; 0 for no material.
fn transparency(mat: GPtr<u8>) -> u32 {
    let mut f = 0u32;
    if mat.is_null() {
        return 0;
    }
    let mat = RpMaterial::from(mat);
    let tex = mat.texture().bits().read();
    if tex != 0 {
        let raster = RwTexture::from(p8(tex)).raster().get();
        let fmt = (u32::from(raster.format().read()) & 0xF) << 8;
        if fmt == 0x100 || fmt == 0x300 || fmt == 0x500 {
            f = 0x10;
        }
    }
    if mat.color().alpha().read() != 0xFF {
        f |= 0x10;
    }
    f
}

/// The `qsort` comparator of the generator (0x759640, cdecl, on pointers to build-mesh
/// triangles): 0 for the same material; else a key per side, `key(b) - key(a)` where `key(x)` =
/// transparency of the *other* side's material (0x10) | 8 (x.rasterIndex < y.rasterIndex) | 4
/// (pipelineIndex <) | 2 (textureIndex <) | 1 (matIndex <), all u16 comparisons, as the bytes compute
/// it (each side's transparency flag is accumulated in the other argument's slot).
#[hook(addr = 0x759640, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "83 EC 0C 8B 44 24 10 8B 4C 24 14",
       route = "L2", hazards = "none", recs = "new-game")]
pub fn material_compare(pa: GPtr<u8>, pb: GPtr<u8>) -> i32 {
    let a = RpBuildMeshTriangle::from(p8(Field::<u32>::at(pa).read()));
    let b = RpBuildMeshTriangle::from(p8(Field::<u32>::at(pb).read()));
    let (ma, mb) = (a.material().bits().read(), b.material().bits().read());
    if ma == mb {
        return 0;
    }
    // slot of argument b holds a's transparency, slot of a holds b's
    let ta = transparency(p8(ma));
    let tb = transparency(p8(mb));
    let lt = |x: u16, y: u16, bit: u32| if x < y { bit } else { 0 };
    let key_a = lt(a.raster_index().read(), b.raster_index().read(), 8)
        | lt(a.pipeline_index().read(), b.pipeline_index().read(), 4)
        | lt(a.texture_index().read(), b.texture_index().read(), 2)
        | lt(a.mat_index().read(), b.mat_index().read(), 1)
        | tb;
    let key_b = lt(b.raster_index().read(), a.raster_index().read(), 8)
        | lt(b.pipeline_index().read(), a.pipeline_index().read(), 4)
        | lt(b.texture_index().read(), a.texture_index().read(), 2)
        | lt(b.mat_index().read(), a.mat_index().read(), 1)
        | ta;
    key_b.wrapping_sub(key_a) as i32
}

/// Moves a triangle node out of its bucket (`buckets[node.count]`).
fn bucket_unlink(t: GPtr<u8>, buckets: GPtr<u8>) {
    let node = RpTriStripNode::from(t);
    let head = slot(buckets, u32::from(node.free_neighbours().read()));
    if head.read() == addr(t) {
        head.write(node.next().read());
        let h = slot(buckets, u32::from(node.free_neighbours().read())).read();
        if h != 0 {
            tri_node(h).prev().write(0);
        }
    } else {
        let next = node.next().read();
        if next != 0 {
            tri_node(next).prev().write(node.prev().read());
        }
        let prev = node.prev().read();
        if prev != 0 {
            tri_node(prev).next().write(node.next().read());
        }
    }
}

/// The two working strips (forward, backward) one material's stripping fills, each with room for
/// `2 * n + 2` indices.
fn work_strips(n: u32) -> (GPtr<u8>, GPtr<u8>) {
    let cap = 2 * n + 2;
    let s1 = RpTriStrip::from(rw_memory_alloc(strip_free_list(), HINT_MESH));
    s1.count().write(0);
    s1.capacity().write(cap);
    s1.indices().write(rw_malloc(cap * 4, HINT_MESH));
    let s2 = RpTriStrip::from(rw_memory_alloc(strip_free_list(), HINT_MESH));
    s2.capacity().write(cap);
    s2.count().write(0);
    s2.indices().write(rw_malloc(cap * 4, HINT_MESH));
    (s1.ptr(), s2.ptr())
}

/// The adjacency of `n` triangles (0x75A090) with every node at the front of the bucket of its
/// neighbour count. Returns the node array.
fn adjacency_in_buckets(tris: GPtr<u8>, n: u32, bp: GPtr<u8>, fls: GPtr<u8>, edges: GPtr<u8>) -> GPtr<u8> {
    let arr = build_adjacency_call(n, fls, edges, tris);
    let node = |i: u32| tri_node(slot(arr, i).read());
    for i in 0..n {
        let t = node(i);
        t.next().write(slot(bp, u32::from(t.free_neighbours().read())).read());
        let nx = t.next().read();
        if nx != 0 {
            tri_node(nx).prev().write(addr(t.ptr()));
        }
        slot(bp, u32::from(t.free_neighbours().read())).write(addr(t.ptr()));
        node(i).prev().write(0);
    }
    arr
}

/// Frees the working strips, the edges, the nodes and the node array.
fn free_work(n: u32, arr: GPtr<u8>, (s1, s2): (GPtr<u8>, GPtr<u8>), edges: u32, fls: [u32; 2]) {
    for s in [s2, s1] {
        let st = RpTriStrip::from(s);
        rw_free(st.indices().read());
        st.indices().bits().write(0);
        rw_memory_free(strip_free_list(), s);
    }
    let mut e = edges;
    while e != 0 {
        let nx = tri_edge(e).next().read();
        rw_memory_free(p8(fls[1]), p8(e));
        e = nx;
    }
    free_list_destroy(p8(fls[1]));
    for i in 0..n {
        rw_memory_free(p8(fls[0]), p8(slot(arr, i).read()));
        slot(arr, i).write(0);
    }
    free_list_destroy(p8(fls[0]));
    rw_free(arr);
}

/// A new strip at the front of `list` with capacity `cap` and `count` indices (buffer not set).
fn push_strip(list: GPtr<u8>, cap: u32, count: u32) -> GPtr<u8> {
    let st = RpTriStrip::from(rw_memory_alloc(strip_free_list(), HINT_STRIP));
    let head = Field::<u32>::at(list);
    st.next().write(head.read());
    head.write(addr(st.ptr()));
    st.capacity().write(cap);
    st.count().write(count);
    st.ptr()
}

/// The isolated triangle `t` as a 3-index strip at the front of `list`.
fn isolated_strip(t: GPtr<u8>, tris: GPtr<u8>, list: GPtr<u8>) {
    let idx = RpTriStripNode::from(t).index().read();
    let st = RpTriStrip::from(push_strip(list, 3, 3));
    let buf = rw_malloc(0xC, HINT_STRIP);
    st.indices().write(buf);
    let tri = triangle(tris, idx).vert_index();
    for k in 0..3 {
        index(st.indices().read(), k).write(tri.at(k as usize).read());
    }
}

/// Takes the head off bucket 0.
fn pop_isolated(buckets: &mut [u32; 4]) {
    buckets[0] = tri_node(buckets[0]).next().read();
    if buckets[0] != 0 {
        tri_node(buckets[0]).prev().write(0);
    }
}

/// Starts the forward strip with `t`'s indices rotated by `r` and sets the edges the strip leaves
/// forwards / backwards (`r` > 2 keeps them).
fn start_strip(t: GPtr<u8>, r: u32, tris: GPtr<u8>, s1: GPtr<u8>, edges: &mut (u32, u32)) {
    let node = RpTriStripNode::from(t);
    let edge = |k: usize| node.edges().at(k).read();
    match r {
        0 => *edges = (edge(1), edge(0)),
        1 => *edges = (edge(2), edge(1)),
        2 => *edges = (edge(0), edge(2)),
        _ => {}
    }
    let tri = triangle(tris, node.index().read()).vert_index();
    let s1 = RpTriStrip::from(s1);
    let b1 = s1.indices().read();
    for k in 0..3 {
        index(b1, k).write(tri.at(((r + k) % 3) as usize).read());
    }
    s1.count().write(3);
}

/// The backward strip from the forward strip's first two indices (swapped) across `edge`, padded
/// to an even length with the index two back. Returns the triangles it added.
fn extend_backwards(s1: GPtr<u8>, s2: GPtr<u8>, edge: u32, bp: GPtr<u8>, tris: GPtr<u8>, pass: u32) -> u32 {
    let (st1, st2) = (RpTriStrip::from(s1), RpTriStrip::from(s2));
    let b2 = st2.indices().read();
    index(b2, 0).write(index(st1.indices().read(), 1).read());
    index(st2.indices().read(), 1).write(index(st1.indices().read(), 0).read());
    st2.count().write(2);
    let added = extend_strip_call(s2, p8(edge), bp, tris, pass);
    let c2 = st2.count().read();
    if c2 & 1 != 0 {
        let b2 = st2.indices().read();
        index(b2, c2).write(index(b2, c2.wrapping_sub(2)).read());
        st2.count().write(st2.count().read() + 1);
    }
    added
}

/// Emits the finished strip at the front of `list`: the backward part reversed followed by the
/// forward strip, or the forward strip alone. The forward copy takes `count * 4` bytes (twice its
/// indices, as the original's `rep movsd`).
fn emit_strip(s1: GPtr<u8>, s2: GPtr<u8>, back: bool, list: GPtr<u8>) {
    let (s1, s2) = (RpTriStrip::from(s1), RpTriStrip::from(s2));
    if back {
        let cap = s1.count().read().wrapping_add(s2.count().read()).wrapping_sub(2);
        let st = RpTriStrip::from(push_strip(list, cap, 0));
        st.indices().write(rw_malloc(cap << 2, HINT_STRIP));
        while s2.count().read() > 2 {
            let c2 = s2.count().read();
            let v = index(s2.indices().read(), c2 - 1).read();
            index(st.indices().read(), st.count().read()).write(v);
            st.count().write(st.count().read() + 1);
            s2.count().write(c2 - 1);
        }
        let dst = st.indices().bits().read().wrapping_add(2 * st.count().read());
        copy_bytes(p8(dst), s1.indices().read(), s1.count().read() << 2);
        st.count().write(st.capacity().read());
    } else {
        let c1 = s1.count().read();
        let st = RpTriStrip::from(push_strip(list, c1, c1));
        let buf = rw_malloc(s1.count().read() << 2, HINT_STRIP);
        st.indices().write(buf);
        copy_bytes(buf, s1.indices().read(), s1.count().read() << 2);
    }
}

/// Copies every node's final used flag into its trial flag.
fn reset_trial_flags(arr: GPtr<u8>, n: u32) {
    for j in 1..=n {
        let tj = tri_node(slot(arr, j - 1).read());
        tj.trial_used().write(tj.used().read());
    }
}

/// Strips one material's triangles (0x759790, cdecl `(tris, n, &list, winding)`): builds the
/// adjacency (0x75A090), puts every node at the front of the bucket of its neighbour count, then
/// until every triangle is in a strip: an isolated triangle (bucket 0) becomes a 3-index strip; else
/// the first node of the lowest non-empty bucket starts a strip. Its rotation comes from the unused
/// neighbours across its edges; with `winding` the passes 0..2 try the three rotations from it (trial
/// flags +0x1C) and pass 3 keeps the best, without it a single pass 3 uses it. A pass marks the
/// triangle (0x75A250), extends the strip forwards across one edge (0x75A370), then backwards across
/// the other when that side has an unused triangle (an odd backward strip gets a repeated index);
/// the final pass emits the backward part reversed followed by the forward strip (or the forward
/// strip alone) at the front of `list`. Returns 1.
#[hook(addr = 0x759790, conv = cdecl, name = "FUN_00759790", expect = "83 EC 4C 8B 44 24 50 53",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn strip_material(tris: GPtr<u8>, n: u32, list: GPtr<u8>, winding: u32) -> u32 {
    let mut buckets = [0u32; 4];
    let mut edges = 0u32;
    let mut fls = [0u32; 2];
    let bp: GPtr<u8> = GPtr::from_raw(buckets.as_mut_ptr()).cast();
    let arr = adjacency_in_buckets(
        tris,
        n,
        bp,
        GPtr::from_raw(fls.as_mut_ptr()).cast(),
        GPtr::from_raw(&mut edges as *mut u32).cast(),
    );
    let (s1, s2) = work_strips(n);

    let mut stripped = 0u32; // [esp+0x14]
    let mut out_edges = (0u32, 0u32); // [esp+0x20], [esp+0x10]
    if n != 0 {
        loop {
            let start_pass: u32 = if winding != 0 { 0 } else { 3 };
            let mut best = 0u32;
            if buckets[0] != 0 {
                isolated_strip(p8(buckets[0]), tris, list);
                let t = tri_node(buckets[0]);
                t.used().write(1);
                t.trial_used().write(1);
                pop_isolated(&mut buckets);
                stripped += 1;
            } else {
                let mut bi = 1usize;
                while buckets[bi] == 0 {
                    bi += 1;
                }
                let head = |b: &[u32; 4]| p8(b[bi]);
                let edges = RpTriStripNode::from(head(&buckets)).edges();
                let (e0, e1, e2) = (p8(edges.at(0).read()), p8(edges.at(1).read()), p8(edges.at(2).read()));
                let used = USED;
                let a = free_on(e2, used);
                let c = free_on(e0, used);
                let g = free_on(e1, used);
                let rot = if a >= 2 && g >= 2 {
                    1
                } else if c >= 2 && a >= 2 {
                    2
                } else if g >= 2 && c >= 2 {
                    0
                } else if c > g {
                    1 + u32::from(c > a)
                } else {
                    u32::from(g <= a)
                };
                let base = stripped;
                let mut best_rot = rot;
                let sel = rot;
                let mut pass = start_pass;
                loop {
                    reset_trial_flags(arr, n);
                    let p = pass;
                    pass += 1;
                    let r = match p {
                        0 => sel % 3,
                        1 => (sel + 1) % 3,
                        2 => (sel + 2) % 3,
                        _ => best_rot,
                    };
                    start_strip(head(&buckets), r, tris, s1, &mut out_edges);
                    mark_used_call(head(&buckets), bp, pass);
                    let added = extend_strip_call(s1, p8(out_edges.0), bp, tris, pass);
                    let mut score = added.wrapping_add(base).wrapping_add(1);
                    stripped = score;
                    let back = free_on(p8(out_edges.1), flag_of(pass)) > 0;
                    if back {
                        score = score.wrapping_add(extend_backwards(s1, s2, out_edges.1, bp, tris, pass));
                        stripped = score;
                    }
                    if score > best {
                        best = score;
                        best_rot = r;
                    }
                    if (pass as i32) < 4 {
                        continue;
                    }
                    emit_strip(s1, s2, back, list);
                    break;
                }
            }
            let _ = best;
            if stripped >= n {
                break;
            }
        }
    }
    free_work(n, arr, (s1, s2), edges, fls);
    1
}

/// One material's strips for the exhaustive generator (inlined in 0x75A960): as 0x759790, but a
/// strip starts from the best of every (triangle, rotation) of the buckets 1..3: each candidate is
/// marked (trial pass 1) and extended forwards from a fresh copy of the used flags, scoring
/// `2 * (triangles + 1) - indices`; the first highest score wins and is replayed as the final pass,
/// then extended backwards when that side has an unused triangle. Isolated triangles only get the
/// final used flag.
fn strip_material_exhaustive(tris: GPtr<u8>, n: u32, list: GPtr<u8>) {
    let mut buckets = [0u32; 4];
    let mut edges = 0u32;
    let mut fls = [0u32; 2];
    let bp: GPtr<u8> = GPtr::from_raw(buckets.as_mut_ptr()).cast();
    let arr = adjacency_in_buckets(
        tris,
        n,
        bp,
        GPtr::from_raw(fls.as_mut_ptr()).cast(),
        GPtr::from_raw(&mut edges as *mut u32).cast(),
    );
    let (s1, s2) = work_strips(n);
    let mut stripped = 0u32;
    let mut out_edges = (0u32, 0u32);
    let mut best_rot = 0u32;
    if n != 0 {
        loop {
            if buckets[0] != 0 {
                isolated_strip(p8(buckets[0]), tris, list);
                tri_node(buckets[0]).used().write(1);
                pop_isolated(&mut buckets);
                stripped += 1;
            } else {
                let base = stripped;
                let mut best_t = GPtr::NULL;
                let mut best = i32::MIN;
                for b in 1..4u32 {
                    let mut t = p8(slot(bp, b).read());
                    while !t.is_null() {
                        for r in 0..3u32 {
                            if free_on(p8(RpTriStripNode::from(t).edges().at(((r + 1) % 3) as usize).read()), USED) == 0 {
                                continue;
                            }
                            reset_trial_flags(arr, n);
                            start_strip(t, r, tris, s1, &mut out_edges);
                            mark_used_call(t, bp, 1);
                            let added = extend_strip_call(s1, p8(out_edges.0), bp, tris, 1);
                            let score = added.wrapping_add(1).wrapping_mul(2).wrapping_sub(RpTriStrip::from(s1).count().read()) as i32;
                            if score > best {
                                best = score;
                                best_t = t;
                                best_rot = r;
                            }
                        }
                        t = p8(RpTriStripNode::from(t).next().read());
                    }
                }
                start_strip(best_t, best_rot, tris, s1, &mut out_edges);
                mark_used_call(best_t, bp, 4);
                stripped = extend_strip_call(s1, p8(out_edges.0), bp, tris, 4).wrapping_add(base).wrapping_add(1);
                let back = free_on(p8(out_edges.1), USED) > 0;
                if back {
                    stripped = stripped.wrapping_add(extend_backwards(s1, s2, out_edges.1, bp, tris, 4));
                }
                emit_strip(s1, s2, back, list);
            }
            if stripped >= n {
                break;
            }
        }
    }
    free_work(n, arr, (s1, s2), edges, fls);
}

/// The adjacency build (0x75A090, cdecl `(n, freelists[2], &edgeList, tris)`): the node pointer
/// array (`n * 4`, hint 0x30502), the node freelist (0x24, `n` per block) and the edge freelist
/// (0x10, `n / 2 + 1` per block) into `freelists`; per triangle a node {index, count 0, links 0,
/// used 0} and its three edges (v0-v1, v1-v2, v2-v0) through 0x75A1B0. Returns the array.
#[hook(addr = 0x75A090, conv = cdecl, name = "FUN_0075a090", expect = "8B 0D 24 7B C9 00 53 55",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn build_adjacency(n: u32, fls: GPtr<u8>, edges: GPtr<u8>, tris: GPtr<u8>) -> GPtr<u8> {
    let arr = rw_malloc(n * 4, HINT_STRIP);
    let (node_fl, edge_fl) = (slot(fls, 0), slot(fls, 1));
    node_fl.write(addr(free_list_create(RpTriStripNode::SIZE as u32, n, 4, HINT_STRIP)));
    edge_fl.write(addr(free_list_create(RpTriStripEdge::SIZE as u32, (n >> 1) + 1, 4, HINT_STRIP)));
    let node = |i: u32| tri_node(slot(arr, i).read());
    for i in 0..n {
        let t = rw_memory_alloc(p8(node_fl.read()), HINT_STRIP);
        slot(arr, i).write(addr(t));
        RpTriStripNode::from(t).free_neighbours().write(0);
        let t = node(i);
        t.index().write(i);
        t.prev().write(0);
        t.next().write(0);
        t.used().write(0);
        let tri = triangle(tris, i).vert_index();
        let v = |k: usize| tri.at(k).read();
        let e = add_edge_call(p8(edge_fl.read()), edges, v(0), v(1), i, arr);
        node(i).edges().at(0).write(addr(e));
        let e = add_edge_call(p8(edge_fl.read()), edges, v(1), v(2), i, arr);
        node(i).edges().at(1).write(addr(e));
        let e = add_edge_call(p8(edge_fl.read()), edges, v(2), v(0), i, arr);
        node(i).edges().at(2).write(addr(e));
    }
    arr
}

/// Edge lookup / creation (0x75A1B0, cdecl `(edgeFreeList, &edgeList, va, vb, index, nodes)`; the
/// vertices are compared and stored as u16): an edge (vb, va) of the list without a second
/// triangle gets `nodes[index]` as its second triangle and both triangles' neighbour counts go up;
/// else a new edge {va, vb, nodes[index], NULL} goes to the front of the list. Returns the edge.
#[hook(addr = 0x75A1B0, conv = cdecl, name = "FUN_0075a1b0", expect = "53 66 8B 5C 24 10 56",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn add_edge(fl: GPtr<u8>, edges: GPtr<u8>, va: u16, vb: u16, index: u32, nodes: GPtr<u8>) -> GPtr<u8> {
    let head = Field::<u32>::at(edges);
    let mut e = head.read();
    while e != 0 {
        let edge = tri_edge(e);
        if edge.v1().read() == va && edge.v0().read() == vb && edge.tri1().read() == 0 {
            let t1 = tri_node(edge.tri0().read());
            t1.free_neighbours().update(|c| c.wrapping_add(1));
            let t = tri_node(slot(nodes, index).read());
            t.free_neighbours().update(|c| c.wrapping_add(1));
            edge.tri1().write(slot(nodes, index).read());
            return edge.ptr();
        }
        e = edge.next().read();
    }
    let edge = RpTriStripEdge::from(rw_memory_alloc(fl, HINT_STRIP));
    edge.v0().write(va);
    edge.v1().write(vb);
    edge.tri1().write(0);
    edge.tri0().write(slot(nodes, index).read());
    edge.next().write(head.read());
    head.write(addr(edge.ptr()));
    edge.ptr()
}

/// Marks a triangle (0x75A250, cdecl `(node, buckets, pass)`): a trial pass (< 4, signed) only sets
/// +0x1C. The final pass sets +0x18, takes the node out of its bucket, and for each edge moves the
/// unused triangle on the other side (the first triangle when it is set, not this node and unused,
/// else the second when set and unused) to the front of the next lower bucket. (The original keeps
/// its edge counter in the `pass` argument slot.)
#[hook(addr = 0x75A250, conv = cdecl, name = "FUN_0075a250", expect = "83 7C 24 0C 04 7D 0C",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn mark_used(t: GPtr<u8>, buckets: GPtr<u8>, pass: u32) {
    let node = RpTriStripNode::from(t);
    if (pass as i32) < 4 {
        node.trial_used().write(1);
        return;
    }
    node.used().write(1);
    bucket_unlink(t, buckets);
    for k in 0..3usize {
        let e = tri_edge(node.edges().at(k).read());
        let t1 = e.tri0().read();
        let other = if t1 != 0 && t1 != addr(t) && tri_node(t1).used().read() == 0 {
            t1
        } else {
            let t2 = e.tri1().read();
            if t2 == 0 || tri_node(t2).used().read() != 0 {
                continue;
            }
            t2
        };
        let other = tri_node(other);
        bucket_unlink(other.ptr(), buckets);
        let c = other.free_neighbours().read().wrapping_sub(1);
        other.free_neighbours().write(c);
        let h = slot(buckets, u32::from(c)).read();
        other.next().write(h);
        if h != 0 {
            tri_node(h).prev().write(addr(other.ptr()));
        }
        slot(buckets, u32::from(other.free_neighbours().read())).write(addr(other.ptr()));
        other.prev().write(0);
    }
}

/// Extends a strip (0x75A370, cdecl `(strip, edge, buckets, tris, pass)`): while the edge has an
/// unused triangle (the first triangle when unused, else the second; the pass's flag), that
/// triangle is marked (0x75A250) and counted; its vertex opposite the edge (from the edge after the
/// entry edge, `(i + 1) % 3`, i = -1 when the entry edge is not one of its own) is the new index.
/// The triangle's edge joining the strip's last index and the new one continues the strip when it
/// has an unused triangle (index appended). Else another of its edges (not the entry edge, not
/// that one; remembered across steps) can continue it after a swap (the index two back repeated)
/// when the strip has an even length and that edge has an unused triangle; otherwise the new index
/// ends the strip. Returns the number of triangles added. (The original keeps the new index in the
/// `edge` argument slot.)
#[hook(addr = 0x75A370, conv = cdecl, name = "FUN_0075a370", expect = "83 EC 14 53 55 56",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn extend_strip(s: GPtr<u8>, edge: GPtr<u8>, buckets: GPtr<u8>, _tris: GPtr<u8>, pass: u32) -> u32 {
    let mut count = 0u32;
    let mut alt = 0u32;
    let mut edge = edge;
    if edge.is_null() {
        return 0;
    }
    let flag = flag_of(pass);
    let s = RpTriStrip::from(s);
    let append = |v: u16| {
        let c = s.count().read();
        index(s.indices().read(), c).write(v);
        s.count().write(c + 1);
    };
    loop {
        let entry = RpTriStripEdge::from(edge);
        let t1 = p8(entry.tri0().read());
        let t = if !t1.is_null() && rd::<u32>(t1, flag) == 0 {
            t1
        } else {
            let t2 = p8(entry.tri1().read());
            if t2.is_null() || rd::<u32>(t2, flag) != 0 {
                return count;
            }
            t2
        };
        count += 1;
        mark_used_call(t, buckets, pass);
        let node = RpTriStripNode::from(t);
        let edges = node.edges();
        let e0 = edges.at(0).read();
        let ea = addr(edge);
        let i: i32 = if ea == e0 {
            0
        } else if ea == edges.at(1).read() {
            1
        } else if ea == edges.at(2).read() {
            2
        } else {
            -1
        };
        let opp = tri_edge(edges.at(((i + 1) % 3) as usize).read());
        let nv = if opp.tri0().read() == addr(t) { opp.v1().read() } else { opp.v0().read() };
        let buf = s.indices().read();
        let c = s.count().read();
        let last = index(buf, c.wrapping_sub(1)).read();
        let joins = |e: u32| {
            let e = tri_edge(e);
            let (a, b) = (e.v0().read(), e.v1().read());
            (a == last && b == nv) || (a == nv && b == last)
        };
        let m = [e0, edges.at(1).read(), edges.at(2).read()].into_iter().find(|&e| joins(e)).unwrap_or(0);
        if m != 0 && free_on(p8(m), flag) != 0 {
            index(buf, c).write(nv);
            s.count().write(s.count().read() + 1);
            edge = p8(m);
            continue;
        }
        for e in [e0, edges.at(1).read(), edges.at(2).read()] {
            if e != ea && e != m {
                alt = e;
                break;
            }
        }
        if alt == 0 || free_on(p8(alt), flag) == 0 || c & 1 != 0 {
            append(nv);
            return count;
        }
        index(buf, c).write(index(buf, c.wrapping_sub(2)).read());
        s.count().write(c + 1);
        index(s.indices().read(), c + 1).write(nv);
        s.count().write(s.count().read() + 1);
        edge = p8(alt);
    }
}

/// Joins a strip list (0x75A660, cdecl `(&list, joinParity)`): NULL list → 0. A new strip of
/// capacity Σ(count + 6) (`* 4` bytes) takes the first strip's indices; then repeatedly the first
/// strip in the list starting with the joined strip's last index (appended as is, or after
/// repeating that index when the joined length is odd and `joinParity`), else the first one starting
/// with the index before the last (its first index once, or twice when the length is even and
/// `joinParity`), else the list's first strip after the degenerate pair (last index, its first
/// index; the first index twice when the length is odd and `joinParity`). Each consumed strip is
/// freed. `list` becomes the joined strip; 1.
#[hook(addr = 0x75A660, conv = cdecl, name = "FUN_0075a660", expect = "53 55 8B 6C 24 0C",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn join_strips(list: GPtr<u8>, join_parity: u32) -> u32 {
    let head = Field::<u32>::at(list);
    if head.read() == 0 {
        return 0;
    }
    let j = RpTriStrip::from(rw_memory_alloc(strip_free_list(), HINT_STRIP));
    j.count().write(0);
    j.capacity().write(0);
    let mut s = head.read();
    while s != 0 {
        j.capacity().write(j.capacity().read().wrapping_add(tri_strip(s).count().read() + 6));
        s = tri_strip(s).next().read();
    }
    j.indices().write(rw_malloc(j.capacity().read() << 2, HINT_STRIP));
    let push = |v: u16| {
        let c = j.count().read();
        index(j.indices().read(), c).write(v);
        j.count().write(c + 1);
    };
    let first = tri_strip(head.read());
    let mut i = 0u32;
    while i < first.count().read() {
        push(index(first.indices().read(), i).read());
        i += 1;
    }
    rw_free(first.indices().read());
    let mut rest = first.next().read();
    first.indices().bits().write(0);
    rw_memory_free(strip_free_list(), first.ptr());
    while rest != 0 {
        let c = j.count().read();
        let jb = j.indices().read();
        let first_of = |s: u32| index(tri_strip(s).indices().read(), 0).read();
        let find = |v: u16| {
            let mut s = rest;
            while s != 0 {
                if first_of(s) == v {
                    return s;
                }
                s = tri_strip(s).next().read();
            }
            0
        };
        let last = index(jb, c.wrapping_sub(1)).read();
        let mut chosen = find(last);
        if chosen != 0 {
            if c & 1 != 0 && join_parity != 0 {
                index(jb, c).write(first_of(chosen));
                j.count().write(j.count().read() + 1);
            }
        } else {
            chosen = find(index(jb, c.wrapping_sub(2)).read());
            if chosen != 0 {
                if c & 1 == 0 && join_parity != 0 {
                    index(jb, c).write(first_of(chosen));
                    index(j.indices().read(), j.count().read() + 1).write(first_of(chosen));
                    j.count().write(j.count().read() + 2);
                } else {
                    index(jb, c).write(first_of(chosen));
                    j.count().write(j.count().read() + 1);
                }
            } else {
                chosen = rest;
                let jb = j.indices().read();
                index(jb, c).write(index(jb, c.wrapping_sub(1)).read());
                index(j.indices().read(), j.count().read() + 1).write(first_of(rest));
                if c & 1 != 0 && join_parity != 0 {
                    index(j.indices().read(), j.count().read() + 2).write(first_of(rest));
                    j.count().write(j.count().read() + 3);
                } else {
                    j.count().write(j.count().read() + 2);
                }
            }
        }
        let cs = tri_strip(chosen);
        let mut i = 0u32;
        while i < cs.count().read() {
            push(index(cs.indices().read(), i).read());
            i += 1;
        }
        rw_free(cs.indices().read());
        cs.indices().bits().write(0);
        if rest == chosen {
            rest = cs.next().read();
        } else {
            let mut prev = rest;
            let mut cur = tri_strip(rest).next().read();
            while cur != chosen {
                prev = cur;
                cur = tri_strip(cur).next().read();
            }
            tri_strip(prev).next().write(cs.next().read());
        }
        rw_memory_free(strip_free_list(), cs.ptr());
    }
    head.write(addr(j.ptr()));
    j.next().write(0);
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_GENERATE_DEFAULT_TRISTRIP,
    HOOK_GENERATE_TRISTRIP,
    HOOK_GENERATE_TRISTRIP_EXHAUSTIVE,
    HOOK_MATERIAL_COMPARE,
    HOOK_STRIP_MATERIAL,
    HOOK_BUILD_ADJACENCY,
    HOOK_ADD_EDGE,
    HOOK_MARK_USED,
    HOOK_EXTEND_STRIP,
    HOOK_JOIN_STRIPS,
];
