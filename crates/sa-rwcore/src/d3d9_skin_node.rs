//! The D3D9 skin all-in-one node and its instancing (batch `std10-skin-1`): `_rpD3D9SkinAllInOneNode` (0x7C7B90),
//! the skin mesh instancing (0x7C8D60) with its index helpers (0x756710 index range, 0x756770 triangle sort), the
//! vertex declaration / vertex buffer set-up (0x7C9680), the re-instancing of the non-blended vertex data (0x7C90D0)
//! and the render step without vertex shaders (0x7C85B0). Ported from the 1.0 US bytes (RenderWare has no
//! gta-reversed source). Unverified (docs/verify/HOWTO.md).
//!
//! The resource entry and `RxD3D9ResEntryHeader` layout are those of `d3d9_mesh_instance.rs`; a vertex stream
//! (0x10, at header +0x10 and +0x20): +0 vertex buffer, +4 offset, +8 stride, +0xC u16 geometry flags, +0xE managed,
//! +0xF dynamic lock; header +0x30 use offsets, +0x34 vertex declaration, +0x38 total index count, +0x3C total vertex
//! count. `D3DVERTEXELEMENT9` (8 bytes): +0 stream, +2 offset, +4 type, +5 method, +6 usage, +7 usage index.
//!
//! With the caps sa-game reports (hardware T&L, no vertex shaders) the node blends the vertices on the CPU each frame
//! into a dynamic stream 0 (positions, normals) and keeps a managed stream 1 (prelit colours, texture coordinates):
//! `_rpD3D9SkinGeometryInstance`'s two-stream layout, the SSE blenders of `d3d9_skin_blend.rs`.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::rdata::ONE;
use sa_core::view::{Array, Field, Place, View};
use sa_core::views::{RpAtomic, RpMesh, RpMeshHeader, RwMatrix, RwV3d};
use sa_core::{hook, orig};
use crate::skin::D3D9_SKIN_MAX_BONES;
use crate::skin::D3D9_SKIN_HWTL;
use crate::skin::{hierarchy_of, skin_of};

use crate::common::{low_byte, p8, rd, wr, x};
use crate::d3d9sys::CPU_SSE;
use crate::memory::use_res_entry;
use crate::mesh::mesh_module;
use crate::views::{
    D3dCaps9, D3dVertexElement9, RpHAnimHierarchy, RwResEntry, RxD3D9InstanceData, RxD3D9ResEntryHeader,
    RxD3D9SkinInstanceNodeData, RxD3D9VertexStream, RxPipelineNode, RxPipelineNodeParam,
};

sa_core::globals! {
    list SKIN_NODE_GLOBALS;
    /// The skin node's copy of the RW primitive type -> `D3DPRIMITIVETYPE` table
    static PRIM_TYPES @ 0x882D74: [u32; 7] = [0, 2, 3, 4, 5, 6, 1];
}

/// The resource entry's destroy notification.
pub(crate) const DESTROY_NOTIFY: u32 = 0x4C9990;
/// The triangle comparator handed to `qsort`.
pub(crate) const TRIANGLE_COMPARE: u32 = 0x7567A0;
/// `D3DDECLTYPE_UNUSED`: the type of the `D3DDECL_END` element.
pub(crate) const DECL_END_TYPE: u8 = 0x11;

use crate::bindings::{add_dynamic_geometry, allocate_res_entry, create_vertex_buffer, create_vertex_declaration};
use crate::bindings::crt_qsort as qsort;
use crate::bindings::{
    destroy_vertex_buffer, dynamic_vertex_buffer_create, dynamic_vertex_buffer_destroy, dynamic_vertex_buffer_lock,
    geometry_get_usage_flags, index_buffer_create, inst_color, inst_tangent, inst_v2d, inst_v3d, set_render_state,
    set_transform_world,
};
use crate::bindings::resources_free_res_entry as free_res_entry;
use crate::bindings::{frame_get_ltm, get_render_state};
use crate::bindings::rw_d3d9_get_caps as get_caps;
orig! {
    /// `IDirect3DVertexBuffer9::Lock` / `Unlock`
    fn vb_lock(vb: GPtr<u8>, offset: u32, size: u32, data: GPtr<u32>, flags: u32) -> i32 = stdcall vslot 0x2C => unported;
    fn vb_unlock(vb: GPtr<u8>) -> i32 = stdcall vslot 0x30 => unported;
    /// `IDirect3DIndexBuffer9::Lock` / `Unlock`
    fn ib_lock(ib: GPtr<u8>, offset: u32, size: u32, data: GPtr<u32>, flags: u32) -> i32 = stdcall vslot 0x2C => unported;
    fn ib_unlock(ib: GPtr<u8>) -> i32 = stdcall vslot 0x30 => unported;
    /// `IDirect3DVertexDeclaration9::GetDeclaration(elements, count)` (+0x10)
    fn decl_get_declaration(decl: GPtr<u8>, elements: GPtr<u8>, count: GPtr<u32>) -> i32 = stdcall vslot 0x10 => unported;
    /// `_rpD3D9IndexRangeMinMax(indices, count, &numVertices, &minVertex)` (0x756710)
    fn index_range_call(indices: GPtr<u8>, n: u32, num_out: GPtr<u32>, min_out: GPtr<u32>) = cdecl 0x756710 => index_range;
    /// `_rpD3D9SortTriangles(indices, count)` (0x756770)
    fn sort_triangles_call(indices: GPtr<u8>, n: u32) = cdecl 0x756770 => sort_triangles;
    /// `_rpD3D9VertexDeclarationGetSize(type)` (0x7522E0)
    fn decl_get_size(ty: u32) -> u32 = cdecl 0x7522E0 => crate::d3d9misc::vertex_declaration_get_size;
    /// `_rpD3D9FindFormatV2d(texCoords, numVertices)` (0x755AA0)
    fn find_format_v2d(uv: GPtr<u8>, n: i32) -> u32 = cdecl 0x755AA0 => crate::d3d9inst::find_format_v2d;
    /// `_rpD3D9SkinUseSoftware(atomic, header)`-like predicate (0x7C89C0; 1 without hardware T&L)
    fn skin_use_software(atomic: u32) -> u32 = cdecl 0x7C89C0 => crate::generated::generated_leaf_logic::g_fun_007c89c0_7c89c0;
    /// `_rpD3D9SkinUseHardware(atomic)`-like predicate (0x7C8A00; vertex shaders with few enough bones)
    fn skin_use_hardware(atomic: u32) -> u32 = cdecl 0x7C8A00 => crate::generated::generated_leaf_logic::g_fun_007c8a00_7c8a00;
    fn inst_weights(ty: u32, dst: u32, src: u32, n: i32, stride: u32) -> u32 = cdecl 0x752320 => crate::d3d9inst::inst_weights;
    fn inst_indices_remap(ty: u32, dst: u32, src: u32, remap: u32, n: i32, stride: u32) -> u32 = cdecl 0x754C80 => crate::d3d9inst::inst_indices_remap;

    /// The skin mesh instancing (0x7C8D60)
    fn instance_meshes_call(atomic: GPtr<u8>, owner: GPtr<u8>, entry_ref: GPtr<u32>, mesh: GPtr<u8>) -> GPtr<u8> = cdecl 0x7C8D60 => skin_instance_meshes;
    /// The vertex declaration / buffer set-up (0x7C9680)
    fn geometry_instance_call(atomic: GPtr<u8>, header: GPtr<u8>, has_hierarchy: u32) -> u32 = cdecl 0x7C9680 => skin_geometry_instance;
    /// The re-instancing of the non-blended vertex data (0x7C90D0)
    fn reinstance_call(atomic: GPtr<u8>, header: GPtr<u8>, hierarchy: GPtr<u8>, flags: u32) = cdecl 0x7C90D0 => skin_reinstance;
    /// The vertex-shader render step (0x7C8060; reached only with vertex shaders)
    fn render_vs(cbs: GPtr<u8>, atomic: GPtr<u8>, geo: GPtr<u8>, skin: GPtr<u8>, hierarchy: GPtr<u8>) = cdecl 0x7C8060 => crate::d3d9_skin_vs::skin_render_vertex_shader;
    /// The render step without vertex shaders (0x7C85B0)
    fn render_sw_call(cbs: GPtr<u8>, entry: GPtr<u8>, atomic: GPtr<u8>, flags: u32) = cdecl 0x7C85B0 => skin_render_software;

    /// The skin matrices (0x7CAA30 with SSE, 0x7CA850 without)
    fn prepare_matrices_sse(atomic: GPtr<u8>, skin: GPtr<u8>, hierarchy: GPtr<u8>) -> GPtr<u8> = cdecl 0x7CAA30 => crate::d3d9_skin_blend::skin_prepare_matrices_sse;
    fn prepare_matrices(atomic: GPtr<u8>, skin: GPtr<u8>, hierarchy: GPtr<u8>) -> GPtr<u8> = cdecl 0x7CA850 => crate::d3d9_skin_blend_x87::skin_prepare_matrices_x87;
    /// SSE blenders (4 / 2 weights, one bone, rigid per vertex)
    fn blend_sse4(n: u32, w: GPtr<u8>, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CAC60 => crate::d3d9_skin_blend::skin_blend_sse_weights4;
    fn blend_sse2(n: u32, w: GPtr<u8>, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CAF50 => crate::d3d9_skin_blend::skin_blend_sse_weights2;
    fn blend_sse_one(n: u32, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CAAD0 => crate::d3d9_skin_blend::skin_blend_sse_one_matrix;
    fn blend_sse_rigid(n: u32, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CAB80 => crate::d3d9_skin_blend::skin_blend_sse_rigid;
    /// x87 blenders (4 / 2 weights, one bone, rigid per vertex)
    fn blend_x87_4(n: u32, w: GPtr<u8>, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7C9DA0 => crate::d3d9_skin_blend_x87::skin_blend_x87_weights4;
    fn blend_x87_2(n: u32, w: GPtr<u8>, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CA410 => crate::d3d9_skin_blend_x87::skin_blend_x87_weights2;
    fn blend_x87_one(n: u32, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CA330 => unported;
    fn blend_x87_rigid(n: u32, i: GPtr<u8>, m: GPtr<u8>, dst: GPtr<u8>, src: GPtr<u8>, dn: GPtr<u8>, sn: GPtr<u8>, stride: u32) = cdecl 0x7CA240 => unported;

    /// The lighting callback `(object)` and the render callback `(entry, object, type, flags)`
    fn call_lighting_cb(f: u32, obj: u32) = cdecl dyn => unported;
    fn call_render_cb(f: u32, e: u32, obj: u32, ty: u32, flags: u32) = cdecl dyn => unported;
}

fn ptr_of<T>(v: &mut T) -> GPtr<u32> {
    GPtr::from_raw(v as *mut T).cast()
}

use sa_core::field::addr32 as addr;

/// The D3D9 header that follows a resource entry.
pub(crate) fn header_of(entry: GPtr<u8>) -> RxD3D9ResEntryHeader {
    RwResEntry::from(entry).offset(1).downcast()
}

/// The first per-mesh instance data, after the header.
pub(crate) fn instances(h: RxD3D9ResEntryHeader) -> RxD3D9InstanceData {
    h.offset(1).downcast()
}

/// Vertex stream `s` of a header.
fn stream(h: RxD3D9ResEntryHeader, s: u32) -> RxD3D9VertexStream {
    h.vertex_stream().at(s as usize)
}

/// Sets every instance's base index to `base(instance)`, for the `num_meshes` instances (at least one, as the
/// original's do-while loop).
fn set_base_indices(h: RxD3D9ResEntryHeader, base: impl Fn(RxD3D9InstanceData) -> u32) {
    let mut inst = instances(h);
    let mut k = h.num_meshes().read();
    loop {
        inst.base_index().write(base(inst));
        inst = inst.offset(1);
        k = k.wrapping_sub(1);
        if k == 0 {
            break;
        }
    }
}

/// `_rpD3D9IndexRangeMinMax(indices, count, &numVertices, &minVertex)` (0x756710, cdecl): over `count` u16 indices
/// the minimum and `max - min + 1`; both 0 for an empty list.
#[hook(addr = 0x756710, conv = cdecl, name = "FUN_00756710", expect = "57 8B 7C 24 0C 85 FF 74 36 56",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn index_range(indices: GPtr<u8>, n: u32, num_out: GPtr<u32>, min_out: GPtr<u32>) {
    if n == 0 {
        num_out.write(0);
        min_out.write(0);
        return;
    }
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    for k in 0..n as isize {
        let v = u32::from(rd::<u16>(indices, 2 * k));
        if lo >= v {
            lo = v;
        }
        if hi <= v {
            hi = v;
        }
    }
    num_out.write(hi.wrapping_sub(lo).wrapping_add(1));
    min_out.write(lo);
}

/// `_rpD3D9SortTriangles(indices, count)` (0x756770, cdecl): `qsort` of the `count / 3` triangles (6 bytes each)
/// with the triangle comparator 0x7567A0.
#[hook(addr = 0x756770, conv = cdecl, name = "FUN_00756770", expect = "B8 AB AA AA AA 68 A0 67 75 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn sort_triangles(indices: GPtr<u8>, n: u32) {
    qsort(indices, n / 3, 6, TRIANGLE_COMPARE);
}

/// The primitive count of `n` indices by `D3DPRIMITIVETYPE` (the 0x7C90BC jump table: 2 n/2, 3 n-1, 4 n/3,
/// 5 / 6 n-2, else 0).
pub(crate) fn primitive_count(prim: u32, n: u32) -> u32 {
    match prim {
        2 => n >> 1,
        3 => n.wrapping_sub(1),
        4 => n / 3,
        5 | 6 => n.wrapping_sub(2),
        _ => 0,
    }
}

/// The skin mesh instancing (0x7C8D60, cdecl; `_rpD3D9SkinInstance`-like): `RwResourcesAllocateResEntry(owner,
/// entryRef, 0x40 + 0x24 * meshes, 0x4C9990)`, zeroed; serial and mesh count from the mesh header; the total index
/// count, the index buffer (created and locked when any indices, the lock result unchecked); the primitive type from
/// the mesh module table; both streams cleared and no declaration. Per mesh: index range, primitive count by type,
/// the material, and with a locked buffer the index count, start index and the indices (rebased by the minimum vertex
/// or copied, then sorted for triangle lists); without, both 0. The buffer is unlocked. The skin's bone count for
/// vertex shaders (+0x1C) is its split bone limit (+0x24) when split (+0x34), else its used-bone count (+4); its
/// hardware flag (+0x20) `skin_use_hardware(atomic)` with a hierarchy, else 0. The header's vertex count is the
/// geometry's; `skin_geometry_instance(atomic, header, hierarchy != 0)`; then `skin_reinstance` with every flag
/// (0xFFF) for the hardware path, else positions (2), normals (4 more), prelit (8) and one bit per texture
/// coordinate set (0x10 << i), less the geometry flags already in a non-managed stream 0. Returns the entry (NULL when
/// the allocation fails: the original then dereferences it, not reproduced here: the caller never sees NULL).
#[hook(addr = 0x7C8D60, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "83 EC 10 53 55 56 8B 74 24 2C",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "the original does not check the entry allocation; the port returns NULL like _rxD3D9Instance")]
pub fn skin_instance_meshes(atomic: GPtr<u8>, owner: GPtr<u8>, entry_ref: GPtr<u32>, mesh: GPtr<u8>) -> GPtr<u8> {
    let mesh = RpMeshHeader::from(mesh);
    let num_meshes = u32::from(mesh.num_meshes().read());
    let size = num_meshes * <RxD3D9InstanceData as View>::SIZE as u32 + <RxD3D9ResEntryHeader as View>::SIZE as u32;
    let e = allocate_res_entry(addr(owner), entry_ref, size, DESTROY_NOTIFY);
    if e.is_null() {
        return GPtr::NULL;
    }
    let h = header_of(e);
    for k in 0..size as isize {
        Field::<u8>::at(h.ptr().byte_add(k)).write(0);
    }
    h.serial_number().write(u32::from(mesh.serial_num().read()));
    h.num_meshes().write(u32::from(mesh.num_meshes().read()));
    let mut locked: u32 = 0;
    h.index_buffer().write(0);
    h.total_num_index().write(0);
    let meshes: RpMesh = mesh.offset(1).downcast();
    for k in 0..u32::from(mesh.num_meshes().read()) as isize {
        h.total_num_index().write(h.total_num_index().read().wrapping_add(meshes.offset(k).num_indices().read()));
    }
    let total = h.total_num_index().read();
    if total != 0 && index_buffer_create(total, addr(h.index_buffer().ptr())) != 0 {
        ib_lock(p8(h.index_buffer().read()), 0, 0, ptr_of(&mut locked), 0);
    }
    let pidx = mesh_module().mesh_flag_to_prim_type().at((mesh.flags().read() & 0xFF) as usize).read();
    h.prim_type().write(PRIM_TYPES.place::<Array<Field<u32>, 7>>().at(pidx as usize).read());
    for s in 0..2 {
        let st = stream(h, s);
        st.vertex_buffer().write(0);
        st.offset().write(0);
        st.stride().write(0);
        st.managed().write(0);
        st.geometry_flags().write(0);
    }
    h.vertex_declaration().write(0);
    let mut start: u32 = 0;
    let mut m = meshes;
    let mut inst = instances(h);
    for _ in 0..u32::from(mesh.num_meshes().read()) {
        let n = m.num_indices().read();
        let src = p8(m.indices().bits().read());
        index_range_call(src, n, inst.num_vertices().ptr().cast(), inst.min_vert().ptr().cast());
        inst.num_primitives().write(primitive_count(h.prim_type().read(), n));
        inst.material().write(m.material().bits().read());
        inst.vertex_shader().write(0);
        inst.base_index().write(0);
        inst.vertex_alpha().write(0);
        if locked != 0 {
            inst.num_index().write(n);
            inst.start_index().write(start);
            let dst = p8(locked);
            let min = inst.min_vert().read();
            if min != 0 {
                for k in 0..n as isize {
                    wr::<u16>(dst, 2 * k, rd::<u16>(src, 2 * k).wrapping_sub(min as u16));
                }
            } else {
                for k in 0..(2 * n) as isize {
                    wr::<u8>(dst, k, rd::<u8>(src, k));
                }
            }
            if header_of(e).prim_type().read() == 4 {
                sort_triangles_call(dst, n);
            }
            locked = locked.wrapping_add(2 * n);
            start = start.wrapping_add(n);
        } else {
            inst.num_index().write(0);
            inst.start_index().write(0);
        }
        inst = inst.offset(1);
        m = m.offset(1);
    }
    if locked != 0 {
        ib_unlock(p8(h.index_buffer().read()));
    }
    let atomic = RpAtomic::from(atomic);
    let geo = atomic.geometry().get();
    let hier = hierarchy_of(atomic);
    let skin = skin_of(geo);
    if !skin.is_null() {
        let bones = if skin.mesh_bone_rle_count().read() != 0 { skin.bone_limit().read() } else { skin.num_bone_ids().read() };
        skin.max_num_bones().write(bones);
        let hw = if hier != 0 { skin_use_hardware(addr(atomic.ptr())) } else { 0 };
        skin.use_vertex_shader().write(hw);
    }
    h.total_num_vertex().write(geo.num_vertices().read() as u32);
    geometry_instance_call(atomic.ptr(), h.ptr(), (hier != 0) as u32);
    let flags = if skin.use_vertex_shader().read() != 0 {
        0xFFF
    } else {
        let gf = geo.flags().read();
        let mut f: u32 = if gf & 0x10 != 0 { 6 } else { 2 };
        if gf & 8 != 0 {
            f |= 8;
        }
        for i in 0..geo.num_tex_coord_sets().read().max(0) as u32 {
            f |= 0x10 << i;
        }
        let s0 = stream(h, 0);
        if s0.managed().read() == 0 {
            f &= !u32::from(s0.geometry_flags().read());
        }
        f
    };
    reinstance_call(atomic.ptr(), h.ptr(), p8(hier), flags);
    e
}

/// One `D3DVERTEXELEMENT9` at `els[i]`.
fn element(els: GPtr<u8>, i: u32, stream: u16, offset: u16, ty: u8, usage: u8, index: u8) {
    let el = View::offset(D3dVertexElement9::from(els), i as isize);
    el.stream().write(stream);
    el.offset().write(offset);
    el.type_().write(ty);
    el.method().write(0);
    el.usage().write(usage);
    el.usage_index().write(index);
}

/// The stream (0 or the last) of a vertex component: 0 when the usage flags ask for it in the static stream.
fn stream_for(usage: u32, bit: u32, last: u32) -> u32 {
    if usage & bit != 0 { 0 } else { last }
}

/// The vertex declaration and vertex buffers of a skinned geometry (0x7C9680, cdecl;
/// `_rpD3D9SkinGeometryInstance`-like). Both streams are released (managed: `RwD3D9DestroyVertexBuffer`; dynamic
/// without offset or dynamic lock: `RwD3D9DynamicVertexBufferDestroy`) and cleared. Without usage flags (0xFFF) and
/// on the hardware path, or with `skin_use_software`, one managed stream; else two (stream 0 dynamic, stream 1
/// managed) and `_rpD3D9AddDynamicGeometry`. Hardware path: positions, normals (DEC3N or FLOAT3 by the caps'
/// DeclTypes +0xEC), tangents, colours, texture coordinates (their format from `_rpD3D9FindFormatV2d`), blend weights
/// (by weight count and DeclTypes) and indices; software path: FLOAT3 positions and normals, D3DCOLOR colours, FLOAT2
/// texture coordinates. `RwD3D9CreateVertexDeclaration`; trailing empty streams dropped; one managed stream:
/// `RwD3D9CreateVertexBuffer`, else per stream a managed buffer (with stream offsets, DevCaps2 +0xD4 bit 0), a
/// dynamic lock flag, or `RwD3D9DynamicVertexBufferCreate`. Base indices: with one stream `offset / stride + minVert`
/// and no offsets, else the minimum vertex. Returns 0 when a buffer cannot be created.
#[hook(addr = 0x7C9680, conv = cdecl, name = "FUN_007c9680", expect = "81 EC AC 00 00 00 53 55 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn skin_geometry_instance(atomic: GPtr<u8>, header: GPtr<u8>, has_hierarchy: u32) -> u32 {
    let caps = D3dCaps9::from(p8(GPtr::<u8>::addr(GPtr::from_addr(get_caps() as usize)) as u32));
    let geo = RpAtomic::from(atomic).geometry().get();
    let skin = skin_of(geo);
    let gflags = geo.flags().read();
    let usage = geometry_get_usage_flags(geo.ptr());
    let num_tex = geo.num_tex_coord_sets().read() as u32;
    let h = RxD3D9ResEntryHeader::from(header);
    for s in 0..2 {
        let st = stream(h, s);
        let vb = st.vertex_buffer().read();
        if vb != 0 {
            if st.managed().read() != 0 {
                let stride = st.stride().read();
                destroy_vertex_buffer(stride, h.total_num_vertex().read().wrapping_mul(stride), vb, st.offset().read());
            } else if st.offset().read() == 0 && st.dynamic_lock().read() == 0 {
                dynamic_vertex_buffer_destroy(vb);
            }
            st.vertex_buffer().write(0);
        }
        st.offset().write(0);
        st.stride().write(0);
        st.geometry_flags().write(0);
        st.managed().write(0);
        st.dynamic_lock().write(0);
    }
    let st = |s: u32| stream(h, s);
    let one = usage & 0xFFF == 0
        && (skin.is_null() || skin.use_vertex_shader().read() != 0 || has_hierarchy == 0 || skin_use_software(addr(atomic)) != 0);
    let num_streams: u32 = if one {
        st(0).managed().write(1);
        1
    } else {
        st(0).managed().write(0);
        st(1).managed().write(1);
        add_dynamic_geometry(addr(geo.ptr()));
        2
    };
    let last = num_streams.wrapping_sub(1);
    let mut els = [0u8; 0x90];
    let e = GPtr::from_raw(els.as_mut_ptr());
    let mut n: u32;
    let decl_types = || caps.decl_types().read();
    let add_stride = |s: u32, v: u32| st(s).stride().write(st(s).stride().read().wrapping_add(v));
    let stride_of = |s: u32| st(s).stride().read() as u16;
    let add_flags = |s: u32, f: u16| st(s).geometry_flags().write(st(s).geometry_flags().read() | f);
    if !skin.is_null() && skin.use_vertex_shader().read() != 0 {
        let s = stream_for(usage, 2, last);
        element(e, 0, s as u16, stride_of(s), 2, 0, 0);
        st(s).stride().write(0xC);
        st(s).geometry_flags().write(2);
        n = 1;
        if gflags & 0x10 != 0 {
            let s = stream_for(usage, 4, last);
            if decl_types() & 0x80 != 0 {
                element(e, 1, s as u16, stride_of(s), 0xE, 3, 0);
                add_stride(s, 4);
            } else {
                element(e, 1, s as u16, stride_of(s), 2, 3, 0);
                add_stride(s, 0xC);
            }
            add_flags(s, 4);
            n = 2;
        }
        if usage & 0x1_0000 != 0 {
            let s = stream_for(usage, 0xFF2, last);
            if decl_types() & 0x80 != 0 {
                element(e, n, s as u16, stride_of(s), 0xE, 6, 0);
                add_stride(s, 4);
            } else {
                element(e, n, s as u16, stride_of(s), 2, 6, 0);
                add_stride(s, 0xC);
            }
            n += 1;
        }
        if gflags & 8 != 0 {
            let s = stream_for(usage, 8, last);
            element(e, n, s as u16, stride_of(s), 4, 0xA, 0);
            add_stride(s, 4);
            low_byte(st(s).geometry_flags()).update(|f| f | 8);
            n += 1;
        }
        for i in 0..num_tex {
            let s = stream_for(usage, 0x10 << i, last);
            let uv = geo.tex_coords().at(i as usize).bits().read();
            let ty = find_format_v2d(p8(uv), h.total_num_vertex().read() as i32) as u8;
            element(e, n, s as u16, stride_of(s), ty, 5, i as u8);
            add_stride(s, decl_size(ty));
            add_flags(s, (0x10u32 << i) as u16);
            n += 1;
        }
        let max_w = skin.max_num_weights_for_vertex().read();
        if max_w > 1 {
            let dt = decl_types();
            let (ty, size): (u8, u32) = if max_w >= 4 || (max_w >= 3 && dt & 0x80 == 0) {
                if dt & 0x20 != 0 {
                    (0xC, 8)
                } else if dt & 8 != 0 {
                    (0xA, 8)
                } else if dt & 2 != 0 {
                    (8, 4)
                } else {
                    (4, 4)
                }
            } else if max_w >= 3 {
                (0xE, 4)
            } else if dt & 0x10 != 0 {
                (0xB, 4)
            } else if dt & 4 != 0 {
                (9, 4)
            } else if dt & 0x80 != 0 {
                (0xE, 4)
            } else if dt & 2 != 0 {
                (8, 4)
            } else {
                (4, 4)
            };
            element(e, n, last as u16, stride_of(last), ty, 1, 0);
            add_stride(last, size);
            n += 1;
        }
        let (ty, size): (u8, u32) = if skin.max_num_weights_for_vertex().read() >= 3 {
            if low_byte(caps.decl_types()).read() & 1 != 0 { (5, 4) } else { (7, 8) }
        } else {
            (6, 4)
        };
        element(e, n, last as u16, stride_of(last), ty, 2, 0);
        add_stride(last, size);
        n += 1;
    } else {
        element(e, 0, 0, stride_of(0), 2, 0, 0);
        st(0).stride().write(0xC);
        st(0).geometry_flags().write(2);
        n = 1;
        if gflags & 0x10 != 0 {
            add_stride(0, 0xC);
            add_flags(0, 4);
            element(e, 1, 0, 0xC, 2, 3, 0);
            n = 2;
        }
        if gflags & 8 != 0 {
            let s = stream_for(usage, 8, last);
            element(e, n, s as u16, stride_of(s), 4, 0xA, 0);
            add_stride(s, 4);
            low_byte(st(s).geometry_flags()).update(|f| f | 8);
            n += 1;
        }
        for i in 0..num_tex {
            let s = stream_for(usage, 0x10 << i, last);
            element(e, n, s as u16, stride_of(s), 1, 5, i as u8);
            add_stride(s, 8);
            add_flags(s, (0x10u32 << i) as u16);
            n += 1;
        }
    }
    element(e, n, 0xFF, 0, DECL_END_TYPE, 0, 0);
    create_vertex_declaration(e, h.vertex_declaration().ptr().cast());
    let mut used = num_streams;
    while used > 1 && st(used - 1).stride().read() == 0 {
        used -= 1;
    }
    let num_verts = || h.total_num_vertex().read();
    let offsets_cap = || low_byte(caps.dev_caps2()).read() & 1 != 0;
    let single_managed = used == 1 && st(0).managed().read() != 0;
    if single_managed {
        let stride = st(0).stride().read();
        if create_vertex_buffer(stride, num_verts().wrapping_mul(stride), st(0).vertex_buffer().ptr().cast(), st(0).offset().ptr().cast()) == 0 {
            return 0;
        }
    } else {
        for s in 0..used {
            let sp = st(s);
            let stride = sp.stride().read();
            let size = num_verts().wrapping_mul(stride);
            if sp.managed().read() != 0 && offsets_cap() {
                if create_vertex_buffer(stride, size, sp.vertex_buffer().ptr().cast(), sp.offset().ptr().cast()) == 0 {
                    return 0;
                }
                continue;
            }
            if skin.use_vertex_shader().read() == 0 && (offsets_cap() || used == 1) {
                sp.dynamic_lock().write(1);
            } else if dynamic_vertex_buffer_create(size, sp.vertex_buffer().ptr().cast()) == 0 {
                return 0;
            }
            sp.managed().write(0);
            sp.offset().write(0);
        }
        if used > 1 {
            if offsets_cap() {
                h.use_offsets().write(1);
            }
            set_base_indices(h, |inst| inst.min_vert().read());
            return 1;
        }
    }
    h.use_offsets().write(0);
    set_base_indices(h, |inst| (st(0).offset().read() / st(0).stride().read()).wrapping_add(inst.min_vert().read()));
    1
}

fn decl_size(ty: u8) -> u32 {
    decl_get_size(u32::from(ty))
}

/// The first element with `usage` and `index` (the original scans without a bound).
pub(crate) fn find_element(els: GPtr<u8>, usage: u8, index: u8) -> GPtr<u8> {
    let mut el = D3dVertexElement9::from(els);
    while !(el.usage().read() == usage && el.usage_index().read() == index) {
        el = View::offset(el, 1);
    }
    el.ptr()
}

/// The re-instancing of a skinned geometry's vertex data (0x7C90D0, cdecl; `_rpD3D9SkinGeometryReinstance`-like):
/// the declaration's elements (`GetDeclaration`) give the stream count; the streams with a requested component (every
/// one for flags 0xFFF) are locked (dynamic stream without offset: DISCARD | NOSYSLOCK over the whole buffer, the
/// stream's flags joining `flags`; else NOSYSLOCK over the geometry's range). Positions (2), on the hardware path with
/// every flag the blend weights (a first weight above 1.0 becomes exactly (1, 0, 0, 0) in the skin) and the bone
/// indices through a remap table (`index * 3`: the split remap, identity up to the vertex-shader bone limit, or the
/// used-bone list), normals (4), tangents (usage 0x10000 with 0xFF2), texture coordinates (0x10 << i) and prelit
/// colours (8, per mesh: the material's vertex alpha) are written; the locked streams are unlocked.
#[hook(addr = 0x7C90D0, conv = cdecl, name = "FUN_007c90d0", expect = "55 8B EC 83 E4 F8 81 EC BC 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "the element buffer is larger than the original's 18 entries (GetDeclaration never writes more here)")]
pub fn skin_reinstance(atomic: GPtr<u8>, header: GPtr<u8>, hierarchy: GPtr<u8>, flags_in: u32) {
    let mut flags = flags_in;
    let geo = RpAtomic::from(atomic).geometry().get();
    let usage = geometry_get_usage_flags(geo.ptr());
    let skin = skin_of(geo);
    let num_tex = geo.num_tex_coord_sets().read() as u32;
    let h = RxD3D9ResEntryHeader::from(header);
    let mut els = [0u8; 65 * 8];
    let e = GPtr::from_raw(els.as_mut_ptr());
    let mut count: u32 = 0;
    decl_get_declaration(p8(h.vertex_declaration().read()), e, ptr_of(&mut count));
    let mut num_streams: u32 = 0;
    let mut el = D3dVertexElement9::from(e);
    while el.type_().read() != DECL_END_TYPE {
        let s = u32::from(el.stream().read());
        if s >= num_streams {
            num_streams = s + 1;
        }
        el = View::offset(el, 1);
    }
    let mut locked = [0u32; 2];
    let st = |s: u32| stream(h, s);
    for i in 0..num_streams {
        let sp = st(i);
        if flags != 0xFFF && flags & u32::from(sp.geometry_flags().read()) == 0 {
            continue;
        }
        let size = sp.stride().read().wrapping_mul(h.total_num_vertex().read());
        let slot: GPtr<u32> = GPtr::from_raw(locked.as_mut_ptr()).wrapping_index(i as i32);
        if sp.managed().read() == 0 && sp.offset().read() == 0 {
            flags |= u32::from(sp.geometry_flags().read());
            vb_lock(p8(sp.vertex_buffer().read()), 0, 0, slot, 0x2800);
        } else {
            vb_lock(p8(sp.vertex_buffer().read()), sp.offset().read(), size, slot, 0x800);
        }
    }
    let dst_of = |el: D3dVertexElement9, locked: &[u32; 2]| {
        let s = u32::from(el.stream().read());
        (locked[s as usize].wrapping_add(u32::from(el.offset().read())), st(s).stride().read())
    };
    let elem = |usage: u8, index: u8| D3dVertexElement9::from(find_element(e, usage, index));
    let ty = |el: D3dVertexElement9| u32::from(el.type_().read());
    let mt = geo.morph_target().get();
    let nv = || h.total_num_vertex().read() as i32;
    if flags & 2 != 0 {
        let el = elem(0, 0);
        let (dst, stride) = dst_of(el, &locked);
        inst_v3d(ty(el), dst, mt.verts().bits().read(), nv(), stride);
    }
    if !skin.is_null() && skin.use_vertex_shader().read() != 0 && flags == 0xFFF {
        let used_bones = skin.num_bone_ids().read();
        if skin.max_num_weights_for_vertex().read() > 1 {
            let el = elem(1, 0);
            let w = p8(skin.vertex_bone_weights().read());
            for k in 0..h.total_num_vertex().read() as isize {
                let v = <Array<Field<f32>, 4> as Place>::at(w.byte_add(0x10 * k));
                if v.at(0).read() > ONE.get() {
                    v.at(0).bits().write(0x3F80_0000);
                    v.at(1).bits().write(0);
                    v.at(2).bits().write(0);
                    v.at(3).bits().write(0);
                }
            }
            let (dst, stride) = dst_of(el, &locked);
            inst_weights(ty(el), dst, addr(w), nv(), stride);
        }
        let el = elem(2, 0);
        let hierarchy = RpHAnimHierarchy::from(hierarchy);
        let mut remap = [0u8; 0x100];
        if skin.mesh_bone_rle_count().read() != 0 {
            let r = skin.matrix_remap_indices().read();
            if i32::from(r.read()) >= hierarchy.num_nodes().read() {
                r.write(0);
            }
            let nodes = hierarchy.num_nodes().read() as u32;
            for k in 0..nodes {
                let b = rd::<u8>(r, k as isize);
                if b < 0xFF {
                    remap[k as usize & 0xFF] = b.wrapping_mul(3);
                }
            }
        } else {
            let nodes = hierarchy.num_nodes().read() as u32;
            if nodes <= D3D9_SKIN_MAX_BONES.get() {
                for k in 0..nodes {
                    remap[k as usize & 0xFF] = (k as u8).wrapping_mul(3);
                }
            } else {
                remap[0] = 0;
                let list = skin.bone_ids().read();
                for k in 0..used_bones {
                    remap[rd::<u8>(list, k as isize) as usize] = (k as u8).wrapping_mul(3);
                }
            }
        }
        let (dst, stride) = dst_of(el, &locked);
        inst_indices_remap(ty(el), dst, skin.vertex_bone_indices().read(), remap.as_ptr() as u32, nv(), stride);
    }
    if low_byte(geo.flags()).read() & 0x10 != 0 && flags & 4 != 0 {
        let el = elem(3, 0);
        let (dst, stride) = dst_of(el, &locked);
        inst_v3d(ty(el), dst, mt.normals().bits().read(), nv(), stride);
    }
    if usage & 0x1_0000 != 0 && flags & 0xFF2 != 0 {
        let el = elem(6, 0);
        let (dst, stride) = dst_of(el, &locked);
        let uv = geo.tex_coords().at(num_tex.wrapping_sub(1) as usize).bits().read();
        inst_tangent(ty(el), dst, mt.verts().bits().read(), uv, addr(h.ptr()), stride);
    }
    if num_tex != 0 && flags & 0xFF0 != 0 {
        for i in 0..num_tex {
            if flags & (0x10 << i) == 0 {
                continue;
            }
            let el = elem(5, i as u8);
            let (dst, stride) = dst_of(el, &locked);
            inst_v2d(ty(el), dst, geo.tex_coords().at(i as usize).bits().read(), nv(), stride);
        }
    }
    if low_byte(geo.flags()).read() & 8 != 0 && flags & 8 != 0 {
        let el = elem(0xA, 0);
        let s = u32::from(el.stream().read());
        let off = u32::from(el.offset().read());
        let stride = st(s).stride().read();
        let mut inst = instances(h);
        let mut k = h.num_meshes().read();
        loop {
            let min = inst.min_vert().read();
            let dst = min.wrapping_mul(stride).wrapping_add(locked[s as usize]).wrapping_add(off);
            let src = geo.pre_lit_lum().bits().read().wrapping_add(4 * min);
            let a = inst_color(dst, src, inst.num_vertices().read(), stride);
            inst.vertex_alpha().write(a);
            inst = inst.offset(1);
            k = k.wrapping_sub(1);
            if k == 0 {
                break;
            }
        }
    }
    for i in 0..num_streams {
        if locked[i as usize] != 0 {
            vb_unlock(p8(st(i).vertex_buffer().read()));
        }
    }
}

/// The squared length `(x*x + y*y) + z*z` of a matrix row (x87, stored as f32) within [0.9, 1.1] by the signed
/// integer compare of its bits.
pub(crate) fn row_normalised(row: RwV3d) -> bool {
    let (vx, vy, vz) = (x(row.x().read()), x(row.y().read()), x(row.z().read()));
    let l = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).to_f32().to_bits() as i32;
    (0x3F66_6666..=0x3F8C_CCCD).contains(&l)
}

/// The skin render step without vertex shaders (0x7C85B0, cdecl): the lighting callback (`cbs` +4), the atomic's LTM
/// as world transform, NORMALIZENORMALS on when lit and (hardware T&L, or an LTM that is neither identity nor
/// orthonormal with a row not of unit length), then the render callback (`cbs` +0) with type 1. The original keeps the
/// LIGHTING value in its atomic argument slot (not reproduced).
#[hook(addr = 0x7C85B0, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "83 EC 08 53 8B 5C 24 10 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn skin_render_software(cbs: GPtr<u8>, entry: GPtr<u8>, atomic: GPtr<u8>, flags: u32) {
    let cbs = RxD3D9SkinInstanceNodeData::from(cbs);
    let light_cb = cbs.lighting_callback().read();
    if light_cb != 0 {
        call_lighting_cb(light_cb, addr(atomic));
    }
    let ltm = RwMatrix::from(frame_get_ltm(RpAtomic::from(atomic).object().object().parent().read()));
    set_transform_world(ltm.ptr());
    let mut lighting: u32 = 0;
    get_render_state(0x89, ptr_of(&mut lighting));
    let normalize = lighting != 0
        && (D3D9_SKIN_HWTL.get() != 0
            || (ltm.flags().read() & 0x2_0001 == 0
                && !(row_normalised(ltm.right()) && row_normalised(ltm.up()) && row_normalised(ltm.forward()))));
    set_render_state(0x8F, normalize as u32);
    let render_cb = cbs.render_callback().read();
    if render_cb != 0 {
        call_render_cb(render_cb, addr(entry), addr(atomic), 1, flags);
    }
}

/// `_rpD3D9SkinAllInOneNode(node, params)` (0x7C7B90, cdecl). Returns 1 for an atomic without vertices or meshes.
/// The resource entry (the geometry's with one morph target, else the atomic's) is freed when its serial differs from
/// the mesh header's; a missing entry is instanced (`skin_instance_meshes`, NULL: returns 0) and the geometry's lock
/// flags cleared, a kept one moves to the head of the used list. With a skin on the software path (+0x20 clear) and a
/// hierarchy: stream 0 is re-instanced first when its managed state does not match `skin_use_software` (lock flags
/// 0xFFF), then locked (managed: its range, NOSYSLOCK; dynamic: DISCARD of a private buffer, or
/// `RwD3D9DynamicVertexBufferLock` with the base indices moved to the new offset unless offsets are used), blended
/// (SSE or x87 by `_rwIntelSSEsupported`: more than two weights, two, one used bone, else rigid) from the morph target's
/// positions and normals and unlocked; lock flags 2 and 4 are cleared. Remaining lock flags re-instance the other
/// data. The atomic's interpolator dirty bit (+0x4C bit 0) is cleared; render through the vertex-shader step (hardware
/// skin) or `skin_render_software`. Returns 1.
#[hook(addr = 0x7C7B90, conv = cdecl, name = "_rpD3D9SkinAllInOneNode", expect = "83 EC 20 8B 54 24 28 8B 44 24",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "the original keeps the morph target's vertex / normal pointers in its argument slots (locals here)")]
pub fn skin_all_in_one_node(node: GPtr<u8>, params: GPtr<u8>) -> u32 {
    let cbs = RxPipelineNode::from(node).private_data().read();
    let atomic = RpAtomic::from(RxPipelineNodeParam::from(params).data_param().read());
    let geo = atomic.geometry().get();
    if geo.num_vertices().read() <= 0 {
        return 1;
    }
    let mesh = geo.mesh().get();
    if mesh.num_meshes().read() == 0 {
        return 1;
    }
    let single = geo.num_morph_targets().read() == 1;
    let mut entry = if single { p8(geo.rep_entry().bits().read()) } else { p8(atomic.rep_entry().bits().read()) };
    if !entry.is_null() && header_of(entry).serial_number().read() != u32::from(mesh.serial_num().read()) {
        free_res_entry(entry);
        entry = GPtr::NULL;
    }
    let flags = geo.flags().read();
    if entry.is_null() {
        let (owner, slot) = if geo.num_morph_targets().read() == 1 {
            (geo.ptr(), geo.rep_entry().ptr())
        } else {
            (atomic.ptr(), atomic.rep_entry().ptr())
        };
        entry = instance_meshes_call(atomic.ptr(), owner, slot.cast(), p8(geo.mesh().bits().read()));
        if entry.is_null() {
            return 0;
        }
        geo.locked_since_last_inst().write(0);
    } else {
        use_res_entry(RwResEntry::from(entry));
    }
    let skin = skin_of(geo);
    let hier = p8(hierarchy_of(atomic));
    if !skin.is_null() && skin.use_vertex_shader().read() == 0 && !hier.is_null() {
        let h = header_of(entry);
        let s0 = stream(h, 0);
        let mt = geo.morph_target().get();
        let src_pos = p8(mt.verts().bits().read());
        let src_nrm = if low_byte(geo.flags()).read() & 0x10 != 0 { p8(mt.normals().bits().read()) } else { GPtr::NULL };
        let mut data: u32 = 0;
        let mut vb: u32;
        let stride: u32;
        if skin_use_software(addr(atomic.ptr())) != 0 {
            if s0.managed().read() == 0 {
                geometry_instance_call(atomic.ptr(), h.ptr(), 1);
                geo.locked_since_last_inst().write(0xFFF);
            }
            vb = s0.vertex_buffer().read();
            stride = s0.stride().read();
            vb_lock(p8(vb), s0.offset().read(), (geo.num_vertices().read() as u32).wrapping_mul(stride), ptr_of(&mut data), 0x800);
        } else {
            if s0.managed().read() != 0 {
                geometry_instance_call(atomic.ptr(), h.ptr(), 1);
                geo.locked_since_last_inst().write(0xFFF);
            }
            vb = s0.vertex_buffer().read();
            stride = s0.stride().read();
            if vb != 0 && s0.offset().read() == 0 && s0.dynamic_lock().read() == 0 {
                vb_lock(p8(vb), 0, 0, ptr_of(&mut data), 0x2800);
            } else {
                let mut base: u32 = 0;
                dynamic_vertex_buffer_lock(stride, geo.num_vertices().read() as u32, ptr_of(&mut vb), ptr_of(&mut data).addr() as u32, ptr_of(&mut base));
                s0.vertex_buffer().write(vb);
                let offset = base.wrapping_mul(stride);
                s0.offset().write(offset);
                if h.use_offsets().read() == 0 {
                    let b = offset / stride;
                    set_base_indices(h, |inst| inst.min_vert().read().wrapping_add(b));
                }
            }
            geo.locked_since_last_inst().write(geo.locked_since_last_inst().read() | s0.geometry_flags().read());
        }
        if data != 0 {
            let dst = p8(data);
            let dst_nrm = if src_nrm.is_null() { GPtr::NULL } else { dst.byte_add(0xC) };
            let n = geo.num_vertices().read() as u32;
            let w = p8(skin.vertex_bone_weights().read());
            let idx = p8(skin.vertex_bone_indices().read());
            let sse = CPU_SSE.get() != 0;
            let m = if sse { prepare_matrices_sse(atomic.ptr(), skin.ptr(), hier) } else { prepare_matrices(atomic.ptr(), skin.ptr(), hier) };
            let max_w = skin.max_num_weights_for_vertex().read();
            if max_w > 2 {
                if sse {
                    blend_sse4(n, w, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
                } else {
                    blend_x87_4(n, w, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
                }
            } else if max_w > 1 {
                if sse {
                    blend_sse2(n, w, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
                } else {
                    blend_x87_2(n, w, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
                }
            } else if skin.num_bone_ids().read() == 1 {
                let one = RwMatrix::from(m).offset(isize::from(skin.bone_ids().read().read())).ptr();
                if sse {
                    blend_sse_one(n, one, dst, src_pos, dst_nrm, src_nrm, stride);
                } else {
                    blend_x87_one(n, one, dst, src_pos, dst_nrm, src_nrm, stride);
                }
            } else if sse {
                blend_sse_rigid(n, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
            } else {
                blend_x87_rigid(n, idx, m, dst, src_pos, dst_nrm, src_nrm, stride);
            }
            vb_unlock(p8(vb));
        }
        low_byte(geo.locked_since_last_inst()).update(|f| f & 0xF9);
    }
    let lock = geo.locked_since_last_inst().read();
    if lock != 0 {
        reinstance_call(atomic.ptr(), header_of(entry).ptr(), hier, u32::from(lock));
        geo.locked_since_last_inst().write(0);
    }
    atomic.interpolator().flags().update(|f| f & !1);
    let cbs = RxD3D9SkinInstanceNodeData::from(cbs);
    if !skin.is_null() && skin.use_vertex_shader().read() != 0 && !hier.is_null() {
        render_vs(cbs.vertex_shader_callbacks().ptr(), atomic.ptr(), geo.ptr(), skin.ptr(), hier);
        return 1;
    }
    render_sw_call(cbs.ptr(), entry, atomic.ptr(), flags);
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_INDEX_RANGE,
    HOOK_SORT_TRIANGLES,
    HOOK_SKIN_INSTANCE_MESHES,
    HOOK_SKIN_GEOMETRY_INSTANCE,
    HOOK_SKIN_REINSTANCE,
    HOOK_SKIN_RENDER_SOFTWARE,
    HOOK_SKIN_ALL_IN_ONE_NODE,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = SKIN_NODE_GLOBALS;
