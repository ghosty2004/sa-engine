//! RpHAnim hierarchy create / destroy / attach / detach / lookup (STD-6, batch `std6-rw-1`). Ported
//! from the 1.0 US bytes (0x7C4C30..0x7C5120, 0x7C51A0). Layouts as in `hanim_stream.rs`.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::hook;

use crate::anim::HANIM_FREELIST;
use crate::common::{p8, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free};
use crate::hanim_stream::frame_ext as ext;
use crate::views::{RpHAnimHierarchy, RpHAnimNodeInfo};

use crate::bindings::hanim_hierarchy_create as hierarchy_create_call;
use crate::bindings::interpolator_create;
use crate::bindings::interpolator_destroy;
use crate::bindings::frame_for_all_children;
use crate::bindings::rw_frame_update_objects as frame_update_objects;

const HINT: u32 = 0x3011E;

fn hier(h: GPtr<u8>) -> RpHAnimHierarchy {
    RpHAnimHierarchy::from(h)
}

fn node(h: GPtr<u8>, i: i32) -> RpHAnimNodeInfo {
    RpHAnimNodeInfo::from(p8(hier(h).node_info().read()).byte_add(i as isize * RpHAnimNodeInfo::SIZE as isize))
}

use sa_core::field::addr32 as a32;

/// `RpHAnimHierarchyCreate(numNodes, nodeFlags, nodeIDs, flags, maxKeyFrameSize)` (0x7C4C30): from the
/// freelist (not zeroed, not checked); +0x20 a new interpolator, +0 flags, +4 numNodes, +0x14 0;
/// matrices (`numNodes * 64 + 15`, 16-aligned at +8, raw at +0xC) unless flag 2; node info
/// (`numNodes * 16`) at +0x10: frame 0, index i, id / flags from the arrays when given (left as
/// allocated otherwise); +0x18 = itself.
#[hook(addr = 0x7C4C30, conv = cdecl, name = "RpHAnimHierarchyCreate", expect = "A1 CC B8 C9 00 8B 0D 24 7B C9 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn rp_hanim_hierarchy_create(n: i32, node_flags: GPtr<u32>, ids: GPtr<i32>, flags: u32, kfs: i32) -> GPtr<u8> {
    let h = rw_memory_alloc(p8(HANIM_FREELIST.get()), HINT);
    let v = hier(h);
    v.current_anim().write(a32(interpolator_create(n, kfs)));
    v.flags().write(flags as i32);
    v.num_nodes().write(n);
    v.parent_frame().write(0);
    if flags & 2 == 0 {
        let m = rw_malloc(((n as u32) << 6).wrapping_add(0xF), HINT);
        v.matrix_array_unaligned().write(a32(m));
        v.matrix_array().write(a32(m).wrapping_add(0xF) & !0xF);
    } else {
        v.matrix_array().write(0);
        v.matrix_array_unaligned().write(0);
    }
    v.node_info().write(a32(rw_malloc((n as u32) << 4, HINT)));
    for i in 0..n.max(0) {
        let nd = node(h, i);
        nd.frame().write(0);
        if !ids.is_null() {
            nd.node_id().write(ids.byte_add(i as isize * 4).read());
        }
        nd.node_index().write(i);
        if !node_flags.is_null() {
            nd.flags().write(node_flags.byte_add(i as isize * 4).read() as i32);
        }
    }
    v.parent_hierarchy().write(a32(h));
    h
}

/// `RpHAnimHierarchyDestroy(hierarchy)` (0x7C4D30): unless flag 1 frees the matrices (not with flag 2)
/// and the node info; clears +0xC, +8, +0x10, destroys the interpolator, returns the hierarchy to its
/// freelist and clears the parent frame's hierarchy word. Returns NULL.
#[hook(addr = 0x7C4D30, conv = cdecl, name = "RpHAnimHierarchyDestroy", expect = "53 56 8B 74 24 0C 57 8B 06",
       route = "L2", hazards = "heap-writes")]
pub fn rp_hanim_hierarchy_destroy(h: GPtr<u8>) -> u32 {
    let v = hier(h);
    let flags = v.flags().read() as u32;
    let parent = p8(v.parent_frame().read());
    if flags & 1 == 0 {
        if flags & 2 == 0 {
            rw_free(p8(v.matrix_array_unaligned().read()));
        }
        rw_free(p8(v.node_info().read()));
    }
    let interp = p8(v.current_anim().read());
    v.matrix_array_unaligned().write(0);
    v.matrix_array().write(0);
    v.node_info().write(0);
    interpolator_destroy(interp);
    rw_memory_free(p8(HANIM_FREELIST.get()), h);
    if !parent.is_null() {
        ext(parent).hierarchy().bits().write(0);
    }
    0
}

/// `RpHAnimHierarchyCreateFromHierarchy(hierarchy, flags, maxKeyFrameSize)` (0x7C4ED0): a new hierarchy
/// of the same node count whose nodes copy flags, index and id (frames cleared).
#[hook(addr = 0x7C4ED0, conv = cdecl, name = "RpHAnimHierarchyCreateFromHierarchy", expect = "8B 4C 24 0C 8B 54 24 08 56",
       route = "L2", hazards = "heap-writes")]
pub fn rp_hanim_hierarchy_create_from_hierarchy(src: GPtr<u8>, flags: u32, kfs: i32) -> GPtr<u8> {
    let h = hierarchy_create_call(hier(src).num_nodes().read(), GPtr::NULL, GPtr::NULL, flags, kfs);
    let mut i = 0;
    while i < hier(h).num_nodes().read() {
        let (d, s) = (node(h, i), node(src, i));
        d.frame().write(0);
        d.flags().write(s.flags().read());
        d.node_index().write(s.node_index().read());
        d.node_id().write(s.node_id().read());
        i += 1;
    }
    h
}

/// Binds every node whose id equals `frame`'s HAnim id to `frame`.
fn bind_frame(h: GPtr<u8>, frame: GPtr<u8>) {
    let mut i = 0;
    while i < hier(h).num_nodes().read() {
        let nd = node(h, i);
        if ext(frame).id().read() == nd.node_id().read() {
            nd.frame().write(a32(frame));
        }
        i += 1;
    }
}

/// `RpHAnimHierarchyAttach(hierarchy)` (0x7C4F40): binds the parent frame and, through
/// `_rpHAnimHierarchyAttachFrameCB`, every descendant whose id matches a node; each bound frame's
/// objects are updated (`RwFrameUpdateObjects`). Returns the hierarchy.
#[hook(addr = 0x7C4F40, conv = cdecl, name = "RpHAnimHierarchyAttach", expect = "56 8B 74 24 08 33 D2 57",
       route = "L2", hazards = "none", recs = "new-game")]
pub fn rp_hanim_hierarchy_attach(h: GPtr<u8>) -> GPtr<u8> {
    let parent = p8(hier(h).parent_frame().read());
    bind_frame(h, parent);
    frame_update_objects(parent);
    frame_for_all_children(parent, 0x7C4F90, GPtr::<u8>::addr(GPtr::from_addr(a32(h) as usize)) as u32);
    h
}

/// `_rpHAnimHierarchyAttachFrameCB(frame, hierarchy)` (0x7C4F90): as `Attach` for one frame and its
/// children. Returns the frame.
#[hook(addr = 0x7C4F90, conv = cdecl, name = "_rpHAnimHierarchyAttachFrameCB", expect = "56 8B 74 24 0C 33 D2 57",
       route = "L2", hazards = "none")]
pub fn rp_hanim_hierarchy_attach_frame_cb(frame: GPtr<u8>, h: GPtr<u8>) -> GPtr<u8> {
    bind_frame(h, frame);
    frame_update_objects(frame);
    frame_for_all_children(frame, 0x7C4F90, GPtr::<u8>::addr(GPtr::from_addr(a32(h) as usize)) as u32);
    frame
}

/// `RpHAnimHierarchyDetach(hierarchy)` (0x7C4FF0): every node's frame cleared. Returns the hierarchy.
#[hook(addr = 0x7C4FF0, conv = cdecl, name = "RpHAnimHierarchyDetach", expect = "8B 44 24 04 33 C9 8B 50 04",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_hierarchy_detach(h: GPtr<u8>) -> GPtr<u8> {
    let mut i = 0;
    while i < hier(h).num_nodes().read() {
        node(h, i).frame().write(0);
        i += 1;
    }
    h
}

/// Binds the nodes with id `id` to `frame` when the frame's HAnim id is `id`.
fn bind_frame_index(h: GPtr<u8>, frame: GPtr<u8>, id: u32) {
    if ext(frame).id().read() as u32 != id {
        return;
    }
    let mut i = 0;
    while i < hier(h).num_nodes().read() {
        let nd = node(h, i);
        if nd.node_id().read() as u32 == id {
            nd.frame().write(a32(frame));
        }
        i += 1;
    }
}

/// `RpHAnimHierarchyAttachFrameIndex(hierarchy, index)` (0x7C5020): binds node `index`'s id to the
/// parent frame or, through `_rpHAnimHierarchyAttachFrameIndexCB`, to the descendant carrying it.
/// Returns the hierarchy.
#[hook(addr = 0x7C5020, conv = cdecl, name = "RpHAnimHierarchyAttachFrameIndex", expect = "83 EC 08 8B 44 24 10 53",
       route = "L2", hazards = "none")]
pub fn rp_hanim_hierarchy_attach_frame_index(h: GPtr<u8>, index: i32) -> GPtr<u8> {
    let id = node(h, index).node_id().read() as u32;
    let parent = p8(hier(h).parent_frame().read());
    bind_frame_index(h, parent, id);
    frame_update_objects(parent);
    let mut data = [a32(h), id];
    frame_for_all_children(parent, 0x7C50A0, GPtr::<u8>::addr(GPtr::from_addr((GPtr::from_raw(data.as_mut_ptr()).addr() as u32) as usize)) as u32);
    h
}

/// `_rpHAnimHierarchyAttachFrameIndexCB(frame, data {hierarchy, id})` (0x7C50A0). Returns the frame.
#[hook(addr = 0x7C50A0, conv = cdecl, name = "_rpHAnimHierarchyAttachFrameIndexCB", expect = "A1 C8 B8 C9 00 53 8B 5C 24 08",
       route = "L2", hazards = "none")]
pub fn rp_hanim_hierarchy_attach_frame_index_cb(frame: GPtr<u8>, data: GPtr<u32>) -> GPtr<u8> {
    let h = p8(data.read());
    let id = data.byte_add(4).read();
    bind_frame_index(h, frame, id);
    frame_update_objects(frame);
    frame_for_all_children(frame, 0x7C50A0, GPtr::<u8>::addr(GPtr::from_addr((data.addr() as u32) as usize)) as u32);
    frame
}

/// `RpHAnimHierarchyDetachFrameIndex(hierarchy, index)` (0x7C5100): node `index`'s frame cleared;
/// returns the hierarchy (EAX keeps it).
#[hook(addr = 0x7C5100, conv = cdecl, name = "RpHAnimHierarchyDetachFrameIndex", expect = "8B 44 24 04 8B 4C 24 08 C1 E1 04",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_hierarchy_detach_frame_index(h: GPtr<u8>, index: i32) -> GPtr<u8> {
    node(h, index).frame().write(0);
    h
}

/// `RpHAnimHierarchyGetMatrixArray(hierarchy)` (0x7C5120): +8.
#[hook(addr = 0x7C5120, conv = cdecl, name = "RpHAnimHierarchyGetMatrixArray", expect = "8B 44 24 04 8B 40 08 C3",
       route = "L1-pure", hazards = "none")]
pub fn rp_hanim_hierarchy_get_matrix_array(h: GPtr<u8>) -> u32 {
    hier(h).matrix_array().read()
}

/// `RpHAnimIDGetIndex(hierarchy, id)` (0x7C51A0): the first node with that id, else -1.
#[hook(addr = 0x7C51A0, conv = cdecl, name = "RpHAnimIDGetIndex", expect = "8B 54 24 04 56 83 C8 FF",
       route = "L1-pure", hazards = "none", recs = "new-game")]
pub fn rp_hanim_id_get_index(h: GPtr<u8>, id: i32) -> i32 {
    let n = hier(h).num_nodes().read();
    for i in 0..n.max(0) {
        if node(h, i).node_id().read() == id {
            return i;
        }
    }
    -1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RP_HANIM_HIERARCHY_CREATE,
    HOOK_RP_HANIM_HIERARCHY_DESTROY,
    HOOK_RP_HANIM_HIERARCHY_CREATE_FROM_HIERARCHY,
    HOOK_RP_HANIM_HIERARCHY_ATTACH,
    HOOK_RP_HANIM_HIERARCHY_ATTACH_FRAME_CB,
    HOOK_RP_HANIM_HIERARCHY_DETACH,
    HOOK_RP_HANIM_HIERARCHY_ATTACH_FRAME_INDEX,
    HOOK_RP_HANIM_HIERARCHY_ATTACH_FRAME_INDEX_CB,
    HOOK_RP_HANIM_HIERARCHY_DETACH_FRAME_INDEX,
    HOOK_RP_HANIM_HIERARCHY_GET_MATRIX_ARRAY,
    HOOK_RP_HANIM_ID_GET_INDEX,
];
