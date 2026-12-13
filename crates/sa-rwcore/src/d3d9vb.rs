//! PORT-RW-4 module `d3d9vb`: the D3D9 driver's vertex-buffer managers (static shared buffers per stride
//! with free-block lists, the dynamic buffer descriptors and the four rotating Im buffers) and
//! `RwD3D9IndexBufferCreate` (see docs/arch/rw-port.md, PORT-RW-4). Ported from the 1.0 US bytes
//! (0x7F5500..0x7F5EE7, 0x4C9970); `docs/re/specs/RW/RwD3D9VertexBuffer.md` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, Global, GlobalDesc};
use sa_core::view::Field;
use sa_core::{hook, orig};

use crate::common::{element, p8, rw_memory_alloc, rw_memory_free};
use crate::d3d9state::device;
use crate::d3d9sys::device_caps;

sa_core::globals! {
    list VB_GLOBALS;
    /// The static manager's stride entries
    static STATIC_LIST @ 0xC97B7C: u32 = 0;
    /// Freelists of the stride entries, free blocks and created buffers
    static FL_NODES @ 0xC97B80: u32 = 0;
    static FL_BLOCKS @ 0xC97B84: u32 = 0;
    static FL_RECORDS @ 0xC97B88: u32 = 0;
    /// The dynamic vertex-buffer descriptors and their freelist
    static DYN_LIST @ 0xC97B8C: u32 = 0;
    static FL_DYN @ 0xC97B90: u32 = 0;
    /// The four rotating Im buffers: the current one, and each one's used bytes, capacity and buffer
    static IM_CURRENT @ 0xC97B94: u32 = 0;
    static IM_USED @ 0xC97B98: [u32; 4] = [0; 4];
    static IM_CAPACITY @ 0xC97BA8: [u32; 4] = [0; 4];
    static IM_VB @ 0xC97BB8: [u32; 4] = [0; 4];
    /// Default static vertex-buffer size in bytes
    static DEFAULT_SIZE @ 0x8E2414: u32 = 0x20000;
}

pub use crate::bindings::free_list_create;
pub use crate::bindings::free_list_destroy;
pub use crate::bindings::dynamic_vertex_buffer_create as dyn_create_call;
pub use crate::bindings::manager_close_call;
use crate::views::{RwD3D9CreatedVB, RwD3D9DynamicVB, RwD3D9FreeVBlock, RwD3D9StrideEntry};
orig! {
    /// `IDirect3DDevice9::CreateVertexBuffer` (+0x68)
    pub fn dev_create_vertex_buffer(dev: GPtr<u8>, len: u32, usage: u32, fvf: u32, pool: u32, out: GPtr<u32>, shared: u32) -> i32 = stdcall vslot 0x68 => unported;
    /// `IDirect3DVertexBuffer9::Lock` (+0x2C)
    pub fn vb_lock(vb: GPtr<u8>, offset: u32, size: u32, data: u32, flags: u32) -> i32 = stdcall vslot 0x2C => unported;
    /// `IDirect3DVertexBuffer9::Unlock` (+0x30)
    pub fn vb_unlock(vb: GPtr<u8>) -> i32 = stdcall vslot 0x30 => unported;
    /// `IUnknown::Release` (+8)
    pub fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
    /// `D3DResourceSystem::CreateIndexBuffer(numIndices, format, out)` (0x7306A0)
    pub fn resource_create_index_buffer(num: u32, fmt: u32, out: u32) -> i32 = cdecl 0x7306A0 => unported;
    /// `_rwD3D9DynamicVertexBufferManagerCreate()` (0x7F5940)
    pub fn dyn_manager_create_call() -> u32 = cdecl 0x7F5940 => dynamic_vertex_buffer_manager_create;
}

fn static_head() -> RwD3D9StrideEntry {
    RwD3D9StrideEntry::from(p8(STATIC_LIST.get()))
}

fn dyn_head() -> RwD3D9DynamicVB {
    RwD3D9DynamicVB::from(p8(DYN_LIST.get()))
}

#[inline]
fn im(array: &Global<[u32; 4]>, i: u32) -> GPtr<u32> {
    element::<Field<u32>>(array.ptr().cast(), i as usize).ptr().cast()
}

use sa_core::field::addr32 as a;

fn hwtl() -> bool {
    device_caps().dev_caps().read() & 0x1_0000 != 0
}

/// `RwD3D9IndexBufferCreate` (0x4C9970): `D3DResourceSystem::CreateIndexBuffer(n, INDEX16, out)`;
/// `hr >= 0`.
#[hook(addr = 0x4C9970, conv = cdecl, name = "RwD3D9IndexBufferCreate", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn index_buffer_create(num: u32, out: u32) -> u32 {
    (resource_create_index_buffer(num, 0x65, out) >= 0) as u32
}

/// `RwD3D9CreateVertexBuffer` (0x7F5500): carves `size` bytes out of a shared managed buffer of the stride
/// (the first free block that is large enough, else a new buffer of `max(size, default rounded to the
/// stride)` bytes, `CreateVertexBuffer(len, WRITEONLY, 0, MANAGED)`); returns the buffer and the byte
/// offset. A failed creation frees the block and returns 0 (the stride node stays).
#[hook(addr = 0x7F5500, conv = cdecl, name = "RwD3D9CreateVertexBuffer", expect = "53 8B 5C 24 08 55")]
pub fn create_vertex_buffer(stride: u32, size: u32, vb_out: GPtr<u32>, offset_out: GPtr<u32>) -> u32 {
    let mut node = p8(STATIC_LIST.get());
    while !node.is_null() && RwD3D9StrideEntry::from(node).stride().read() != stride {
        node = p8(RwD3D9StrideEntry::from(node).next().read());
    }
    if node.is_null() {
        node = rw_memory_alloc(p8(FL_NODES.get()), 0x30411);
        RwD3D9StrideEntry::from(node).stride().write(stride);
        RwD3D9StrideEntry::from(node).free_list().write(0);
        RwD3D9StrideEntry::from(node).vb_list().write(0);
        RwD3D9StrideEntry::from(node).next().write(STATIC_LIST.get());
        STATIC_LIST.set(a(node));
    }
    let mut blk = p8(RwD3D9StrideEntry::from(node).free_list().read());
    while !blk.is_null() && RwD3D9FreeVBlock::from(blk).size().read() < size {
        blk = p8(RwD3D9FreeVBlock::from(blk).next().read());
    }
    if blk.is_null() {
        blk = rw_memory_alloc(p8(FL_BLOCKS.get()), 0x30411);
        RwD3D9FreeVBlock::from(blk).offset().write(0);
        let rounded = (DEFAULT_SIZE.get().wrapping_add(stride).wrapping_sub(1) / stride).wrapping_mul(stride);
        RwD3D9FreeVBlock::from(blk).size().write(rounded);
        if size >= rounded {
            RwD3D9FreeVBlock::from(blk).size().write(size);
        }
        let hr = dev_create_vertex_buffer(device(), RwD3D9FreeVBlock::from(blk).size().read(), 8, 0, 1, blk.byte_add(8).cast(), 0);
        if hr != 0 {
            rw_memory_free(p8(FL_BLOCKS.get()), blk);
            return 0;
        }
        RwD3D9FreeVBlock::from(blk).prev().write(0);
        RwD3D9FreeVBlock::from(blk).next().write(RwD3D9StrideEntry::from(node).free_list().read());
        let head = RwD3D9StrideEntry::from(node).free_list().read();
        if head != 0 {
            RwD3D9FreeVBlock::from(p8(head)).prev().write(a(blk));
        }
        RwD3D9StrideEntry::from(node).free_list().write(a(blk));
        let rec = rw_memory_alloc(p8(FL_RECORDS.get()), 0x30411);
        RwD3D9CreatedVB::from(rec).vertex_buffer().write(RwD3D9FreeVBlock::from(blk).vertex_buffer().read());
        RwD3D9CreatedVB::from(rec).next().write(RwD3D9StrideEntry::from(node).vb_list().read());
        RwD3D9StrideEntry::from(node).vb_list().write(a(rec));
    }
    vb_out.write(RwD3D9FreeVBlock::from(blk).vertex_buffer().read());
    let off = RwD3D9FreeVBlock::from(blk).offset().read();
    offset_out.write(off);
    RwD3D9FreeVBlock::from(blk).offset().write(off.wrapping_add(size));
    let left = RwD3D9FreeVBlock::from(blk).size().read().wrapping_sub(size);
    RwD3D9FreeVBlock::from(blk).size().write(left);
    if left == 0 {
        let prev = RwD3D9FreeVBlock::from(blk).prev().read();
        if prev != 0 {
            RwD3D9FreeVBlock::from(p8(prev)).next().write(RwD3D9FreeVBlock::from(blk).next().read());
        }
        let next = RwD3D9FreeVBlock::from(blk).next().read();
        if next != 0 {
            RwD3D9FreeVBlock::from(p8(next)).prev().write(RwD3D9FreeVBlock::from(blk).prev().read());
        }
        if RwD3D9StrideEntry::from(node).free_list().read() == a(blk) {
            RwD3D9StrideEntry::from(node).free_list().write(RwD3D9FreeVBlock::from(blk).next().read());
        }
        rw_memory_free(p8(FL_BLOCKS.get()), blk);
    }
    1
}

/// A free block of `node` on `vb` adjacent to `[offset, offset + size)` (either side), from the head.
fn find_adjacent(node: GPtr<u8>, vb: u32, offset: u32, size: u32) -> GPtr<u8> {
    let rw_d3_d9_stride_entry = RwD3D9StrideEntry::from(node);
    let mut b = p8(rw_d3_d9_stride_entry.free_list().read());
    while !b.is_null() {
        if RwD3D9FreeVBlock::from(b).vertex_buffer().read() == vb {
            let (o, s) = (RwD3D9FreeVBlock::from(b).offset().read(), RwD3D9FreeVBlock::from(b).size().read());
            if o.wrapping_add(s) == offset || size.wrapping_add(offset) == o {
                return b;
            }
        }
        b = p8(RwD3D9FreeVBlock::from(b).next().read());
    }
    GPtr::NULL
}

/// `RwD3D9DestroyVertexBuffer` (0x7F56A0): gives `[offset, offset + size)` of `vb` back to its stride
/// node: merged into an adjacent free block (and the merged block again into further adjacent ones,
/// each absorbed block unlinked and freed), else a new free block at the list head. Unknown strides are
/// ignored.
#[hook(addr = 0x7F56A0, conv = cdecl, name = "RwD3D9DestroyVertexBuffer", expect = "51 53 55 8B 2D 7C 7B C9 00")]
pub fn destroy_vertex_buffer(stride: u32, size: u32, vb: u32, offset: u32) {
    let mut node = p8(STATIC_LIST.get());
    while !node.is_null() && RwD3D9StrideEntry::from(node).stride().read() != stride {
        node = p8(RwD3D9StrideEntry::from(node).next().read());
    }
    if node.is_null() {
        return;
    }
    let mut blk = find_adjacent(node, vb, offset, size);
    if blk.is_null() {
        let b = rw_memory_alloc(p8(FL_BLOCKS.get()), 0x30411);
        RwD3D9FreeVBlock::from(b).offset().write(offset);
        RwD3D9FreeVBlock::from(b).size().write(size);
        RwD3D9FreeVBlock::from(b).vertex_buffer().write(vb);
        RwD3D9FreeVBlock::from(b).prev().write(0);
        RwD3D9FreeVBlock::from(b).next().write(RwD3D9StrideEntry::from(node).free_list().read());
        let head = RwD3D9StrideEntry::from(node).free_list().read();
        if head != 0 {
            RwD3D9FreeVBlock::from(p8(head)).prev().write(a(b));
        }
        RwD3D9StrideEntry::from(node).free_list().write(a(b));
        return;
    }
    let (mut off, mut sz) = (offset, size);
    loop {
        let (o, s) = (RwD3D9FreeVBlock::from(blk).offset().read(), RwD3D9FreeVBlock::from(blk).size().read());
        if o.wrapping_add(s) == off {
            RwD3D9FreeVBlock::from(blk).size().write(s.wrapping_add(sz));
        } else if sz.wrapping_add(off) == o {
            RwD3D9FreeVBlock::from(blk).offset().write(off);
            RwD3D9FreeVBlock::from(blk).size().write(s.wrapping_add(sz));
        }
        off = RwD3D9FreeVBlock::from(blk).offset().read();
        sz = RwD3D9FreeVBlock::from(blk).size().read();
        let merged = blk;
        blk = find_adjacent(node, vb, off, sz);
        if blk.is_null() {
            return;
        }
        let prev = RwD3D9FreeVBlock::from(merged).prev().read();
        if prev != 0 {
            RwD3D9FreeVBlock::from(p8(prev)).next().write(RwD3D9FreeVBlock::from(merged).next().read());
        }
        let next = RwD3D9FreeVBlock::from(merged).next().read();
        if next != 0 {
            RwD3D9FreeVBlock::from(p8(next)).prev().write(RwD3D9FreeVBlock::from(merged).prev().read());
        }
        if RwD3D9StrideEntry::from(node).free_list().read() == a(merged) {
            RwD3D9StrideEntry::from(node).free_list().write(RwD3D9FreeVBlock::from(merged).next().read());
        }
        rw_memory_free(p8(FL_BLOCKS.get()), merged);
    }
}

/// `RwD3D9VertexBufferManagerChangeDefaultSize` (0x7F57F0).
#[hook(addr = 0x7F57F0, conv = cdecl, name = "RwD3D9VertexBufferManagerChangeDefaultSize", expect = "8B 44 24 04 A3 14 24 8E 00")]
pub fn vertex_buffer_manager_change_default_size(size: u32) {
    DEFAULT_SIZE.set(size);
}

/// `FUN_007f5800` (`_rwD3D9DynamicVertexBufferManagerFrame`): the four Im buffers' used counts 0, the
/// current index advanced (mod 4).
#[hook(addr = 0x7F5800, conv = cdecl, name = "FUN_007f5800", expect = "33 C0 A3 98 7B C9 00")]
pub fn dynamic_vertex_buffer_manager_frame() {
    for i in 0..4 {
        im(&IM_USED, i).write(0);
    }
    let c = IM_CURRENT.get().wrapping_add(1);
    IM_CURRENT.set(c);
    if c >= 4 {
        IM_CURRENT.set(0);
    }
}

/// The dynamic descriptor of `vb` marked unused (owner cleared), if any.
fn dyn_forget(vb: u32) {
    let mut d = p8(DYN_LIST.get());
    while !d.is_null() {
        if RwD3D9DynamicVB::from(d).vertex_buffer().read() == vb {
            RwD3D9DynamicVB::from(d).used().write(0);
            RwD3D9DynamicVB::from(d).owner().write(0);
            return;
        }
        d = p8(RwD3D9DynamicVB::from(d).next().read());
    }
}

/// The Im-buffer reset of release / close: index 0, every buffer's used / capacity 0, its descriptor
/// forgotten and the slot cleared.
fn im_reset() {
    IM_CURRENT.set(0);
    for i in 0..4 {
        let vb = im(&IM_VB, i).read();
        im(&IM_USED, i).write(0);
        im(&IM_CAPACITY, i).write(0);
        if vb != 0 {
            dyn_forget(vb);
            im(&IM_VB, i).write(0);
        }
    }
}

/// `_rwD3D9DynamicVertexBufferRelease` (0x7F5840): Im reset; with hardware T&L every descriptor's buffer
/// is released and its owner variable cleared (D3DPOOL_DEFAULT buffers before a device reset).
#[hook(addr = 0x7F5840, conv = cdecl, name = "_rwD3D9DynamicVertexBufferRelease", expect = "53 33 DB 56 8B 35 8C 7B C9 00")]
pub fn dynamic_vertex_buffer_release() {
    im_reset();
    if !hwtl() {
        return;
    }
    let mut d = p8(DYN_LIST.get());
    while !d.is_null() {
        let next = RwD3D9DynamicVB::from(d).next().read();
        let vb = RwD3D9DynamicVB::from(d).vertex_buffer().read();
        if vb != 0 {
            com_release(p8(vb));
            RwD3D9DynamicVB::from(d).vertex_buffer().write(0);
            let owner = RwD3D9DynamicVB::from(d).owner().read();
            if owner != 0 {
                Field::<u32>::at(p8(owner)).write(0);
            }
        }
        d = p8(next);
    }
}

/// `_rwD3D9DynamicVertexBufferRestore` (0x7F58D0): with hardware T&L re-creates every released
/// descriptor buffer (`CreateVertexBuffer(size, DYNAMIC | WRITEONLY, 0, DEFAULT)`, owner updated; a failure
/// returns 0), then (tail call) `_rwD3D9DynamicVertexBufferManagerCreate`.
#[hook(addr = 0x7F58D0, conv = cdecl, name = "_rwD3D9DynamicVertexBufferRestore", expect = "8B 0D 1C BF C9 00")]
pub fn dynamic_vertex_buffer_restore() -> u32 {
    if hwtl() {
        let mut d = p8(DYN_LIST.get());
        while !d.is_null() {
            let next = RwD3D9DynamicVB::from(d).next().read();
            if RwD3D9DynamicVB::from(d).vertex_buffer().read() == 0 {
                let hr = dev_create_vertex_buffer(device(), RwD3D9DynamicVB::from(d).size().read(), 0x208, 0, 0, d.byte_add(8).cast(), 0);
                let owner = RwD3D9DynamicVB::from(d).owner().read();
                if owner != 0 {
                    Field::<u32>::at(p8(owner)).write(RwD3D9DynamicVB::from(d).vertex_buffer().read());
                }
                if hr < 0 {
                    return 0;
                }
            }
            d = p8(next);
        }
    }
    dyn_manager_create_call()
}

/// `FUN_007f5940` (`_rwD3D9DynamicVertexBufferManagerCreate`): index 0; with hardware T&L four Im
/// buffers of 0x40000 bytes, else one (the other slots cleared after it succeeds). 0 on a failed
/// creation.
#[hook(addr = 0x7F5940, conv = cdecl, name = "FUN_007f5940", expect = "A1 1C BF C9 00 53")]
pub fn dynamic_vertex_buffer_manager_create() -> u32 {
    IM_CURRENT.set(0);
    if hwtl() {
        for i in 0..4 {
            im(&IM_USED, i).write(0);
            im(&IM_CAPACITY, i).write(0x40000);
            if dyn_create_call(0x40000, im(&IM_VB, i)) == 0 {
                return 0;
            }
        }
        return 1;
    }
    im(&IM_USED, 0).write(0);
    im(&IM_CAPACITY, 0).write(0x40000);
    if dyn_create_call(0x40000, im(&IM_VB, 0)) == 0 {
        return 0;
    }
    for i in 1..4 {
        im(&IM_USED, i).write(0);
        im(&IM_VB, i).write(0);
        im(&IM_CAPACITY, i).write(0);
    }
    1
}

/// `RwD3D9DynamicVertexBufferCreate` (0x7F5A00): reuses an unused descriptor of exactly `size` bytes;
/// else releases the buffer of the largest unused one (first on ties) and re-creates it, or allocates a
/// new descriptor at the list head. `CreateVertexBuffer(size, DYNAMIC | WRITEONLY, 0, DEFAULT with
/// hardware T&L / SYSTEMMEM)`; any non-zero HRESULT returns 0.
#[hook(addr = 0x7F5A00, conv = cdecl, name = "RwD3D9DynamicVertexBufferCreate", expect = "A1 8C 7B C9 00 53")]
pub fn dynamic_vertex_buffer_create(size: u32, out: GPtr<u32>) -> u32 {
    let mut best = GPtr::<u8>::NULL;
    let mut d = p8(DYN_LIST.get());
    while !d.is_null() {
        let next = RwD3D9DynamicVB::from(d).next().read();
        if RwD3D9DynamicVB::from(d).used().read() == 0 {
            let s = RwD3D9DynamicVB::from(d).size().read();
            if s == size {
                RwD3D9DynamicVB::from(d).used().write(1);
                out.write(RwD3D9DynamicVB::from(d).vertex_buffer().read());
                RwD3D9DynamicVB::from(d).owner().write(out.addr() as u32);
                return 1;
            }
            if best.is_null() || RwD3D9DynamicVB::from(best).size().read() < s {
                best = d;
            }
        }
        d = p8(next);
    }
    let desc = if !best.is_null() {
        com_release(p8(RwD3D9DynamicVB::from(best).vertex_buffer().read()));
        RwD3D9DynamicVB::from(best).vertex_buffer().write(0);
        best
    } else {
        let n = rw_memory_alloc(p8(FL_DYN.get()), 0x40411);
        RwD3D9DynamicVB::from(n).next().write(DYN_LIST.get());
        DYN_LIST.set(a(n));
        n
    };
    let pool = (!device_caps().dev_caps().read() >> 15) & 2;
    if dev_create_vertex_buffer(device(), size, 0x208, 0, pool, out, 0) != 0 {
        return 0;
    }
    RwD3D9DynamicVB::from(desc).size().write(size);
    RwD3D9DynamicVB::from(desc).used().write(1);
    RwD3D9DynamicVB::from(desc).owner().write(out.addr() as u32);
    RwD3D9DynamicVB::from(desc).vertex_buffer().write(out.read());
    1
}

/// `RwD3D9DynamicVertexBufferDestroy` (0x7F5AE0): the descriptor of `vb` becomes unused (buffer kept).
#[hook(addr = 0x7F5AE0, conv = cdecl, name = "RwD3D9DynamicVertexBufferDestroy", expect = "A1 8C 7B C9 00 33 D2")]
pub fn dynamic_vertex_buffer_destroy(vb: u32) {
    dyn_forget(vb);
}

/// `RwD3D9DynamicVertexBufferLock` (0x7F5B10): `bytes = vertexSize * numVertices` from the current Im
/// buffer at the used count rounded up to the vertex size; when it does not fit (hardware T&L) another
/// buffer with room becomes current, else the next one is started from 0. A buffer too small for
/// `bytes` is re-created at that size. Offset 0 locks with DISCARD, else NOOVERWRITE (both NOSYSLOCK);
/// returns the buffer, the data pointer, the base vertex index and `hr >= 0`.
#[hook(addr = 0x7F5B10, conv = cdecl, name = "RwD3D9DynamicVertexBufferLock", expect = "8B 4C 24 04 A1 1C BF C9 00")]
pub fn dynamic_vertex_buffer_lock(vsize: u32, num: u32, vb_out: GPtr<u32>, data: u32, base_index: GPtr<u32>) -> u32 {
    let bytes = vsize.wrapping_mul(num);
    let mut cur = IM_CURRENT.get();
    let fits = |i: u32| {
        let off = (im(&IM_USED, i).read().wrapping_add(vsize).wrapping_sub(1) / vsize).wrapping_mul(vsize);
        let end = off.wrapping_add(bytes);
        (off, end, end <= im(&IM_CAPACITY, i).read())
    };
    let (mut off, mut end) = (0u32, bytes);
    if hwtl() {
        let (o, e, ok) = fits(cur);
        if ok {
            (off, end) = (o, e);
        } else {
            let mut found = None;
            for i in 0..4u32 {
                if i == cur {
                    continue;
                }
                let (o, e, ok) = fits(i);
                if ok {
                    found = Some((i, o, e));
                    break;
                }
            }
            if let Some((i, o, e)) = found {
                cur = i;
                IM_CURRENT.set(cur);
                (off, end) = (o, e);
            } else {
                cur = cur.wrapping_add(1);
                IM_CURRENT.set(cur);
                if cur >= 4 {
                    cur = 0;
                    IM_CURRENT.set(0);
                }
            }
        }
    }
    if bytes > im(&IM_CAPACITY, cur).read() {
        dyn_forget(im(&IM_VB, cur).read());
        cur = IM_CURRENT.get();
        im(&IM_CAPACITY, cur).write(bytes);
        dyn_create_call(bytes, im(&IM_VB, cur));
        cur = IM_CURRENT.get();
    }
    let vb = p8(im(&IM_VB, cur).read());
    let hr = if off == 0 {
        let hr = vb_lock(vb, 0, bytes, data, 0x2800);
        im(&IM_USED, IM_CURRENT.get()).write(bytes);
        base_index.write(0);
        hr
    } else {
        let hr = vb_lock(vb, off, bytes, data, 0x1800);
        im(&IM_USED, IM_CURRENT.get()).write(end);
        base_index.write(off / vsize);
        hr
    };
    vb_out.write(im(&IM_VB, IM_CURRENT.get()).read());
    (hr >= 0) as u32
}

/// `RwD3D9DynamicVertexBufferUnlock` (0x7F5C90): `Unlock`; `hr >= 0`.
#[hook(addr = 0x7F5C90, conv = cdecl, name = "RwD3D9DynamicVertexBufferUnlock", expect = "8B 44 24 04 50 8B 08")]
pub fn dynamic_vertex_buffer_unlock(vb: GPtr<u8>) -> u32 {
    (vb_unlock(vb) >= 0) as u32
}

/// `_rwD3D9VertexBufferManagerOpen` (0x7F5CB0): close, the four freelists (nodes 0x10 x 16, blocks
/// 0x14 x 100, records 8 x 100, dynamic descriptors 0x14 x 42; alignment 4, hint 0x40411), the dynamic
/// manager (result ignored); returns 1.
#[hook(addr = 0x7F5CB0, conv = cdecl, name = "_rwD3D9VertexBufferManagerOpen", expect = "E8 6B 00 00 00")]
pub fn vertex_buffer_manager_open() -> u32 {
    manager_close_call();
    FL_NODES.set(a(free_list_create(0x10, 0x10, 4, 0x4_0411)));
    FL_BLOCKS.set(a(free_list_create(0x14, 0x64, 4, 0x4_0411)));
    FL_RECORDS.set(a(free_list_create(8, 0x64, 4, 0x4_0411)));
    FL_DYN.set(a(free_list_create(0x14, 0x2A, 4, 0x4_0411)));
    dyn_manager_create_call();
    1
}

/// `_rwD3D9VertexBufferManagerClose` (0x7F5D20): Im reset; every dynamic descriptor's buffer released
/// (owner cleared) and the descriptor freed; every stride node's free blocks freed, its buffers released
/// and records freed, the node freed; the four freelists destroyed.
#[hook(addr = 0x7F5D20, conv = cdecl, name = "_rwD3D9VertexBufferManagerClose", expect = "8B 0D 8C 7B C9 00 57")]
pub fn vertex_buffer_manager_close() {
    im_reset();
    while DYN_LIST.get() != 0 {
        let d = p8(DYN_LIST.get());
        let next = RwD3D9DynamicVB::from(d).next().read();
        let vb = RwD3D9DynamicVB::from(d).vertex_buffer().read();
        if vb != 0 {
            com_release(p8(vb));
            dyn_head().vertex_buffer().write(0);
            let owner = dyn_head().owner().read();
            if owner != 0 {
                Field::<u32>::at(p8(owner)).write(0);
            }
        }
        rw_memory_free(p8(FL_DYN.get()), p8(DYN_LIST.get()));
        DYN_LIST.set(next);
    }
    if FL_DYN.get() != 0 {
        free_list_destroy(p8(FL_DYN.get()));
        FL_DYN.set(0);
    }
    while STATIC_LIST.get() != 0 {
        let node = p8(STATIC_LIST.get());
        let next = RwD3D9StrideEntry::from(node).next().read();
        while static_head().free_list().read() != 0 {
            let b = p8(static_head().free_list().read());
            let nb = RwD3D9FreeVBlock::from(b).next().read();
            rw_memory_free(p8(FL_BLOCKS.get()), b);
            static_head().free_list().write(nb);
        }
        while static_head().vb_list().read() != 0 {
            let r = p8(static_head().vb_list().read());
            let nr = RwD3D9CreatedVB::from(r).next().read();
            let vb = RwD3D9CreatedVB::from(r).vertex_buffer().read();
            if vb != 0 {
                com_release(p8(vb));
            }
            rw_memory_free(p8(FL_RECORDS.get()), p8(static_head().vb_list().read()));
            static_head().vb_list().write(nr);
        }
        rw_memory_free(p8(FL_NODES.get()), p8(STATIC_LIST.get()));
        STATIC_LIST.set(next);
    }
    for fl in [&FL_RECORDS, &FL_BLOCKS, &FL_NODES] {
        if fl.get() != 0 {
            free_list_destroy(p8(fl.get()));
            fl.set(0);
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_INDEX_BUFFER_CREATE,
    HOOK_CREATE_VERTEX_BUFFER,
    HOOK_DESTROY_VERTEX_BUFFER,
    HOOK_VERTEX_BUFFER_MANAGER_CHANGE_DEFAULT_SIZE,
    HOOK_DYNAMIC_VERTEX_BUFFER_MANAGER_FRAME,
    HOOK_DYNAMIC_VERTEX_BUFFER_RELEASE,
    HOOK_DYNAMIC_VERTEX_BUFFER_RESTORE,
    HOOK_DYNAMIC_VERTEX_BUFFER_MANAGER_CREATE,
    HOOK_DYNAMIC_VERTEX_BUFFER_CREATE,
    HOOK_DYNAMIC_VERTEX_BUFFER_DESTROY,
    HOOK_DYNAMIC_VERTEX_BUFFER_LOCK,
    HOOK_DYNAMIC_VERTEX_BUFFER_UNLOCK,
    HOOK_VERTEX_BUFFER_MANAGER_OPEN,
    HOOK_VERTEX_BUFFER_MANAGER_CLOSE,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = VB_GLOBALS;
