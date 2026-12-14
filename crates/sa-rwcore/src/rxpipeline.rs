//! Rx heap and the pipeline module's open/close (PORT-RW-1 follow-up, written for the native boot).
//! Ported from the 1.0 US bytes; RW has no gta-reversed source.
//!
//! `RxHeap` (0x1C): +0 superBlockSize, +4 head block, +8 first free header, +0xC entry array
//! (8 bytes per entry: +0 size, +4 header), +0x10 entries allocated, +0x14 entries used, +0x18 dirty.
//! Heap block (`rwmalloc(size + 0x8B)`): +0 memory (block + 0x8B rounded down to 0x80), +4 size,
//! +8 next block. Header (0x20 bytes at the start and at the end of a block's memory): +0 prev,
//! +4 next, +8 size, +0xC entry.
//!
//! Pipeline module `P = G + [0xC9BC60]` (the offset is written by the pipe engine module, engine.rs):
//! +0 pipeline freelist, +4 default `RxRenderStateVector` (0x2C), +0x30, +0x34, +0x38 max nodes.

use sa_core::view::{Field, View};
use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{error1, error2, p8, rd, rw_free, rw_globals, rw_malloc, rw_memory_alloc, rw_memory_free, rw_realloc, wr};
use crate::engine::pipe_globals;
use crate::views::{
    RwSList, RxHeap, RxHeapBlockHeader, RxHeapFreeBlock, RxHeapSuperBlockDescriptor, RxPipeline, RxPipelineNode,
    RxRenderStateVector,
};

sa_core::globals! {
    list RX_GLOBALS;
    /// `_rxPipelineOpen` done flag
    pub static PIPELINE_OPEN @ 0xC9A6AC: u32 = 0;
    /// The global `RxHeap*` created by `_rxPipelineOpen`
    pub static RX_HEAP_GLOBAL @ 0xC9A6B0: u32 = 0;
    /// Static space of the pipeline freelist (`RwFreeList`, 0x24 bytes)
    pub static PIPELINE_FREELIST_SPACE @ 0xC9A688: [u32; 9] = [0; 9];
    /// Global heap size passed to `RxHeapCreate` (0x1000)
    pub static RX_HEAP_INITIAL_SIZE @ 0x8E2698: u32 = 0x1000;
    /// Default max nodes per pipeline, stored at `P + 0x38` (0x40)
    pub static PIPELINE_MAX_NODES @ 0x8E269C: u32 = 0x40;
    /// Pipeline freelist entries per block (0x40)
    pub static PIPELINE_FL_PER_BLOCK @ 0x8E26A0: u32 = 0x40;
    /// Pipeline freelist preallocated blocks (1)
    pub static PIPELINE_FL_PREALLOC @ 0x8E26A4: u32 = 1;
}

use crate::bindings::free_list_create_prealloc;
use crate::bindings::free_list_destroy;
use crate::bindings::heap_add_block as heap_add_block_call;
use crate::bindings::heap_new_entry as heap_new_entry_call;
use crate::bindings::node_destroy_call as pipeline_node_destroy_recurse;
orig! {
    /// `RxHeapCreate(size)` (0x809F90)
    fn rx_heap_create_call(size: u32) -> GPtr<u8> = cdecl 0x809F90 => rx_heap_create;
    /// `RxHeapDestroy(heap)` (0x809F30)
    fn rx_heap_destroy_call(heap: GPtr<u8>) = cdecl 0x809F30 => rx_heap_destroy;
    /// `RxRenderStateVectorSetDefaultRenderStateVector(rsvp)` (0x80EA40)
    fn rsv_set_default_call(rsvp: GPtr<u8>) -> GPtr<u8> = cdecl 0x80EA40 => rx_render_state_vector_set_default;
}

use sa_core::field::addr32 as a32;

/// The pipeline freelist of the pipe module, whose address is recomputed on every access as the original
/// reloads both globals.
fn pipes_free_list() -> Field<u32> {
    pipe_globals().pipes_free_list().bits()
}

/// `_rxPipelineOpen` (0x804FE0): creates the global Rx heap (`RxHeapCreate([0x8E2698])`), the
/// pipeline freelist (entry 0x34, hint 0x40409, static space 0xC9A688; failure destroys the heap),
/// stores the default max node count at `P+0x38`, sets the default render-state vector at `P+4`,
/// clears `P+0x34` / `P+0x30` and sets the open flag. Quirk kept: when the flag is already set it
/// returns FALSE (not TRUE) and changes nothing.
#[hook(addr = 0x804FE0, conv = cdecl, name = "_rxPipelineOpen", expect = "A1 AC A6 C9 00")]
pub fn rx_pipeline_open() -> i32 {
    if PIPELINE_OPEN.get() != 0 {
        return 0;
    }
    let heap = rx_heap_create_call(RX_HEAP_INITIAL_SIZE.get());
    RX_HEAP_GLOBAL.set(a32(heap));
    if heap.is_null() {
        return 0;
    }
    let fl = free_list_create_prealloc(
        0x34,
        PIPELINE_FL_PER_BLOCK.get(),
        4,
        PIPELINE_FL_PREALLOC.get(),
        PIPELINE_FREELIST_SPACE.ptr().cast(),
        0x40409,
    );
    pipes_free_list().write(a32(fl));
    if pipes_free_list().read() == 0 {
        rx_heap_destroy_call(p8(RX_HEAP_GLOBAL.get()));
        RX_HEAP_GLOBAL.set(0);
        return 0;
    }
    pipe_globals().max_nodes_per_pipe().write(PIPELINE_MAX_NODES.get());
    rsv_set_default_call(pipe_globals().default_render_state().ptr());
    pipe_globals().all_pipelines().link().prev().bits().write(0);
    pipe_globals().all_pipelines().link().next().bits().write(0);
    PIPELINE_OPEN.set(1);
    1
}

/// `_rxPipelineClose` (0x804F60): when open, destroys the pipeline freelist (`P+0` = NULL) and the
/// global heap, then clears the heap pointer and the open flag. Always returns TRUE.
#[hook(addr = 0x804F60, conv = cdecl, name = "_rxPipelineClose", expect = "A1 AC A6 C9 00")]
pub fn rx_pipeline_close() -> i32 {
    if PIPELINE_OPEN.get() != 0 {
        free_list_destroy(p8(pipes_free_list().read()));
        pipes_free_list().write(0);
        rx_heap_destroy_call(p8(RX_HEAP_GLOBAL.get()));
        RX_HEAP_GLOBAL.set(0);
        PIPELINE_OPEN.set(0);
    }
    1
}

/// `RxHeapDestroy(heap)` (0x809F30): frees the entry array (and clears it), every block of the
/// block list, then the heap. NULL is ignored.
#[hook(addr = 0x809F30, conv = cdecl, name = "RxHeapDestroy", expect = "57 8B 7C 24 08")]
pub fn rx_heap_destroy(heap: GPtr<u8>) {
    if heap.is_null() {
        return;
    }
    let h = RxHeap::from(heap);
    let e = h.free_blocks().bits().read();
    if e != 0 {
        rw_free(p8(e));
        h.free_blocks().bits().write(0);
    }
    let mut b = h.head().bits().read();
    while b != 0 {
        let next = RxHeapSuperBlockDescriptor::from(p8(b)).next().bits().read();
        rw_free(p8(b));
        b = next;
    }
    rw_free(heap);
}

/// `RxHeapCreate(size)` (0x809F90): size at least 0x400, rounded up to 0x20 (then at least 0x80);
/// heap struct `rwmalloc(0x1C, 0x40409)`, first block `rwmalloc(size + 0x8B, 0x1040409)` with its
/// memory 0x80-aligned. Then the inlined reset as the bytes do it: the loop over the blocks after the
/// head (always empty here: the new block's `next` is 0), then `_rxHeapAddBlock(head, prev, heap)`;
/// `heap+8` = the head block's memory when no previous block was added; dirty flag cleared. On a
/// failed add both allocations are freed. Returns the heap or NULL.
#[hook(addr = 0x809F90, conv = cdecl, name = "RxHeapCreate", expect = "53 55 56 57 8B 7C 24 14")]
pub fn rx_heap_create(size: u32) -> GPtr<u8> {
    let mut sz = if size < 0x400 { 0x400 } else { size };
    let heap = rw_malloc(0x1C, 0x40409);
    if heap.is_null() {
        return GPtr::NULL;
    }
    sz = sz.wrapping_add(0x1F) & !0x1F;
    if sz < 0x80 {
        sz = 0x80;
    }
    let blk = rw_malloc(sz.wrapping_add(0x8B), 0x1040409);
    if blk.is_null() {
        rw_free(heap);
        return GPtr::NULL;
    }
    let mem = a32(blk).wrapping_add(0x8B) & !0x7F;
    let (block, h) = (RxHeapSuperBlockDescriptor::from(blk), RxHeap::from(heap));
    block.size().write(sz);
    block.next().bits().write(0);
    block.start().write(p8(mem));
    h.super_block_size().write(sz);
    h.head().bits().write(a32(blk));
    h.free_blocks().bits().write(0);
    h.entries_alloced().write(0);
    h.dirty().write(1);
    h.entries_used().write(0);
    let mut prev: u32 = 0;
    let mut b = block.next().bits().read();
    let fail = |blk: GPtr<u8>, heap: GPtr<u8>| {
        rw_free(blk);
        rw_free(heap);
        GPtr::NULL
    };
    while b != 0 {
        if heap_add_block_call(p8(b), p8(prev), heap) == 0 {
            return fail(blk, heap);
        }
        let block = RxHeapSuperBlockDescriptor::from(p8(b));
        if prev == 0 {
            h.head_block().bits().write(block.start().bits().read());
        }
        prev = b;
        b = block.next().bits().read();
    }
    let head = p8(h.head().bits().read());
    if heap_add_block_call(head, p8(prev), heap) == 0 {
        return fail(blk, heap);
    }
    if prev == 0 {
        h.head_block().bits().write(RxHeapSuperBlockDescriptor::from(head).start().bits().read());
    }
    h.dirty().write(0);
    heap
}

/// `_rxHeapAddBlock(block, prevBlock, heap)` (0x809BF0, catalogue `FUN_00809bf0`): takes a free
/// entry; clears the first four words of the block's memory and copies its first 0x20 bytes to the
/// end header (`mem + size - 0x20`); one free header at `mem + 0x20` spanning to the end header,
/// linked both ways, with size `size - 0x60` and the entry; entry = {that size, header}. With a
/// previous block, its end header's `next` and this block's start header's `prev` link the two.
/// Returns FALSE when no entry could be had.
#[hook(addr = 0x809BF0, conv = cdecl, name = "FUN_00809bf0", expect = "8B 44 24 0C 56")]
pub fn rx_heap_add_block(block: GPtr<u8>, prev: GPtr<u8>, heap: GPtr<u8>) -> i32 {
    let entry = heap_new_entry_call(heap);
    if entry.is_null() {
        return 0;
    }
    const HEADER_SIZE: u32 = RxHeapBlockHeader::SIZE as u32;
    let block = RxHeapSuperBlockDescriptor::from(block);
    let mem = block.start().read();
    let size = block.size().read();
    let end = p8(a32(mem).wrapping_add(size).wrapping_sub(HEADER_SIZE));
    let first = RxHeapBlockHeader::from(mem);
    first.prev().bits().write(0);
    first.next().bits().write(0);
    first.size().write(0);
    first.free_entry().bits().write(0);
    for i in 0..8isize {
        wr::<u32>(end, i * 4, rd::<u32>(mem, i * 4));
    }
    let h = mem.byte_add(HEADER_SIZE as isize);
    let (free_header, last, entry_view) = (RxHeapBlockHeader::from(h), RxHeapBlockHeader::from(end), RxHeapFreeBlock::from(entry));
    first.next().bits().write(a32(h));
    free_header.prev().bits().write(a32(mem));
    free_header.next().bits().write(a32(end));
    last.prev().bits().write(a32(h));
    let free = a32(end).wrapping_sub(a32(h)).wrapping_sub(HEADER_SIZE);
    free_header.free_entry().bits().write(a32(entry));
    free_header.size().write(free);
    entry_view.header().bits().write(a32(h));
    entry_view.size().write(free_header.size().read());
    if !prev.is_null() {
        let prev = RxHeapSuperBlockDescriptor::from(prev);
        let psize = prev.size().read();
        let pmem = prev.start().bits().read();
        let pend = p8(psize.wrapping_add(pmem).wrapping_sub(HEADER_SIZE));
        RxHeapBlockHeader::from(pend).next().bits().write(a32(mem));
        first.prev().bits().write(a32(pend));
    }
    1
}

/// `_rxHeapGetEntry(heap)` (0x8099F0, catalogue `FUN_008099f0`): the next free slot of the entry
/// array. When it is full, the allocation grows by 0x20 entries (`rwrealloc(array, n * 8,
/// 0x1030409)`, the count is stored before the call); on failure `{1, E_RW_NOMEM(n * 8)}` is reported,
/// the count is reduced again and NULL returned; when the array moved, every used entry's header gets
/// its entry pointer back. Returns `&array[used++]`, or NULL when the array is NULL.
#[hook(addr = 0x8099F0, conv = cdecl, name = "FUN_008099f0", expect = "83 EC 08 53 56")]
pub fn rx_heap_new_entry(heap: GPtr<u8>) -> GPtr<u8> {
    const ENTRY_SIZE: u32 = RxHeapFreeBlock::SIZE as u32;
    let h = RxHeap::from(heap);
    let used = h.entries_used().read();
    let alloced = h.entries_alloced().read();
    let mut arr = h.free_blocks().bits().read();
    if alloced <= used {
        let n = alloced.wrapping_add(0x20);
        h.entries_alloced().write(n);
        arr = a32(rw_realloc(p8(arr), n << 3, 0x1030409));
        if arr == 0 {
            error2(0x8000_0013, h.entries_alloced().read() << 3);
            h.entries_alloced().write(h.entries_alloced().read().wrapping_sub(0x20));
            return GPtr::NULL;
        }
        if arr != h.free_blocks().bits().read() && used != 0 {
            let mut e = arr;
            let mut k = used;
            while k != 0 {
                let hdr = RxHeapFreeBlock::from(p8(e)).header().get();
                hdr.free_entry().bits().write(e);
                e = e.wrapping_add(ENTRY_SIZE);
                k -= 1;
            }
        }
        h.free_blocks().bits().write(arr);
    }
    if arr == 0 {
        return GPtr::NULL;
    }
    let n = h.entries_used().read();
    let r = arr.wrapping_add(n.wrapping_mul(ENTRY_SIZE));
    h.entries_used().write(n.wrapping_add(1));
    p8(r)
}

/// `RxRenderStateVectorSetDefaultRenderStateVector(rsvp)` (0x80EA40): NULL reports
/// `{1, E_RW_NULLP}` (0x80000016). While the engine is started (`G+0x150 == 3`) the module's default
/// vector (`P+4`, 11 words) is copied into `rsvp`. Otherwise only the module's own vector may be set
/// (anything else reports `{1, 0x80000018}`): flags 7, shade 2, src/dest blend 5/6, raster NULL,
/// address U/V 1/1, filter 2, border and fog colour 0xFFFFFFFF, fog type 0. Returns `rsvp`, or NULL.
#[hook(addr = 0x80EA40, conv = cdecl, name = "RxRenderStateVectorSetDefaultRenderStateVector", expect = "8B 44 24 04 83 EC 08")]
pub fn rx_render_state_vector_set_default(rsvp: GPtr<u8>) -> GPtr<u8> {
    if rsvp.is_null() {
        error1(0x8000_0016);
        return GPtr::NULL;
    }
    let started = rw_globals().engine_status().read() == 3;
    let def = pipe_globals().default_render_state().ptr();
    if started {
        for i in 0..11isize {
            wr::<u32>(rsvp, i * 4, rd::<u32>(def, i * 4));
        }
        return rsvp;
    }
    if rsvp != def {
        error1(0x8000_0018);
        return GPtr::NULL;
    }
    let v = RxRenderStateVector::from(rsvp);
    v.texture_raster().bits().write(0);
    v.shade_mode().write(2);
    v.filter_mode().write(2);
    v.fog_type().write(0);
    v.flags().write(7);
    v.src_blend().write(5);
    v.dest_blend().write(6);
    v.address_mode_u().write(1);
    v.address_mode_v().write(1);
    Field::<u32>::at(v.border_color().ptr()).write(0xFFFF_FFFF);
    Field::<u32>::at(v.fog_color().ptr()).write(0xFFFF_FFFF);
    rsvp
}

/// `_rwSListCreate(entrySize, hint)` (0x809160): list struct `rwmalloc(0x10, 0x30000)` (failure:
/// `{1, E_RW_NOMEM(0x10)}`), +0xC entry size, +4 count 0, +8 capacity 0x14, +0 entries
/// `rwmalloc(entrySize * 20, hint | 0x1000000)` (failure: `{1, E_RW_NOMEM(capacity * size)}`, struct
/// freed). Returns the list or NULL.
#[hook(addr = 0x809160, conv = cdecl, name = "_rwSListCreate", expect = "A1 24 7B C9 00")]
pub fn rw_slist_create(entry_size: u32, hint: u32) -> GPtr<u8> {
    let s = rw_malloc(0x10, 0x30000);
    if s.is_null() {
        error2(0x8000_0013, 0x10);
        return GPtr::NULL;
    }
    let list = RwSList::from(s);
    list.entry_size().write(entry_size as i32);
    list.num_entries().write(0);
    list.num_entries_allocated().write(0x14);
    let p = rw_malloc(entry_size.wrapping_mul(20), hint | 0x0100_0000);
    list.entries().write(p);
    if p.is_null() {
        error2(0x8000_0013, (list.num_entries_allocated().read() as u32).wrapping_mul(list.entry_size().read() as u32));
        rw_free(s);
        return GPtr::NULL;
    }
    s
}

/// `_rwSListDestroy(list)` (0x809440): frees the entries when both the pointer and the capacity are
/// non-zero (and clears them), then the struct. Returns TRUE.
#[hook(addr = 0x809440, conv = cdecl, name = "_rwSListDestroy", expect = "56 8B 74 24 08")]
pub fn rw_slist_destroy(s: GPtr<u8>) -> i32 {
    let list = RwSList::from(s);
    let e = list.entries().bits().read();
    if e != 0 && list.num_entries_allocated().read() != 0 {
        rw_free(p8(e));
        list.entries().bits().write(0);
        list.num_entries_allocated().write(0);
    }
    rw_free(s);
    1
}

/// `RxPipelineCreate()` (0x8057B0): a pipeline from the module freelist (`G->memoryAlloc(P+0,
/// 0x30409)`), its 13 words cleared; on failure `{1, E_RW_NOMEM(0x34)}` and NULL.
#[hook(addr = 0x8057B0, conv = cdecl, name = "RxPipelineCreate", expect = "A1 24 7B C9 00")]
pub fn rx_pipeline_create() -> GPtr<u8> {
    let p = rw_memory_alloc(p8(pipes_free_list().read()), 0x30409);
    if p.is_null() {
        error2(0x8000_0013, 0x34);
        return GPtr::NULL;
    }
    for k in 0..13isize {
        wr::<u32>(p, k * 4, 0);
    }
    RxPipeline::from(p).locked().write(0);
    p
}

/// `_rxPipelineDestroy(pipeline)` (0x805820): NULL is ignored; each of the `numNodes` (+4) nodes
/// (0x28 bytes from +8) goes through `_rxPipelineNodeDestroyRecurse(node, pipeline)`, the node pointer
/// is cleared, the cluster/scratch block (+0x20) is freed when present (+0x20, +0x24 cleared) and the
/// pipeline returns to the module freelist.
#[hook(addr = 0x805820, conv = cdecl, name = "_rxPipelineDestroy", expect = "56 8B 74 24 08")]
pub fn rx_pipeline_destroy(p: GPtr<u8>) {
    if p.is_null() {
        return;
    }
    let pipe = RxPipeline::from(p);
    let n = pipe.num_nodes().read();
    let mut node = pipe.nodes().read();
    let mut k = n;
    while k != 0 {
        pipeline_node_destroy_recurse(GPtr::<u8>::addr(p8(node)) as u32, p.addr() as u32);
        node = node.wrapping_add(RxPipelineNode::SIZE as u32);
        k -= 1;
    }
    let b = pipe.super_block().read();
    pipe.nodes().write(0);
    if b != 0 {
        rw_free(p8(b));
        pipe.super_block().write(0);
        pipe.super_block_size().write(0);
    }
    rw_memory_free(p8(pipes_free_list().read()), p);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RX_PIPELINE_OPEN,
    HOOK_RX_PIPELINE_CLOSE,
    HOOK_RX_HEAP_DESTROY,
    HOOK_RX_HEAP_CREATE,
    HOOK_RX_HEAP_ADD_BLOCK,
    HOOK_RX_HEAP_NEW_ENTRY,
    HOOK_RX_RENDER_STATE_VECTOR_SET_DEFAULT,
    HOOK_RW_SLIST_CREATE,
    HOOK_RW_SLIST_DESTROY,
    HOOK_RX_PIPELINE_CREATE,
    HOOK_RX_PIPELINE_DESTROY,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = RX_GLOBALS;
