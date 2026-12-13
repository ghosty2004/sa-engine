//! PORT-RW-4 module `skin`: RpSkin and its D3D9 pipeline (see docs/arch/rw-port.md, PORT-RW-4).
//! Ported from the 1.0 US bytes; the specs under `docs/re/specs/RW/` are reading aids.
//!
//! Plugin offsets: engine 0xC978A0, atomic 0xC978A4 (the `RpHAnimHierarchy*`), geometry 0xC978A8 (the
//! `RpSkin*`). Skin freelist `[0xC978B8]` (create parameters 0x8DECE0 / 0x8DECE4). Skin pipelines
//! 0xC978C4..0xC978D4 (only [0] is created on D3D9). D3D9 skin state: 0xC978E0 hardware T&L, 0xC978E4 vertex
//! shaders usable, 0xC978E8 max bones per mesh, 0xC978EC max vertex shader constants.
//!
//! `RpSkin` (0x40, freelist): +0 numBones, +4 numBoneIndices used, +8 bone index list (also the heap
//! block), +0xC inverse matrices (16-aligned), +0x10 max weights per vertex, +0x14 vertex bone indices
//! (u8[4] each), +0x18 vertex weights (f32[4] each), +0x24 split boneLimit, +0x28 numMeshes, +0x2C numRLE,
//! +0x30 split block (remap indices), +0x34 RLE counts, +0x38 RLE, +0x3C data block.
//!
//! The skin all-in-one node (0x7C7B90) and its CPU skinning are in `d3d9_skin_node.rs` / `d3d9_skin_blend.rs`.

use sa_core::view::{Field, View};
use sa_core::views::{RpAtomic, RpGeometry};

use crate::views::{D3dCaps9, RpHAnimHierarchy, RpHAnimNodeInfo, RpSkin, RxD3D9SkinInstanceNodeData, RxPipeline, RxPipelineNode};
use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{copy_bytes, element, f32_of, plugin_data, p8, rd, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free, wr, x};

sa_core::globals! {
    list SKIN_GLOBALS;
    /// The skin's plugin offsets in the engine, `RpAtomic` (the HAnim hierarchy) and `RpGeometry` (the `RpSkin`)
    static SKIN_ENGINE_OFFSET @ 0xC978A0: i32 = 0;
    pub(crate) static SKIN_ATOMIC_OFFSET @ 0xC978A4: i32 = 0;
    pub(crate) static SKIN_GEOMETRY_OFFSET @ 0xC978A8: i32 = 0;
    /// The bone matrices the blenders and the vertex-shader path build
    pub(crate) static MATRIX_BUFFER @ 0xC978AC: u32 = 0;
    /// The unaligned allocation behind [`MATRIX_BUFFER`]
    static MATRIX_BUFFER_BLOCK @ 0xC978B0: u32 = 0;
    pub(crate) static SKIN_FREELIST @ 0xC978B8: u32 = 0;
    /// The skin engine module's open count
    static SKIN_OPEN_COUNT @ 0xC978C0: u32 = 0;
    /// The skin pipelines (4 slots)
    static SKIN_PIPELINES @ 0xC978C4: [u32; 4] = [0; 4];
    /// The bone-matrix cache key: hierarchy, render frame and the atomic's frame
    pub(crate) static MATRIX_CACHE_HIERARCHY @ 0xC978D4: u32 = 0;
    pub(crate) static MATRIX_CACHE_FRAME @ 0xC978D8: u32 = 0;
    pub(crate) static MATRIX_CACHE_ATOMIC_FRAME @ 0xC978DC: u32 = 0;
    /// The D3D9 skin state: hardware T&L, vertex shaders, their bone and constant limits
    pub(crate) static D3D9_SKIN_HWTL @ 0xC978E0: u32 = 0;
    static D3D9_SKIN_VS @ 0xC978E4: u32 = 0;
    pub(crate) static D3D9_SKIN_MAX_BONES @ 0xC978E8: u32 = 0;
    pub(crate) static D3D9_SKIN_MAX_VS_CONST @ 0xC978EC: u32 = 0;
    /// The skin freelist's entries per block and blocks to preallocate
    static FL_BLOCK_SIZE @ 0x8DECE0: u32 = 0x14;
    static FL_PREALLOC @ 0x8DECE4: u32 = 1;
    /// The in-place `RwFreeList` of the skins
    static SKIN_FREELIST_SPACE @ 0xC97078: [u32; 9] = [0; 9];
}
/// `RxNodeDefinition` of the D3D9 skin all-in-one node.
const D3D9_SKIN_NODE_DEF: u32 = 0x8DED08;
/// rwID_SKINPLUGIN
const SKIN_ID: u32 = 0x116;
/// Allocation hint.
const HINT: u32 = 0x30116;

use crate::bindings::atomic_set_stream_always_cb as rp_atomic_set_stream_always_callback;
use crate::bindings::atomic_set_stream_rights_cb as rp_atomic_set_stream_rights_callback;
use crate::bindings::crt_qsort as qsort;
use crate::bindings::engine_get_plugin_offset as rw_engine_get_plugin_offset;
use crate::bindings::rw_engine_register_plugin;
use sa_core::bindings::rx_locked_pipe_add_fragment;
use sa_core::bindings::rx_locked_pipe_unlock;
use sa_core::bindings::rx_pipeline_create;
use sa_core::bindings::rx_pipeline_destroy;
use sa_core::bindings::rx_pipeline_lock;
use crate::bindings::frame_get_ltm as rw_frame_get_ltm;
use crate::bindings::rp_atomic_register_plugin;
use crate::bindings::rp_atomic_register_plugin_stream;
use crate::bindings::rp_geometry_register_plugin;
use crate::bindings::rp_geometry_register_plugin_stream;
use crate::bindings::rw_d3d9_get_caps;
use crate::bindings::atomic_set_pipeline as atomic_set_pipeline_call;
use crate::bindings::bones_used_call as skin_find_used_bones;
use crate::bindings::skin_deinitialize as skin_deinitialize_call;
use crate::bindings::skin_initialize as skin_initialize_call;
use crate::bindings::skin_split_data_destroy as split_data_destroy_call;
use crate::bindings::rw_matrix_multiply;
use crate::bindings::rp_skin_get_skin_to_bone_matrices as get_skin_to_bone_matrices_call;
orig! {
    /// `_rwD3D9VSGetInverseWorldMatrix(out)` (0x7647B0)
    fn vs_get_inverse_world_matrix(out: GPtr<u8>) = cdecl 0x7647B0 => crate::d3d9vsmat::vs_get_inverse_world_matrix;
    /// `_rpD3D9SkinPipelineCreate()` (0x7CB2B0)
    fn d3d9_skin_pipeline_create_call() -> GPtr<u8> = cdecl 0x7CB2B0 => rp_d3d9_skin_pipeline_create;
}


/// The skin of a geometry (NULL for none).
#[inline(always)]
pub(crate) fn skin_of(geo: RpGeometry) -> RpSkin {
    RpSkin::from(p8(skin_slot(geo.ptr()).read()))
}

/// The HAnim hierarchy an atomic is skinned by (0 for none).
#[inline(always)]
pub(crate) fn hierarchy_of(atomic: RpAtomic) -> u32 {
    Field::<u32>::at(plugin_data(atomic.ptr(), &SKIN_ATOMIC_OFFSET)).read()
}

/// A 16-byte aligned local RwMatrix.
#[repr(C, align(16))]
struct Mat([u32; 16]);

impl Mat {
    fn p(&mut self) -> GPtr<u8> {
        GPtr::from_raw(self.0.as_mut_ptr()).cast()
    }
}

/// Writes the 3x4 transpose of `a` (right/up/at/pos columns) as 12 dwords at `out`.
fn store_3x4(out: GPtr<u8>, a: GPtr<u8>) {
    for r in 0..3isize {
        for c in 0..4isize {
            wr::<u32>(out, (r * 4 + c) * 4, rd::<u32>(a, (c * 4 + r) * 4));
        }
    }
}

fn freelist() -> GPtr<u8> {
    p8(SKIN_FREELIST.get())
}

/// A geometry's skin pointer.
fn skin_slot(geom: GPtr<u8>) -> Field<u32> {
    Field::at(plugin_data(geom, &SKIN_GEOMETRY_OFFSET))
}

/// `RpSkinSetFreeListCreateParams(blockSize, numBlocksToPrealloc)` (0x7C67F0). EAX = blockSize.
#[hook(addr = 0x7C67F0, conv = cdecl, name = "RpSkinSetFreeListCreateParams", expect = "8B 44 24 04 8B 4C 24 08")]
pub fn rp_skin_set_free_list_create_params(block: u32, prealloc: u32) -> u32 {
    FL_BLOCK_SIZE.set(block);
    FL_PREALLOC.set(prealloc);
    block
}

/// `_rpD3D9SkinVertexShaderMatrixUpdate(out, atomic, skin)` (0x7C78A0): skipped when hierarchy, render
/// frame (`~(u16)G+8`) and atomic frame equal the cached ones (else cached). Per node, out (0x30 each,
/// the 3x4 transpose) = NOMATRICES: (skinToBone[i] * LTM(node frame)) * inverseWorld; LOCALSPACE:
/// skinToBone[i] * matrices[i]; else (skinToBone[i] * matrices[i]) * inverseWorld.
#[hook(addr = 0x7C78A0, conv = cdecl, name = "_rpD3D9SkinVertexShaderMatrixUpdate", expect = "8B 44 24 08 8B 0D A4 78 C9 00")]
pub fn rp_d3d9_skin_vertex_shader_matrix_update(out: GPtr<u8>, atomic: GPtr<u8>, skin: GPtr<u8>) {
    let atomic = RpAtomic::from(atomic);
    let h = RpHAnimHierarchy::from(p8(hierarchy_of(atomic)));
    if h.is_null() {
        return;
    }
    let frame = !(crate::common::rw_globals().render_frame().read() as u32);
    let atomic_frame = || atomic.object().object().parent().bits().read();
    if MATRIX_CACHE_HIERARCHY.get() == h.ptr().addr() as u32
        && MATRIX_CACHE_FRAME.get() == frame
        && MATRIX_CACHE_ATOMIC_FRAME.get() == atomic_frame()
    {
        return;
    }
    MATRIX_CACHE_HIERARCHY.set(h.ptr().addr() as u32);
    MATRIX_CACHE_FRAME.set(frame);
    MATRIX_CACHE_ATOMIC_FRAME.set(atomic_frame());
    let mut bone = GPtr::from_addr(get_skin_to_bone_matrices_call(skin) as usize);
    let flags = h.flags().read() as u32;
    let (mut a, mut l, mut inv) = (Mat([0; 16]), Mat([0; 16]), Mat([0; 16]));
    let mut o = out;
    if flags & 2 != 0 {
        let mut info = RpHAnimNodeInfo::from(p8(h.node_info().read()));
        vs_get_inverse_world_matrix(inv.p());
        let mut i = 0i32;
        while i < h.num_nodes().read() {
            let ltm = rw_frame_get_ltm(p8(info.frame().read()));
            rw_matrix_multiply(l.p(), bone, ltm);
            rw_matrix_multiply(a.p(), l.p(), inv.p());
            store_3x4(o, a.p());
            i += 1;
            info = info.offset(1);
            bone = bone.byte_add(0x40);
            o = o.byte_add(0x30);
        }
        return;
    }
    let mut mats = p8(h.matrix_array().read());
    if flags & 0x4000 != 0 {
        let mut i = 0i32;
        while i < h.num_nodes().read() {
            rw_matrix_multiply(a.p(), bone, mats);
            store_3x4(o, a.p());
            i += 1;
            bone = bone.byte_add(0x40);
            mats = mats.byte_add(0x40);
            o = o.byte_add(0x30);
        }
        return;
    }
    vs_get_inverse_world_matrix(inv.p());
    let mut i = 0i32;
    while i < h.num_nodes().read() {
        rw_matrix_multiply(l.p(), bone, mats);
        rw_matrix_multiply(a.p(), l.p(), inv.p());
        store_3x4(o, a.p());
        i += 1;
        bone = bone.byte_add(0x40);
        mats = mats.byte_add(0x40);
        o = o.byte_add(0x30);
    }
}

/// `RpSkinPluginAttach()` (0x7C6820): engine plugin (0, open 0x7C68E0, close 0x7C69A0), atomic plugin (4,
/// 0x7C6A80/0x7C6AA0/0x7C6AC0) + stream (0x7C72A0/0x7C7500/0x7C7510), always 0x7C6AE0, rights 0x7C6B70,
/// geometry plugin (4, 0x7C69F0/0x7C6A10/0x7C6A70) + stream (0x7C6D20/0x7C6C30/0x7C6BE0). No error checks;
/// returns 1.
#[hook(addr = 0x7C6820, conv = cdecl, name = "RpSkinPluginAttach", expect = "68 A0 69 7C 00")]
pub fn rp_skin_plugin_attach() -> u32 {
    let e = rw_engine_register_plugin(0, SKIN_ID, 0x7C68E0, 0x7C69A0);
    SKIN_ENGINE_OFFSET.set(e);
    let a = rp_atomic_register_plugin(4, SKIN_ID, 0x7C6A80, 0x7C6AA0, 0x7C6AC0);
    SKIN_ATOMIC_OFFSET.set(a);
    rp_atomic_register_plugin_stream(SKIN_ID, 0x7C72A0, 0x7C7500, 0x7C7510);
    rp_atomic_set_stream_always_callback(SKIN_ID, 0x7C6AE0);
    rp_atomic_set_stream_rights_callback(SKIN_ID, 0x7C6B70);
    let gm = rp_geometry_register_plugin(4, SKIN_ID, 0x7C69F0, 0x7C6A10, 0x7C6A70);
    SKIN_GEOMETRY_OFFSET.set(gm);
    rp_geometry_register_plugin_stream(SKIN_ID, 0x7C6D20, 0x7C6C30, 0x7C6BE0);
    1
}

/// `RpSkinAtomicSetHAnimHierarchy(atomic, hierarchy)` (0x7C7520). EAX = atomic.
#[hook(addr = 0x7C7520, conv = cdecl, name = "RpSkinAtomicSetHAnimHierarchy", expect = "8B 44 24 04 8B 15 A4 78 C9 00")]
pub fn rp_skin_atomic_set_hanim_hierarchy(atomic: GPtr<u8>, h: u32) -> GPtr<u8> {
    wr::<u32>(atomic, SKIN_ATOMIC_OFFSET.get() as isize, h);
    atomic
}

/// `RpSkinAtomicGetHAnimHierarchy(atomic)` (0x7C7540).
#[hook(addr = 0x7C7540, conv = cdecl, name = "RpSkinAtomicGetHAnimHierarchy", expect = "8B 44 24 04 8B 0D A4 78 C9 00")]
pub fn rp_skin_atomic_get_hanim_hierarchy(atomic: GPtr<u8>) -> u32 {
    rd::<u32>(atomic, SKIN_ATOMIC_OFFSET.get() as isize)
}

/// `RpSkinGeometryGetSkin(geometry)` (0x7C7550).
#[hook(addr = 0x7C7550, conv = cdecl, name = "RpSkinGeometryGetSkin", expect = "8B 44 24 04 8B 0D A8 78 C9 00")]
pub fn rp_skin_geometry_get_skin(geom: GPtr<u8>) -> u32 {
    rd::<u32>(geom, SKIN_GEOMETRY_OFFSET.get() as isize)
}

/// `RpSkinGeometrySetSkin(geometry, skin)` (0x7C7560): a different skin deinitialises the old one (if
/// any), is stored, and (non-NULL) initialised; `_rpSkinInitialize` failing returns NULL. Returns geometry.
#[hook(addr = 0x7C7560, conv = cdecl, name = "RpSkinGeometrySetSkin", expect = "A1 A8 78 C9 00")]
pub fn rp_skin_geometry_set_skin(geom: GPtr<u8>, skin: GPtr<u8>) -> GPtr<u8> {
    let old = skin_slot(geom).read();
    if skin.addr() as u32 == old {
        return geom;
    }
    if old != 0 {
        skin_deinitialize_call(geom);
    }
    skin_slot(geom).write(skin.addr() as u32);
    if !skin.is_null() && skin_initialize_call(geom).is_null() {
        return GPtr::NULL;
    }
    geom
}

/// `RpSkinCreate(numVertices, numBones, weights, indices, inverseMatrices)` (0x7C75B0): skin from the
/// freelist (no NULL check) zeroed, max weights = 1 + the leading non-zero weight dwords per vertex
/// (at most 4); the used-bone scan 0x7C70C0 into a 0x100-byte stack list; one zeroed heap block of
/// `numBones*64 + numVertices*20 + used + 15` bytes: used list, 16-aligned matrices, indices, weights;
/// matrices copied last-to-first, then indices and weights. Heap failure frees the skin, NULL.
#[hook(addr = 0x7C75B0, conv = cdecl, name = "RpSkinCreate", expect = "81 EC 04 01 00 00")]
pub fn rp_skin_create(nverts: u32, nbones: u32, weights: GPtr<u8>, indices: GPtr<u8>, inv: GPtr<u8>) -> GPtr<u8> {
    let mut used_count = 0u32;
    let mut used = [0u8; 0x100];
    let skin = rw_memory_alloc(freelist(), HINT);
    for k in 0..16 {
        wr::<u32>(skin, k * 4, 0);
    }
    let sk = RpSkin::from(skin);
    sk.max_num_weights_for_vertex().write(1);
    'verts: for v in 0..nverts {
        let mut k = sk.max_num_weights_for_vertex().read();
        if k >= 4 {
            continue;
        }
        while rd::<u32>(weights, ((k + v * 4) * 4) as isize) != 0 {
            let m = sk.max_num_weights_for_vertex().read().wrapping_add(1);
            sk.max_num_weights_for_vertex().write(m);
            if m == 4 {
                break 'verts;
            }
            k += 1;
            if k >= 4 {
                break;
            }
        }
    }
    let usedp: GPtr<u8> = GPtr::from_raw(used.as_mut_ptr());
    skin_find_used_bones(skin, indices, weights, usedp, GPtr::from_raw(&mut used_count), nverts);
    let ucount = used_count;
    let size = (nbones << 6).wrapping_add(nverts.wrapping_mul(20)).wrapping_add(ucount).wrapping_add(0xF);
    let data = rw_malloc(size, HINT);
    sk.unaligned().write(data.addr() as u32);
    if data.is_null() {
        rw_memory_free(freelist(), skin);
        return GPtr::NULL;
    }
    for k in 0..size as isize {
        wr::<u8>(data, k, 0);
    }
    let data = p8(sk.unaligned().read());
    sk.num_bones().write(nbones);
    sk.num_bone_ids().write(ucount);
    let mats = (data.addr() as u32).wrapping_add(ucount).wrapping_add(0xF) & !0xF;
    sk.skin_to_bone_matrices().write(mats);
    let idx = mats.wrapping_add(nbones << 6);
    sk.vertex_bone_indices().write(idx);
    sk.vertex_bone_weights().write(idx.wrapping_add(nverts.wrapping_mul(4)));
    sk.bone_ids().write(data);
    if ucount != 0 {
        copy_bytes(data, usedp, ucount);
    }
    if !inv.is_null() {
        let mut b = sk.num_bones().read();
        while b != 0 {
            let off = (b << 6).wrapping_sub(0x40);
            let dst = p8(sk.skin_to_bone_matrices().read().wrapping_add(off));
            copy_bytes(dst, inv.byte_add(off as i32 as isize), 0x40);
            b -= 1;
        }
    }
    if !indices.is_null() {
        copy_bytes(p8(sk.vertex_bone_indices().read()), indices, nverts.wrapping_mul(4));
    }
    if !weights.is_null() {
        copy_bytes(p8(sk.vertex_bone_weights().read()), weights, nverts.wrapping_mul(16));
    }
    skin
}

/// `RpSkinDestroy(skin)` (0x7C77A0): frees the data block (if any), the split data, the skin. Returns 0.
#[hook(addr = 0x7C77A0, conv = cdecl, name = "RpSkinDestroy", expect = "56 8B 74 24 08")]
pub fn rp_skin_destroy(skin: GPtr<u8>) -> u32 {
    let d = RpSkin::from(skin).unaligned().read();
    if d != 0 {
        rw_free(p8(d));
    }
    split_data_destroy_call(skin);
    rw_memory_free(freelist(), skin);
    0
}

/// `RpSkinGetNumBones(skin)` (0x7C77E0).
#[hook(addr = 0x7C77E0, conv = cdecl, name = "RpSkinGetNumBones", expect = "8B 44 24 04 8B 00")]
pub fn rp_skin_get_num_bones(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).num_bones().read()
}

/// `RpSkinGetVertexBoneWeights(skin)` (0x7C77F0).
#[hook(addr = 0x7C77F0, conv = cdecl, name = "RpSkinGetVertexBoneWeights", expect = "8B 44 24 04 8B 40 18")]
pub fn rp_skin_get_vertex_bone_weights(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).vertex_bone_weights().read()
}

/// `RpSkinGetVertexBoneIndices(skin)` (0x7C7800).
#[hook(addr = 0x7C7800, conv = cdecl, name = "RpSkinGetVertexBoneIndices", expect = "8B 44 24 04 8B 40 14")]
pub fn rp_skin_get_vertex_bone_indices(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).vertex_bone_indices().read()
}

/// `RpSkinGetSkinToBoneMatrices(skin)` (0x7C7810).
#[hook(addr = 0x7C7810, conv = cdecl, name = "RpSkinGetSkinToBoneMatrices", expect = "8B 44 24 04 8B 40 0C")]
pub fn rp_skin_get_skin_to_bone_matrices(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).skin_to_bone_matrices().read()
}

/// `RpSkinIsSplit(skin)` (0x7C7820): `numMeshes != 0`.
#[hook(addr = 0x7C7820, conv = cdecl, name = "RpSkinIsSplit", expect = "8B 4C 24 04 33 C0")]
pub fn rp_skin_is_split(skin: GPtr<u8>) -> u32 {
    (RpSkin::from(skin).num_meshes().read() != 0) as u32
}

/// `RpSkinAtomicSetType(atomic, type)` (0x7C7830): type 2 (MatFX) without plugin 0x120, or type 3 without
/// plugin 0x12E, falls back to 1; `_rpSkinAtomicSetPipeline(atomic, type)`.
#[hook(addr = 0x7C7830, conv = cdecl, name = "RpSkinAtomicSetType", expect = "56 8B 74 24 0C")]
pub fn rp_skin_atomic_set_type(atomic: GPtr<u8>, ty: u32) -> GPtr<u8> {
    let mut t = ty;
    let mut fallback = rw_engine_get_plugin_offset(0x120) == -1 && t == 2;
    if !fallback {
        fallback = rw_engine_get_plugin_offset(0x12E) == -1 && t == 3;
    }
    if fallback {
        t = 1;
    }
    atomic_set_pipeline_call(atomic, t)
}

/// `RpSkinAtomicGetType(atomic)` (0x7C7880): the pipeline's plugin data when its pluginId is the skin's.
#[hook(addr = 0x7C7880, conv = cdecl, name = "RpSkinAtomicGetType", expect = "8B 44 24 04 8B 40 6C")]
pub fn rp_skin_atomic_get_type(atomic: GPtr<u8>) -> u32 {
    let p = RxPipeline::from(p8(RpAtomic::from(atomic).pipeline().bits().read()));
    if p.plugin_id().read() == SKIN_ID {
        p.plugin_data().read()
    } else {
        0
    }
}

/// `_rpSkinPipelinesDestroy()` (0x7C86F0): every non-NULL slot of 0xC978C4..0xC978D4 destroyed and
/// cleared. Returns 1.
#[hook(addr = 0x7C86F0, conv = cdecl, name = "_rpSkinPipelinesDestroy", expect = "56 BE C4 78 C9 00")]
pub fn rp_skin_pipelines_destroy() -> u32 {
    for i in 0..4 {
        let slot = element::<Field<u32>>(SKIN_PIPELINES.ptr().cast(), i);
        let p = slot.read();
        if p != 0 {
            rx_pipeline_destroy(p8(p));
            slot.write(0);
        }
    }
    1
}

/// `_rpSkinInitialize(geometry)` (0x7C8740): per vertex whose first weight is below 1.0 (signed integer
/// compare of the bits), a bubble pass sorting the 4 weights descending (signed integer compares; the
/// moved-down weight goes through `fld`/`fstp`, the moved-up one is copied raw) with the bone indices; a
/// swap of the last pair restarts the pass. Then `qsort(usedList, usedCount, 1, 0x7C8720)` when the list
/// exists. Returns geometry. Original bug kept: a geometry without skin dereferences NULL+8.
#[hook(addr = 0x7C8740, conv = cdecl, name = "_rpSkinInitialize", expect = "A1 A8 78 C9 00")]
pub fn rp_skin_initialize(geom: GPtr<u8>) -> GPtr<u8> {
    let geo = RpGeometry::from(geom);
    let skin = skin_of(geo);
    if !skin.is_null() && geo.num_vertices().read() > 0 {
        let mut w = p8(skin.vertex_bone_weights().read());
        let mut ix = p8(skin.vertex_bone_indices().read());
        let mut v = 0i32;
        loop {
            if Field::<i32>::at(w).read() < 0x3F80_0000 {
                loop {
                    let mut swapped = false;
                    let mut last = false;
                    for k in 0..3isize {
                        if rd::<i32>(w, k * 4) < rd::<i32>(w, k * 4 + 4) {
                            let (a, b) = (rd::<u8>(ix, k), rd::<u8>(ix, k + 1));
                            wr::<u8>(ix, k, b);
                            wr::<u8>(ix, k + 1, a);
                            let lo = f32_of(x(rd::<f32>(w, k * 4)));
                            let hi = rd::<u32>(w, k * 4 + 4);
                            wr::<f32>(w, k * 4 + 4, lo);
                            wr::<u32>(w, k * 4, hi);
                            swapped = true;
                            last = k == 2;
                        }
                    }
                    if !(last || swapped) {
                        break;
                    }
                }
            }
            w = w.byte_add(0x10);
            ix = ix.byte_add(4);
            v += 1;
            if v >= geo.num_vertices().read() {
                break;
            }
        }
    }
    let list = skin.bone_ids().read();
    if !list.is_null() {
        qsort(list, skin.num_bone_ids().read(), 1, 0x7C8720);
    }
    geom
}

/// `_rpSkinDeinitialize(geometry)` (0x7C8820): returns geometry.
#[hook(addr = 0x7C8820, conv = cdecl, name = "_rpSkinDeinitialize", expect = "8B 44 24 04 C3")]
pub fn rp_skin_deinitialize(geom: GPtr<u8>) -> GPtr<u8> {
    geom
}

/// `_rpSkinPipelinesCreate(flags)` (0x7C8980): bit 0 creates the D3D9 skin pipeline into slot 0 (stored
/// even when NULL). Returns 0 when it failed, else 1.
#[hook(addr = 0x7C8980, conv = cdecl, name = "_rpSkinPipelinesCreate", expect = "8A 44 24 04 56")]
pub fn rp_skin_pipelines_create(flags: u32) -> u32 {
    let mut ok = 1;
    if flags & 1 != 0 {
        let p = d3d9_skin_pipeline_create_call();
        if p.is_null() {
            ok = 0;
        }
        element::<Field<u32>>(SKIN_PIPELINES.ptr().cast(), 0).write(p.addr() as u32);
    }
    ok
}

/// `_rpSkinAtomicSetPipeline(atomic, type)` (0x7C89B0): atomic->pipeline = slot 0 (type ignored). EAX =
/// atomic.
#[hook(addr = 0x7C89B0, conv = cdecl, name = "_rpSkinAtomicSetPipeline", expect = "8B 44 24 04 8B 0D C4 78 C9 00")]
pub fn rp_skin_atomic_set_pipeline(atomic: GPtr<u8>, _ty: u32) -> GPtr<u8> {
    RpAtomic::from(atomic).pipeline().bits().write(element::<Field<u32>>(SKIN_PIPELINES.ptr().cast(), 0).read());
    atomic
}

/// `_rpSkinGetMeshBoneRemapIndices(skin)` (0x7C8A40).
#[hook(addr = 0x7C8A40, conv = cdecl, name = "_rpSkinGetMeshBoneRemapIndices", expect = "8B 44 24 04 8B 40 30")]
pub fn rp_skin_get_mesh_bone_remap_indices(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).matrix_remap_indices().bits().read()
}

/// `_rpSkinGetMeshBoneRLECount(skin)` (0x7C8A50).
#[hook(addr = 0x7C8A50, conv = cdecl, name = "_rpSkinGetMeshBoneRLECount", expect = "8B 44 24 04 8B 40 34")]
pub fn rp_skin_get_mesh_bone_rle_count(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).mesh_bone_rle_count().read()
}

/// `_rpSkinGetMeshBoneRLE(skin)` (0x7C8A60).
#[hook(addr = 0x7C8A60, conv = cdecl, name = "_rpSkinGetMeshBoneRLE", expect = "8B 44 24 04 8B 40 38")]
pub fn rp_skin_get_mesh_bone_rle(skin: GPtr<u8>) -> u32 {
    RpSkin::from(skin).mesh_bone_rle().read()
}

/// Clears the 6 split fields after freeing the split block.
pub(crate) fn split_clear(skin: GPtr<u8>) {
    let skin = RpSkin::from(skin);
    let b = skin.matrix_remap_indices().bits().read();
    if b != 0 {
        rw_free(p8(b));
    }
    skin.bone_limit().write(0);
    skin.num_meshes().write(0);
    skin.num_rle().write(0);
    skin.matrix_remap_indices().bits().write(0);
    skin.mesh_bone_rle_count().write(0);
    skin.mesh_bone_rle().write(0);
}

/// `_rpSkinSplitDataCreate(skin, boneLimit, numBones, numMeshes, numRLE)` (0x7C8A70): old split data
/// freed and cleared; one zeroed block of `numBones + 2 * (numMeshes + numRLE)` bytes: remap indices,
/// RLE counts (+numBones), RLE (+2 * numMeshes). Returns skin, or NULL (fields left cleared).
#[hook(addr = 0x7C8A70, conv = cdecl, name = "_rpSkinSplitDataCreate", expect = "53 55 56 8B 74 24 10")]
pub fn rp_skin_split_data_create(skin: GPtr<u8>, bone_limit: u32, nbones: u32, nmeshes: u32, nrle: u32) -> GPtr<u8> {
    split_clear(skin);
    let size = nbones.wrapping_add(nmeshes.wrapping_add(nrle).wrapping_mul(2));
    let sk = RpSkin::from(skin);
    let p = rw_malloc(size, HINT);
    sk.matrix_remap_indices().write(p);
    if p.is_null() {
        return GPtr::NULL;
    }
    for k in 0..size as isize {
        wr::<u8>(p, k, 0);
    }
    let blk = sk.matrix_remap_indices().bits().read();
    sk.bone_limit().write(bone_limit);
    sk.num_rle().write(nrle);
    sk.num_meshes().write(nmeshes);
    let rlec = nbones.wrapping_add(blk);
    sk.mesh_bone_rle_count().write(rlec);
    sk.mesh_bone_rle().write(rlec.wrapping_add(nmeshes.wrapping_mul(2)));
    skin
}

/// `_rpSkinSplitDataDestroy(skin)` (0x7C8B10): frees the split block, clears the fields. Returns 1.
#[hook(addr = 0x7C8B10, conv = cdecl, name = "_rpSkinSplitDataDestroy", expect = "56 8B 74 24 08")]
pub fn rp_skin_split_data_destroy(skin: GPtr<u8>) -> u32 {
    split_clear(skin);
    1
}

/// `_rpD3D9SkinPipelineInit(node)` (0x7CB240): the node's private data gets the instance (0x756DF0) and
/// lighting (0x757400) callbacks, and with vertex shaders the VS callbacks (0x7CB190, 0x761170, 0x761010,
/// 0x761030, 0x761000), else zeros. Returns 1.
#[hook(addr = 0x7CB240, conv = cdecl, name = "_rpD3D9SkinPipelineInit", expect = "8B 44 24 04 33 C9")]
pub fn rp_d3d9_skin_pipeline_init(node: GPtr<u8>) -> u32 {
    let d = RxD3D9SkinInstanceNodeData::from(RxPipelineNode::from(node).private_data().read());
    d.render_callback().write(0x756DF0);
    d.lighting_callback().write(0x757400);
    let vs = D3D9_SKIN_VS.get() != 0;
    let cbs: [u32; 5] = if vs { [0x7CB190, 0x761170, 0x761010, 0x761030, 0x761000] } else { [0; 5] };
    let vsc = d.vertex_shader_callbacks();
    for (f, v) in [vsc.begin_callback(), vsc.lighting_callback(), vsc.get_material_shader_callback(), vsc.mesh_render_callback(), vsc.end_callback()].into_iter().zip(cbs) {
        f.write(v);
    }
    1
}

/// `RxNodeDefinitionGetD3D9SkinAtomicAllInOne()` (0x7CB2A0).
#[hook(addr = 0x7CB2A0, conv = cdecl, name = "RxNodeDefinitionGetD3D9SkinAtomicAllInOne", expect = "B8 08 ED 8D 00")]
pub fn rx_node_definition_get_d3d9_skin_atomic_all_in_one() -> u32 {
    D3D9_SKIN_NODE_DEF
}

/// `_rpD3D9SkinPipelineCreate()` (0x7CB2B0): skin caps from `RwD3D9GetCaps` (hardware T&L bit of byte
/// +0x1E; VS version (+0xC4) and PS version (+0xCC) low words >= 0x101 enable vertex shaders, max bones =
/// (MaxVertexShaderConst (+0xC8) - 12) / 3), then a pipeline (pluginId 0x116, data 1) with the all-in-one
/// node; a lock failure destroys it (NULL).
#[hook(addr = 0x7CB2B0, conv = cdecl, name = "_rpD3D9SkinPipelineCreate", expect = "E8 6B FA 02 00")]
pub fn rp_d3d9_skin_pipeline_create() -> GPtr<u8> {
    let caps = D3dCaps9::from(GPtr::<u8>::from_addr(rw_d3d9_get_caps() as usize));
    let hw = u32::from(Field::<u8>::at(caps.dev_caps().ptr().byte_add(2)).read() & 1);
    D3D9_SKIN_HWTL.set(hw);
    if hw != 0 && caps.vertex_shader_version().read() & 0xFFFF >= 0x101 && caps.pixel_shader_version().read() & 0xFFFF >= 0x101 {
        D3D9_SKIN_VS.set(1);
        let m = caps.max_vertex_shader_const().read();
        D3D9_SKIN_MAX_VS_CONST.set(m);
        D3D9_SKIN_MAX_BONES.set(m.wrapping_sub(0xC) / 3);
    } else {
        D3D9_SKIN_VS.set(0);
        D3D9_SKIN_MAX_BONES.set(0);
        D3D9_SKIN_MAX_VS_CONST.set(0);
    }
    let p = rx_pipeline_create();
    if p.is_null() {
        return GPtr::NULL;
    }
    RxPipeline::from(p).plugin_id().write(SKIN_ID);
    RxPipeline::from(p).plugin_data().write(1);
    let l = rx_pipeline_lock(p);
    if l.is_null() {
        rx_pipeline_destroy(p);
        return GPtr::NULL;
    }
    let f = rx_locked_pipe_add_fragment(l, 0, p8(D3D9_SKIN_NODE_DEF), 0);
    rx_locked_pipe_unlock(f);
    p
}

use crate::bindings::free_list_create_prealloc as freelist_create_prealloc;
use crate::bindings::free_list_destroy as freelist_destroy;
orig! {
    /// `_rpSkinPipelinesCreate(flags)` (0x7C8980)
    fn skin_pipelines_create_call(flags: u32) -> u32 = cdecl 0x7C8980 => rp_skin_pipelines_create;
    /// `_rpSkinPipelinesDestroy()` (0x7C86F0)
    fn skin_pipelines_destroy_call() -> u32 = cdecl 0x7C86F0 => rp_skin_pipelines_destroy;
}

/// `cb_SKINPLUGIN_RwEngine_Open(instance, offset, size)` (0x7C68E0). On the first instance: the
/// pipeline flags (1; 3 when the MatFX engine plugin 0x120 is attached; | 4 with plugin 0x12E),
/// `_rpSkinPipelinesCreate(flags)` (result ignored), the matrix freelist (0x40-byte entries,
/// `[0x8DECE0]` per block, `[0x8DECE4]` preallocated, space 0xC97078, hint 0x40116) -> 0xC978B8, a
/// zeroed 0x400F-byte block (`rwmalloc`, not NULL-checked) -> 0xC978B0 and its 16-aligned address
/// -> 0xC978AC. Counts the instance and returns it.
#[hook(addr = 0x7C68E0, conv = cdecl, name = "cb_SKINPLUGIN_RwEngine_Open", expect = "A1 C0 78 C9 00 85 C0",
       route = "L2", hazards = "heap-writes")]
pub fn skin_engine_open(instance: u32, _offset: u32, _size: u32) -> u32 {
    if SKIN_OPEN_COUNT.get() == 0 {
        let mut flags = 1u32;
        if rw_engine_get_plugin_offset(0x120) != -1 {
            flags = 3;
        }
        if rw_engine_get_plugin_offset(0x12E) != -1 {
            flags |= 4;
        }
        skin_pipelines_create_call(flags);
        let fl = freelist_create_prealloc(
            0x40,
            FL_BLOCK_SIZE.get(),
            4,
            FL_PREALLOC.get(),
            SKIN_FREELIST_SPACE.ptr().cast(),
            0x40116,
        );
        SKIN_FREELIST.set(fl.addr() as u32);
        let buf = rw_malloc(0x400F, 0x40116);
        MATRIX_BUFFER_BLOCK.set(buf.addr() as u32);
        for k in 0..0x400F {
            buf.byte_add(k).write(0u8);
        }
        let b = MATRIX_BUFFER_BLOCK.get();
        MATRIX_BUFFER.set(b.wrapping_add(0xF) & !0xF);
    }
    SKIN_OPEN_COUNT.set(SKIN_OPEN_COUNT.get().wrapping_add(1));
    instance
}

/// `cb_SKINPLUGIN_RwEngine_Close(instance, offset, size)` (0x7C69A0): on the last instance the
/// pipelines, the matrix freelist (0xC978B8 = NULL) and the 0x400F-byte block (0xC978B0 = NULL) are
/// released. Returns the instance.
#[hook(addr = 0x7C69A0, conv = cdecl, name = "cb_SKINPLUGIN_RwEngine_Close", expect = "A1 C0 78 C9 00 48 A3",
       route = "L2", hazards = "heap-writes")]
pub fn skin_engine_close(instance: u32, _offset: u32, _size: u32) -> u32 {
    let n = SKIN_OPEN_COUNT.get().wrapping_sub(1);
    SKIN_OPEN_COUNT.set(n);
    if n == 0 {
        skin_pipelines_destroy_call();
        freelist_destroy(p8(SKIN_FREELIST.get()));
        let b = MATRIX_BUFFER_BLOCK.get();
        SKIN_FREELIST.set(0);
        rw_free(p8(b));
        MATRIX_BUFFER_BLOCK.set(0);
    }
    instance
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_SKIN_ENGINE_OPEN,
    HOOK_SKIN_ENGINE_CLOSE,
    HOOK_RP_SKIN_SET_FREE_LIST_CREATE_PARAMS,
    HOOK_RP_SKIN_PLUGIN_ATTACH,
    HOOK_RP_SKIN_ATOMIC_SET_HANIM_HIERARCHY,
    HOOK_RP_SKIN_ATOMIC_GET_HANIM_HIERARCHY,
    HOOK_RP_SKIN_GEOMETRY_GET_SKIN,
    HOOK_RP_SKIN_GEOMETRY_SET_SKIN,
    HOOK_RP_SKIN_CREATE,
    HOOK_RP_SKIN_DESTROY,
    HOOK_RP_SKIN_GET_NUM_BONES,
    HOOK_RP_SKIN_GET_VERTEX_BONE_WEIGHTS,
    HOOK_RP_SKIN_GET_VERTEX_BONE_INDICES,
    HOOK_RP_SKIN_GET_SKIN_TO_BONE_MATRICES,
    HOOK_RP_SKIN_IS_SPLIT,
    HOOK_RP_SKIN_ATOMIC_SET_TYPE,
    HOOK_RP_SKIN_ATOMIC_GET_TYPE,
    HOOK_RP_D3D9_SKIN_VERTEX_SHADER_MATRIX_UPDATE,
    HOOK_RP_SKIN_PIPELINES_DESTROY,
    HOOK_RP_SKIN_INITIALIZE,
    HOOK_RP_SKIN_DEINITIALIZE,
    HOOK_RP_SKIN_PIPELINES_CREATE,
    HOOK_RP_SKIN_ATOMIC_SET_PIPELINE,
    HOOK_RP_SKIN_GET_MESH_BONE_REMAP_INDICES,
    HOOK_RP_SKIN_GET_MESH_BONE_RLE_COUNT,
    HOOK_RP_SKIN_GET_MESH_BONE_RLE,
    HOOK_RP_SKIN_SPLIT_DATA_CREATE,
    HOOK_RP_SKIN_SPLIT_DATA_DESTROY,
    HOOK_RP_D3D9_SKIN_PIPELINE_INIT,
    HOOK_RX_NODE_DEFINITION_GET_D3D9_SKIN_ATOMIC_ALL_IN_ONE,
    HOOK_RP_D3D9_SKIN_PIPELINE_CREATE,
];

/// Globals owned by this module (skin state is accessed raw; other modules read the plugin offsets).
pub const GLOBALS: &[GlobalDesc] = SKIN_GLOBALS;
