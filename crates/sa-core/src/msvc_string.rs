//! The game's one `std::string` instantiation (MSVC 7.1 STL) and the `std::logic_error` / `std::length_error`
//! objects the vectors' `_Xlen` throw with it.
//!
//! `std::string` (0x1C): +0 allocator, +4 the 16-byte inline buffer or the heap pointer (capacity >= 0x10), +0x14
//! size, +0x18 capacity. `std::logic_error` (0x28): `std::exception` (vtable, what, do-free), then the message
//! string at +0xC.

use crate::abi::HookReg;
use crate::bindings::crt_free_8214bd as operator_delete;
use crate::bindings::crt_new as operator_new;
use crate::mem::GPtr;
use crate::view::{Field, View};
use crate::{hook, orig};

orig! {
    /// `std::_String_base::_Xlen()` (0x821255): throws `length_error("string too long")`
    fn string_xlen() = cdecl 0x821255 => unported;
    /// `std::_String_base::_Xran()` (0x8211FD): throws `out_of_range("invalid string position")`
    fn string_xran() = cdecl 0x8211FD => unported;
    /// `std::exception::exception()` (0x822D97)
    fn exception_ctor(this: GPtr<u8>) -> GPtr<u8> = thiscall 0x822D97 => unported;
    /// `std::exception::exception(const exception&)` (0x822DE5)
    fn exception_copy_ctor(this: GPtr<u8>, other: GPtr<u8>) -> GPtr<u8> = thiscall 0x822DE5 => unported;
    /// `std::exception::~exception()` (0x822E2F)
    fn exception_dtor(this: GPtr<u8>) = thiscall 0x822E2F => unported;
}

/// Capacity of the inline buffer; at or above 0x10 the text lives on the heap.
const BUF_SIZE: u32 = 0x10;
/// `npos`
const NPOS: u32 = u32::MAX;
/// `std::logic_error`'s vtable
const LOGIC_ERROR_VTABLE: u32 = 0x887D5C;
/// `std::length_error`'s vtable
const LENGTH_ERROR_VTABLE: u32 = 0x887D68;

crate::view!(pub struct MsvcString, size 0x1C);

impl MsvcString {
    #[inline(always)]
    fn heap(self) -> Field<u32> {
        self.field(0x4)
    }

    #[inline(always)]
    pub fn size(self) -> Field<u32> {
        self.field(0x14)
    }

    #[inline(always)]
    pub fn capacity(self) -> Field<u32> {
        self.field(0x18)
    }

    /// The text: the heap block, or the inline buffer.
    pub fn data(self) -> GPtr<u8> {
        if self.capacity().read() < BUF_SIZE {
            self.ptr().byte_add(4)
        } else {
            GPtr::from_addr(self.heap().read() as usize)
        }
    }

    /// The empty inline state: capacity 0xF, size 0, a terminator.
    fn init_empty(self) {
        self.capacity().write(0xF);
        self.size().write(0);
        self.ptr().byte_add(4).write(0);
    }

    /// Size `n`, terminator at `n`.
    fn set_end(self, n: u32) {
        self.size().write(n);
        self.data().byte_add(n as isize).write(0);
    }

    fn copy_in(self, src: u32, n: u32) {
        let dst = self.data();
        for k in 0..n as isize {
            dst.byte_add(k).write(GPtr::<u8>::from_addr(src as usize).byte_add(k).read());
        }
    }
}

#[hook]
impl MsvcString {
    /// `_Copy(new_size, old_len)`: a block of `new_size | 0xF` (`new_size` when that wraps past -2) plus one, the
    /// first `old_len` bytes copied over, the old block freed; capacity, size `old_len`, terminator.
    #[hook(addr = 0x4f39c0, conv = thiscall, name = "FUN_004f39c0", expect = "55 8B EC 6A FF E9 7C E1 F0 FF",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes",
           note = "the original retries a failed allocation with the exact size in a catch block; operator new throws here")]
    pub fn copy(self, new_size: u32, old_len: u32) {
        let mut cap = new_size | 0xF;
        if cap > 0xFFFF_FFFE {
            cap = new_size;
        }
        let block = operator_new(cap.wrapping_add(1));
        if old_len > 0 {
            let src = self.data();
            for k in 0..old_len as isize {
                block.byte_add(k).write(src.byte_add(k).read());
            }
        }
        self.tidy();
        self.heap().write(block.addr() as u32);
        self.capacity().write(cap);
        self.set_end(old_len);
    }

    /// `_Tidy(true)`: a heap block freed; the empty inline state.
    #[hook(addr = 0x4f3ba0, conv = thiscall, name = "FUN_004f3ba0", expect = "56 8B F1 83 7E 18 10",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn tidy(self) {
        if self.capacity().read() >= BUF_SIZE {
            operator_delete(GPtr::from_addr(self.heap().read() as usize));
        }
        self.init_empty();
    }

    /// `_Grow(n, trim)`: n above -2 throws `_Xlen`; a capacity below `n` reallocates (keeping the text unless
    /// trimming); trimming to under 0x10 drops a heap block; `n` 0 empties the text. True when `n` is not 0.
    #[hook(addr = 0x4f3bd0, conv = thiscall, name = "FUN_004f3bd0", expect = "56 57 8B 7C 24 0C 83 FF FE",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes,ax-al-return")]
    pub fn grow(self, n: u32, trim: bool) -> bool {
        if n > 0xFFFF_FFFE {
            string_xlen();
        }
        if self.capacity().read() < n {
            let keep = if trim { 0 } else { self.size().read() };
            self.copy(n, keep);
        } else if trim && n < BUF_SIZE {
            self.tidy();
        } else if n == 0 {
            self.set_end(0);
        }
        n > 0
    }

    /// `erase(pos, count)`: pos past the size throws `_Xran`; up to `count` bytes removed at `pos` (the tail moved
    /// down), the new size kept through `_Grow`. Returns this.
    #[hook(addr = 0x4f3db0, conv = thiscall, name = "FUN_004f3db0", expect = "53 55 56 8B 74 24 10 57 8B F9",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn erase(self, pos: u32, count: u32) -> MsvcString {
        let size = self.size().read();
        if size < pos {
            string_xran();
        }
        let rest = size.wrapping_sub(pos);
        let n = count.min(rest);
        if n > 0 {
            let at = self.data().byte_add(pos as isize);
            for k in 0..(rest - n) as isize {
                at.byte_add(k).write(at.byte_add(k + n as isize).read());
            }
            let new_size = size - n;
            if self.grow(new_size, false) {
                self.set_end(new_size);
            }
        }
        self
    }

    /// `assign(const string&, pos, count)`: pos past the source's size throws `_Xran`; the same string is cut to
    /// the range by two erases; otherwise the range copied in. Returns this.
    #[hook(addr = 0x4f3e80, conv = thiscall, name = "FUN_004f3e80", expect = "53 55 56 8B 74 24 10 8B 46 14",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn assign_sub(self, src: MsvcString, pos: u32, count: u32) -> MsvcString {
        if src.size().read() < pos {
            string_xran();
        }
        let n = count.min(src.size().read() - pos);
        if self == src {
            self.erase(pos.wrapping_add(n), NPOS);
            self.erase(0, pos);
        } else if self.grow(n, true) {
            self.copy_in(src.data().addr() as u32 + pos, n);
            self.set_end(n);
        }
        self
    }

    /// `assign(const char*, n)`: a pointer into the own text assigns that substring; otherwise `n` bytes copied
    /// in. Returns this.
    #[hook(addr = 0x4f3f60, conv = thiscall, name = "FUN_004f3f60", expect = "53 8B D9 8B 4B 18 83 F9 10",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn assign(self, s: u32, n: u32) -> MsvcString {
        let data = self.data().addr() as u32;
        if data <= s && s < data.wrapping_add(self.size().read()) {
            return self.assign_sub(self, s - data, n);
        }
        if self.grow(n, true) {
            self.copy_in(s, n);
            self.set_end(n);
        }
        self
    }

    /// `basic_string(const char*)`: empty, then the C string assigned. Returns this.
    #[hook(addr = 0x4f4170, conv = thiscall, name = "FUN_004f4170", expect = "8B 54 24 04 56 8B F1",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn from_c_str(self, s: u32) -> MsvcString {
        self.init_empty();
        let mut len = 0u32;
        while GPtr::<u8>::from_addr(s.wrapping_add(len) as usize).read() != 0 {
            len += 1;
        }
        self.assign(s, len)
    }
}

crate::view!(pub struct LogicError, size 0x28);

impl LogicError {
    #[inline(always)]
    fn vtable(self) -> Field<u32> {
        self.field(0x0)
    }

    #[inline(always)]
    pub fn message(self) -> MsvcString {
        self.field(0xC)
    }

    /// The vtable, an empty message, then `src` assigned whole.
    fn init_message(self, src: MsvcString) -> LogicError {
        self.vtable().write(LOGIC_ERROR_VTABLE);
        self.message().init_empty();
        self.message().assign_sub(src, 0, NPOS);
        self
    }
}

#[hook]
impl LogicError {
    /// `logic_error(const string&)`: `exception()`, then the message. Returns this.
    #[hook(addr = 0x4f4090, conv = thiscall, name = "FUN_004f4090", expect = "6A FF 68 F8 C1 83 00",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn constructor(self, msg: MsvcString) -> LogicError {
        exception_ctor(self.ptr());
        self.init_message(msg)
    }

    /// `logic_error(const logic_error&)`: `exception(const exception&)`, then the other's message. Returns this.
    #[hook(addr = 0x4f4230, conv = thiscall, name = "FUN_004f4230", expect = "6A FF 68 38 C2 83 00",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn copy_constructor(self, other: LogicError) -> LogicError {
        exception_copy_ctor(self.ptr(), other.ptr());
        self.init_message(other.message())
    }

    /// `length_error(const length_error&)`: the `logic_error` copy, then its own vtable. Returns this.
    #[hook(addr = 0x4f42a0, conv = thiscall, name = "(missed by ghidra: data-struct-array)",
           expect = "8B 44 24 04 56 50 8B F1",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn length_error_copy_constructor(self, other: LogicError) -> LogicError {
        self.copy_constructor(other);
        self.vtable().write(LENGTH_ERROR_VTABLE);
        self
    }

    /// `what()`: the message text.
    #[hook(addr = 0x4f3d50, conv = thiscall, name = "(missed by ghidra: data-vtable)", expect = "83 79 24 10 72 04",
           unverified = "frontier-rest-3", route = "L2", hazards = "none")]
    pub fn what(self) -> GPtr<u8> {
        self.message().data()
    }

    /// `~logic_error()`: the `logic_error` vtable, the message freed, `~exception()`.
    #[hook(addr = 0x4f3d10, conv = thiscall, name = "FUN_004f3d10", expect = "56 8B F1 C7 06 5C 7D 88 00",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn destructor(self) {
        self.vtable().write(LOGIC_ERROR_VTABLE);
        self.message().tidy();
        exception_dtor(self.ptr());
    }

    /// `~length_error()`: the same bytes as `~logic_error()`.
    #[hook(addr = 0x4f4130, conv = thiscall, name = "FUN_004f4130", expect = "56 8B F1 C7 06 5C 7D 88 00",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn length_error_destructor(self) {
        self.destructor();
    }

    /// `logic_error`'s scalar deleting destructor: the destructor, freed when bit 0 of `flags`. Returns this.
    #[hook(addr = 0x4f3d60, conv = thiscall, name = "FUN_004f3d60", expect = "56 8B F1 E8 A8 FF FF FF",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }

    /// `length_error`'s scalar deleting destructor: as `logic_error`'s.
    #[hook(addr = 0x4f4110, conv = thiscall, name = "FUN_004f4110", expect = "56 8B F1 E8 18 00 00 00",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn length_error_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.deleting_destructor(flags)
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_MSVC_STRING_COPY,
    HOOK_MSVC_STRING_TIDY,
    HOOK_MSVC_STRING_GROW,
    HOOK_MSVC_STRING_ERASE,
    HOOK_MSVC_STRING_ASSIGN_SUB,
    HOOK_MSVC_STRING_ASSIGN,
    HOOK_MSVC_STRING_FROM_C_STR,
    HOOK_LOGIC_ERROR_CONSTRUCTOR,
    HOOK_LOGIC_ERROR_COPY_CONSTRUCTOR,
    HOOK_LOGIC_ERROR_LENGTH_ERROR_COPY_CONSTRUCTOR,
    HOOK_LOGIC_ERROR_WHAT,
    HOOK_LOGIC_ERROR_DESTRUCTOR,
    HOOK_LOGIC_ERROR_LENGTH_ERROR_DESTRUCTOR,
    HOOK_LOGIC_ERROR_DELETING_DESTRUCTOR,
    HOOK_LOGIC_ERROR_LENGTH_ERROR_DELETING_DESTRUCTOR,
];
