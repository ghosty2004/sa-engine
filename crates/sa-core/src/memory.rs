//! `CMemoryMgr` (0x72F3B0–0x72F4FF) and `CMemoryHeap::Init` (0x72F180).
//!
//! On PC the memory manager is a thin layer over the CRT heap: `Malloc`/`Free`/`Realloc`/`Calloc` call
//! `malloc` (0x824257), `free` (0x82413F), `realloc` (0x824269), `calloc` (0x824416); `MallocAlign`
//! over-allocates and stores the raw pointer in the word before the aligned block. `CMemoryHeap` (the
//! console heap) is only initialised for the 16 KiB scratch pad. Everything follows the 1.0 US bytes;
//! `CMemoryHeap::Init` is written at the byte-offset level because that is what the bytes define:
//!
//! ```text
//! CMemoryHeap: +0x00 first block, +0x04 last block, +0x08 free-list begin (HeapFreeBlockDesc, 0x18),
//!              +0x20 free-list end (0x18), +0x38 common sizes, +0x3C moving restricted (byte),
//!              +0x40 mem used, +0x44 mem id
//! HeapBlockDesc: +0x00 size, +0x04 in use (byte), +0x06 mem id (u16), +0x0C previous block;
//!                HeapFreeBlockDesc adds +0x10 next, +0x14 prev
//! CommonSize (0x3C): +0x10, +0x2C, +0x30 size, +0x34, +0x38 (see `common_size_init`)
//! ```
//!
//! Where gta-reversed's `MemoryHeap.cpp` differs, the original is kept: it writes neither
//! `m_FreeListBegin.m_Prev` (+0x1C) nor `m_FreeListEnd.m_Next` (+0x30), and it clears
//! `m_paCommonSizes` (+0x38) only when `bInitSizes` is set.

use crate::mem::GPtr;
use crate::{globals, hook, orig};

globals! {
    list GLOBALS;
}

/// `gScratchPadHeap` (the `CMemoryHeap` that `InitScratchPad` initialises).
pub const SCRATCH_PAD_HEAP: u32 = 0xC87BD0;
/// `PC_Scratch` / `s_MemoryHeapBuffer` (16 KiB).
pub const SCRATCH_PAD: u32 = 0xC8E0C8;

pub use crate::bindings::calloc;
pub use crate::bindings::crt_realloc as realloc;
pub use crate::bindings::crt_malloc as malloc;
orig! {
    /// CRT `free` (0x82413F)
    pub fn free(p: GPtr<u8>) = cdecl 0x82413F => unported;
    /// `CMemoryHeap::Malloc` (0x72ED80, thiscall)
    pub fn heap_malloc(heap: GPtr<u8>, size: u32) -> GPtr<u8> = thiscall 0x72ED80 => unported;
    /// `CMemoryHeap::Init` (0x72F180, thiscall), as `InitScratchPad` calls it
    pub fn heap_init_call(heap: GPtr<u8>, mem: GPtr<u8>, size: u32, init_sizes: u8) = thiscall 0x72F180 => heap_init;
}

/// `CMemoryMgr::Init` (0x72F3B0): empty (`ret`). Not hookable: a lone `ret` cannot be relocated.
#[crate::native(addr = 0x72F3B0, conv = cdecl, name = "CMemoryMgr::Init")]
pub fn init() {}

/// 0x72F3C0: an empty function (`ret`) called once from WinMain (gta-reversed
/// `nullsub_0x72F3C0`). Not hookable (lone `ret`).
#[crate::native(addr = 0x72F3C0, conv = cdecl, name = "nullsub_0x72F3C0")]
pub fn nullsub_72f3c0() {}

/// `CMemoryMgr::Malloc(size)` (0x72F420, cdecl).
#[hook(addr = 0x72F420, conv = cdecl, name = "CMemoryMgr::Malloc-", expect = "8B 44 24 04 50")]
pub fn mgr_malloc(size: u32) -> GPtr<u8> {
    malloc(size)
}

/// `CMemoryMgr::Free(p)` (0x72F430, cdecl): `jmp free`.
#[hook(addr = 0x72F430, conv = cdecl, name = "CMemoryMgr::Free", expect = "E9 0A 4D 0F 00 90 90 90")]
pub fn mgr_free(p: GPtr<u8>) {
    free(p)
}

/// `CMemoryMgr::Realloc(p, size)` (0x72F440, cdecl).
#[hook(addr = 0x72F440, conv = cdecl, name = "CMemoryMgr::Realloc-", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn mgr_realloc(p: GPtr<u8>, size: u32) -> GPtr<u8> {
    realloc(p, size)
}

/// `CMemoryMgr::Calloc(n, size)` (0x72F460, cdecl).
#[hook(addr = 0x72F460, conv = cdecl, name = "CMemoryMgr::Calloc-", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn mgr_calloc(n: u32, size: u32) -> GPtr<u8> {
    calloc(n, size)
}

/// `CMemoryMgr::InitScratchPad()` (0x72F480, cdecl):
/// `gScratchPadHeap.Init(PC_Scratch, 0x4000, false)`.
#[hook(addr = 0x72F480, conv = cdecl, name = "CMemoryMgr::InitScratchPad", expect = "6A 00 68 00 40 00 00")]
pub fn init_scratch_pad() {
    heap_init_call(
        GPtr::from_addr(SCRATCH_PAD_HEAP as usize),
        GPtr::from_addr(SCRATCH_PAD as usize),
        0x4000,
        0,
    )
}

/// The aligned pointer `MallocAlign` returns for a raw block: `(raw + align) & ~(align - 1)`
/// (32-bit wrapping; no null check in the original).
pub fn align_up(raw: u32, align: u32) -> u32 {
    raw.wrapping_add(align) & !align.wrapping_sub(1)
}

/// `CMemoryMgr::MallocAlign(size, align)` (0x72F4C0, cdecl): `raw = malloc(size + align)`, the
/// aligned pointer gets `raw` in the word before it. A failed `malloc` is not checked (the original
/// then writes near address 0 as well).
#[hook(addr = 0x72F4C0, conv = cdecl, name = "CMemoryMgr::MallocAlign-", expect = "8B 44 24 04 56")]
pub fn malloc_align(size: u32, align: u32) -> GPtr<u8> {
    let raw = malloc(size.wrapping_add(align));
    let p = GPtr::<u8>::from_addr(align_up(raw.addr() as u32, align) as usize);
    p.byte_add(-4).cast::<u32>().write(raw.addr() as u32);
    p
}

/// `CMemoryMgr::FreeAlign(p)` (0x72F4F0, cdecl): `free(((void**)p)[-1])` (tail jump).
#[hook(addr = 0x72F4F0, conv = cdecl, name = "CMemoryMgr::FreeAlign", expect = "8B 44 24 04 8B 48 FC")]
pub fn free_align(p: GPtr<u8>) {
    let raw = p.byte_add(-4).cast::<u32>().read();
    free(GPtr::from_addr(raw as usize))
}

use crate::field::wr32 as w32;

/// `CommonSize::Init(size)` as inlined (unrolled x8) in `CMemoryHeap::Init`: `+0x10 = this + 0x18`,
/// `+0x2C = this`, `+0x30 = size`, `+0x34 = 0`, `+0x38 = 0`.
pub fn common_size_init(cs: GPtr<u8>, size: u32) {
    w32(cs, 0x10, cs.addr() as u32 + 0x18);
    w32(cs, 0x2C, cs.addr() as u32);
    w32(cs, 0x34, 0);
    w32(cs, 0x38, 0);
    w32(cs, 0x30, size);
}

/// `CMemoryHeap::Init(void* mem, uint32 size, bool bInitSizes)` (0x72F180, thiscall, `ret 0Ch`).
#[hook(addr = 0x72F180, conv = thiscall, name = "CMemoryHeap::Init", expect = "8B 44 24 08 53 83 E8 10")]
pub fn heap_init(heap: GPtr<u8>, mem: GPtr<u8>, size: u32, init_sizes: u8) {
    let h = heap.addr() as u32;
    let first = mem.addr() as u32;
    let last = first.wrapping_add(size.wrapping_sub(0x10));
    // 32-bit wrapping `mem + size - 0x10` (offset form keeps 64-bit host builds on the same memory)
    let lastp = mem.byte_add(size.wrapping_sub(0x10) as i32 as isize);
    w32(heap, 0x00, first);
    w32(heap, 0x04, last);
    w32(heap, 0x40, 0);
    heap.byte_add(0x3C).write(1);
    w32(heap, 0x44, 0xFFFF_FFFF);
    lastp.byte_add(4).write(1);
    lastp.byte_add(6).cast::<u16>().write(0xFFFF);
    w32(lastp, 0, 0);
    w32(lastp, 0x0C, first);
    w32(mem, 0, size.wrapping_sub(0x20));
    mem.byte_add(4).write(0);
    w32(mem, 0x0C, 0);
    let begin = h.wrapping_add(8);
    let end = h.wrapping_add(0x20);
    w32(heap, 0x34, begin); // end.prev = begin
    w32(heap, 0x20, 0x7FFF_FFFF); // end.size
    w32(heap, 0x18, end); // begin.next = end
    // InsertHeapFreeBlock(first) after begin
    let next = heap.byte_add(0x18).cast::<u32>().read();
    // `next` is the `end` just stored (re-read as the original does); keep the full-width pointer
    // so a 64-bit build addresses the same memory.
    let next_p = if next == end {
        heap.byte_add(0x20)
    } else {
        GPtr::from_addr(next as usize)
    };
    w32(mem, 0x10, next);
    w32(next_p, 0x14, first);
    w32(mem, 0x14, begin);
    w32(heap, 0x18, first);
    if init_sizes != 0 {
        w32(heap, 0x38, 0);
        let cs = heap_malloc(heap, 0xF00);
        w32(heap, 0x38, cs.addr() as u32);
        for i in 0..64u32 {
            // `[esi+38h]` is re-read for every element (it is `cs`, see above)
            let v = heap.byte_add(0x38).cast::<u32>().read();
            let base = if v == cs.addr() as u32 {
                cs
            } else {
                GPtr::from_addr(v as usize)
            };
            common_size_init(base.byte_add((0x3C * i) as isize), 16 * (i + 1));
        }
    }
}

orig! {
    /// `CMemoryHeap::FillInBlockData(HeapFreeBlockDesc* block, HeapFreeBlockDesc* next, uint32 size)` (0x72EC80, thiscall)
    fn heap_fill_in_block_data(heap: GPtr<u8>, block: GPtr<u8>, next: GPtr<u8>, size: u32) = thiscall 0x72EC80 => heap_fill_in_block_data_port;
    /// `CMemoryHeap::CombineFreeBlocks(HeapFreeBlockDesc*)` (0x72E870, thiscall)
    fn heap_combine_free_blocks(heap: GPtr<u8>, block: GPtr<u8>) -> GPtr<u8> = thiscall 0x72E870 => heap_combine_free_blocks_port;
}

/// The 32-bit address `a` as a heap pointer.
fn at(a: u32) -> GPtr<u8> {
    GPtr::from_addr(a as usize)
}

/// Unlinks a free block from its list: `next->prev = prev`, `prev->next = next` (+0x10 next, +0x14 prev).
fn unlink_free(b: GPtr<u8>) {
    w32(hp(b, 0x10), 0x14, crate::field::rd32(b, 0x14));
    w32(hp(b, 0x14), 0x10, crate::field::rd32(b, 0x10));
}

/// Links free block `b` after `after`: `b->next = after->next`, `after->next->prev = b`, `b->prev = after`,
/// `after->next = b`.
fn link_free_after(b: GPtr<u8>, after: GPtr<u8>) {
    w32(b, 0x10, crate::field::rd32(after, 0x10));
    w32(hp(after, 0x10), 0x14, b.addr() as u32);
    w32(b, 0x14, after.addr() as u32);
    w32(after, 0x10, b.addr() as u32);
}

/// `CMemoryHeap::CombineFreeBlocks(HeapFreeBlockDesc* block)` (0x72E870, thiscall, `ret 4`; `this` not read; unnamed in
/// the catalogue; FRONTIER-2 lane C turn 4): the following block (`block + size + 0x10`) when free is unlinked and
/// absorbed; the previous block (+0xC) when set and free is unlinked and becomes the result; the result's size spans to
/// the block after, whose previous pointer becomes the result.
#[hook(addr = 0x72E870, conv = thiscall, name = "FUN_0072e870", expect = "8B 44 24 04 8B 08",
       route = "L2", hazards = "heap-writes")]
pub fn heap_combine_free_blocks_port(_heap: GPtr<u8>, block: GPtr<u8>) -> GPtr<u8> {
    let mut r = block.addr() as u32;
    let mut end = r.wrapping_add(crate::field::rd32(block, 0)).wrapping_add(0x10);
    let prev = crate::field::rd32(block, 0xC);
    if at(end).byte_add(4).read() == 0 {
        unlink_free(at(end));
        end = end.wrapping_add(crate::field::rd32(at(end), 0)).wrapping_add(0x10);
    }
    if prev != 0 && at(prev).byte_add(4).read() == 0 {
        unlink_free(at(prev));
        r = prev;
    }
    w32(at(r), 0, end.wrapping_sub(r).wrapping_sub(0x10));
    w32(at(end), 0xC, r);
    at(r)
}

/// `CMemoryHeap::FillInBlockData(HeapFreeBlockDesc* block, HeapFreeBlockDesc* next, uint32 size)` (0x72EC80, thiscall,
/// `ret 0xC`; FRONTIER-2 lane C turn 4; the SecuROM fragment 0x40687B in its body is a plain `cmp ecx, 0x400`): `block`
/// gets `size`; when the rest (`block + size + 0x10`) does not leave room for a block header before `next` (unsigned
/// `>= next - 0x10`) the block keeps the whole span up to `next` (when it ends before it), `next->prev = block`, and the
/// block is marked used (byte +4 = 1, word +6 = the heap's memory id +0x44, the heap's used size +0x40 += its size +
/// 0x10). Otherwise the block is marked used with `size`, the rest becomes a free block (prev = block, size up to
/// `next`, byte +4 = 0; `next->prev` = it), `CombineFreeBlocks(rest)` merges it, and the merged block goes into the
/// common-size list `size / 16 - 1` (0x3C each, count +0x38 += 1, at the head) when the heap has the cache (+0x38) and
/// its size is at most 0x400, else into the free list from +0x18 before the first block not smaller than it.
#[hook(addr = 0x72EC80, conv = thiscall, name = "CMemoryHeap::FillInBlockData", expect = "8B 54 24 08 53 56 57",
       route = "L2", hazards = "heap-writes")]
pub fn heap_fill_in_block_data_port(heap: GPtr<u8>, block: GPtr<u8>, next: GPtr<u8>, size: u32) {
    let b = block.addr() as u32;
    let n = next.addr() as u32;
    let rest = b.wrapping_add(size).wrapping_add(0x10);
    w32(block, 0, size);
    let mark_used = |used: u32| {
        block.byte_add(4).write(1);
        block.byte_add(6).cast::<u16>().write(heap.byte_add(0x44).cast::<u16>().read());
        w32(heap, 0x40, crate::field::rd32(heap, 0x40).wrapping_add(used.wrapping_add(0x10)));
    };
    if rest >= n.wrapping_sub(0x10) {
        if rest < n {
            w32(block, 0, n.wrapping_sub(b).wrapping_sub(0x10));
        }
        w32(next, 0xC, b);
        mark_used(crate::field::rd32(block, 0));
        return;
    }
    mark_used(size);
    let r = at(rest);
    w32(r, 0xC, b);
    w32(r, 0, n.wrapping_sub(rest).wrapping_sub(0x10));
    r.byte_add(4).write(0);
    w32(next, 0xC, rest);
    let m = heap_combine_free_blocks(heap, r);
    let cs = crate::field::rd32(heap, 0x38);
    if cs != 0 {
        let sz = crate::field::rd32(m, 0);
        if sz <= 0x400 {
            let list = at(cs.wrapping_add((sz >> 4).wrapping_mul(0x3C)).wrapping_sub(0x3C));
            link_free_after(m, list);
            w32(list, 0x38, crate::field::rd32(list, 0x38).wrapping_add(1));
            return;
        }
    }
    let mut e = hp(heap, 0x18);
    let want = crate::field::rd32(m, 0);
    if crate::field::rd32(e, 0) < want {
        loop {
            e = hp(e, 0x10);
            if crate::field::rd32(e, 0) >= want {
                break;
            }
        }
    }
    link_free_after(m, hp(e, 0x14));
}

/// The heap pointer field at `off` of `p` as a pointer (a 32-bit address).
fn hp(p: GPtr<u8>, off: isize) -> GPtr<u8> {
    GPtr::from_addr(p.byte_add(off).cast::<u32>().read() as usize)
}

/// `CMemoryHeap::Malloc(uint32 size)` (0x72ED80, thiscall, `ret 4`; FRONTIER-2 turn 2). The size is rounded up to 16.
/// With a common-size cache (+0x38) and size <= 0x400 the cache lists from index `size / 16 - 1` (signed, below 0x40)
/// upwards are scanned (0x3C each, up to offset 0xF00; `[heap + 0x38]` re-read each step): an empty list (`first`
/// +0x10 == its own end +0x18) counts a miss (+0x34 += 1); the first non-empty one gives its first block: the list's
/// count +0x38 -= 1, the block unlinked (+0x10 next / +0x14 prev), marked used (byte +4 = 1, word +6 = the heap's
/// memory id +0x44), the heap's used size +0x40 += block size + 0x10; returns the block + 0x10. Otherwise the free list
/// from +0x18 up to its end +0x20: the first block of at least `size` is unlinked and `FillInBlockData(block, block +
/// block size + 0x10, size)` splits it; returns the block + 0x10. None: NULL.
#[hook(addr = 0x72ED80, conv = thiscall, name = "CMemoryHeap::Malloc", expect = "53 8B 5C 24 08 F6 C3 0F",
       route = "L2", hazards = "heap-writes")]
pub fn heap_malloc_port(heap: GPtr<u8>, size: u32) -> GPtr<u8> {
    let mut n = size;
    if n & 0xF != 0 {
        n = (n & 0xFFFF_FFF0).wrapping_add(0x10);
    }
    if heap.byte_add(0x38).cast::<u32>().read() != 0 && n <= 0x400 {
        let i = ((n >> 4) as i32).wrapping_sub(1);
        if i < 0x40 {
            let mut off = i.wrapping_mul(0x3C);
            loop {
                let list = hp(heap, 0x38).byte_add(off as isize);
                let first = list.byte_add(0x10).cast::<u32>().read();
                if first != (list.addr() as u32).wrapping_add(0x18) {
                    let b = GPtr::<u8>::from_addr(first as usize);
                    w32(list, 0x38, list.byte_add(0x38).cast::<u32>().read().wrapping_sub(1));
                    let prev = b.byte_add(0x14).cast::<u32>().read();
                    w32(hp(b, 0x10), 0x14, prev);
                    let next = b.byte_add(0x10).cast::<u32>().read();
                    w32(hp(b, 0x14), 0x10, next);
                    b.byte_add(4).write(1);
                    b.byte_add(6).cast::<u16>().write(heap.byte_add(0x44).cast::<u16>().read());
                    let used = b.cast::<u32>().read().wrapping_add(0x10);
                    w32(heap, 0x40, heap.byte_add(0x40).cast::<u32>().read().wrapping_add(used));
                    return b.byte_add(0x10);
                }
                w32(list, 0x34, list.byte_add(0x34).cast::<u32>().read().wrapping_add(1));
                off = off.wrapping_add(0x3C);
                if off >= 0xF00 {
                    break;
                }
            }
        }
    }
    let end = (heap.addr() as u32).wrapping_add(0x20);
    let mut b = heap.byte_add(0x18).cast::<u32>().read();
    while b != end {
        let bp = GPtr::<u8>::from_addr(b as usize);
        if bp.cast::<u32>().read() >= n {
            let prev = bp.byte_add(0x14).cast::<u32>().read();
            w32(hp(bp, 0x10), 0x14, prev);
            let next = bp.byte_add(0x10).cast::<u32>().read();
            w32(hp(bp, 0x14), 0x10, next);
            let after = bp.byte_add(bp.cast::<u32>().read().wrapping_add(0x10) as i32 as isize);
            heap_fill_in_block_data(heap, bp, after, n);
            return bp.byte_add(0x10);
        }
        b = bp.byte_add(0x10).cast::<u32>().read();
    }
    GPtr::NULL
}

/// This module's registrations (collected by [`crate::hooks`]).
/// `CMemoryHeap::IntegrityCheck()` (0x72E8E0, thiscall): walks the free list (+0x18 to its end +0x20), the 64
/// common-size lists (+0x38, 0x3C each), every block (summing the used sizes per memory id into a local table)
/// and the +0xC chain. Nothing is written outside its own frame; the walks are kept for their reads.
#[hook(addr = 0x72E8E0, conv = thiscall, name = "CMemoryHeap::IntegrityCheck", expect = "8B D1 8B 42 18 8D 4A 20",
       unverified = "frontier-rest-6", route = "L2", hazards = "none",
       note = "a memory id outside 0..20 would index past the original's stack table; skipped here")]
pub fn heap_integrity_check(heap: GPtr<u8>) {
    let next = |p: u32, off: u32| crate::field::rd::<u32>(GPtr::from_addr(p as usize), off as isize);
    let end = heap.addr() as u32 + 0x20;
    let mut b = next(heap.addr() as u32, 0x18);
    while b != end {
        b = next(b, 0x10);
    }
    let sizes = next(heap.addr() as u32, 0x38);
    if sizes != 0 {
        for i in 0..0x40u32 {
            let list_end = sizes + 0x18 + i * 0x3C;
            let mut b = next(list_end, 0u32.wrapping_sub(8));
            while b != list_end {
                b = next(b, 0x10);
            }
        }
    }
    let mut used = [0u32; 0x14];
    let (mut b, last) = (next(heap.addr() as u32, 0), next(heap.addr() as u32, 4));
    while b != last {
        let blk = GPtr::<u8>::from_addr(b as usize);
        let id = crate::field::rd::<u16>(blk, 6) as i16;
        if crate::field::rd::<u8>(blk, 4) != 0 && id != -1 {
            if let Some(slot) = used.get_mut(id as usize) {
                *slot = slot.wrapping_add(next(b, 0).wrapping_add(0x10));
            }
        }
        b = b.wrapping_add(next(b, 0)).wrapping_add(0x10);
    }
    let mut c = next(last, 0xC);
    while c != 0 {
        c = next(c, 0xC);
    }
}

pub const HOOKS: &[crate::abi::HookReg] = &[
    HOOK_HEAP_INTEGRITY_CHECK,
    HOOK_HEAP_COMBINE_FREE_BLOCKS_PORT,
    HOOK_HEAP_FILL_IN_BLOCK_DATA_PORT,
    HOOK_MGR_MALLOC,
    HOOK_MGR_FREE,
    HOOK_MGR_REALLOC,
    HOOK_MGR_CALLOC,
    HOOK_INIT_SCRATCH_PAD,
    HOOK_MALLOC_ALIGN,
    HOOK_FREE_ALIGN,
    HOOK_HEAP_INIT,
    HOOK_HEAP_MALLOC_PORT,
];

// Host tests use Rust-owned memory; a phase A build cannot run them.
#[cfg(all(test, not(sa_phase_a)))]
mod tests {
    use super::*;
    use std::vec;

    #[test]
    fn align() {
        assert_eq!(align_up(0x1001, 16), 0x1010);
        assert_eq!(align_up(0x1000, 16), 0x1010);
        assert_eq!(align_up(0x100F, 16), 0x1010);
        init();
        nullsub_72f3c0();
    }

    #[test]
    fn heap_init_without_sizes() {
        let mut heap = vec![0xAAu8; 0x48];
        let mut mem = vec![0xBBu8; 0x100];
        let (h, m) = (
            GPtr::from_raw(heap.as_mut_ptr()),
            GPtr::from_raw(mem.as_mut_ptr()),
        );
        heap_init(h, m, 0x100, 0);
        let r = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let (ha, ma) = (h.addr() as u32, m.addr() as u32);
        assert_eq!(r(&heap, 0), ma);
        assert_eq!(r(&heap, 4), ma + 0xF0);
        assert_eq!(r(&heap, 0x18), ma);
        assert_eq!(r(&heap, 0x20), 0x7FFF_FFFF);
        assert_eq!(r(&heap, 0x1C), 0xAAAA_AAAA); // begin.prev untouched
        assert_eq!(r(&heap, 0x30), 0xAAAA_AAAA); // end.next untouched
        assert_eq!(r(&heap, 0x38), 0xAAAA_AAAA); // common sizes untouched
        assert_eq!(heap[0x3C], 1);
        assert_eq!(r(&heap, 0x40), 0);
        assert_eq!(r(&heap, 0x44), 0xFFFF_FFFF);
        assert_eq!(r(&mem, 0), 0xE0);
        assert_eq!(mem[4], 0);
        assert_eq!(r(&mem, 0x0C), 0);
        assert_eq!(r(&mem, 0x10), ha + 0x20);
        assert_eq!(r(&mem, 0x14), ha + 8);
        assert_eq!(r(&mem, 0xF0), 0);
        assert_eq!(mem[0xF4], 1);
        assert_eq!(&mem[0xF6..0xF8], &[0xFF, 0xFF]);
        assert_eq!(r(&mem, 0xFC), ma);
        assert_eq!(r(&heap, 0x20 + 0x14), ma); // end.prev = first
    }
}
