//! `RxPipelineExecute` and the Rx heap / packet helpers it needs (batch `std9-rw-1`), ported from the 1.0 US bytes (RW
//! has no gta-reversed source). The heap layout is in `rxpipeline.rs`. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::View;
use sa_core::{hook, orig};

use crate::common::p8;
use crate::rxpipeline::RX_HEAP_GLOBAL;
use crate::views::{
    RxHeap, RxHeapBlockHeader, RxHeapFreeBlock, RxHeapSuperBlockDescriptor, RxNodeDefinition, RxPacket,
    RxPipeline, RxPipelineNode, RxPipelineNodeParam,
};

sa_core::globals! {
    list EXEC_GLOBALS;
    /// The pipeline being executed
    static EXEC_PIPELINE @ 0xC9BC40: u32 = 0;
    /// The execution's result (cleared by a failing node body)
    static EXEC_EXIT_CODE @ 0xC9BC48: u32 = 0;
    /// The `RxPipelineNodeParam` handed to the first node body
    static EXEC_PARAMS @ 0xC9BC50: [u32; 2] = [0; 2];
}

fn exec_params() -> RxPipelineNodeParam {
    RxPipelineNodeParam::from(EXEC_PARAMS.ptr().cast::<u8>())
}

use crate::bindings::heap_add_block;
use crate::bindings::heap_new_entry;
orig! {
    /// `_rxHeapReset(heap)` (0x809EC0)
    fn heap_reset_call(heap: GPtr<u8>) -> i32 = cdecl 0x809EC0 => rx_heap_reset;
    /// `RxHeapFree(heap, block)` (0x8098B0)
    fn heap_free_call(heap: GPtr<u8>, block: GPtr<u8>) = cdecl 0x8098B0 => rx_heap_free;
    /// `_rxPacketDestroy(packet)` (0x80F070)
    fn packet_destroy_call(packet: GPtr<u8>) = cdecl 0x80F070 => rx_packet_destroy;
    /// A pipeline node's body (`nodeDef->nodeMethods.nodeBody`, `RwBool (*)(RxPipelineNode*, const RxPipelineNodeParam*)`)
    fn node_body(f: u32, node: GPtr<u8>, params: GPtr<u8>) -> i32 = cdecl dyn => unported;
}

/// `_rxHeapReset(heap)` (0x809EC0, cdecl): entries used (+0x14) = 0; every block after the head (+4, linked by +8) and
/// then the head block are re-added (`_rxHeapAddBlock(block, previous, heap)`), the first one's memory becoming the
/// first free header (+8); a failing add returns FALSE at once. Dirty (+0x18) = 0; TRUE.
#[hook(addr = 0x809EC0, conv = cdecl, name = "_rxHeapReset", expect = "53 8B 5C 24 08 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn rx_heap_reset(heap: GPtr<u8>) -> i32 {
    let rx = RxHeap::from(heap);
    rx.entries_used().write(0);
    let mut prev = GPtr::<u8>::NULL;
    let mut b = p8(rx.head().get().next().bits().read());
    while !b.is_null() {
        if heap_add_block(b, prev, heap) == 0 {
            return 0;
        }
        if prev.is_null() {
            rx.head_block().bits().write(RxHeapSuperBlockDescriptor::from(b).start().read().addr() as u32);
        }
        prev = b;
        b = p8(RxHeapSuperBlockDescriptor::from(b).next().bits().read());
    }
    let head = p8(rx.head().bits().read());
    if heap_add_block(head, prev, heap) == 0 {
        return 0;
    }
    if prev.is_null() {
        rx.head_block().bits().write(RxHeapSuperBlockDescriptor::from(head).start().read().addr() as u32);
    }
    rx.dirty().write(0);
    1
}

/// `RxHeapFree(heap, block)` (0x8098B0, cdecl): the header `h` sits 0x20 bytes before `block` (+0 prev, +4 next, +8
/// size, +0xC free entry). Both neighbours free: the next one's entry is replaced by the last used entry (whose header
/// gets the new slot; entries used - 1), the previous header absorbs `h` and the next (`size += h.size + next.size +
/// 0x40`, its entry's size updated) and links past them. Only the previous free: it absorbs `h` (`+ h.size + 0x20`).
/// Only the next free: `h` absorbs it (`h.size += next.size + 0x20`) and takes over its entry (pointer and size).
/// Neither: a new entry (`_rxHeapGetEntry`) = `{h.size, h}`, `h.entry` = it (nothing when none is free).
#[hook(addr = 0x8098B0, conv = cdecl, name = "RxHeapFree", expect = "8B 44 24 08 56 57 8D 70 E0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn rx_heap_free(heap: GPtr<u8>, block: GPtr<u8>) {
    let rx = RxHeap::from(heap);
    let hdr = |b: GPtr<u8>| RxHeapBlockHeader::from(b);
    let free = |e: u32| RxHeapFreeBlock::from(p8(e));
    let h = hdr(block.byte_add(-(RxHeapBlockHeader::SIZE as isize)));
    let prev = p8(h.prev().bits().read());
    let prev_free = !prev.is_null() && hdr(prev).free_entry().bits().read() != 0;
    let next = p8(h.next().bits().read());
    let next_free = !next.is_null() && hdr(next).free_entry().bits().read() != 0;
    let link_back = |n: u32, to: GPtr<u8>| {
        if n != 0 {
            hdr(p8(n)).prev().bits().write(to.addr() as u32);
        }
    };
    if prev_free && next_free {
        let e = hdr(next).free_entry().bits().read();
        let used = rx.entries_used().read();
        let arr = rx.free_blocks().bits().read();
        let last = arr
            .wrapping_add(used.wrapping_mul(RxHeapFreeBlock::SIZE as u32))
            .wrapping_sub(RxHeapFreeBlock::SIZE as u32);
        if last != e {
            free(e).size().write(free(last).size().read());
            let lh = free(last).header().bits().read();
            free(e).header().bits().write(lh);
            hdr(p8(lh)).free_entry().bits().write(e);
        }
        rx.entries_used().write(used.wrapping_sub(1));
        let (next, prev) = (hdr(p8(h.next().bits().read())), hdr(p8(h.prev().bits().read())));
        let add = h.size().read().wrapping_add(next.size().read()).wrapping_add(2 * RxHeapBlockHeader::SIZE as u32);
        prev.size().write(prev.size().read().wrapping_add(add));
        free(prev.free_entry().bits().read()).size().write(prev.size().read());
        prev.next().bits().write(next.next().bits().read());
        link_back(next.next().bits().read(), prev.ptr());
    } else if prev_free {
        let prev = hdr(prev);
        let add = h.size().read().wrapping_add(RxHeapBlockHeader::SIZE as u32);
        prev.size().write(prev.size().read().wrapping_add(add));
        free(prev.free_entry().bits().read()).size().write(prev.size().read());
        prev.next().bits().write(h.next().bits().read());
        link_back(h.next().bits().read(), prev.ptr());
    } else if next_free {
        let next = hdr(next);
        let size = next.size().read().wrapping_add(RxHeapBlockHeader::SIZE as u32).wrapping_add(h.size().read());
        h.size().write(size);
        h.free_entry().bits().write(next.free_entry().bits().read());
        free(next.free_entry().bits().read()).header().bits().write(h.ptr().addr() as u32);
        let after = || hdr(p8(h.next().bits().read()));
        free(after().free_entry().bits().read()).size().write(h.size().read());
        let nn = after().next().bits().read();
        h.next().bits().write(nn);
        link_back(nn, h.ptr());
    } else {
        let e = heap_new_entry(heap);
        if !e.is_null() {
            let e = RxHeapFreeBlock::from(e);
            e.header().bits().write(h.ptr().addr() as u32);
            e.size().write(h.size().read());
            h.free_entry().bits().write(e.ptr().addr() as u32);
        }
    }
}

/// `_rxPacketDestroy(packet)` (0x80F070, cdecl): the packet's pipeline (+4) gets +0x10 = 1; for each of the
/// `numClusters` (u16 +2) clusters (0x1C bytes from +0x14) with a cluster reference (+0x14): its data (+4), unless
/// external (flags byte +0 bit 1), goes back to the global heap (`RxHeapFree`), and +0, +4, +0xC, +0x10, +0x14 are
/// cleared. The flags word (+0) = 0.
#[hook(addr = 0x80F070, conv = cdecl, name = "_rxPacketDestroy", expect = "53 55 8B 6C 24 0C 56 57",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "a zero cluster count wraps the 32-bit loop counter as the original does")]
pub fn rx_packet_destroy(packet: GPtr<u8>) {
    let p = RxPacket::from(packet);
    RxPipeline::from(p.pipeline().read()).embedded_packet_state().write(1);
    let mut n = u32::from(p.num_clusters().read());
    let mut c = p.clusters();
    loop {
        if c.cluster_ref().bits().read() != 0 {
            let data = c.data().bits().read();
            if data != 0 && c.flags().read() & 2 == 0 {
                heap_free_call(p8(RX_HEAP_GLOBAL.get()), p8(data));
            }
            c.flags().write(0);
            c.stride().write(0);
            c.data().bits().write(0);
            c.num_alloced().write(0);
            c.num_used().write(0);
            c.cluster_ref().bits().write(0);
        }
        c = c.offset(1);
        n = n.wrapping_sub(1);
        if n == 0 {
            break;
        }
    }
    p.flags().write(0);
}

/// `RxPipelineExecute(pipeline, data, heapReset)` (0x805710, cdecl): with `heapReset` and a dirty global heap,
/// `_rxHeapReset`. The execution context: exit code 1, the pipeline, `{data, global heap}`; pipeline +0x10 = 0; the
/// first node's body (`nodes[0].nodeDef->body(node, &params)`); FALSE makes the exit code 0. A pipeline +0x10 above 1
/// becomes 2 and its packet (+0x14) is destroyed. The context is cleared; returns the pipeline, or NULL on failure.
#[hook(addr = 0x805710, conv = cdecl, name = "RxPipelineExecute", expect = "8B 44 24 0C 56 57 33 FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn rx_pipeline_execute(pipeline: GPtr<u8>, data: GPtr<u8>, heap_reset: i32) -> GPtr<u8> {
    if heap_reset != 0 {
        let heap = p8(RX_HEAP_GLOBAL.get());
        if RxHeap::from(heap).dirty().read() != 0 {
            heap_reset_call(heap);
        }
    }
    let heap = RX_HEAP_GLOBAL.get();
    EXEC_EXIT_CODE.set(1);
    EXEC_PIPELINE.set(pipeline.addr() as u32);
    exec_params().data_param().write(data);
    exec_params().heap().write(heap);
    let pipe = RxPipeline::from(pipeline);
    let node = p8(pipe.nodes().read());
    pipe.embedded_packet_state().write(0);
    let body = RxNodeDefinition::from(p8(RxPipelineNode::from(node).node_def().read())).node_body().read();
    if node_body(body, node, exec_params().ptr()) == 0 {
        EXEC_EXIT_CODE.set(0);
    }
    if pipe.embedded_packet_state().read() as i32 > 1 {
        pipe.embedded_packet_state().write(2);
        packet_destroy_call(p8(pipe.embedded_packet().read()));
    }
    let ok = EXEC_EXIT_CODE.get() != 0;
    EXEC_PIPELINE.set(0);
    exec_params().data_param().write(GPtr::NULL);
    exec_params().heap().write(0);
    if ok { pipeline } else { GPtr::NULL }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_RX_HEAP_RESET, HOOK_RX_HEAP_FREE, HOOK_RX_PACKET_DESTROY, HOOK_RX_PIPELINE_EXECUTE];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = EXEC_GLOBALS;
