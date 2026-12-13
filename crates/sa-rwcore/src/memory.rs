//! RW freelists, `_rwMemoryOpen`, RESOURCESMODULE (resource entries and the per-frame purge) and the
//! resource arena (PORT-RW-1). Ported from the 1.0 US bytes; `docs/re/specs/RW/RwMemory.md` is the
//! reading aid.
//!
//! `RwFreeList` (0x24): +0 entrySize, +4 entriesPerBlock, +8 heapSize (bitmap bytes), +0xC alignment,
//! +0x10 block list head, +0x18 flags, +0x1C link in the global freelist list (head 0xC9A604). A block
//! is `next +0, prev +4, bitmap +8`, entries at `(block + alignment + heapSize + 7) & ~(alignment - 1)`.
//!
//! Not reproduced: `_rwFreeListCreateInternal` keeps the block size in its `alignment` argument slot
//! and `_rwFreeListAllocReal` its remaining-entries counter in its `fl` argument slot.

use sa_core::view::{Field, View};
use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{element, error2, low_byte, llink, module, p8, rw_free, rw_globals, rw_malloc, rw_memory_alloc, rw_memory_free};
use crate::plugin::{REGISTRY_COUNT, REG_ENTRY_BLOCK_SIZE, REG_ENTRY_FREELIST, REG_ENTRY_FREELIST_SPACE, REG_ENTRY_PREALLOC_BLOCKS};
use sa_core::field::addr32 as a32;
use sa_core::views::RwLlLink;

use sa_core::views::RwLinkList;
use crate::views::{RwFreeList, RwFreeListBlock, RwResEntry, RwResourcesArena, RwResourcesArenaBlock, RwResourcesGlobals};

sa_core::globals! {
    list MEMORY_GLOBALS;
    /// Every freelist, linked through `RwFreeList::link`
    static FREELIST_LIST @ 0xC9A604: [u32; 2] = [0; 2];
    /// The in-place `RwFreeList` of the freelist-of-freelists
    static FREELIST_OF_FREELISTS_SPACE @ 0xC9A60C: [u32; 9] = [0; 9];
    static MEMORY_OPEN @ 0xC9A630: u32 = 0;
    /// The freelist of `RwFreeList` structs
    static FREELIST_OF_FREELISTS @ 0xC9A634: u32 = 0;
    /// Whether new freelists preallocate their blocks
    static FREELIST_PREALLOC @ 0x8E266C: u32 = 1;
    /// RESOURCESMODULE's offset in `RwGlobals` and its open count
    pub(crate) static RESOURCES_MODULE_OFFSET @ 0xC9BC58: u32 = 0;
    static RESOURCES_INSTANCES @ 0xC9BC5C: u32 = 0;
}

/// RESOURCESMODULE.
#[inline(always)]
pub(crate) fn resources() -> RwResourcesGlobals {
    RwResourcesGlobals::from(module(&RESOURCES_MODULE_OFFSET))
}

/// `_rwResourcesUseResEntry`, inlined by the instancing nodes: a linked entry moves to the head of the used
/// list.
#[inline(always)]
pub(crate) fn use_res_entry(e: RwResEntry) {
    let link = e.link();
    if link.next().bits().read() == 0 {
        return;
    }
    llink::remove_reread(link);
    let head = || RwLlLink::from(p8(resources().used_entries().bits().read()));
    link.next().bits().write(head().next().bits().read());
    link.prev().bits().write(a32(head().ptr()));
    RwLlLink::from(p8(head().next().bits().read())).prev().bits().write(a32(e.ptr()));
    head().next().bits().write(a32(e.ptr()));
}

pub use crate::bindings::free_list_purge as freelist_purge_call;
pub use crate::bindings::free_list_create_prealloc as freelist_create_prealloc_call;
orig! {
    /// `_rwFreeListCreateInternal(...)` (0x8019B0)
    pub fn freelist_create_internal_call(size: u32, per_block: u32, align: u32, n: u32, space: GPtr<u8>, hint: u32) -> GPtr<u8> = cdecl 0x8019B0 => rw_freelist_create_internal;
    /// `_rwResourcesArenaInit(mem, size)` (0x80FFE0)
    pub fn arena_init_call(mem: GPtr<u8>, size: u32) -> u32 = cdecl 0x80FFE0 => rw_resources_arena_init;
    /// `_rwResourcesArenaFreeBlock(data)` (0x810040)
    pub fn arena_free_block_call(data: GPtr<u8>) = cdecl 0x810040 => rw_resources_arena_free_block;
    /// `_rwResourcesArenaFindFree(arena, size)` (0x8100C0)
    pub fn arena_find_free_call(arena: GPtr<u8>, size: u32) -> GPtr<u8> = cdecl 0x8100C0 => rw_resources_arena_find_free;
    /// `_rwResourcesArenaSplitBlock(b, size)` (0x810140)
    pub fn arena_split_block_call(b: GPtr<u8>, size: u32) -> GPtr<u8> = cdecl 0x810140 => rw_resources_arena_split_block;
    /// `RwResEntry::destroyNotify(e)` (stored pointer)
    pub fn call_destroy_notify(f: u32, e: GPtr<u8>) = cdecl dyn => unported;
}

/// `_rwFreeListSetFlags(flag)` (0x801970): sets [`FREELIST_PREALLOC`].
#[hook(addr = 0x801970, conv = cdecl, name = "_rwFreeListSetFlags", expect = "8B 44 24 04 A3 6C 26 8E 00")]
pub fn rw_freelist_set_flags(flag: u32) {
    FREELIST_PREALLOC.set(flag);
}

/// `_rwFreeListCreate(entrySize, entriesPerBlock, alignment, hint)` (0x801980).
#[hook(addr = 0x801980, conv = cdecl, name = "_rwFreeListCreate", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn rw_freelist_create(size: u32, per_block: u32, align: u32, hint: u32) -> GPtr<u8> {
    freelist_create_internal_call(size, per_block, align, 1, GPtr::NULL, hint)
}

/// Bytes of one block: `entriesPerBlock * entrySize + heapSize + alignment + 7`.
fn block_size(fl: RwFreeList) -> u32 {
    fl.entries_per_block()
        .read()
        .wrapping_mul(fl.entry_size().read())
        .wrapping_add(fl.heap_size().read())
        .wrapping_add(fl.alignment().read())
        .wrapping_add(7)
}

/// The first entry of block `b`.
fn entries(fl: RwFreeList, b: RwFreeListBlock) -> u32 {
    let align = fl.alignment().read();
    a32(b.ptr())
        .wrapping_add(align)
        .wrapping_add(fl.heap_size().read())
        .wrapping_add(7)
        & !align.wrapping_sub(1)
}

fn zero_bitmap(b: RwFreeListBlock, n: u32) {
    for i in 0..n as isize {
        b.bitmap().at(i as usize).write(0);
    }
}

/// The bitmap's byte sum: 0 when no entry of the block is in use.
fn bitmap_sum(b: RwFreeListBlock, n: u32) -> u32 {
    let mut sum = 0u32;
    for k in 0..n as isize {
        sum = sum.wrapping_add(u32::from(b.bitmap().at(k as usize).read()));
    }
    sum
}

/// The freelist whose `link` is `l`.
fn freelist_of_link(l: GPtr<u8>) -> RwFreeList {
    RwFreeList::from(l.byte_add(-0x1C))
}

/// The global list of every freelist.
fn freelist_list() -> RwLinkList {
    FREELIST_LIST.place::<RwLinkList>()
}

/// Frees `fl` itself: back to the freelist-of-freelists unless it is that list or none exists.
fn free_freelist_struct(fl: GPtr<u8>) {
    let ff = FREELIST_OF_FREELISTS.get();
    if ff != fl.addr() as u32 && ff != 0 {
        rw_memory_free(p8(ff), fl);
    } else {
        rw_free(fl);
    }
}

/// Unlinks and frees every block of `fl` (head.next first).
fn free_blocks(fl: RwFreeList) {
    let head = fl.block_list().ptr();
    loop {
        let b = llink::next(head);
        if b.addr() == head.addr() {
            break;
        }
        llink::remove(b);
        rw_free(b);
    }
}

/// `_rwFreeListCreateInternal(entrySize, entriesPerBlock, alignment, numBlocks, inPlaceSpace, hint)`
/// (0x8019B0).
#[hook(addr = 0x8019B0, conv = cdecl, name = "_rwFreeListCreateInternal", expect = "A1 6C 26 8E 00")]
pub fn rw_freelist_create_internal(
    size: u32,
    per_block: u32,
    align: u32,
    n: u32,
    space: GPtr<u8>,
    hint: u32,
) -> GPtr<u8> {
    let mut n = n;
    if FREELIST_PREALLOC.get() == 0 {
        n = 0;
    }
    let align = if align == 0 { 4 } else { align };
    let fl = if space.is_null() {
        let ff = FREELIST_OF_FREELISTS.get();
        let fl = if ff != 0 {
            rw_memory_alloc(p8(ff), hint & 0xFF_0000)
        } else {
            rw_malloc(0x24, hint & 0xFF_0000)
        };
        if fl.is_null() {
            return fl;
        }
        RwFreeList::from(fl).flags().write(2);
        RwFreeList::from(fl)
    } else {
        RwFreeList::from(space).flags().write(3);
        RwFreeList::from(space)
    };
    let heap = per_block.wrapping_add(7) >> 3;
    let head = fl.block_list().ptr();
    fl.entry_size().write(size.wrapping_add(align).wrapping_sub(1) & !align.wrapping_sub(1));
    fl.entries_per_block().write(per_block);
    fl.alignment().write(align);
    fl.heap_size().write(heap);
    llink::init(head);
    if n != 0 {
        let bsize = block_size(fl);
        loop {
            let b = RwFreeListBlock::from(rw_malloc(bsize, hint));
            if b.is_null() {
                free_blocks(fl);
                if low_byte(fl.flags()).read() & 1 == 0 {
                    free_freelist_struct(fl.ptr());
                }
                return GPtr::NULL;
            }
            b.link().prev().bits().write(0);
            b.link().next().bits().write(0);
            llink::add_head(head, b.ptr());
            zero_bitmap(b, heap);
            n -= 1;
            if n == 0 {
                break;
            }
        }
    }
    llink::add_head(freelist_list().ptr(), fl.link().ptr());
    fl.ptr()
}

/// `RwFreeListDestroy(fl)` (0x801B80): unlink, free every block, free the struct unless static.
#[hook(addr = 0x801B80, conv = cdecl, name = "RwFreeListDestroy", expect = "56 8B 74 24 08 57")]
pub fn rw_freelist_destroy(fl: GPtr<u8>) -> u32 {
    let fl = RwFreeList::from(fl);
    llink::remove(fl.link().ptr());
    free_blocks(fl);
    if low_byte(fl.flags()).read() & 1 == 0 {
        free_freelist_struct(fl.ptr());
    }
    1
}

/// `_rwFreeListAllocReal(fl, hint)` (0x801C30): the first clear bitmap bit of the first block that has
/// one (blocks from the list head; `rem` = entries left in the block), else a new block at the head.
#[hook(addr = 0x801C30, conv = cdecl, name = "_rwFreeListAllocReal", expect = "51 53 55 8B 6C 24 10")]
pub fn rw_freelist_alloc_real(fl: GPtr<u8>, hint: u32) -> GPtr<u8> {
    let fl = RwFreeList::from(fl);
    let head = fl.block_list().ptr();
    let heap = fl.heap_size().read();
    let mut b = llink::next(head);
    while b.addr() != head.addr() {
        let blk = RwFreeListBlock::from(b);
        let mut rem = fl.entries_per_block().read();
        let mut i = 0u32;
        while i < heap {
            let byte = blk.bitmap().at(i as usize).read();
            if byte == 0xFF {
                rem = rem.wrapping_sub(8);
            } else {
                let mut j = 0u32;
                while rem != 0 {
                    let mask = (0x80u32 >> j) as u8;
                    if byte & mask == 0 {
                        blk.bitmap().at(i as usize).write(byte | mask);
                        let p = entries(fl, blk).wrapping_add((j + i * 8).wrapping_mul(fl.entry_size().read()));
                        if p != 0 {
                            return p8(p);
                        }
                        break;
                    }
                    j += 1;
                    rem = rem.wrapping_sub(1);
                    if j >= 8 {
                        break;
                    }
                }
            }
            i += 1;
        }
        b = llink::next(b);
    }
    let nb = RwFreeListBlock::from(rw_malloc(block_size(fl), hint));
    if nb.is_null() {
        return nb.ptr();
    }
    zero_bitmap(nb, heap);
    llink::add_head(head, nb.ptr());
    nb.bitmap().at(0).write(0x80);
    p8(entries(fl, nb))
}

/// `_rwFreeListFreeReal(fl, p)` (0x801D50): clears the entry's bit in the first block whose unaligned
/// range `[b + heapSize + 8, + entriesPerBlock * entrySize]` (inclusive) holds it; with flag 2 an empty
/// block is unlinked and freed. Returns fl, or NULL when no block holds p.
#[hook(addr = 0x801D50, conv = cdecl, name = "_rwFreeListFreeReal", expect = "53 55 56 57 8B 7C 24 14")]
pub fn rw_freelist_free_real(fl: GPtr<u8>, p: GPtr<u8>) -> GPtr<u8> {
    let fl = RwFreeList::from(fl);
    let head = fl.block_list().ptr();
    let heap = fl.heap_size().read();
    let pa = p.addr() as u32;
    let mut b = llink::next(head);
    while b.addr() != head.addr() {
        let blk = RwFreeListBlock::from(b);
        let start = a32(blk.bitmap().ptr()).wrapping_add(heap);
        let end = fl.entries_per_block().read().wrapping_mul(fl.entry_size().read()).wrapping_add(start);
        if pa >= start && pa <= end {
            let idx = (pa - start) / fl.entry_size().read();
            let bits = blk.bitmap().at((idx >> 3) as usize);
            let mask = !((0x80u32 >> (idx & 7)) as u8);
            bits.write(bits.read() & mask);
            if low_byte(fl.flags()).read() & 2 != 0 && bitmap_sum(blk, heap) == 0 {
                llink::remove(b);
                rw_free(b);
            }
            return fl.ptr();
        }
        b = llink::next(b);
    }
    GPtr::NULL
}

/// `RwFreeListPurge(fl)` (0x801E00): frees the empty blocks, re-inserts the others at the head (in
/// reverse order); returns `entrySize * freed blocks`.
#[hook(addr = 0x801E00, conv = cdecl, name = "RwFreeListPurge", expect = "51 8B 4C 24 08")]
pub fn rw_freelist_purge(fl: GPtr<u8>) -> i32 {
    let fl = RwFreeList::from(fl);
    let head = fl.block_list().ptr();
    let heap = fl.heap_size().read();
    let mut count = 0u32;
    let mut b = llink::next(head);
    while b.addr() != head.addr() {
        llink::remove(b);
        let next = llink::next(b);
        if bitmap_sum(RwFreeListBlock::from(b), heap) == 0 {
            rw_free(b);
            count = count.wrapping_add(1);
        } else {
            llink::add_head(head, b);
        }
        b = next;
    }
    fl.entry_size().read().wrapping_mul(count) as i32
}

/// `RwFreeListPurgeAllFreeLists()` (0x801F90): the sum of the positive purge results.
#[hook(addr = 0x801F90, conv = cdecl, name = "RwFreeListPurgeAllFreeLists", expect = "56 8B 35 04 A6 C9 00")]
pub fn rw_freelist_purge_all() -> i32 {
    let mut total = 0i32;
    let mut l = llink::next(freelist_list().ptr());
    while l != freelist_list().ptr() {
        let r = freelist_purge_call(freelist_of_link(l).ptr());
        if r > 0 {
            total = total.wrapping_add(r);
        }
        l = llink::next(l);
    }
    total
}

/// `_rwMemoryOpen(funcs)` (0x801FD0).
#[hook(addr = 0x801FD0, conv = cdecl, name = "_rwMemoryOpen", expect = "68 00 00 04 00")]
pub fn rw_memory_open(funcs: GPtr<u8>) -> u32 {
    llink::init(freelist_list().ptr());
    MEMORY_OPEN.set(1);
    let fl = freelist_create_internal_call(0x24, 0x10, 4, 0, FREELIST_OF_FREELISTS_SPACE.ptr().cast(), 0x40000);
    FREELIST_OF_FREELISTS.set(a32(fl));
    if fl.is_null() {
        MEMORY_OPEN.set(0);
        return 0;
    }
    llink::remove(RwFreeList::from(fl).link().ptr());
    let gl = rw_globals();
    if !funcs.is_null() {
        for k in 0..4 {
            gl.memory_funcs().at(k).write(element::<Field<u32>>(funcs, k).read());
        }
    } else {
        gl.memory_funcs().at(0).write(0x8020A0);
        rw_globals().memory_funcs().at(1).write(0x82413F);
        rw_globals().memory_funcs().at(2).write(0x8020B0);
        rw_globals().memory_funcs().at(3).write(0x8020D0);
    }
    1
}

/// `_rwMemoryClose()` (0x8020F0): every freelist on the global list destroyed (the inline
/// `RwFreeListDestroy`), then the freelist-of-freelists itself; its pointer and the open flag
/// cleared.
#[hook(addr = 0x8020F0, conv = cdecl, name = "_rwMemoryClose", expect = "A1 04 A6 C9 00 55",
       route = "L2", hazards = "heap-writes")]
pub fn rw_memory_close() {
    while llink::next(freelist_list().ptr()) != freelist_list().ptr() {
        rw_freelist_destroy(freelist_of_link(llink::next(freelist_list().ptr())).ptr());
    }
    rw_freelist_destroy(p8(FREELIST_OF_FREELISTS.get()));
    FREELIST_OF_FREELISTS.set(0);
    MEMORY_OPEN.set(0);
}

/// `cb_RESOURCESMODULE_RwEngine_Open(instance, offset, size)` (0x807C90).
#[hook(addr = 0x807C90, conv = cdecl, name = "cb_RESOURCESMODULE_RwEngine_Open", expect = "8B 4C 24 08 A1 24 7B C9 00")]
pub fn resources_module_open(instance: u32, offset: u32, _size: u32) -> u32 {
    RESOURCES_MODULE_OFFSET.set(offset);
    let gl = rw_globals();
    let size0 = gl.res_arena_init_size().read();
    let r = RwResourcesGlobals::from(gl.ptr().byte_add(offset as i32 as isize));
    if size0 != 0 {
        let mem = rw_malloc(size0, 0x4040B);
        r.mem_heap().write(mem);
        if mem.is_null() {
            error2(0x8000_0013, size0);
            return 0;
        }
        if arena_init_call(mem, size0) == 0 {
            rw_free(r.mem_heap().read());
            error2(0xC, 0);
            return 0;
        }
    } else {
        r.mem_heap().write(GPtr::NULL);
    }
    let (a, b) = (r.entries_a().link(), r.entries_b().link());
    a.prev().bits().write(a32(a.ptr()));
    b.prev().bits().write(a32(b.ptr()));
    a.next().bits().write(a32(a.ptr()));
    b.next().bits().write(a32(b.ptr()));
    r.used_entries().bits().write(a32(a.ptr()));
    r.free_entries().bits().write(a32(b.ptr()));
    r.max_size().write(size0);
    r.current_size().write(0);
    r.reusage_size().write(0);
    RESOURCES_INSTANCES.set(RESOURCES_INSTANCES.get().wrapping_add(1));
    instance
}

/// `RwResourcesEmptyArena()` (0x8081F0): the used list is spliced onto the free list's head and every entry
/// destroyed; both lists are emptied and the used size cleared. Returns 1.
#[hook(addr = 0x8081F0, conv = cdecl, name = "RwResourcesEmptyArena", expect = "A1 58 BC C9 00 8B 0D 24 7B C9 00 53 57",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn rw_resources_empty_arena() -> u32 {
    let m = resources();
    let (a, b) = (m.entries_a().link(), m.entries_b().link());
    RwLlLink::from(p8(a.prev().bits().read())).next().bits().write(b.next().bits().read());
    let end = b.ptr();
    let mut e = p8(a.next().bits().read());
    while e != end {
        let next = llink::next(e);
        destroy_entry(e);
        e = next;
    }
    for l in [a, b] {
        l.next().bits().write(a32(l.ptr()));
        l.prev().bits().write(a32(l.ptr()));
    }
    m.reusage_size().write(0);
    1
}

/// `RwResourcesSetArenaSize(size)` (0x8080C0): before the module opens, the size goes to `RwGlobals` +0x154.
/// Otherwise the arena is emptied and released, its memory freed and reallocated (`rwmalloc(size, 0x3040B)`):
/// none -> the module's size cleared, `E_RW_NOMEM`, 0; the arena initialised on it, or the memory freed and
/// error 0xC, 0. 1 on success.
#[hook(addr = 0x8080C0, conv = cdecl, name = "RwResourcesSetArenaSize", expect = "A1 5C BC C9 00 83 EC 08",
       unverified = "frontier-rest-5", route = "L2", hazards = "heap-writes")]
pub fn rw_resources_set_arena_size(size: u32) -> u32 {
    if RESOURCES_INSTANCES.get() == 0 {
        rw_globals().res_arena_init_size().write(size);
        return 1;
    }
    let m = resources();
    m.max_size().write(size);
    rw_resources_empty_arena();
    crate::generated::generated_leaves::g_fun_00810030_810030();
    rw_free(m.mem_heap().read());
    let mem = rw_malloc(size, 0x3040B);
    m.mem_heap().write(mem);
    if mem.is_null() {
        m.max_size().write(0);
        crate::common::error2(0x8000_0013, size);
        return 0;
    }
    if arena_init_call(mem, size) != 0 {
        return 1;
    }
    rw_free(m.mem_heap().read());
    crate::common::error2(0xC, 0);
    0
}

/// `cb_RESOURCESMODULE_RwEngine_Close(instance, offset, size)` (0x807D80): empties the arena, releases and frees
/// its memory (+0xC; the arena release 0x810030 only returns 1) and drops the instance count. Returns `instance`.
#[hook(addr = 0x807D80, conv = cdecl, name = "cb_RESOURCESMODULE_RwEngine_Close", expect = "E8 6B 04 00 00 A1 58 BC C9 00",
       unverified = "frontier2-rw2", route = "L2", hazards = "heap-writes")]
pub fn resources_module_close(instance: u32, _offset: u32, _size: u32) -> u32 {
    rw_resources_empty_arena();
    crate::generated::generated_leaves::g_fun_00810030_810030();
    rw_free(resources().mem_heap().read());
    resources().mem_heap().write(GPtr::NULL);
    RESOURCES_INSTANCES.set(RESOURCES_INSTANCES.get().wrapping_sub(1));
    instance
}

/// Destroys a resource entry as `RwResourcesFreeResEntry` and the purge loop of
/// `RwResourcesAllocateResEntry` do.
fn destroy_entry(e: GPtr<u8>) {
    let entry = RwResEntry::from(e);
    let f = entry.destroy_notify().read();
    if f != 0 {
        call_destroy_notify(f, e);
    }
    let r = entry.owner_ref().read();
    if r != 0 {
        Field::<u32>::at(p8(r)).write(0);
    }
    if entry.link().next().bits().read() != 0 {
        llink::remove(e);
        let m = resources();
        m.current_size().write(m.current_size().read().wrapping_sub(entry.size().read() as u32));
        arena_free_block_call(e);
    } else {
        rw_free(e);
    }
}

/// `RwResourcesFreeResEntry(e)` (0x807DE0); returns 1.
#[hook(addr = 0x807DE0, conv = cdecl, name = "RwResourcesFreeResEntry", expect = "56 8B 74 24 08 8B 46 14")]
pub fn rw_resources_free_res_entry(e: GPtr<u8>) -> u32 {
    destroy_entry(e);
    1
}

/// `_rwResourcesPurge()` (0x807E50): appends the older list to the current one and swaps them;
/// `reusageSize = 0`.
#[hook(addr = 0x807E50, conv = cdecl, name = "_rwResourcesPurge", expect = "8B 15 58 BC C9 00")]
pub fn rw_resources_purge() {
    let m = resources();
    let cur = p8(m.used_entries().bits().read());
    let old = p8(m.free_entries().bits().read());
    let first = llink::next(old);
    if first.addr() != old.addr() {
        let (cur_l, first_l) = (RwLlLink::from(cur), RwLlLink::from(first));
        if llink::next(cur).addr() == cur.addr() {
            cur_l.next().bits().write(a32(first));
            first_l.prev().bits().write(a32(cur));
            let last = llink::prev(old);
            cur_l.prev().bits().write(a32(last));
            RwLlLink::from(last).next().bits().write(a32(cur));
        } else {
            let tail = llink::prev(cur);
            RwLlLink::from(tail).next().bits().write(a32(first));
            first_l.prev().bits().write(a32(tail));
            let last = llink::prev(old);
            RwLlLink::from(last).next().bits().write(a32(cur));
            cur_l.prev().bits().write(a32(last));
        }
        llink::init(old);
    }
    resources().used_entries().bits().write(a32(old));
    resources().free_entries().bits().write(a32(cur));
    resources().reusage_size().write(0);
}

/// `RwResourcesAllocateResEntry(owner, ownerRef, size, destroyNotify)` (0x807ED0).
#[hook(addr = 0x807ED0, conv = cdecl, name = "RwResourcesAllocateResEntry", expect = "83 EC 08 53 56 57")]
pub fn rw_resources_allocate_res_entry(
    owner: u32,
    owner_ref: GPtr<u32>,
    size: u32,
    destroy_notify: u32,
) -> GPtr<u8> {
    let e = loop {
        let e = arena_find_free_call(resources().mem_heap().read(), size.wrapping_add(RwResEntry::SIZE as u32));
        if !e.is_null() {
            break e;
        }
        let older = p8(resources().free_entries().bits().read());
        let last = llink::prev(older);
        if last.addr() != older.addr() {
            destroy_entry(last);
            continue;
        }
        let cur = p8(resources().used_entries().bits().read());
        let last = llink::prev(cur);
        if last.addr() == cur.addr() {
            if !owner_ref.is_null() {
                owner_ref.write(0);
            }
            error2(0xC, size);
            return GPtr::NULL;
        }
        let m = resources();
        m.reusage_size().write(m.reusage_size().read().wrapping_add(RwResEntry::from(last).size().read() as u32));
        destroy_entry(last);
    };
    let cur = RwLlLink::from(p8(resources().used_entries().bits().read()));
    let entry = RwResEntry::from(e);
    entry.link().next().bits().write(cur.next().bits().read());
    entry.link().prev().bits().write(a32(cur.ptr()));
    RwLlLink::from(p8(cur.next().bits().read())).prev().bits().write(a32(e));
    cur.next().bits().write(a32(e));
    entry.owner().write(owner);
    entry.size().write(size as i32);
    entry.owner_ref().write(owner_ref.addr() as u32);
    entry.destroy_notify().write(destroy_notify);
    let m = resources();
    m.current_size().write(m.current_size().read().wrapping_add(size));
    if !owner_ref.is_null() {
        owner_ref.write(e.addr() as u32);
    }
    e
}

/// `_rwResourcesOpen()` (0x8082E0; by its bytes RW's `_rwPluginRegistryOpen`): the plugin-registry
/// entry freelist, no registries.
#[hook(addr = 0x8082E0, conv = cdecl, name = "FUN_008082e0", expect = "A1 B0 26 8E 00")]
pub fn rw_resources_open() -> u32 {
    let n = REG_ENTRY_PREALLOC_BLOCKS.get();
    let per = REG_ENTRY_BLOCK_SIZE.get();
    let fl = freelist_create_prealloc_call(0x3C, per, 4, n, REG_ENTRY_FREELIST_SPACE.ptr().cast(), 0x40000);
    REG_ENTRY_FREELIST.set(a32(fl));
    if fl.is_null() {
        return 0;
    }
    REGISTRY_COUNT.set(0);
    1
}

/// `_rwResourcesArenaInit(mem, size)` (0x80FFE0).
#[hook(addr = 0x80FFE0, conv = cdecl, name = "_rwResourcesArenaInit", expect = "8B 54 24 04 8B 4C 24 08")]
pub fn rw_resources_arena_init(mem: GPtr<u8>, size: u32) -> u32 {
    let m = mem.addr() as u32;
    let blk = m.wrapping_add(0x27) & !0x1F;
    let avail = (m.wrapping_add(size) & !0x1F)
        .wrapping_sub(blk)
        .wrapping_sub(0x20);
    if (avail as i32) < 0x20 {
        return 0;
    }
    let b = RwResourcesArenaBlock::from(p8(blk));
    b.arena().write(m);
    b.next().write(0);
    b.prev().write(0);
    b.used().write(0);
    b.size().write(avail);
    let arena = RwResourcesArena::from(mem);
    arena.first_block().write(blk);
    arena.free_hint().write(blk);
    1
}

fn arena_block_free(b: RwResourcesArenaBlock) -> bool {
    b.used().read() & 1 == 0
}

fn block(addr: u32) -> RwResourcesArenaBlock {
    RwResourcesArenaBlock::from(p8(addr))
}

/// `_rwResourcesArenaFreeBlock(data)` (0x810040): marks the block free, lowers the hint, merges with a
/// free previous and then a free next block.
#[hook(addr = 0x810040, conv = cdecl, name = "_rwResourcesArenaFreeBlock", expect = "8B 44 24 04 56 83 C0 E0")]
pub fn rw_resources_arena_free_block(data: GPtr<u8>) {
    let b = RwResourcesArenaBlock::from(data).offset(-1);
    let arena = RwResourcesArena::from(p8(b.arena().read()));
    let prev = block(b.prev().read());
    let next = block(b.next().read());
    b.used().write(0);
    let hint = arena.free_hint().read();
    if hint == 0 || a32(b.ptr()) < hint {
        arena.free_hint().write(a32(b.ptr()));
    }
    let mut cur = b;
    if !prev.is_null() && arena_block_free(prev) {
        prev.next().write(a32(next.ptr()));
        if !next.is_null() {
            next.prev().write(a32(prev.ptr()));
        }
        let s = b.size().read().wrapping_add(0x20);
        prev.size().write(prev.size().read().wrapping_add(s));
        cur = prev;
    }
    if !next.is_null() && arena_block_free(next) {
        let nn = next.next().read();
        cur.next().write(nn);
        if nn != 0 {
            block(nn).prev().write(a32(cur.ptr()));
        }
        let s = next.size().read().wrapping_add(0x20);
        cur.size().write(cur.size().read().wrapping_add(s));
    }
}

/// `_rwResourcesArenaFindFree(arena, size)` (0x8100C0): first free block from the hint with room for
/// `(size + 0x1F) & ~0x1F`; split when more than 0x40 bytes would remain; hint advanced past used
/// blocks when it was the hint. Returns the data pointer (block + 0x20) or NULL.
#[hook(addr = 0x8100C0, conv = cdecl, name = "FUN_008100c0", expect = "8B 44 24 08 56 57")]
pub fn rw_resources_arena_find_free(arena: GPtr<u8>, size: u32) -> GPtr<u8> {
    let arena = RwResourcesArena::from(arena);
    let need = size.wrapping_add(0x1F) & !0x1F;
    let mut found = block(0);
    let mut b = block(arena.free_hint().read());
    while !b.is_null() {
        if arena_block_free(b) && b.size().read() >= need {
            found = b;
            break;
        }
        b = block(b.next().read());
    }
    if found.is_null() {
        return found.ptr();
    }
    if found.size().read() > need.wrapping_add(0x40) {
        arena_split_block_call(found.ptr(), need);
    }
    if a32(found.ptr()) == arena.free_hint().read() {
        loop {
            let n = block(arena.free_hint().read()).next().read();
            arena.free_hint().write(n);
            if n == 0 || low_byte(block(n).used()).read() & 1 == 0 {
                break;
            }
        }
    }
    found.used().write(1);
    found.offset(1).ptr()
}

/// `_rwResourcesArenaSplitBlock(b, size)` (0x810140): the new block after `size` bytes of data absorbs
/// a free next block (`size = next.size - size + b.size`, as the bytes compute it).
#[hook(addr = 0x810140, conv = cdecl, name = "FUN_00810140", expect = "8B 4C 24 04 56 57")]
pub fn rw_resources_arena_split_block(b: GPtr<u8>, size: u32) -> GPtr<u8> {
    let b = RwResourcesArenaBlock::from(b);
    let next = block(b.next().read());
    let n = RwResourcesArenaBlock::from(b.offset(1).ptr().byte_add(size as i32 as isize));
    if !next.is_null() && arena_block_free(next) {
        n.next().write(next.next().read());
        let s = block(b.next().read()).size().read().wrapping_sub(size).wrapping_add(b.size().read());
        n.size().write(s);
    } else {
        n.next().write(a32(next.ptr()));
        n.size().write(b.size().read().wrapping_sub(size).wrapping_sub(0x20));
    }
    b.next().write(a32(n.ptr()));
    let nn = n.next().read();
    n.used().write(0);
    n.prev().write(a32(b.ptr()));
    if nn != 0 {
        block(nn).prev().write(a32(n.ptr()));
    }
    b.size().write(size);
    n.arena().write(b.arena().read());
    n.ptr()
}

/// Every `#[hook]` of this module.
/// `RwFreeListCreateAndPreallocateSpace(entrySize, entriesPerBlock, alignment, numBlocks,
/// inPlaceSpace, hint)` (0x801B70): a `jmp _rwFreeListCreateInternal` (STD-3, written, unverified).
// Not hooked: a 5-byte `jmp` into .text (sa-hook only takes jmp stubs into .HOODLUM).
#[sa_core::native(addr = 0x801B70, conv = cdecl, name = "RwFreeListCreateAndPreallocateSpace")]
pub fn rw_freelist_create_and_preallocate_space(
    size: u32,
    per_block: u32,
    align: u32,
    n: u32,
    space: GPtr<u8>,
    hint: u32,
) -> GPtr<u8> {
    freelist_create_internal_call(size, per_block, align, n, space, hint)
}

pub const HOOKS: &[HookReg] = &[
    HOOK_RW_RESOURCES_SET_ARENA_SIZE,
    HOOK_RESOURCES_MODULE_CLOSE,
    HOOK_RW_RESOURCES_EMPTY_ARENA,
    HOOK_RW_FREELIST_SET_FLAGS,
    HOOK_RW_FREELIST_CREATE,
    HOOK_RW_FREELIST_CREATE_INTERNAL,
    HOOK_RW_FREELIST_DESTROY,
    HOOK_RW_FREELIST_ALLOC_REAL,
    HOOK_RW_FREELIST_FREE_REAL,
    HOOK_RW_FREELIST_PURGE,
    HOOK_RW_FREELIST_PURGE_ALL,
    HOOK_RW_MEMORY_OPEN,
    HOOK_RW_MEMORY_CLOSE,
    HOOK_RESOURCES_MODULE_OPEN,
    HOOK_RW_RESOURCES_FREE_RES_ENTRY,
    HOOK_RW_RESOURCES_PURGE,
    HOOK_RW_RESOURCES_ALLOCATE_RES_ENTRY,
    HOOK_RW_RESOURCES_OPEN,
    HOOK_RW_RESOURCES_ARENA_INIT,
    HOOK_RW_RESOURCES_ARENA_FREE_BLOCK,
    HOOK_RW_RESOURCES_ARENA_FIND_FREE,
    HOOK_RW_RESOURCES_ARENA_SPLIT_BLOCK,
];

/// Every `#[native]` of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_RW_FREELIST_CREATE_AND_PREALLOCATE_SPACE];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = MEMORY_GLOBALS;
