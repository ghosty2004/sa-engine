//! The leftover remote-request object of the debug screenshot tool (vtable 0x862E70: the header-line parser
//! filling `method`, `user_name`, `target_name` and `target_ip`) and the growable byte buffer it sends.

use sa_core::abi::HookReg;
use sa_core::bindings::crt_free_8214bd as operator_delete;
use sa_core::bindings::crt_new as operator_new;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::{hook, orig};

orig! {
    /// CRT `printf` (0x821982) with one string argument
    fn printf_str(fmt: GPtr<u8>, s: GPtr<u8>) -> i32 = cdecl 0x821982 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// The remote-request vtable
    pub static REMOTE_REQUEST_VTABLE @ 0x862E70: [u32; 5] = [0x509170, 0x508E90, 0x508EA0, 0x82263A, 0x508F90];
    pub static LINE_FMT @ 0x862EB0: [u8; 4] = *b"%s\n\0";
}

sa_core::view!(pub struct RemoteRequest, size 0xDA);

impl RemoteRequest {
    #[inline(always)]
    fn vtable(self) -> Field<u32> {
        self.field(0x0)
    }

    #[inline(always)]
    fn method(self) -> Field<[u8; 10]> {
        self.field(0x10)
    }

    #[inline(always)]
    fn user_name(self) -> Field<[u8; 0x40]> {
        self.field(0x1A)
    }

    #[inline(always)]
    fn target_name(self) -> Field<[u8; 0x40]> {
        self.field(0x5A)
    }

    #[inline(always)]
    fn target_ip(self) -> Field<[u8; 0x40]> {
        self.field(0x9A)
    }
}

/// Copies up to the line's `'\n'` (no other bound) into `dst`, terminated.
fn copy_value(dst: GPtr<u8>, mut src: GPtr<u8>) {
    let mut n = 0isize;
    while src.read() != b'\n' {
        dst.byte_add(n).write(src.read());
        src = src.byte_add(1);
        n += 1;
    }
    dst.byte_add(n).write(0);
}

#[hook]
impl RemoteRequest {
    /// Parses one `key: value` header line: the key up to `':'`; `method`, `user_name`, `target_name` and
    /// `target_ip` take the value after the spaces, up to the `'\n'`. The line is printed before and after.
    #[hook(addr = 0x508f90, conv = thiscall, name = "(missed by ghidra: data-vtable)", expect = "83 EC 68 53 55 56",
           unverified = "frontier-rest-3", route = "L2", hazards = "none",
           note = "the key is copied to a 0x64-byte stack buffer without a bound, as in the original")]
    pub fn parse_line(self, line: GPtr<u8>) {
        printf_str(LINE_FMT.ptr().cast(), line);
        let mut i = 0isize;
        while line.byte_add(i).read() != b':' {
            i += 1;
        }
        let key_is = |name: &[u8]| {
            name.len() as isize == i && name.iter().enumerate().all(|(k, &c)| line.byte_add(k as isize).read() == c)
        };
        let dst = if key_is(b"target_ip") {
            Some(self.target_ip().ptr())
        } else if key_is(b"target_name") {
            Some(self.target_name().ptr())
        } else if key_is(b"user_name") {
            Some(self.user_name().ptr())
        } else if key_is(b"method") {
            Some(self.method().ptr())
        } else {
            None
        };
        if let Some(dst) = dst {
            let mut v = line.byte_add(i + 1);
            while v.read() == b' ' {
                v = v.byte_add(1);
            }
            copy_value(dst, v);
        }
        printf_str(LINE_FMT.ptr().cast(), line);
    }

    /// Scalar deleting destructor: the vtable, freed when bit 0 of `flags`. Returns this.
    #[hook(addr = 0x509170, conv = thiscall, name = "(missed by ghidra: data-vtable)", expect = "F6 44 24 04 01 56",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.vtable().write(REMOTE_REQUEST_VTABLE.ptr().addr() as u32);
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }
}

sa_core::view!(pub struct ByteBuffer, size 0x8);

impl ByteBuffer {
    #[inline(always)]
    fn data(self) -> Field<GPtr<u8>> {
        self.field(0x0)
    }

    #[inline(always)]
    fn len(self) -> Field<u32> {
        self.field(0x4)
    }
}

sa_core::view!(pub struct ByteRecord, size 0x8);

impl ByteRecord {
    #[inline(always)]
    fn kind(self) -> Field<u32> {
        self.field(0x0)
    }

    #[inline(always)]
    fn len(self) -> Field<u32> {
        self.field(0x4)
    }

    /// The bytes after the header.
    fn bytes(self) -> GPtr<u8> {
        self.offset(1).ptr()
    }
}

fn copy_bytes(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    for k in 0..n as isize {
        dst.byte_add(k).write(src.byte_add(k).read());
    }
}

#[hook]
impl ByteBuffer {
    /// Appends `n` bytes: a zeroed block of the new length, the old bytes and the new ones copied in, the old
    /// block freed.
    #[hook(addr = 0x508930, conv = thiscall, name = "FUN_00508930", expect = "53 55 56 8B 74 24 14",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn append(self, src: GPtr<u8>, n: u32) {
        let old = self.len().read();
        let total = old.wrapping_add(n);
        let block = operator_new(total);
        for k in 0..total as isize {
            block.byte_add(k).write(0);
        }
        copy_bytes(block, self.data().read(), old);
        copy_bytes(block.byte_add(old as isize), src, n);
        operator_delete(self.data().read());
        self.data().write(block);
        self.len().write(old.wrapping_add(n));
    }

    /// Appends one record: the `kind` dword, the length dword, then the bytes.
    #[hook(addr = 0x5089b0, conv = thiscall, name = "(missed by ghidra: cat7-call)", expect = "51 53 55 56 8B 74 24 1C",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn append_record(self, kind: u32, len: u32, src: GPtr<u8>) {
        let block = operator_new(len.wrapping_add(8));
        let record = ByteRecord::from_ptr(block);
        record.kind().write(kind);
        record.len().write(len);
        copy_bytes(record.bytes(), src, len);
        self.append(block, len.wrapping_add(8));
        operator_delete(block);
    }

    /// The block freed when there is one, then data and length cleared.
    #[hook(addr = 0x509140, conv = thiscall, name = "FUN_00509140", expect = "56 8B F1 8B 06 85 C0",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes")]
    pub fn clear(self) {
        let data = self.data().read();
        if !data.is_null() {
            operator_delete(data);
            self.data().write(GPtr::NULL);
            self.len().write(0);
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_REMOTE_REQUEST_PARSE_LINE,
    HOOK_REMOTE_REQUEST_DELETING_DESTRUCTOR,
    HOOK_BYTE_BUFFER_APPEND,
    HOOK_BYTE_BUFFER_APPEND_RECORD,
    HOOK_BYTE_BUFFER_CLEAR,
];
