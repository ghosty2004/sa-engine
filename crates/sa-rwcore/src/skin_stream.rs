//! RpSkin geometry stream read and its helpers (STD-6, batch `std6-rw-1`). Ported from the 1.0 US
//! bytes (0x7C6D20, 0x7C70C0, 0x7C7190, 0x7C8BE0). `RpSkin` layout as in `skin.rs`.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::{hook, orig};
use crate::skin::SKIN_GEOMETRY_OFFSET;
use crate::skin::SKIN_FREELIST;
use crate::skin::{skin_of, split_clear};

use crate::common::{low_byte, p8, rd, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free, wr};

use crate::bindings::read_int32;
use crate::bindings::read_real;
use crate::bindings::skin_deinitialize;
use crate::bindings::atomic_set_pipeline;
use crate::bindings::bones_used_call;
use crate::bindings::engine_get_plugin_offset;
use crate::bindings::skin_initialize;
use crate::bindings::rw_stream_skip as stream_skip;
use crate::bindings::stream_read;
use crate::bindings::{rw_stream_write_int32, stream_write_chunk_header};
use sa_core::bindings::rw_stream_write;
use crate::stream::rw_stream_write_real;
use crate::views::RpSkin;
use sa_core::views::RpGeometry;
use sa_core::views::RpAtomic;
orig! {
    /// `_rpSkinGeometryNativeRead(stream, geometry)` (0x7C88B0)
    fn geometry_native_read(s: GPtr<u8>, geom: GPtr<u8>) -> GPtr<u8> = cdecl 0x7C88B0 => unported;
    /// `_rpSkinCreateData(skin, numBones, numUsed, numVertices, list, weights, indices, matrices)` (0x7C7190)
    fn create_data_call(skin: GPtr<u8>, nb: u32, nu: u32, nv: u32, list: GPtr<u8>, w: GPtr<u8>, idx: GPtr<u8>, m: GPtr<u8>) -> u32 = cdecl 0x7C7190 => rp_skin_create_data;
    /// `_rpSkinSplitDataStreamRead(stream, skin)` (0x7C8BE0)
    fn split_read_call(s: GPtr<u8>, skin: GPtr<u8>) -> GPtr<u8> = cdecl 0x7C8BE0 => rp_skin_split_data_stream_read;
}

const HINT: u32 = 0x30116;

use sa_core::field::addr32 as a32;

/// `_rpSkinGetBonesUsed(skin, indices, weights, list, count, numVertices)` (0x7C70C0): `*count = 0`;
/// for every vertex and each of its `skin->maxWeights` (+0x10) weights that is non-zero (as a dword),
/// the vertex's bone index byte (`indices[v] >> 8 * j`) is appended to `list` unless already there.
#[hook(addr = 0x7C70C0, conv = cdecl, name = "FUN_007c70c0", expect = "51 8B 44 24 1C 55",
       route = "L2", hazards = "none")]
pub fn rp_skin_get_bones_used(skin: GPtr<u8>, indices: GPtr<u8>, weights: GPtr<u8>, list: GPtr<u8>, count: GPtr<u32>, nv: u32) {
    let rp_skin = RpSkin::from(skin);
    count.write(0);
    for v in 0..nv {
        let mut j = 0u32;
        while j < rp_skin.max_num_weights_for_vertex().read() {
            if rd::<u32>(weights, (v * 16 + j * 4) as isize) != 0 {
                let idx = (rd::<u32>(indices, (v * 4) as isize) >> (j * 8)) as u8;
                let n = count.read();
                if !(0..n).any(|k| rd::<u8>(list, k as isize) == idx) {
                    wr::<u8>(list, n as isize, idx);
                    count.write(n + 1);
                }
            }
            j += 1;
        }
    }
}

/// `_rpSkinCreateData(skin, numBones, numUsed, numVertices, list, weights, indices, matrices)`
/// (0x7C7190): one zeroed `RwMalloc` block (hint 0x30116) of `numBones * 64 + numVertices * 20 +
/// numUsed + 15` bytes at +0x3C (NULL returns 0): +8 the used-bone list (numUsed bytes), +0xC the
/// inverse matrices (16-aligned after the list), +0x14 the vertex bone indices (after the matrices),
/// +0x18 the weights; +0 numBones, +4 numUsed; the non-NULL sources are copied in. Returns 1.
#[hook(addr = 0x7C7190, conv = cdecl, name = "FUN_007c7190", expect = "8B 44 24 10 53 8B 5C 24 10",
       route = "L2", hazards = "heap-writes")]
#[allow(clippy::too_many_arguments)]
pub fn rp_skin_create_data(skin: GPtr<u8>, nb: u32, nu: u32, nv: u32, list: GPtr<u8>, w: GPtr<u8>, idx: GPtr<u8>, m: GPtr<u8>) -> u32 {
    let rp_skin = RpSkin::from(skin);
    let size = (nb << 6).wrapping_add(nv.wrapping_mul(20)).wrapping_add(nu).wrapping_add(0xF);
    let data = rw_malloc(size, HINT);
    rp_skin.unaligned().write(a32(data));
    if data.is_null() {
        return 0;
    }
    for k in 0..size {
        wr::<u8>(data, k as isize, 0);
    }
    rp_skin.num_bones().write(nb);
    rp_skin.num_bone_ids().write(nu);
    let mats = a32(data).wrapping_add(nu).wrapping_add(0xF) & !0xF;
    rp_skin.skin_to_bone_matrices().write(mats);
    let inds = mats.wrapping_add(nb << 6);
    rp_skin.vertex_bone_indices().write(inds);
    rp_skin.vertex_bone_weights().write(inds.wrapping_add(nv * 4));
    rp_skin.bone_ids().bits().write(a32(data));
    let copy = |dst: u32, src: GPtr<u8>, n: u32| {
        for k in 0..n {
            wr::<u8>(p8(dst), k as isize, rd::<u8>(src, k as isize));
        }
    };
    if !list.is_null() && nu != 0 {
        copy(a32(data), list, nu);
    }
    if !m.is_null() {
        for i in (0..nb).rev() {
            copy(mats + i * 64, m.byte_add((i * 64) as isize), 64);
        }
    }
    if !idx.is_null() {
        copy(inds, idx, nv * 4);
    }
    if !w.is_null() {
        copy(rp_skin.vertex_bone_weights().read(), w, nv * 16);
    }
    1
}

/// `_rpSkinSplitDataStreamRead(stream, skin)` (0x7C8BE0): boneLimit, numMeshes, numRLE (int32 each, a
/// failure returns NULL); numMeshes <= 0 returns the stream. Otherwise the old split block is freed, the
/// split fields cleared, a zeroed block of `numBones + 2 * (numMeshes + numRLE)` bytes allocated (NULL
/// returns NULL) and laid out as in `_rpSkinSplitDataCreate`, then read in one `RwStreamRead`; a read of
/// 0 bytes frees `skin + 0x24` (the original's pointer, not the block) and returns NULL.
#[hook(addr = 0x7C8BE0, conv = cdecl, name = "FUN_007c8be0", expect = "8B 44 24 08 83 EC 18",
       route = "L2", hazards = "heap-writes")]
pub fn rp_skin_split_data_stream_read(s: GPtr<u8>, skin: GPtr<u8>) -> GPtr<u8> {
    let rp_skin = RpSkin::from(skin);
    let mut v = [0i32; 3];
    for (i, slot) in v.iter_mut().enumerate() {
        let _ = i;
        if read_int32(s, GPtr::from_raw(slot as *mut i32).cast(), 4).is_null() {
            return GPtr::NULL;
        }
    }
    let [bone_limit, nmeshes, nrle] = v;
    if nmeshes <= 0 {
        return s;
    }
    let nbones = rp_skin.num_bones().read();
    split_clear(skin);
    let size = nbones.wrapping_add((nmeshes as u32).wrapping_add(nrle as u32).wrapping_mul(2));
    let blk = rw_malloc(size, HINT);
    rp_skin.matrix_remap_indices().write(blk);
    if blk.is_null() {
        return GPtr::NULL;
    }
    for k in 0..size {
        wr::<u8>(blk, k as isize, 0);
    }
    rp_skin.bone_limit().write(bone_limit as u32);
    rp_skin.num_meshes().write(nmeshes as u32);
    let rlec = a32(blk).wrapping_add(nbones);
    rp_skin.mesh_bone_rle_count().write(rlec);
    rp_skin.num_rle().write(nrle as u32);
    rp_skin.mesh_bone_rle().write(rlec.wrapping_add(nmeshes as u32 * 2));
    let n = nbones.wrapping_add((nrle as u32).wrapping_add(nmeshes as u32).wrapping_mul(2));
    if stream_read(s, blk, n) == 0 {
        rw_free(rp_skin.bone_limit().ptr());
        return GPtr::NULL;
    }
    s
}

/// `cb_SKINPLUGIN_RpGeometry_StreamRead(stream, length, geometry, offset, size)` (0x7C6D20): a native
/// geometry (flag 0x1000000) goes to `_rpSkinGeometryNativeRead`. Otherwise the header dword: numBones
/// (byte 0), numUsed (byte 1), maxWeights (byte 2). A skin comes from the freelist (16 words zeroed);
/// maxWeights 0 (old format): the data block sized with numUsed = numBones; else the used-bone list is
/// read (numUsed bytes, a short read returns NULL). Then the vertex bone indices (int32) and weights
/// (real). New format: maxWeights stored, the inverse matrices read in one block, then the split data.
/// Old format: per bone a 4-byte skip and a 64-byte matrix, maxWeights derived from the weights (1 + the
/// leading non-zero weights after the current count, up to 4), the used-bone list recomputed. The skin
/// replaces the geometry's (`_rpSkinDeinitialize` on an old one, `_rpSkinInitialize` after). Failures
/// return NULL (a failed data allocation returns the skin to the freelist).
#[hook(addr = 0x7C6D20, conv = cdecl, name = "cb_SKINPLUGIN_RpGeometry_StreamRead", expect = "81 EC 14 02 00 00",
       route = "L2", hazards = "heap-writes,uninit-locals", recs = "new-game",
       note = "the original copies an uninitialised stack bone list into the new data block before overwriting it; here zeros")]
pub fn skin_geometry_stream_read(s: GPtr<u8>, _len: i32, geom: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(geom);
    if rp_geometry.flags().read() & 0x100_0000 != 0 {
        if geometry_native_read(s, geom).is_null() {
            return GPtr::NULL;
        }
        return s;
    }
    let mut header = 0u32;
    if read_int32(s, GPtr::from_raw(&mut header as *mut u32).cast(), 4).is_null() {
        return GPtr::NULL;
    }
    let nbones = header & 0xFF;
    let nused_hdr = (header >> 8) & 0xFF;
    let max_weights = (header >> 16) & 0xFF;
    let nv = rp_geometry.num_vertices().read() as u32;
    let fl = p8(SKIN_FREELIST.get());
    let skin = rw_memory_alloc(fl, HINT);
    for k in 0..16 {
        wr::<u32>(skin, k * 4, 0);
    }
    let mut list = [0u8; 0x100];
    let lp = GPtr::from_raw(list.as_mut_ptr());
    let mut nused: u32 = if max_weights == 0 { nbones } else { nused_hdr };
    if nused == 0 {
        bones_used_call(skin, GPtr::NULL, GPtr::NULL, lp, GPtr::from_raw(&mut nused as *mut u32), nv);
    }
    if create_data_call(skin, nbones, nused, nv, lp, GPtr::NULL, GPtr::NULL, GPtr::NULL) == 0 {
        rw_memory_free(fl, skin);
        return GPtr::NULL;
    }
    if skin.is_null() {
        return GPtr::NULL;
    }
    let sk = RpSkin::from(skin);
    if max_weights != 0 && stream_read(s, p8(sk.bone_ids().bits().read()), nused_hdr) != nused_hdr {
        return GPtr::NULL;
    }
    if read_int32(s, p8(sk.vertex_bone_indices().read()), nv * 4).is_null() {
        return GPtr::NULL;
    }
    let weights = p8(sk.vertex_bone_weights().read());
    if read_real(s, weights, nv * 16).is_null() {
        return GPtr::NULL;
    }
    if max_weights != 0 {
        sk.max_num_weights_for_vertex().write(max_weights);
        if read_real(s, p8(sk.skin_to_bone_matrices().read()), sk.num_bones().read() << 6).is_null() {
            return GPtr::NULL;
        }
        if split_read_call(s, skin).is_null() {
            return GPtr::NULL;
        }
    } else {
        let mut i = 0u32;
        while i < sk.num_bones().read() {
            if stream_skip(s, 4).is_null() {
                return GPtr::NULL;
            }
            if read_real(s, p8(sk.skin_to_bone_matrices().read() + i * 64), 0x40).is_null() {
                return GPtr::NULL;
            }
            i += 1;
        }
        sk.max_num_weights_for_vertex().write(1);
        'all: for v in 0..nv {
            let mut j = sk.max_num_weights_for_vertex().read();
            while j < 4 {
                if rd::<u32>(weights, ((j + v * 4) * 4) as isize) == 0 {
                    break;
                }
                let m = sk.max_num_weights_for_vertex().read() + 1;
                sk.max_num_weights_for_vertex().write(m);
                if m == 4 {
                    break 'all;
                }
                j += 1;
            }
        }
        bones_used_call(
            skin,
            p8(sk.vertex_bone_indices().read()),
            weights,
            p8(sk.bone_ids().bits().read()),
            skin.byte_add(4).cast(),
            nv,
        );
    }
    let off = SKIN_GEOMETRY_OFFSET.get() as isize;
    let cur = rd::<u32>(geom, off);
    if cur == a32(skin) {
        return s;
    }
    if cur != 0 {
        skin_deinitialize(geom);
    }
    wr::<u32>(geom, SKIN_GEOMETRY_OFFSET.get() as isize, a32(skin));
    skin_initialize(geom);
    s
}

/// The `qsort` comparator of `_rpSkinInitialize`'s used-bone list (0x7C8720): `*a - *b` on bytes.
#[hook(addr = 0x7C8720, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 4C 24 04 33 C0 33 D2",
       route = "L1-pure", hazards = "none")]
pub fn skin_bone_compare(a: GPtr<u8>, b: GPtr<u8>) -> i32 {
    a.read() as i32 - b.read() as i32
}

/// `_rpSkinAtomicAlwaysCB(atomic, offset, size, extraData)` (0x7C6B70, the atomic's rights callback):
/// for an atomic whose geometry has a skin, the pipeline type `extraData` falls back to 1 when it asks
/// for MatFX (2) without the MatFX plugin (0x120) or for toon (3) without that plugin (0x12E), then
/// `_rpSkinAtomicSetPipeline(atomic, type)`. Returns 1.
#[hook(addr = 0x7C6B70, conv = cdecl, name = "FUN_007c6b70", expect = "57 8B 7C 24 08 8B 47 18",
       route = "L2", hazards = "none", recs = "new-game")]
pub fn skin_atomic_always_cb(atomic: GPtr<u8>, _offset: i32, _size: i32, extra: u32) -> u32 {
    let rp_atomic = RpAtomic::from(atomic);
    let geom = rp_atomic.geometry().bits().read();
    if geom != 0 && !skin_of(RpGeometry::from(p8(geom))).is_null() {
        let mut ty = extra;
        if (engine_get_plugin_offset(0x120) == -1 && ty == 2) || (engine_get_plugin_offset(0x12E) == -1 && ty == 3) {
            ty = 1;
        }
        atomic_set_pipeline(atomic, ty);
    }
    1
}

/// `_rpSkinSplitDataStreamWrite(stream, skin)` (0x7C8B50): the bone limit, mesh and RLE counts (+0x24, +0x28,
/// +0x2C), then with meshes the remap data (+0x30: one byte per bone, two per mesh and RLE entry). The stream,
/// or null on a failed write.
#[hook(addr = 0x7C8B50, conv = cdecl, name = "FUN_007c8b50", expect = "8B 44 24 08 53 55 56 57 8B 7C 24 14 8D 70 24",
       unverified = "frontier2-rw2", route = "L2", hazards = "none", note = "writes a stream")]
pub fn rp_skin_split_data_stream_write(s: GPtr<u8>, skin: GPtr<u8>) -> GPtr<u8> {
    let rp_skin = RpSkin::from(skin);
    for o in [0x24, 0x28, 0x2C] {
        if rw_stream_write_int32(s, skin.byte_add(o), 4).is_null() {
            return GPtr::NULL;
        }
    }
    if rp_skin.num_meshes().read() != 0 {
        let len = rp_skin.num_bones().read().wrapping_add(rp_skin.num_meshes().read().wrapping_add(rp_skin.num_rle().read()).wrapping_mul(2));
        if rw_stream_write(s, p8(rp_skin.matrix_remap_indices().bits().read()), len).is_null() {
            return GPtr::NULL;
        }
    }
    s
}

/// `_rpSkinGeometryNativeWrite(stream, geometry)` (0x7C8840): a struct chunk (size -0xC, as the original), the
/// platform id 9 and the first word of the geometry's skin. The stream, or null on a failed write.
#[hook(addr = 0x7C8840, conv = cdecl, name = "FUN_007c8840", expect = "51 56 8B 74 24 0C 68 FF FF 00 00",
       unverified = "frontier2-rw2", route = "L2", hazards = "none", note = "writes a stream")]
pub fn skin_geometry_native_write(s: GPtr<u8>, geom: GPtr<u8>) -> GPtr<u8> {
    let mut platform = 9u32;
    if stream_write_chunk_header(s, 1, 0xFFFF_FFF4, 0x36003, 0xFFFF).is_null()
        || rw_stream_write_int32(s, GPtr::from_raw(&mut platform as *mut u32).cast(), 4).is_null()
        || rw_stream_write_int32(s, skin_of(RpGeometry::from(geom)).ptr(), 4).is_null()
    {
        return GPtr::NULL;
    }
    s
}

/// `cb_SKINPLUGIN_RpGeometry_StreamWrite(stream, len, geometry, offset, size)` (0x7C6C30): nothing without a skin;
/// native geometries (flag 0x1000000) write the native form; else the bone, used-bone and weight counts packed in
/// one word, the used-bone list, the indices, weights and inverse matrices and the split data. The stream, or null
/// on a failed write.
#[hook(addr = 0x7C6C30, conv = cdecl, name = "cb_SKINPLUGIN_RpGeometry_StreamWrite", expect = "8B 44 24 0C 8B 0D A8 78 C9 00",
       unverified = "frontier2-rw2", route = "L2", hazards = "none", note = "writes a stream")]
pub fn skin_geometry_stream_write(s: GPtr<u8>, _len: i32, geom: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let rp_geometry = RpGeometry::from(geom);
    let skin = skin_of(RpGeometry::from(geom)).ptr();
    if skin.is_null() {
        return s;
    }
    if rp_geometry.flags().read() & 0x100_0000 != 0 {
        return skin_geometry_native_write(s, geom);
    }
    let nv = rp_geometry.num_vertices().read() as u32;
    let sk = RpSkin::from(skin);
    let mut counts = u32::from(low_byte(sk.num_bones()).read())
        | u32::from(low_byte(sk.num_bone_ids()).read()) << 8
        | u32::from(low_byte(sk.max_num_weights_for_vertex()).read()) << 16;
    if rw_stream_write_int32(s, GPtr::from_raw(&mut counts as *mut u32).cast(), 4).is_null()
        || rw_stream_write(s, p8(sk.bone_ids().bits().read()), sk.num_bone_ids().read()).is_null()
        || rw_stream_write_int32(s, p8(sk.vertex_bone_indices().read()), nv.wrapping_mul(4)).is_null()
        || rw_stream_write_real(s, p8(sk.vertex_bone_weights().read()), nv.wrapping_mul(16)).is_null()
        || rw_stream_write_real(s, p8(sk.skin_to_bone_matrices().read()), sk.num_bones().read().wrapping_mul(64)).is_null()
    {
        return GPtr::NULL;
    }
    rp_skin_split_data_stream_write(s, skin)
}

/// `cb_SKINPLUGIN_RpAtomic_StreamRead(stream, len, atomic, offset, size)` (0x7C72A0): the legacy skin stored with
/// the atomic. A geometry that already has a skin skips the chunk. Else the bone count, a new skin (its used-bone
/// list computed when the count is 0), the indices, weights and inverse matrices (each after a skipped 12-byte
/// header), the weights per vertex (the highest count of non-zero weights, 1..4), the used bones; the skin then
/// replaces the geometry's. The stream, or null on a failed read. With a non-zero bone count the original hands
/// `_rpSkinCreateData` its uninitialised 256-byte list; the port's is zeroed.
#[hook(addr = 0x7C72A0, conv = cdecl, name = "cb_SKINPLUGIN_RpAtomic_StreamRead", expect = "81 EC 10 01 00 00 8B 84 24 1C 01 00 00",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes", note = "reads a stream, allocates the skin")]
pub fn skin_atomic_stream_read(s: GPtr<u8>, len: i32, atomic: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    let geom = p8(rp_atomic.geometry().bits().read());
    if !skin_of(RpGeometry::from(geom)).ptr().is_null() {
        return if stream_skip(s, len as u32).is_null() { GPtr::NULL } else { s };
    }
    let mut nbones = 0u32;
    if read_int32(s, GPtr::from_raw(&mut nbones as *mut u32).cast(), 4).is_null() {
        return GPtr::NULL;
    }
    let nv = RpGeometry::from(geom).num_vertices().read() as u32;
    let mut skin = rw_memory_alloc(p8(SKIN_FREELIST.get()), HINT);
    for k in 0..0x10 {
        wr::<u32>(skin, k * 4, 0);
    }
    let mut list = [0u8; 0x100];
    let lp: GPtr<u8> = GPtr::from_raw(list.as_mut_ptr());
    let mut nused = nbones;
    if nbones == 0 {
        bones_used_call(skin, GPtr::NULL, GPtr::NULL, lp, GPtr::from_raw(&mut nused as *mut u32), nv);
    }
    if create_data_call(skin, nbones, nused, nv, lp, GPtr::NULL, GPtr::NULL, GPtr::NULL) == 0 {
        rw_memory_free(p8(SKIN_FREELIST.get()), skin);
        skin = GPtr::NULL;
    }
    if stream_skip(s, 4).is_null()
        || read_int32(s, p8(RpSkin::from(skin).vertex_bone_indices().read()), nv.wrapping_mul(4)).is_null()
        || read_real(s, p8(RpSkin::from(skin).vertex_bone_weights().read()), nv.wrapping_mul(16)).is_null()
    {
        return GPtr::NULL;
    }
    let mut i = 0u32;
    while i < RpSkin::from(skin).num_bones().read() {
        if stream_skip(s, 0xC).is_null() || read_real(s, p8(RpSkin::from(skin).skin_to_bone_matrices().read()).byte_add(i as isize * 0x40), 0x40).is_null() {
            return GPtr::NULL;
        }
        i += 1;
    }
    let weights = p8(RpSkin::from(skin).vertex_bone_weights().read());
    RpSkin::from(skin).max_num_weights_for_vertex().write(1);
    'verts: for v in 0..nv {
        let mut k = RpSkin::from(skin).max_num_weights_for_vertex().read();
        while k < 4 {
            if rd::<u32>(weights, ((v * 4 + k) * 4) as isize) == 0 {
                break;
            }
            RpSkin::from(skin).max_num_weights_for_vertex().write(RpSkin::from(skin).max_num_weights_for_vertex().read() + 1);
            if RpSkin::from(skin).max_num_weights_for_vertex().read() == 4 {
                break 'verts;
            }
            k += 1;
        }
    }
    bones_used_call(skin, p8(RpSkin::from(skin).vertex_bone_indices().read()), weights, p8(RpSkin::from(skin).bone_ids().bits().read()), skin.byte_add(4).cast(), nv);
    let cur = skin_of(RpGeometry::from(geom)).ptr();
    if skin != cur {
        if !cur.is_null() {
            skin_deinitialize(geom);
        }
        wr::<u32>(geom, SKIN_GEOMETRY_OFFSET.get() as isize, skin.addr() as u32);
        skin_initialize(geom);
    }
    s
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RP_SKIN_SPLIT_DATA_STREAM_WRITE,
    HOOK_SKIN_GEOMETRY_NATIVE_WRITE,
    HOOK_SKIN_GEOMETRY_STREAM_WRITE,
    HOOK_SKIN_ATOMIC_STREAM_READ,
    HOOK_RP_SKIN_GET_BONES_USED,
    HOOK_RP_SKIN_CREATE_DATA,
    HOOK_RP_SKIN_SPLIT_DATA_STREAM_READ,
    HOOK_SKIN_GEOMETRY_STREAM_READ,
    HOOK_SKIN_BONE_COMPARE,
    HOOK_SKIN_ATOMIC_ALWAYS_CB,
];
