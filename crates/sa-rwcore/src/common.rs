//! Helpers shared by the PORT-RW-1 modules: raw field access, x87 shorthands, `RwGlobals` (`[0xC97B24]`)
//! and its memory function table, engine-plugin module bases, and the RW error calls.

use sa_core::mem::{GPtr, GameData, Global, GlobalDesc};
use sa_core::orig;
use sa_core::view::{Field, Place};
use sa_core::views::RwObjectHasFrame;

use crate::views::RwGlobals;

sa_core::globals! {
    list COMMON_GLOBALS;
    /// `RwEngineInstance` (the `RwGlobals*`, `G` in the specs)
    pub static RW_ENGINE_INSTANCE @ 0xC97B24: u32 = 0;
}

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = COMMON_GLOBALS;

pub use sa_core::field::at;

pub use sa_core::field::rd;

pub use sa_core::field::wr;

pub use sa_core::field::g;

pub use sa_core::field::p8;

pub use sa_math::fpu::x;

pub use sa_math::fpu::f32_of;

/// `G` = `[0xC97B24]`.
#[inline]
pub fn rw_globals() -> RwGlobals {
    RwGlobals::from(p8(RW_ENGINE_INSTANCE.get()))
}

/// The global that holds a plugin's offset (an engine plugin's data in `RwGlobals`, an object plugin's
/// data in its object; the plugin's registration stores it): a named global, or its address where it has
/// no name yet.
pub trait PluginOffset: Copy {
    fn offset(self) -> u32;
}

impl PluginOffset for usize {
    #[inline(always)]
    fn offset(self) -> u32 {
        g::<u32>(self).read()
    }
}

impl PluginOffset for &Global<u32> {
    #[inline(always)]
    fn offset(self) -> u32 {
        self.get()
    }
}

impl PluginOffset for &Global<i32> {
    #[inline(always)]
    fn offset(self) -> u32 {
        self.get() as u32
    }
}

/// An engine-plugin module: `G + [offset_global]`.
#[inline]
pub fn module(offset_global: impl PluginOffset) -> GPtr<u8> {
    let off = offset_global.offset();
    p8(RW_ENGINE_INSTANCE.get().wrapping_add(off))
}

/// Element `i` of an array at `base`, its address computed as an integer (`base + i * size`) the way the
/// original indexes the driver's fixed arrays; LLVM keeps the per-element accesses of a loop over it.
#[inline(always)]
pub fn element<P: Place>(base: GPtr<u8>, i: usize) -> P {
    P::at(GPtr::from_addr(base.addr().wrapping_add(i.wrapping_mul(P::SIZE))))
}

/// A pointer field's dword, for the original's plain moves of it.
#[inline(always)]
pub fn word<T>(field: Field<T>) -> Field<u32> {
    Field::at(field.ptr())
}

/// A field's low byte, for the original's byte loads and stores of a wider field.
#[inline(always)]
pub fn low_byte<T>(field: Field<T>) -> Field<u8> {
    Field::at(field.ptr())
}

/// An object's frame-sync callback.
#[inline(always)]
pub fn sync_callback(object: RwObjectHasFrame) -> Field<u32> {
    Field::at(object.sync().ptr())
}

/// An object plugin's data: `object + [offset_global]`.
#[inline]
pub fn plugin_data(object: GPtr<u8>, offset_global: impl PluginOffset) -> GPtr<u8> {
    object.byte_add(offset_global.offset() as i32 as isize)
}

pub use sa_core::bindings::rw_error1;
pub use sa_core::bindings::rw_error_set;
orig! {
    /// `G->rwmalloc(size, hint)` (`RwGlobals` +0x134)
    pub fn rw_malloc(size: u32, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x134 => unported;
    /// `G->rwfree(p)` (+0x138)
    pub fn rw_free(p: GPtr<u8>) = cdecl table 0xC97B24 0x138 => unported;
    /// `G->rwrealloc(p, size, hint)` (+0x13C)
    pub fn rw_realloc(p: GPtr<u8>, size: u32, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x13C => unported;
    /// `G->rwcalloc(n, size, hint)` (+0x140)
    pub fn rw_calloc(n: u32, size: u32, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x140 => unported;
    /// `G->memoryAlloc(freelist, hint)` (+0x144, `_rwFreeListAllocReal` by default)
    pub fn rw_memory_alloc(fl: GPtr<u8>, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x144 => unported;
    /// `G->memoryFree(freelist, p)` (+0x148, `_rwFreeListFreeReal` by default)
    pub fn rw_memory_free(fl: GPtr<u8>, p: GPtr<u8>) -> GPtr<u8> = cdecl table 0xC97B24 0x148 => unported;
    /// `_rwerror(code, a)` (0x8088D0, varargs; two arguments)
    pub fn rw_error2(code: u32, a: u32) -> u32 = cdecl 0x8088D0 => unported;
}

/// Byte copy `n` bytes (`rep movs` dword part, then the byte tail; no overlap in the callers).
pub fn copy_bytes(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    let dw = n >> 2;
    for k in 0..dw as isize {
        wr::<u32>(dst, k * 4, rd::<u32>(src, k * 4));
    }
    for k in (dw * 4) as isize..n as isize {
        wr::<u8>(dst, k, rd::<u8>(src, k));
    }
}

/// `RwError` {pluginID, errorCode}.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RwError {
    pub plugin_id: i32,
    pub error_code: i32,
}

// SAFETY: two integers.
#[allow(unsafe_code)]
unsafe impl GameData for RwError {}

/// `RwErrorSet({1, _rwerror(code)})` as the originals build it on their stack.
pub fn error1(code: u32) {
    error1_code(code);
}

/// [`error1`], returning `_rwerror(code)` (the value the original leaves in its stack-built RwError,
/// for [`sa_core::abi::stack_footprint`]).
pub fn error1_code(code: u32) -> u32 {
    let mut e = RwError {
        plugin_id: 1,
        error_code: 0,
    };
    let c = rw_error1(code);
    e.error_code = c as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
    c
}

/// `RwErrorSet({1, _rwerror(code, a)})`.
pub fn error2(code: u32, a: u32) {
    error2_plugin(1, code, a);
}

/// `RwErrorSet({plugin, _rwerror(code, a)})`: a plugin's error as the originals build it on their stack.
pub fn error2_plugin(plugin_id: i32, code: u32, a: u32) {
    let mut e = RwError {
        plugin_id,
        error_code: 0,
    };
    e.error_code = rw_error2(code, a) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

/// `RwLLLink` / `RwLinkList` helpers (next +0, prev +4; a list head is a link to itself when empty).
pub mod llink {
    use super::p8;
    use sa_core::field::addr32 as a32;
    use sa_core::mem::GPtr;
    use sa_core::view::Field;
    use sa_core::views::RwLlLink;

    /// A link's `next` / `prev` word.
    fn words(l: impl Into<GPtr<u8>>) -> (Field<u32>, Field<u32>) {
        let l = RwLlLink::from(l.into());
        (Field::at(l.next().ptr()), Field::at(l.prev().ptr()))
    }

    pub fn next(l: impl Into<GPtr<u8>>) -> GPtr<u8> {
        p8(words(l).0.read())
    }
    pub fn prev(l: impl Into<GPtr<u8>>) -> GPtr<u8> {
        p8(words(l).1.read())
    }
    /// `rwLinkListInitialize`: head.next = head.prev = head.
    pub fn init(head: impl Into<GPtr<u8>>) {
        let head = head.into();
        let (next, prev) = words(head);
        next.write(a32(head));
        prev.write(a32(head));
    }
    /// `rwLinkListAddLLLink`: insert `l` after `head` (link.next = head.next; link.prev = head;
    /// head.next.prev = link; head.next = link), in the store order of RW's macro.
    pub fn add_head(head: impl Into<GPtr<u8>>, l: impl Into<GPtr<u8>>) {
        let (head, l) = (head.into(), l.into());
        let n = words(head).0.read();
        words(l).0.write(n);
        words(l).1.write(a32(head));
        words(p8(n)).1.write(a32(l));
        words(head).0.write(a32(l));
    }
    /// `rwLinkListAddLLLink` as the world-object plugin's inlined copies store it: link.prev = head first,
    /// then link.next = head.next, head.next.prev = link (head.next read again), head.next = link.
    pub fn add_head_prev_first(head: impl Into<GPtr<u8>>, l: impl Into<GPtr<u8>>) {
        let (head, l) = (head.into(), l.into());
        words(l).1.write(a32(head));
        words(l).0.write(words(head).0.read());
        words(p8(words(head).0.read())).1.write(a32(l));
        words(head).0.write(a32(l));
    }
    /// `rwLinkListRemoveLLLink`: prev.next = next; next.prev = prev.
    pub fn remove(l: impl Into<GPtr<u8>>) {
        let (next, prev) = words(l);
        let n = next.read();
        let p = prev.read();
        words(p8(p)).0.write(n);
        words(p8(n)).1.write(p);
    }
    /// `rwLinkListRemoveLLLink` as the world plugin's inlined copies compile it: both words read again
    /// before the second store.
    pub fn remove_reread(l: impl Into<GPtr<u8>>) {
        let (next, prev) = words(l);
        let (n, p) = (next.read(), prev.read());
        words(p8(p)).0.write(n);
        let (n, p) = (next.read(), prev.read());
        words(p8(n)).1.write(p);
    }
}
