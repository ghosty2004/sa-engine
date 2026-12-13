//! PORT-RW-1 module `frame`: `RwFrame`, the frame list stream reader, the dirty-frame list and LTM sync,
//! `RwObjectHasFrame` (see docs/arch/rw-port.md). Ported from the 1.0 US bytes; `docs/re/specs/RW/RwFrame.md`
//! as a reading aid.
//!
//! The registry gives a frame 0xC8 bytes in GTA (0xA4 of `RwFrame`, then the plugins). A dirty root sits in
//! `RwGlobals::dirty_frame_list` with HIERARCHY_SYNC set; its subtree's frames carry SUBTREE_SYNC.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RwFrame, RwLlLink, RwMatrix, RwObjectHasFrame};
use sa_core::{hook, orig};

use crate::common::{
    error1, error2, rd, rw_free, rw_globals, rw_malloc, rw_memory_alloc, rw_memory_free, sync_callback, wr,
};
use crate::views::{RwFrameList, RwPluginRegistry};

/// `RwFrame` private flags (rwFRAMEPRIVATE*): the root's LTM / objects need a sync (it is in the dirty list).
const HIERARCHY_SYNC_LTM: u8 = 0x01;
const HIERARCHY_SYNC: u8 = 0x03;
/// A frame of a dirty subtree: its LTM / objects need a sync.
const SUBTREE_SYNC_LTM: u8 = 0x04;
const SUBTREE_SYNC_OBJ: u8 = 0x08;
const SUBTREE_SYNC: u8 = 0x0C;
/// `_rwFrameInit`'s mark of a frame in static memory (rwFRAMEPRIVATESTATIC).
const STATIC: u8 = 0x10;
/// `RwMatrix` flags: rwMATRIXTYPEORTHONORMAL | rwMATRIXINTERNALIDENTITY.
const MATRIX_IDENTITY: u32 = 0x2_0003;
/// rwMATRIXINTERNALIDENTITY.
const MATRIX_INTERNAL_IDENTITY: u32 = 0x2_0000;

sa_core::globals! {
    list FRAME_GLOBALS;
    /// FRAMEMODULE offset in `RwGlobals` (written by the module Open callback)
    pub static FRAME_MODULE_OFFSET @ 0xC9796C: u32 = 0;
    /// FRAMEMODULE open-instance counter
    pub static FRAME_OPEN_COUNT @ 0xC97970: i32 = 0;
    /// The frame freelist's in-place `RwFreeList` (0x24 bytes)
    pub static FRAME_FREELIST_SPACE @ 0xC97974: [u32; 9] = [0; 9];
    /// Frame `RwPluginRegistry` (sizeOfStruct, origSizeOfStruct, maxSizeOfStruct, staticAlloc, first, last)
    pub static FRAME_REGISTRY @ 0x8E2270: [u32; 6] = [0xA4, 0xA4, 0, 0, 0, 0];
    /// Frame freelist entries per block
    pub static FRAME_FREELIST_BLOCK_SIZE @ 0x8E2288: i32 = 0x32;
    /// Frame freelist blocks to preallocate
    pub static FRAME_FREELIST_PREALLOC @ 0x8E228C: i32 = 1;
    /// `frameListAutoUpdate` (RwFrameListSetAutoUpdate)
    pub static FRAME_LIST_AUTO_UPDATE @ 0x8E26A8: i32 = 1;
}

/// `[0x858C58]` = 0.01f: matrix normal/orthogonal error tolerance of `_rwFrameListStreamRead`.
const MATRIX_ERROR_TOL: f32 = f32::from_bits(0x3C23_D70A);
/// `[0x862CD0]` = 0.99f: minimum determinant of `_rwFrameListStreamRead`.
const MATRIX_DET_MIN: f32 = f32::from_bits(0x3F7D_70A4);

pub use crate::bindings::free_list_destroy;
pub use crate::bindings::matrix_ortho_normalize;
pub use crate::bindings::plugin_add as registry_add_plugin;
pub use crate::bindings::plugin_add_stream as registry_add_plugin_stream;
pub use crate::bindings::plugin_deinit_object as registry_deinit_object;
pub use crate::bindings::plugin_init_object as registry_init_object;
pub use crate::bindings::plugin_read_data_chunks as registry_read_data_chunks;
pub use crate::bindings::registry_copy_object;
pub use crate::bindings::rw_matrix_multiply as matrix_multiply;
pub use sa_core::bindings::rw_matrix_transform as matrix_transform;
pub use crate::bindings::stream_read;
pub use crate::bindings::frame_destroy_hierarchy as destroy_hierarchy_call;
pub use crate::bindings::free_list_create_prealloc as free_list_create_and_preallocate_space;
pub use crate::bindings::matrix_normal_error;
pub use crate::bindings::matrix_orthogonal_error;
pub use crate::bindings::rw_frame_add_child as add_child_call;
pub use crate::bindings::rw_frame_create as create_call;
pub use crate::bindings::rw_frame_update_objects as update_objects_call;
pub use sa_core::bindings::rw_matrix_rotate as matrix_rotate;
pub use sa_core::bindings::rw_matrix_scale as matrix_scale;
pub use sa_core::bindings::rw_matrix_translate as matrix_translate;
pub use sa_core::bindings::rw_stream_find_chunk_call as stream_find_chunk;
orig! {
    /// `_rwMatrixDeterminant(m)` (0x7F1450, ST0 result)
    pub fn matrix_determinant(m: GPtr<u8>) -> f64 = cdecl 0x7F1450 => unported;
    /// `RwObjectHasFrame` sync callback `obj->sync(obj)` (stored at obj + 0x10)
    pub fn call_object_sync(f: u32, obj: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
    /// `RwFrameForAllChildren` callback `cb(frame, data)`
    pub fn call_frame_cb(f: u32, frame: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
    /// `RwFrameForAllObjects` callback `cb(object, data)`
    pub fn call_object_cb(f: u32, obj: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;

    /// `_rwFrameCloneRecurse` (0x7F0050)
    pub fn clone_recurse_call(old: GPtr<u8>, new_root: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F0050 => clone_recurse;
    /// `_rwSetHierarchyRoot` (0x7F0210)
    pub fn set_hierarchy_root_call(f: GPtr<u8>, root: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F0210 => set_hierarchy_root;
    /// `_rwFrameInternalInit` (0x7F0360)
    pub fn internal_init_call(f: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F0360 => internal_init;
    /// `_rwFrameDestroyRecurse` (0x7F0830)
    pub fn destroy_recurse_call(f: GPtr<u8>) = cdecl 0x7F0830 => destroy_recurse;
    /// `RwFrameAddChildNoUpdate` (0x7F09C0)
    pub fn add_child_no_update_call(parent: GPtr<u8>, child: GPtr<u8>) -> GPtr<u8> = cdecl 0x7F09C0 => add_child_no_update;
    /// `RwFrameCount` (0x7F0E00)
    pub fn count_call(f: GPtr<u8>) -> i32 = cdecl 0x7F0E00 => count;
    /// `_rwFrameSyncDirtyLTM` (0x809700)
    pub fn sync_dirty_ltm_call(f: GPtr<u8>, parent_flags: u32) = cdecl 0x809700 => sync_dirty_ltm;
    /// `_rwFrameSyncDirtyObjects` (0x809780)
    pub fn sync_dirty_objects_call(f: GPtr<u8>) = cdecl 0x809780 => sync_dirty_objects;
    /// `_rwFrameSyncHierarchyLTM` (0x8097D0)
    pub fn sync_hierarchy_ltm_call(root: GPtr<u8>) = cdecl 0x8097D0 => sync_hierarchy_ltm;
    /// `_rwFrameSyncHierarchyLTMRecurse` (0x809850)
    pub fn sync_hierarchy_ltm_recurse_call(f: GPtr<u8>, parent_flags: u32) = cdecl 0x809850 => sync_hierarchy_ltm_recurse;
}

// ---- field helpers ----

fn flags(f: RwFrame) -> u8 {
    f.object().private_flags().read()
}
fn set_flags(f: RwFrame, v: u8) {
    f.object().private_flags().write(v)
}

/// The frame registry (`0x8E2270`).
pub fn frame_registry() -> GPtr<u8> {
    FRAME_REGISTRY.ptr().cast()
}

/// The frame freelist: `[G + [0xC9796C]]`.
fn frame_freelist() -> GPtr<u8> {
    rd::<GPtr<u8>>(rw_globals().ptr(), FRAME_MODULE_OFFSET.get() as i32 as isize)
}

/// The head of the dirty frame list, `G` read again on every call as the original does.
fn dirty_list() -> RwLlLink {
    rw_globals().dirty_frame_list().link()
}

/// Copies the 16 dwords of a matrix (`rep movsd`, ascending).
fn copy_matrix(dst: RwMatrix, src: RwMatrix) {
    for i in 0..16 {
        wr::<u32>(dst.ptr(), i * 4, rd::<u32>(src.ptr(), i * 4));
    }
}

/// The frame that holds `link` as its `in_dirty_list_link`.
fn frame_of_dirty_link(link: RwLlLink) -> RwFrame {
    RwFrame::from(link.ptr().byte_add(-8))
}

/// The object that holds `link` as its frame link.
fn object_of_frame_link(link: RwLlLink) -> RwObjectHasFrame {
    RwObjectHasFrame::from(link.ptr().byte_add(-8))
}

/// MarkDirty(f): the inlined body of `RwFrameUpdateObjects` (0x7F0910..0x7F098C) in its store order. The
/// root's flags are read once; `f->root` and `G` are re-read for every store, as the original does.
fn mark_dirty(f: RwFrame) {
    let rf = flags(f.root().get());
    if rf & HIERARCHY_SYNC == 0 {
        f.root().get().in_dirty_list_link().next().write(dirty_list().next().read());
        f.root().get().in_dirty_list_link().prev().set(dirty_list());
        dirty_list().next().get().prev().set(f.root().get().in_dirty_list_link());
        dirty_list().next().set(f.root().get().in_dirty_list_link());
    }
    set_flags(f.root().get(), rf | HIERARCHY_SYNC);
    set_flags(f, flags(f) | SUBTREE_SYNC);
}

/// Unlink(f) from the dirty list (link fields kept).
fn unlink_dirty(f: RwFrame) {
    let link = f.in_dirty_list_link();
    link.prev().get().next().write(link.next().read());
    link.next().get().prev().write(link.prev().read());
}

/// Unlink an `RwLLLink` (prev->next = next; next->prev = prev).
fn unlink_link(l: RwLlLink) {
    l.prev().get().next().write(l.next().read());
    l.next().get().prev().write(l.prev().read());
}

/// Detach(child) from its (non-NULL) parent's child list, make it a root and re-root its subtree.
/// No termination guard in the sibling walk (child must be in the list).
fn detach(c: RwFrame) {
    let p = c.parent().get();
    let first = p.child().get();
    if c == first {
        p.child().write(c.next().read());
    } else {
        let mut s = first;
        loop {
            let n = s.next().get();
            if c == n {
                break;
            }
            s = n;
        }
        s.next().write(c.next().read());
    }
    let mut k = c.child().read();
    c.parent().clear();
    c.next().clear();
    c.root().set(c);
    while let Some(kf) = k {
        set_hierarchy_root_call(kf.ptr(), c.ptr());
        k = kf.next().read();
    }
}

/// SyncObjects(f): `obj->sync(obj)` for every attached object, next link read after the callback.
fn sync_objects(f: RwFrame) {
    let head = f.object_list().link();
    let mut l = head.next().get();
    while head != l {
        let obj = object_of_frame_link(l);
        call_object_sync(sync_callback(obj).read(), obj.ptr());
        l = l.next().get();
    }
}

// ---- module ----

/// `FRAMEMODULE` engine Open (0x7EFEF0): records the module offset, creates the frame freelist in its
/// static space, empties the dirty list, counts the instance.
#[hook(addr = 0x7EFEF0, conv = cdecl, name = "cb_FRAMEMODULE_RwEngine_Open", expect = "8B 44 24 08 8B 0D 8C 22 8E 00")]
pub fn module_open(instance: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    let prealloc = FRAME_FREELIST_PREALLOC.get();
    let per_block = FRAME_FREELIST_BLOCK_SIZE.get();
    FRAME_MODULE_OFFSET.set(offset as u32);
    let size = FRAME_REGISTRY.place::<RwPluginRegistry>().size_of_struct().read();
    let fl = free_list_create_and_preallocate_space(
        size as u32,
        per_block as u32,
        4,
        prealloc as u32,
        FRAME_FREELIST_SPACE.ptr().cast(),
        0x4000E,
    );
    wr::<GPtr<u8>>(rw_globals().ptr(), FRAME_MODULE_OFFSET.get() as i32 as isize, fl);
    if frame_freelist().is_null() {
        return GPtr::NULL;
    }
    dirty_list().next().set(dirty_list());
    rw_globals().dirty_frame_list().link().prev().set(dirty_list());
    FRAME_OPEN_COUNT.set(FRAME_OPEN_COUNT.get().wrapping_add(1));
    instance
}

/// `FRAMEMODULE` engine Close (0x7EFF70): destroys the frame freelist, clears its slot, uncounts.
#[hook(addr = 0x7EFF70, conv = cdecl, name = "cb_FRAMEMODULE_RwEngine_Close", expect = "A1 24 7B C9 00")]
pub fn module_close(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let fl = frame_freelist();
    if !fl.is_null() {
        free_list_destroy(fl);
        wr::<u32>(rw_globals().ptr(), FRAME_MODULE_OFFSET.get() as i32 as isize, 0);
    }
    FRAME_OPEN_COUNT.set(FRAME_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

// ---- clone ----

/// Clear the clone's "in dirty list" bits and mark it dirty (shared by 0x7EFFB0 and 0x7F0250).
fn mark_clone_dirty(c: RwFrame) {
    set_flags(c, flags(c) & !HIERARCHY_SYNC);
    mark_dirty(c);
}

/// Gives `f`'s subtree the root `r` (`f` itself, then `_rwSetHierarchyRoot` for each child).
fn set_subtree_root(f: RwFrame, r: RwFrame) {
    let mut c = f.child().read();
    f.root().set(r);
    while let Some(cf) = c {
        set_hierarchy_root_call(cf.ptr(), r.ptr());
        c = cf.next().read();
    }
}

/// Inline `_rwFramePurgeClone` body.
fn purge_clone_body(f: RwFrame) {
    let r = match f.parent().read() {
        None => f,
        Some(p) => p.root().get(),
    };
    set_subtree_root(f, r);
}

/// `_rwFrameCloneAndLinkClones` (0x7EFFB0): clones the hierarchy; every original's `root` then points at
/// its clone until `_rwFramePurgeClone`.
#[hook(addr = 0x7EFFB0, conv = cdecl, name = "_rwFrameCloneAndLinkClones", expect = "8B 44 24 04 6A 00")]
pub fn clone_and_link_clones(root_frame: GPtr<u8>) -> GPtr<u8> {
    let c = clone_recurse_call(root_frame, GPtr::NULL);
    if c.is_null() {
        return c;
    }
    mark_clone_dirty(RwFrame::from(c));
    c
}

/// `_rwFrameCloneRecurse` (0x7F0050). The dirty link, the ltm and the plugin area are not initialised
/// before the plugin constructors run. The failure path (freelist exhaustion) keeps the original's
/// bugs: plugin destructors on an unconstructed frame, an unlink through the copied flags' stale link.
#[hook(addr = 0x7F0050, conv = cdecl, name = "_rwFrameCloneRecurse", expect = "A1 24 7B C9 00")]
pub fn clone_recurse(old: GPtr<u8>, new_root: GPtr<u8>) -> GPtr<u8> {
    let old = RwFrame::from(old);
    let f = rw_memory_alloc(frame_freelist(), 0x3000E);
    if f.is_null() {
        return GPtr::NULL;
    }
    let f = RwFrame::from(f);
    let new_root = if new_root.is_null() { f } else { RwFrame::from(new_root) };
    f.object().kind().write(old.object().kind().read());
    f.object().sub_type().write(old.object().sub_type().read());
    f.object().flags().write(old.object().flags().read());
    f.object().private_flags().write(old.object().private_flags().read());
    let list = f.object_list().link();
    list.prev().set(list);
    list.next().set(list);
    f.parent().clear();
    copy_matrix(f.modelling(), old.modelling());
    f.child().clear();
    f.next().clear();
    f.root().set(new_root);
    let mut c = old.child().read();
    old.root().set(f);
    while let Some(cf) = c {
        let cc = clone_recurse_call(cf.ptr(), new_root.ptr());
        if cc.is_null() {
            let mut k = f.child().read();
            while let Some(kf) = k {
                let n = kf.next().read();
                destroy_recurse_call(kf.ptr());
                k = n;
            }
            registry_deinit_object(frame_registry(), f.ptr());
            if flags(f) & HIERARCHY_SYNC != 0 {
                unlink_dirty(f);
            }
            rw_memory_free(frame_freelist(), f.ptr());
            return GPtr::NULL;
        }
        let cc = RwFrame::from(cc);
        cc.next().write(f.child().read());
        f.child().set(cc);
        cc.parent().set(f);
        c = cf.next().read();
    }
    registry_init_object(frame_registry(), f.ptr());
    registry_copy_object(frame_registry(), f.ptr(), old.ptr());
    f.ptr()
}

/// `_rwFramePurgeClone` (0x7F01A0): restores `root` of a hierarchy after `_rwFrameCloneAndLinkClones`.
#[hook(addr = 0x7F01A0, conv = cdecl, name = "_rwFramePurgeClone", expect = "53 56 57 8B 7C 24 10")]
pub fn purge_clone(f: GPtr<u8>) -> GPtr<u8> {
    purge_clone_body(RwFrame::from(f));
    f
}

/// `_rwSetHierarchyRoot` (0x7F0210): sets `root` of f and its whole subtree (not f's siblings). Returns
/// EAX = f. Not hooked: every frame function that calls it keeps ECX and EDX across the call (88 uses,
/// sa-hook `callers` test); a `preserve = "ecx,edx"` hook would need an L1 spec, and the function writes
/// game memory.
pub fn set_hierarchy_root(f: GPtr<u8>, r: GPtr<u8>) -> GPtr<u8> {
    set_subtree_root(RwFrame::from(f), RwFrame::from(r));
    f
}

/// `RwFrameCloneHierarchy` (0x7F0250): clone + mark dirty, then (also when cloning failed) the inline
/// `_rwFramePurgeClone` of the original hierarchy.
#[hook(addr = 0x7F0250, conv = cdecl, name = "RwFrameCloneHierarchy", expect = "56 8B 74 24 08")]
pub fn clone_hierarchy(f: GPtr<u8>) -> GPtr<u8> {
    let c = clone_recurse_call(f, GPtr::NULL);
    if !c.is_null() {
        mark_clone_dirty(RwFrame::from(c));
    }
    purge_clone_body(RwFrame::from(f));
    c
}

/// `RwFrameDirty` (0x7F0340): `f->root->privateFlags & 3` (EAX fully defined).
#[hook(addr = 0x7F0340, conv = cdecl, name = "RwFrameDirty", expect = "8B 44 24 04 8B 88 A0 00 00 00")]
pub fn dirty(f: GPtr<u8>) -> u32 {
    (flags(RwFrame::from(f).root().get()) & HIERARCHY_SYNC) as u32
}

// ---- create / destroy ----

/// The identity's rows in the original's store order (the pads are not written).
fn store_identity_rows(m: RwMatrix) {
    m.forward().z().write(1.0);
    m.up().y().write(1.0);
    m.right().x().write(1.0);
    m.up().x().write(0.0);
    m.right().z().write(0.0);
    m.right().y().write(0.0);
    m.forward().y().write(0.0);
    m.forward().x().write(0.0);
    m.up().z().write(0.0);
    m.pos().z().write(0.0);
    m.pos().y().write(0.0);
    m.pos().x().write(0.0);
}

/// `_rwFrameInternalInit` (0x7F0360): identity matrices, empty links, then the plugin constructors.
/// Matrix pads and the dirty link are not written.
#[hook(addr = 0x7F0360, conv = cdecl, name = "_rwFrameInternalInit", expect = "8B 44 24 04 33 C9")]
pub fn internal_init(f: GPtr<u8>) -> GPtr<u8> {
    let f = RwFrame::from(f);
    let list = f.object_list().link();
    f.object().kind().write(0);
    list.prev().set(list);
    f.object().sub_type().write(0);
    list.next().set(list);
    f.object().flags().write(0);
    f.object().private_flags().write(0);
    f.parent().clear();
    for m in [f.modelling(), f.ltm()] {
        store_identity_rows(m);
        m.flags().write(MATRIX_IDENTITY);
    }
    f.child().clear();
    f.next().clear();
    f.root().set(f);
    registry_init_object(frame_registry(), f.ptr())
}

/// `RwFrameCreate` (0x7F0410): no RwError on allocation failure; a plugin constructor failure still
/// returns the frame.
#[hook(addr = 0x7F0410, conv = cdecl, name = "RwFrameCreate", expect = "A1 24 7B C9 00")]
pub fn create() -> GPtr<u8> {
    let f = rw_memory_alloc(frame_freelist(), 0x3000E);
    if f.is_null() {
        return f;
    }
    internal_init_call(f);
    f
}

/// `_rwFrameInit` (0x7F0450): `_rwFrameInternalInit`, then marks the frame static; returns 1.
#[hook(addr = 0x7F0450, conv = cdecl, name = "_rwFrameInit", expect = "56 8B 74 24 08")]
pub fn frame_init(f: GPtr<u8>) -> u32 {
    internal_init_call(f);
    let f = RwFrame::from(f);
    set_flags(f, flags(f) | STATIC);
    1
}

/// The shared body of `RwFrameDestroy` and `_rwFrameDeInit`: plugin destructors first, detach + mark
/// dirty when parented, unlink from the dirty list, orphan the children (their `root` stays f).
fn destroy_body(f: RwFrame) {
    registry_deinit_object(frame_registry(), f.ptr());
    if f.parent().is_some() {
        detach(f);
        mark_dirty(f);
    }
    if flags(f) & HIERARCHY_SYNC != 0 {
        unlink_dirty(f);
    }
    let mut c = f.child().read();
    while let Some(cf) = c {
        cf.parent().clear();
        c = cf.next().read();
    }
}

/// `_rwFrameDeInit` (0x7F06F0): `RwFrameDestroy` without the free; returns 1.
#[hook(addr = 0x7F06F0, conv = cdecl, name = "_rwFrameDeInit", expect = "56 8B 74 24 08")]
pub fn frame_deinit(f: GPtr<u8>) -> u32 {
    destroy_body(RwFrame::from(f));
    1
}

/// `RwFrameDestroy` (0x7F05A0): always 1. Attached objects are not detached.
#[hook(addr = 0x7F05A0, conv = cdecl, name = "RwFrameDestroy", expect = "56 8B 74 24 08")]
pub fn destroy(f: GPtr<u8>) -> u32 {
    destroy_body(RwFrame::from(f));
    rw_memory_free(frame_freelist(), f);
    1
}

fn destroy_recurse_body(f: RwFrame) {
    let mut c = f.child().read();
    while let Some(cf) = c {
        let n = cf.next().read();
        destroy_recurse_call(cf.ptr());
        c = n;
    }
    registry_deinit_object(frame_registry(), f.ptr());
    if flags(f) & HIERARCHY_SYNC != 0 {
        unlink_dirty(f);
    }
    rw_memory_free(frame_freelist(), f.ptr());
}

/// `_rwFrameDestroyRecurse` (0x7F0830): children first (next read before the call), then f; no detach.
#[hook(addr = 0x7F0830, conv = cdecl, name = "_rwFrameDestroyRecurse", expect = "57 8B 7C 24 08")]
pub fn destroy_recurse(f: GPtr<u8>) {
    if f.is_null() {
        return;
    }
    destroy_recurse_body(RwFrame::from(f));
}

/// `RwFrameDestroyHierarchy` (0x7F08A0): as `_rwFrameDestroyRecurse`; returns 1 (also for NULL).
#[hook(addr = 0x7F08A0, conv = cdecl, name = "RwFrameDestroyHierarchy", expect = "57 8B 7C 24 08")]
pub fn destroy_hierarchy(f: GPtr<u8>) -> u32 {
    if !f.is_null() {
        destroy_recurse_body(RwFrame::from(f));
    }
    1
}

// ---- hierarchy ----

/// `RwFrameUpdateObjects` (0x7F0910): MarkDirty(f); returns f.
#[hook(addr = 0x7F0910, conv = cdecl, name = "RwFrameUpdateObjects", expect = "8B 44 24 04 33 C9")]
pub fn update_objects(f: GPtr<u8>) -> GPtr<u8> {
    mark_dirty(RwFrame::from(f));
    f
}

/// `RwFrameGetLTM` (0x7F0990): syncs the hierarchy's LTMs when the root has HIERARCHYSYNCLTM.
#[hook(addr = 0x7F0990, conv = cdecl, name = "RwFrameGetLTM", expect = "56 8B 74 24 08")]
pub fn get_ltm(f: GPtr<u8>) -> GPtr<u8> {
    let f = RwFrame::from(f);
    let r = f.root().get();
    if flags(r) & HIERARCHY_SYNC_LTM != 0 {
        sync_hierarchy_ltm_call(r.ptr());
    }
    f.ltm().ptr()
}

/// `RwFrameGetRoot` (0x7F09B0).
#[hook(addr = 0x7F09B0, conv = cdecl, name = "RwFrameGetRoot", expect = "8B 44 24 04 8B 80 A0 00 00 00")]
pub fn get_root(f: GPtr<u8>) -> GPtr<u8> {
    RwFrame::from(f).root().get().ptr()
}

/// Link `c` as the first child of `p` and give its subtree p's root (the root read once).
fn link_child(p: RwFrame, c: RwFrame) {
    c.next().write(p.child().read());
    p.child().set(c);
    let mut k = c.child().read();
    c.parent().set(p);
    let r = p.root().get();
    c.root().set(r);
    while let Some(kf) = k {
        set_hierarchy_root_call(kf.ptr(), r.ptr());
        k = kf.next().read();
    }
}

/// `RwFrameAddChildNoUpdate` (0x7F09C0): detach (+ mark dirty) when parented, prepend; no dirty
/// handling for the new position. Returns parent.
#[hook(addr = 0x7F09C0, conv = cdecl, name = "RwFrameAddChildNoUpdate", expect = "8B 4C 24 08 56")]
pub fn add_child_no_update(p: GPtr<u8>, c: GPtr<u8>) -> GPtr<u8> {
    let c = RwFrame::from(c);
    if c.parent().is_some() {
        detach(c);
        mark_dirty(c);
    }
    link_child(RwFrame::from(p), c);
    p
}

/// `RwFrameAddChild` (0x7F0B00): as NoUpdate, then the child leaves the dirty list (if it was a dirty
/// root) and the new root is marked dirty. Always prepends. Returns parent.
#[hook(addr = 0x7F0B00, conv = cdecl, name = "RwFrameAddChild", expect = "8B 4C 24 08 56")]
pub fn add_child(p: GPtr<u8>, c: GPtr<u8>) -> GPtr<u8> {
    let c = RwFrame::from(c);
    if c.parent().is_some() {
        detach(c);
        mark_dirty(c);
    }
    link_child(RwFrame::from(p), c);
    if flags(c) & HIERARCHY_SYNC != 0 {
        unlink_dirty(c);
        set_flags(c, flags(c) & !HIERARCHY_SYNC);
    }
    mark_dirty(c);
    p
}

/// `RwFrameRemoveChild` (0x7F0CD0): no NULL check of the parent. Returns child.
#[hook(addr = 0x7F0CD0, conv = cdecl, name = "RwFrameRemoveChild", expect = "8B 4C 24 04 8B 41 04")]
pub fn remove_child(c: GPtr<u8>) -> GPtr<u8> {
    let child = RwFrame::from(c);
    detach(child);
    mark_dirty(child);
    c
}

/// `RwFrameForAllChildren` (0x7F0DC0): direct children, next read before the callback, stops on NULL.
#[hook(addr = 0x7F0DC0, conv = cdecl, name = "RwFrameForAllChildren", expect = "53 55 8B 6C 24 0C")]
pub fn for_all_children(f: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let mut c = RwFrame::from(f).child().read();
    while let Some(cf) = c {
        let n = cf.next().read();
        if call_frame_cb(cb, cf.ptr(), data).is_null() {
            break;
        }
        c = n;
    }
    f
}

/// `RwFrameCount` (0x7F0E00): frames in the subtree including f.
#[hook(addr = 0x7F0E00, conv = cdecl, name = "RwFrameCount", expect = "8B 44 24 04 56")]
pub fn count(f: GPtr<u8>) -> i32 {
    let mut n: i32 = 1;
    let mut c = RwFrame::from(f).child().read();
    while let Some(cf) = c {
        let k = count_call(cf.ptr());
        c = cf.next().read();
        n = n.wrapping_add(k);
    }
    n
}

// ---- modelling matrix ----

/// `RwFrameTranslate` (0x7F0E30).
#[hook(addr = 0x7F0E30, conv = cdecl, name = "RwFrameTranslate", expect = "8B 44 24 0C 8B 4C 24 08")]
pub fn translate(f: GPtr<u8>, v: GPtr<u8>, op: i32) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    matrix_translate(frame.modelling().ptr(), v, op as u32);
    mark_dirty(frame);
    f
}

/// `RwFrameScale` (0x7F0ED0).
#[hook(addr = 0x7F0ED0, conv = cdecl, name = "RwFrameScale", expect = "8B 44 24 0C 8B 4C 24 08")]
pub fn scale(f: GPtr<u8>, v: GPtr<u8>, op: i32) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    matrix_scale(frame.modelling().ptr(), v, op);
    mark_dirty(frame);
    f
}

/// `RwFrameTransform` (0x7F0F70).
#[hook(addr = 0x7F0F70, conv = cdecl, name = "RwFrameTransform", expect = "8B 44 24 0C 8B 4C 24 08")]
pub fn transform(f: GPtr<u8>, m: GPtr<u8>, op: i32) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    matrix_transform(frame.modelling().ptr(), m, op as u32);
    mark_dirty(frame);
    f
}

/// `RwFrameRotate` (0x7F1010): the angle is forwarded as its raw dword.
#[hook(addr = 0x7F1010, conv = cdecl, name = "RwFrameRotate", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rotate(f: GPtr<u8>, axis: GPtr<u8>, angle: u32, op: i32) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    matrix_rotate(frame.modelling().ptr(), axis, f32::from_bits(angle), op as u32);
    mark_dirty(frame);
    f
}

/// `RwFrameSetIdentity` (0x7F10B0): identity rows; flags |= 0x20003 (other bits kept).
#[hook(addr = 0x7F10B0, conv = cdecl, name = "RwFrameSetIdentity", expect = "8B 44 24 04 B9 00 00 80 3F")]
pub fn set_identity(f: GPtr<u8>) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    store_identity_rows(frame.modelling());
    frame.modelling().flags().update(|v| v | MATRIX_IDENTITY);
    mark_dirty(frame);
    f
}

/// `RwFrameOrthoNormalize` (0x7F1170): in place.
#[hook(addr = 0x7F1170, conv = cdecl, name = "RwFrameOrthoNormalize", expect = "56 8B 74 24 08")]
pub fn ortho_normalize(f: GPtr<u8>) -> GPtr<u8> {
    let frame = RwFrame::from(f);
    let m = frame.modelling().ptr();
    matrix_ortho_normalize(m, m);
    mark_dirty(frame);
    f
}

/// `RwFrameForAllObjects` (0x7F1200): `cb(object, data)`, next link read before the callback.
#[hook(addr = 0x7F1200, conv = cdecl, name = "RwFrameForAllObjects", expect = "8B 44 24 04 53")]
pub fn for_all_objects(f: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let head = RwFrame::from(f).object_list().link();
    let mut l = head.next().get();
    while head != l {
        let n = l.next().get();
        if call_object_cb(cb, object_of_frame_link(l).ptr(), data).is_null() {
            break;
        }
        l = n;
    }
    f
}

// ---- plugins ----

/// `RwFrameRegisterPlugin` (0x7F1260).
#[hook(addr = 0x7F1260, conv = cdecl, name = "RwFrameRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    registry_add_plugin(frame_registry(), size, id, ctor, dtor, copy)
}

/// `RwFrameRegisterPluginStream` (0x807580).
#[hook(addr = 0x807580, conv = cdecl, name = "RwFrameRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    registry_add_plugin_stream(frame_registry(), id, read, write, get_size)
}

// ---- RwObjectHasFrame ----

/// `_rwObjectHasFrameSetFrame` (0x804EF0): unlink from the old frame, link at the head of the new
/// frame's object list and mark it dirty. EAX on return is not meaningful in the original (void here).
#[hook(addr = 0x804EF0, conv = cdecl, name = "_rwObjectHasFrameSetFrame", expect = "8B 4C 24 04 8B 41 04")]
pub fn object_has_frame_set_frame(obj: GPtr<u8>, frame: GPtr<u8>) {
    let obj = RwObjectHasFrame::from(obj);
    if obj.object().parent().read() != GPtr::NULL {
        unlink_link(obj.frame());
    }
    obj.object().parent().write(frame);
    if frame.is_null() {
        return;
    }
    let list = RwFrame::from(frame).object_list().link();
    let link = obj.frame();
    let old = list.next().read();
    link.prev().set(list);
    link.next().write(old);
    list.next().get().prev().set(link);
    list.next().set(link);
    update_objects_call(frame);
}

/// `_rwObjectHasFrameReleaseFrame` (0x804F40): unlink only; `parent` is kept. Returns EAX = obj.
#[hook(addr = 0x804F40, conv = cdecl, name = "_rwObjectHasFrameReleaseFrame", expect = "8B 44 24 04 8B 48 04")]
pub fn object_has_frame_release_frame(obj: GPtr<u8>) -> GPtr<u8> {
    let o = RwObjectHasFrame::from(obj);
    if o.object().parent().read() != GPtr::NULL {
        unlink_link(o.frame());
    }
    obj
}

// ---- frame lists ----

/// `RwFrameListSetAutoUpdate` (0x807570). Returns EAX = the value.
#[hook(addr = 0x807570, conv = cdecl, name = "RwFrameListSetAutoUpdate", expect = "8B 44 24 04 A3 A8 26 8E 00")]
pub fn frame_list_set_auto_update(v: i32) -> i32 {
    FRAME_LIST_AUTO_UPDATE.set(v);
    v
}

/// The frame at `i` of the list's array (the array pointer read again on every call).
fn list_frame(list: RwFrameList, i: i32) -> Field<GPtr<u8>> {
    Field::at(list.frames().read().byte_add((i as isize) * 4))
}

/// `_rwFrameListDeinitialize` (0x807720): frees the frame array when `numFrames != 0`; frames stay.
#[hook(addr = 0x807720, conv = cdecl, name = "_rwFrameListDeinitialize", expect = "56 8B 74 24 08")]
pub fn frame_list_deinitialize(list: GPtr<u8>) -> GPtr<u8> {
    let l = RwFrameList::from(list);
    if l.num_frames().read() != 0 {
        rw_free(l.frames().read());
    }
    list
}

/// `_rwFrameListStreamRead` (0x807970). `numFrames` is the local read from the stream (not re-read
/// from the list); a parent index is not bounds-checked; frames created before a read failure leak.
/// The three matrix tests compare the callees' ST0 results (received as f64; exact under the game's
/// 24-bit precision control) with 0.01f / 0.99f.
#[hook(addr = 0x807970, conv = cdecl, name = "_rwFrameListStreamRead", expect = "83 EC 4C 8D 44 24 04")]
pub fn frame_list_stream_read(s: GPtr<u8>, list: GPtr<u8>) -> GPtr<u8> {
    let frame_list = RwFrameList::from(list);
    let mut version = [0u32; 1];
    let mut length = [0u32; 1];
    if stream_find_chunk(
        s,
        1,
        GPtr::from_raw(length.as_mut_ptr()),
        GPtr::from_raw(version.as_mut_ptr()),
    ) == 0
    {
        return GPtr::NULL;
    }
    let v = version[0];
    if !(0x34000..=0x36003).contains(&v) {
        error1(0x8000_0004);
        return GPtr::NULL;
    }
    let mut nf_buf = [0i32; 1];
    if stream_read(s, GPtr::from_raw(nf_buf.as_mut_ptr()).cast(), 4) != 4 {
        return GPtr::NULL;
    }
    let nf = nf_buf[0];
    frame_list.num_frames().write(nf);
    let frames = rw_malloc((nf as u32).wrapping_shl(2), 0x3000E);
    frame_list.frames().write(frames);
    if frames.is_null() {
        error2(0x8000_0013, (nf as u32).wrapping_mul(4));
        return GPtr::NULL;
    }
    let mut buf = [0u32; 14];
    let mut i: i32 = 0;
    while i < nf {
        if stream_read(s, GPtr::from_raw(buf.as_mut_ptr()).cast(), 0x38) != 0x38 {
            rw_free(frame_list.frames().read());
            return GPtr::NULL;
        }
        let fr = create_call();
        if fr.is_null() {
            rw_free(frame_list.frames().read());
            return GPtr::NULL;
        }
        let m = RwFrame::from(fr).modelling();
        for (row, v) in [m.right(), m.up(), m.forward(), m.pos()].into_iter().enumerate() {
            v.x().bits().write(buf[row * 3]);
            v.y().bits().write(buf[row * 3 + 1]);
            v.z().bits().write(buf[row * 3 + 2]);
        }
        let tol = MATRIX_ERROR_TOL as f64;
        let ok = matrix_normal_error(m.ptr()) <= tol
            && matrix_orthogonal_error(m.ptr()) <= tol
            && matrix_determinant(m.ptr()) >= MATRIX_DET_MIN as f64;
        let mask = if ok { !MATRIX_INTERNAL_IDENTITY } else { !MATRIX_IDENTITY };
        m.flags().update(|f| f & mask);
        list_frame(frame_list, i).write(fr);
        let pi = buf[12] as i32;
        if pi >= 0 {
            let auto = FRAME_LIST_AUTO_UPDATE.get();
            let p = list_frame(frame_list, pi).read();
            if auto != 0 {
                add_child_call(p, fr);
            } else {
                add_child_no_update_call(p, fr);
            }
        }
        i += 1;
    }
    let mut i: i32 = 0;
    while i < nf {
        let fr = list_frame(frame_list, i).read();
        if registry_read_data_chunks(frame_registry(), s, fr).is_null() {
            destroy_hierarchy_call(list_frame(frame_list, 0).read());
            rw_free(frame_list.frames().read());
            return GPtr::NULL;
        }
        i += 1;
    }
    list
}

// ---- dirty list sync ----

/// `RwMatrixMultiply(&f->ltm, &f->modelling, &f->parent->ltm)`.
fn multiply_ltm(f: RwFrame) {
    matrix_multiply(f.ltm().ptr(), f.modelling().ptr(), f.parent().get().ltm().ptr());
}

/// `_rwFrameSyncDirty` (0x809550): syncs every root in the dirty list, then empties the list (frames are
/// not unlinked one by one). The root's flags are written from the snapshot taken before its sync.
#[hook(addr = 0x809550, conv = cdecl, name = "_rwFrameSyncDirty", expect = "83 EC 10 A1 24 7B C9 00")]
pub fn sync_dirty() -> u32 {
    let head = dirty_list();
    let mut link = head.next().get();
    while head != link {
        let fr = frame_of_dirty_link(link);
        let fl = flags(fr) as u32;
        if fl & HIERARCHY_SYNC_LTM as u32 != 0 {
            let inh = fl & SUBTREE_SYNC_LTM as u32;
            if inh != 0 {
                copy_matrix(fr.ltm(), fr.modelling());
            }
            sync_objects(fr);
            let mut c = fr.child().read();
            while let Some(cf) = c {
                let sub = flags(cf) as u32 | inh;
                if sub & SUBTREE_SYNC_LTM as u32 != 0 {
                    multiply_ltm(cf);
                }
                sync_objects(cf);
                let k = cf.child().read();
                set_flags(cf, flags(cf) & !SUBTREE_SYNC);
                sync_dirty_ltm_call(k.into(), sub);
                c = cf.next().read();
            }
        } else {
            sync_objects(fr);
            let mut c = fr.child().read();
            while let Some(cf) = c {
                sync_objects(cf);
                let k = cf.child().read();
                set_flags(cf, flags(cf) & !SUBTREE_SYNC_OBJ);
                sync_dirty_objects_call(k.into());
                c = cf.next().read();
            }
        }
        set_flags(fr, (fl & 0xF0) as u8);
        link = link.next().get();
    }
    dirty_list().next().set(dirty_list());
    rw_globals().dirty_frame_list().link().prev().set(dirty_list());
    1
}

/// `_rwFrameSyncDirtyLTM` (0x809700): siblings loop with recursion into children.
#[hook(addr = 0x809700, conv = cdecl, name = "_rwFrameSyncDirtyLTM", expect = "56 8B 74 24 08")]
pub fn sync_dirty_ltm(f: GPtr<u8>, parent_flags: u32) {
    let mut f: Option<RwFrame> = f.into();
    while let Some(fr) = f {
        let sub = flags(fr) as u32 | parent_flags;
        if sub & SUBTREE_SYNC_LTM as u32 != 0 {
            multiply_ltm(fr);
        }
        sync_objects(fr);
        set_flags(fr, flags(fr) & !SUBTREE_SYNC);
        sync_dirty_ltm_call(fr.child().read().into(), sub);
        f = fr.next().read();
    }
}

/// `_rwFrameSyncDirtyObjects` (0x809780).
#[hook(addr = 0x809780, conv = cdecl, name = "_rwFrameSyncDirtyObjects", expect = "55 8B 6C 24 08")]
pub fn sync_dirty_objects(f: GPtr<u8>) {
    let mut f: Option<RwFrame> = f.into();
    while let Some(fr) = f {
        sync_objects(fr);
        set_flags(fr, flags(fr) & !SUBTREE_SYNC_OBJ);
        sync_dirty_objects_call(fr.child().read().into());
        f = fr.next().read();
    }
}

/// `_rwFrameSyncHierarchyLTM` (0x8097D0): LTMs only; the root keeps HIERARCHYSYNCOBJ (stays in the
/// dirty list). Its flags are written from the snapshot.
#[hook(addr = 0x8097D0, conv = cdecl, name = "_rwFrameSyncHierarchyLTM", expect = "55 8B 6C 24 08")]
pub fn sync_hierarchy_ltm(r: GPtr<u8>) {
    let r = RwFrame::from(r);
    let fl = flags(r) as u32;
    if fl & SUBTREE_SYNC_LTM as u32 != 0 {
        copy_matrix(r.ltm(), r.modelling());
    }
    let mut c = r.child().read();
    while let Some(cf) = c {
        let sub = flags(cf) as u32 | fl;
        if sub & SUBTREE_SYNC_LTM as u32 != 0 {
            multiply_ltm(cf);
            set_flags(cf, flags(cf) & !SUBTREE_SYNC_LTM);
        }
        sync_hierarchy_ltm_recurse_call(cf.child().read().into(), sub);
        c = cf.next().read();
    }
    set_flags(r, (fl & !(HIERARCHY_SYNC_LTM | SUBTREE_SYNC_LTM) as u32) as u8);
}

/// `_rwFrameSyncHierarchyLTMRecurse` (0x809850).
#[hook(addr = 0x809850, conv = cdecl, name = "_rwFrameSyncHierarchyLTMRecurse", expect = "56 8B 74 24 08")]
pub fn sync_hierarchy_ltm_recurse(f: GPtr<u8>, parent_flags: u32) {
    let mut f: Option<RwFrame> = f.into();
    while let Some(fr) = f {
        let sub = flags(fr) as u32 | parent_flags;
        if sub & SUBTREE_SYNC_LTM as u32 != 0 {
            multiply_ltm(fr);
            set_flags(fr, flags(fr) & !SUBTREE_SYNC_LTM);
        }
        sync_hierarchy_ltm_recurse_call(fr.child().read().into(), sub);
        f = fr.next().read();
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_MODULE_OPEN,
    HOOK_MODULE_CLOSE,
    HOOK_CLONE_AND_LINK_CLONES,
    HOOK_CLONE_RECURSE,
    HOOK_PURGE_CLONE,
    HOOK_CLONE_HIERARCHY,
    HOOK_DIRTY,
    HOOK_INTERNAL_INIT,
    HOOK_CREATE,
    HOOK_FRAME_INIT,
    HOOK_FRAME_DEINIT,
    HOOK_DESTROY,
    HOOK_DESTROY_RECURSE,
    HOOK_DESTROY_HIERARCHY,
    HOOK_UPDATE_OBJECTS,
    HOOK_GET_LTM,
    HOOK_GET_ROOT,
    HOOK_ADD_CHILD_NO_UPDATE,
    HOOK_ADD_CHILD,
    HOOK_REMOVE_CHILD,
    HOOK_FOR_ALL_CHILDREN,
    HOOK_COUNT,
    HOOK_TRANSLATE,
    HOOK_SCALE,
    HOOK_TRANSFORM,
    HOOK_ROTATE,
    HOOK_SET_IDENTITY,
    HOOK_ORTHO_NORMALIZE,
    HOOK_FOR_ALL_OBJECTS,
    HOOK_REGISTER_PLUGIN,
    HOOK_REGISTER_PLUGIN_STREAM,
    HOOK_OBJECT_HAS_FRAME_SET_FRAME,
    HOOK_OBJECT_HAS_FRAME_RELEASE_FRAME,
    HOOK_FRAME_LIST_SET_AUTO_UPDATE,
    HOOK_FRAME_LIST_DEINITIALIZE,
    HOOK_FRAME_LIST_STREAM_READ,
    HOOK_SYNC_DIRTY,
    HOOK_SYNC_DIRTY_LTM,
    HOOK_SYNC_DIRTY_OBJECTS,
    HOOK_SYNC_HIERARCHY_LTM,
    HOOK_SYNC_HIERARCHY_LTM_RECURSE,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = FRAME_GLOBALS;
