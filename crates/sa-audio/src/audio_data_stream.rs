//! The streamed audio track readers (batch `mvpl-audio-2`): `CAEDataStream` (a Win32 file window over a track of the
//! stream archives, optionally XOR-encrypted), `CAEStreamTransformer::TransformBuffer`, `CAEStreamingDecoder`'s
//! destructor, `CAEVorbisDecoder` (the vorbisfile callbacks and wrappers) and the user tracks' RIFF reader
//! `CAEWaveDecoder` (game code, no library). Ported from the 1.0 US bytes
//! (gta-reversed `AEDataStream.cpp` / `AEVorbisDecoder.cpp` as reading aids; the bytes win). Unverified
//! (docs/verify/HOWTO.md).
//!
//! `CAEDataStream` (0x28): +0 vtable, +4 file handle, +8 file name (heap), +0xC open, +0x10 current position, +0x14
//! start position, +0x18 length, +0x1C track id, +0x20 encrypted, +0x24 reference count. `CAEVorbisDecoder`: +4 the
//! data stream (`CAEStreamingDecoder`), +8 the four `ov_callbacks` (read, seek, close, tell), +0x18 the
//! `OggVorbis_File` (heap, 0x2D0 bytes), +0x1C initialised, +0x1D check the length, +0x20 the data source, +0x24 the
//! `vorbis_info`.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::crt_free_8214bd as crt_free;
use sa_core::bindings::crt_new as crt_operator_new;
use sa_core::bindings::file_set_dir as file_mgr_set_dir;
orig! {
    /// KERNEL32 `CreateFileA` (IAT 0x8580A0)
    fn create_file_a(name: GPtr<u8>, access: u32, share: u32, sec: u32, disp: u32, flags: u32, tmpl: u32) -> u32 = stdcall cell 0x8580A0 => unported;
    /// KERNEL32 `SetFilePointer` (IAT 0x858090)
    fn set_file_pointer(h: u32, lo: u32, hi: u32, method: u32) -> u32 = stdcall cell 0x858090 => unported;
    /// KERNEL32 `ReadFile` (IAT 0x858098)
    fn read_file(h: u32, buf: GPtr<u8>, n: u32, read: GPtr<u32>, ov: u32) -> i32 = stdcall cell 0x858098 => unported;
    /// KERNEL32 `GetLastError` (IAT 0x858094)
    fn get_last_error() -> u32 = stdcall cell 0x858094 => unported;
    /// KERNEL32 `GetFileSize` (IAT 0x858074)
    fn get_file_size(h: u32, hi: u32) -> u32 = stdcall cell 0x858074 => unported;
    /// KERNEL32 `CloseHandle` (IAT 0x858078)
    fn close_handle(h: u32) -> i32 = stdcall cell 0x858078 => unported;
    /// `CAEVorbisDecoder::GetStreamLengthMs()` (vtable +8)
    fn v_get_stream_length_ms(d: GPtr<u8>) -> i32 = thiscall vslot 0x8 => unported;
    /// `CAEStreamTransformer::TransformBuffer(void*, uint32, uint32)` (0x4F17D0, `ret 0xC`)
    fn transform_buffer_call(t: GPtr<u8>, buf: GPtr<u8>, size: u32, pos: u32) = thiscall 0x4F17D0 => stream_transformer_transform_buffer;
    /// KERNEL32 `lstrlenA` (IAT 0x8580DC, by its use here)
    pub(crate) fn lstrlen_a(s: GPtr<u8>) -> u32 = stdcall cell 0x8580DC => unported;
    /// KERNEL32 `lstrcpyA` (IAT 0x8580D4, by its use here)
    pub(crate) fn lstrcpy_a(d: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = stdcall cell 0x8580D4 => unported;
    /// KERNEL32 `lstrcatA` (IAT 0x8580D8, by its use here)
    pub(crate) fn lstrcat_a(d: GPtr<u8>, s: GPtr<u8>) -> GPtr<u8> = stdcall cell 0x8580D8 => unported;
    /// KERNEL32 `InterlockedIncrement` (IAT 0x8580CC)
    fn interlocked_increment(p: GPtr<u32>) -> u32 = stdcall cell 0x8580CC => unported;
    /// KERNEL32 `InterlockedDecrement` (IAT 0x8580D0)
    fn interlocked_decrement(p: GPtr<u32>) -> u32 = stdcall cell 0x8580D0 => unported;
    /// `IUnknown::AddRef` through the object's vtable (slot +4)
    fn v_add_ref(this: GPtr<u8>) -> u32 = stdcall vslot 0x4 => unported;
    /// `ov_clear(OggVorbis_File*)` (VORBISFILE.DLL thunk 0x818062)
    fn ov_clear(vf: GPtr<u8>) -> i32 = cdecl 0x818062 => unported;
    /// `ov_read(vf, buffer, length, bigendian, word, signed, int* bitstream)` (thunk 0x818068)
    fn ov_read(vf: GPtr<u8>, buf: GPtr<u8>, len: u32, big: u32, word: u32, sgn: u32, bitstream: GPtr<i32>) -> i32 = cdecl 0x818068 => unported;
    /// `ov_info(vf, link)` (thunk 0x81806E)
    fn ov_info(vf: GPtr<u8>, link: i32) -> GPtr<u8> = cdecl 0x81806E => unported;
    /// `ov_open_callbacks(datasource, vf, initial, ibytes, ov_callbacks (16 bytes by value))` (thunk 0x818074)
    fn ov_open_callbacks(ds: GPtr<u8>, vf: GPtr<u8>, initial: u32, ibytes: u32, read: u32, seek: u32, close: u32, tell: u32) -> i32 = cdecl 0x818074 => unported;
    /// `ov_time_total(vf, link)` (thunk 0x81807A, double in ST0)
    fn ov_time_total(vf: GPtr<u8>, link: i32) -> f64 = cdecl 0x81807A => unported;
    /// `ov_time_tell(vf)` (thunk 0x818080, double in ST0)
    fn ov_time_tell(vf: GPtr<u8>) -> f64 = cdecl 0x818080 => unported;
    /// `ov_time_seek(vf, double seconds)` (thunk 0x818086)
    fn ov_time_seek(vf: GPtr<u8>, s: f64) -> i32 = cdecl 0x818086 => unported;
}

/// The stream transformer (0xB612D8) used for encrypted tracks
const STREAM_TRANSFORMER: usize = 0xB612D8;
/// 1000.0 (double, 0x85A318): seconds to milliseconds
const K_MS_PER_S: f64 = 1000.0;
/// 2^32 (0x858C54) and 0.001 (0x858CDC): `SetCursor`'s unsigned-to-seconds conversion
const K_TWO_32: usize = 0x858C54;
const K_S_PER_MS: usize = 0x858CDC;

use sa_core::field::gf as k;
use crate::views::{AeDataStream, AeStreamingDecoder, AeTrackLoader, AeVorbisDecoder, AeWaveDecoder};
use sa_core::view::View;

#[hook]
impl AeDataStream {
    /// `n = min(size, cur - length - start)` (unsigned, as the original computes it); `ReadFile(handle,
    /// dest, n, &read, NULL)` with `read` in the original's own `size` argument slot (so it keeps `size` if
    /// ReadFile does not write it); a failed ReadFile only calls `GetLastError`. Encrypted →
    /// `TransformBuffer(dest, read, cur)` on the transformer 0xB612D8 (ECX set in the chunk 0x40233E). `cur
    /// += read`; returns `read`.
    #[hook(addr = 0x4dc1c0, conv = thiscall, name = "CAEDataStream::FillBuffer", expect = "56 8B F1 8B 4E 18",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "reads the track file (ReadFile, file position): one run per OS state; writes the caller's buffer")]
    pub fn fill_buffer(self, dest: GPtr<u8>, size: u32) -> u32 {
        let avail = self.current_position().read().wrapping_sub(self.length().read()).wrapping_sub(self.start_position().read());
        let n = if size >= avail { avail } else { size };
        let mut read = size;
        if read_file(rd::<u32>(self.into(), 4), dest, n, GPtr::from_raw(&mut read as *mut u32), 0) == 0 {
            get_last_error();
        }
        if self.is_encrypted().read() {
            transform_buffer_call(GPtr::from_addr(STREAM_TRANSFORMER), dest, read, self.current_position().read());
        }
        self.current_position().write(self.current_position().read().wrapping_add(read));
        read
    }

    /// `SetFilePointer(handle, 0, NULL, FILE_CURRENT) - start`.
    #[hook(addr = 0x4dc230, conv = thiscall, name = "CAEDataStream::GetCurrentPosition", expect = "56 6A 01 6A 00",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "queries the OS file position")]
    pub fn get_current_position(self) -> u32 {
        set_file_pointer(rd::<u32>(self.into(), 4), 0, 0, 1).wrapping_sub(self.start_position().read())
    }

    /// Whence 0: `start + offset`, method 0; whence 2: `(length + start) - offset`, method 0; otherwise
    /// `offset` with method `whence`. `cur = SetFilePointer(handle, that, NULL, method)`; returns `cur -
    /// start`.
    #[hook(addr = 0x4dc250, conv = thiscall, name = "CAEDataStream::Seek-OG", expect = "56 8B F1 8B 4C 24 0C",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "moves the OS file position")]
    pub fn data_stream_seek(self, offset: u32, whence: u32) -> u32 {
        let (pos, method) = match whence {
            0 => (offset.wrapping_add(self.start_position().read()), 0),
            2 => (self.length().read().wrapping_add(self.start_position().read()).wrapping_sub(offset), 0),
            _ => (offset, whence),
        };
        let cur = set_file_pointer(rd::<u32>(self.into(), 4), pos, 0, method);
        self.current_position().write(cur);
        cur.wrapping_sub(self.start_position().read())
    }

    /// , AL. Open → 1. Else `handle = CreateFileA(name, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING,
    /// 0, NULL)`; valid → `cur = SetFilePointer(handle, start, NULL, FILE_BEGIN)`, open, result 1. Then a
    /// zero length becomes `GetFileSize(handle, NULL)` (also after a failed open, with the invalid handle).
    /// AL only: the upper EAX bytes are the caller's (open) or the last call's.
    #[hook(addr = 0x4dc2b0, conv = thiscall, name = "CAEDataStream::Initialise", expect = "56 8B F1 8A 46 0C",
           route = "split", hazards = "ax-al-return", recs = "grove-walk",
           note = "opens the track file (CreateFileA): one run per OS state")]
    pub fn initialise(self) -> u8 {
        if self.is_open().read() {
            return 1;
        }
        let mut ok = 0;
        let h = create_file_a(self.filename().read(), 0x8000_0000, 1, 0, 3, 0, 0);
        wr::<u32>(self.into(), 4, h);
        if h != u32::MAX {
            let cur = set_file_pointer(h, self.start_position().read(), 0, 0);
            ok = 1;
            self.current_position().write(cur);
            self.is_open().write(true);
        }
        if self.length().read() == 0 {
            let n = get_file_size(rd::<u32>(self.into(), 4), 0);
            self.length().write(n);
        }
        ok
    }

    /// Vtable 0x85F0BC; open → cleared, `CloseHandle(handle)`; a file name → `free` and cleared.
    #[hook(addr = 0x4dc490, conv = thiscall, name = "CAEDataStream::Destructor", expect = "56 8B F1 8A 46 0C",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "closes the OS file handle and frees the name")]
    pub fn destructor(self) {
        let open = self.is_open().read_raw();
        wr::<u32>(self.into(), 0, 0x85F0BC);
        if open != 0 {
            let h = rd::<u32>(self.into(), 4);
            self.is_open().write(false);
            close_handle(h);
        }
        let name = self.filename().read();
        if !name.is_null() {
            crt_free(name);
            self.filename().clear();
        }
    }
}

#[hook]
impl AeStreamingDecoder {
    /// Vtable 0x85F418; a data stream (+4) → `CAEDataStream::~CAEDataStream`, `free`, cleared.
    #[hook(addr = 0x4f2830, conv = thiscall, name = "CAEStreamingDecoder::Destructor", expect = "56 8B F1 57 8B 7E 04",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "closes the stream's OS file handle and frees it")]
    pub fn destructor(self) {
        let s = self.data_stream().get();
        self.vtable().write(0x85F418);
        if !s.is_null() {
            s.destructor();
            crt_free(s.into());
            self.data_stream().write(None);
        }
    }
}

/// `CAEStreamTransformer::TransformBuffer(void* buf, uint32 size, uint32 pos)` (0x4F17D0, thiscall, `ret 0xC`):
/// `buf[i] ^= this[(pos + i) & 15]` for each byte.
#[hook(addr = 0x4f17d0, conv = thiscall, name = "CAEStreamTransformer::TransformBuffer", expect = "56 8B 74 24 0C",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the caller's stream buffer")]
pub fn stream_transformer_transform_buffer(this: GPtr<u8>, buf: GPtr<u8>, size: u32, pos: u32) {
    for i in 0..size {
        let b = buf.byte_add(i as isize);
        let key = rd::<u8>(this, (pos.wrapping_add(i) & 0xF) as isize);
        b.write(b.read() ^ key);
    }
}

#[hook]
impl AeVorbisDecoder {
    /// No data source → 0; else `FillBuffer(ds, ptr, size * n) / size` (unsigned; a zero `size` faults like
    /// the original's `div`).
    #[hook(addr = 0x502580, conv = cdecl, name = "CAEVorbisDecoder::ReadCallback", expect = "8B 4C 24 10 85 C9",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "reads the track file through CAEDataStream::FillBuffer")]
    pub fn read_callback(ptr: GPtr<u8>, size: u32, n: u32, ds: GPtr<u8>) -> u32 {
        if ds.is_null() {
            return 0;
        }
        AeDataStream::from(ds).fill_buffer(ptr, size.wrapping_mul(n)) / size
    }

    /// No data source → -1; else `Seek(ds, low dword of offset, whence)`.
    #[hook(addr = 0x5025b0, conv = cdecl, name = "CAEVorbisDecoder::SeekCallback", expect = "8B 4C 24 04 85 C9",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "moves the OS file position")]
    pub fn seek_callback(ds: GPtr<u8>, off_lo: u32, _off_hi: u32, whence: u32) -> u32 {
        if ds.is_null() {
            return u32::MAX;
        }
        AeDataStream::from(ds).data_stream_seek(off_lo, whence)
    }

    /// No data source → -1; else the tail jump into the uncatalogued `CAEDataStream::Close` (0x4DC2A0):
    /// open cleared, `CloseHandle(handle)`'s result.
    #[hook(addr = 0x5025d0, conv = cdecl, name = "CAEVorbisDecoder::CloseCallback", expect = "8B 4C 24 04 85 C9",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "closes the OS file handle")]
    pub fn close_callback(ds: GPtr<u8>) -> i32 {
        if ds.is_null() {
            return -1;
        }
        let h = rd::<u32>(ds, 4);
        wr::<u8>(ds, 0xC, 0);
        close_handle(h)
    }

    /// No data source → -1; else the tail jump into `CAEDataStream::GetCurrentPosition`.
    #[hook(addr = 0x5025f0, conv = cdecl, name = "CAEVorbisDecoder::TellCallback", expect = "8B 4C 24 04 85 C9",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "queries the OS file position")]
    pub fn tell_callback(ds: GPtr<u8>) -> u32 {
        if ds.is_null() {
            return u32::MAX;
        }
        AeDataStream::from(ds).get_current_position()
    }

    /// Initialised → `vorbis_info->rate` (+0x24 → +8), else -1.
    #[hook(addr = 0x502560, conv = thiscall, name = "CAEVorbisDecoder::GetSampleRate", expect = "8A 41 1C 84 C0",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn get_sample_rate(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        rd::<i32>(self.vorbis_info().read(), 8)
    }

    /// Initialised → `_ftol(ov_time_total(vf, -1) * 1000.0)` (x87, the double constant 0x85A318 as a memory
    /// operand; the low dword), else -1.
    #[hook(addr = 0x502610, conv = thiscall, name = "CAEVorbisDecoder::GetStreamLengthMs", expect = "8A 41 1C 84 C0",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn get_stream_length_ms(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        let t = X87::from_f64_exact(ov_time_total(self.vorbis_file_handle().read(), -1));
        ftol32(t.fmul(X87::from_f64_exact(K_MS_PER_S)))
    }

    /// Initialised → `_ftol(ov_time_tell(vf) * 1000.0)`, else -1.
    #[hook(addr = 0x502640, conv = thiscall, name = "CAEVorbisDecoder::GetStreamPlayTimeMs", expect = "8A 41 1C 84 C0",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn get_stream_play_time_ms(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        let t = X87::from_f64_exact(ov_time_tell(self.vorbis_file_handle().read()));
        ftol32(t.fmul(X87::from_f64_exact(K_MS_PER_S)))
    }

    /// Initialised → `ov_time_seek(vf, (ms as unsigned, `fild` + 2^32 when negative) * 0.001)` (x87, passed
    /// as a double).
    #[hook(addr = 0x502670, conv = thiscall, name = "CAEVorbisDecoder::SetCursor", expect = "8A 41 1C 84 C0",
           route = "split", hazards = "none", recs = "grove-walk",
           note = "seeks the track file through vorbisfile")]
    pub fn set_cursor(self, ms: i32) {
        if !self.initialized().read() {
            return;
        }
        let mut v = X87::from_i32(ms);
        if ms < 0 {
            v = v.fadd_m(k(K_TWO_32));
        }
        let s = v.fmul_m(k(K_S_PER_MS));
        ov_time_seek(self.vorbis_file_handle().read(), s.to_f64());
    }

    /// Vtable 0x862D70; an `OggVorbis_File` (+0x18) → `ov_clear`, `free`; then the `CAEStreamingDecoder`
    /// part (0x4F2830). The SEH frame of the original is not needed.
    #[hook(addr = 0x5023f0, conv = thiscall, name = "CAEVorbisDecoder::Destructor", expect = "6A FF 68 E8 C4 83 00",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "frees the vorbisfile state and closes the stream's file handle")]
    pub fn destructor(self) {
        self.vtable().write(0x862D70);
        let vf = self.vorbis_file_handle().read();
        if !vf.is_null() {
            ov_clear(vf);
            crt_free(self.vorbis_file_handle().read());
        }
        AeStreamingDecoder::from(self.ptr()).destructor();
    }

    /// `CAEVorbisDecoder` scalar deleting destructor (0x502700, thiscall, `ret 4`): the destructor, `free(this)` when
    /// `flags & 1`; returns `this`.
    #[hook(addr = 0x502700, conv = thiscall, name = "CAEVorbisDecoder::~CAEVorbisDecoder", expect = "56 8B F1 E8 E8 FC FF FF",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "frees the decoder")]
    pub fn vorbis_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags as u8 & 1 != 0 {
            crt_free(self.into());
        }
        self.into()
    }

    /// `ov_read(vf, dest + n, size
    /// - n, little endian, 16-bit, signed, &bitstream)` (bitstream starts at -1) while it returns above 0
    ///   and `n < size` (unsigned); returns `n`.
    #[hook(addr = 0x502470, conv = thiscall, name = "CAEVorbisDecoder::FillBuffer", expect = "51 53 55 56 57",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "decodes through vorbisfile, which reads the track file")]
    pub fn fill_buffer(self, dest: GPtr<u8>, size: u32) -> u32 {
        let mut bitstream: i32 = -1;
        let mut n: u32 = 0;
        while n < size {
            let r = ov_read(
                self.vorbis_file_handle().read(),
                dest.byte_add(n as isize),
                size - n,
                0,
                2,
                1,
                GPtr::from_raw(&mut bitstream as *mut i32),
            );
            if r <= 0 {
                break;
            }
            n = n.wrapping_add(r as u32);
        }
        n
    }

    /// , AL. `vf = operator new(0x2D0)` (+0x18); `ov_open_callbacks(data source +0x20, vf, NULL, 0, the
    /// callbacks +8..+0x17)` non-zero → 0. Else `vorbis_info = ov_info(vf, -1)` (+0x24), initialised; with
    /// the length check (+0x1D) a stream shorter than 7000 ms (virtual `GetStreamLengthMs`) clears
    /// initialised again and gives 0; else 1. AL only: the upper EAX bytes are the last call's.
    #[hook(addr = 0x5024d0, conv = thiscall, name = "CAEVorbisDecoder::Initialise", expect = "53 56 57 68 D0 02 00 00",
           route = "split", hazards = "ax-al-return,heap-writes", recs = "grove-walk",
           note = "allocates the vorbisfile state and reads the stream header (file position)")]
    pub fn initialise(self) -> u8 {
        let vf = crt_operator_new(0x2D0);
        let cb = [rd::<u32>(self.into(), 8), rd::<u32>(self.into(), 0xC), rd::<u32>(self.into(), 0x10), rd::<u32>(self.into(), 0x14)];
        self.vorbis_file_handle().write(vf);
        if ov_open_callbacks(self.data_stream_copy().get().into(), vf, 0, 0, cb[0], cb[1], cb[2], cb[3]) != 0 {
            return 0;
        }
        let info = ov_info(self.vorbis_file_handle().read(), -1);
        self.vorbis_info().write(info);
        self.initialized().write(true);
        if self.is_user_track().read() && v_get_stream_length_ms(self.into()) < 7000 {
            self.initialized().write(false);
            return 0;
        }
        1
    }

    /// The `CAEStreamingDecoder` part, data source (+0x20) = the stream, +0x1C, +0x24 and +0x18 cleared,
    /// vtable 0x862D70 (in the chunk 0x40A1D0), +0x1D = the flag, callbacks read 0x502580 (+8), close
    /// 0x5025D0 (+0x10), seek 0x5025B0 (+0xC), tell 0x5025F0 (+0x14); returns `this`.
    #[hook(addr = 0x5026b0, conv = thiscall, name = "CAEVorbisDecoder::Constructor", expect = "56 57 8B 7C 24 0C",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "constructs a heap decoder")]
    pub fn constructor(self, stream: GPtr<u8>, check: u32) -> GPtr<u8> {
        AeStreamingDecoder::from(self.ptr()).constructor(stream);
        self.data_stream_copy().set(stream.into());
        self.initialized().write(false);
        self.vorbis_info().clear();
        self.vorbis_file_handle().clear();
        self.vtable().write(0x862D70);
        self.is_user_track().write_raw(check as u8);
        wr::<u32>(self.into(), 8, 0x502580);
        wr::<u32>(self.into(), 0x10, 0x5025D0);
        wr::<u32>(self.into(), 0xC, 0x5025B0);
        wr::<u32>(self.into(), 0x14, 0x5025F0);
        self.into()
    }
}

#[hook]
impl AeTrackLoader {
    /// Layout: +4 track count, +8 the last valid stream pack index, +0xC the track table (12 bytes: pack
    /// byte +0, offset +4, length +8), +0x10 the pack names (16 bytes each), +0x14 has a root path, +0x18
    /// the root path. `track >= count` (unsigned) or its pack above +8 → NULL. The name buffer (`operator
    /// new`) holds `lstrlenA(pack name) [+ lstrlenA(root)] + 0x15` bytes: `[root +] "AUDIO\\STREAMS\\"`
    /// (0x85F1BC) + the pack name (`lstrcpyA` / `lstrcatA`). A `CAEDataStream(track, name, offset + 0x1F84,
    /// length, true)` (`operator new(0x28)`, NULL when that fails); `CFileMgr::SetDir("")`; `Initialise` on
    /// it (on NULL too, as the original); a failed `Initialise` destroys and frees it and gives NULL. The
    /// SEH frame of the original is not needed.
    #[hook(addr = 0x4e0d20, conv = thiscall, name = "CAETrackLoader::GetDataStream", expect = "6A FF 68 9B BF 83 00",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "allocates the stream and its name and opens the stream archive (CreateFileA, file position)")]
    pub fn get_data_stream(self, track: u32) -> GPtr<u8> {
        if track >= self.track_count().read() {
            return GPtr::NULL;
        }
        let row = (track.wrapping_mul(12)) as isize;
        let pack = u32::from(self.pa_track_lookups().read().byte_add(row).read());
        if pack > self.stream_pack_count().read() {
            return GPtr::NULL;
        }
        let pack_name = |p: u32| self.pa_stream_packs().read().byte_add((p << 4) as isize);
        let has_root = self.streaming_from_dvd().read();
        let size = if has_root {
            let a = lstrlen_a(pack_name(pack));
            let b = lstrlen_a(self.dvd_drive_path().read());
            b.wrapping_add(a).wrapping_add(0x15)
        } else {
            lstrlen_a(pack_name(pack)).wrapping_add(0x15)
        };
        let name = crt_operator_new(size);
        let streams_dir: GPtr<u8> = GPtr::from_addr(0x85F1BC);
        if self.streaming_from_dvd().read() {
            lstrcpy_a(name, self.dvd_drive_path().read());
            lstrcat_a(name, streams_dir);
        } else {
            lstrcpy_a(name, streams_dir);
        }
        let pack = u32::from(self.pa_track_lookups().read().byte_add(row).read());
        lstrcat_a(name, pack_name(pack));
        let mem = crt_operator_new(0x28);
        let stream = if mem.is_null() {
            GPtr::NULL
        } else {
            let t = self.pa_track_lookups().read().byte_add(row);
            let length = rd::<u32>(t, 8);
            let offset = rd::<u32>(t, 4).wrapping_add(0x1F84);
            AeDataStream::from(mem).constructor(track as i32, name, offset, length, 1)
        };
        file_mgr_set_dir(GPtr::from_addr(0x858B54));
        if AeDataStream::from(stream).initialise() != 0 {
            return stream;
        }
        if !stream.is_null() {
            AeDataStream::from(stream).destructor();
            crt_free(stream);
        }
        GPtr::NULL
    }
}

#[hook]
impl AeDataStream {
    /// thiscall, `ret 0x14`. Name +8, open +0xC cleared, current position +0x10 cleared, start +0x14,
    /// length +0x18, vtable 0x85F0BC, track +0x1C, encrypted +0x20 (the byte), reference count +0x24 = 1;
    /// returns `this`. The file handle (+4) is left as it was.
    #[hook(addr = 0x4dc620, conv = thiscall, name = "CAEDataStream::Constructor", expect = "8B 54 24 0C 8B C1",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "constructs a heap stream")]
    pub fn constructor(self, track: i32, name: GPtr<u8>, start: u32, length: u32, encrypted: u32) -> GPtr<u8> {
        self.filename().write(name);
        self.is_open().write(false);
        self.current_position().write(0);
        self.start_position().write(start);
        self.length().write(length);
        wr::<u32>(self.into(), 0, 0x85F0BC);
        self.track_id().write(track as u32);
        self.is_encrypted().write_raw(encrypted as u8);
        self.ref_count().write(1);
        self.into()
    }

    /// IStream, stdcall `ret 0x10`. `*read = FillBuffer(pv, cb)` (no NULL check, as the original); `S_OK`.
    #[hook(addr = 0x4dc320, conv = stdcall, name = "CAEDataStream::Read", expect = "8B 44 24 0C 8B 4C 24 08",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "reads the track file through FillBuffer")]
    pub fn read(self, pv: GPtr<u8>, cb: u32, read: GPtr<u32>) -> u32 {
        let n = self.fill_buffer(pv, cb);
        read.write(n);
        0
    }

    /// IStream, stdcall `ret 0x14`. Origin 0: `start + move.lo`, method 0; origin 2: `(length + start) -
    /// move.lo`, method 0; otherwise `move.lo` with method `origin` (the high dword is ignored). `cur =
    /// SetFilePointer(handle, that, NULL, method)`; a `pos` gets `(cur - start, 0)`; `S_OK`.
    #[hook(addr = 0x4dc340, conv = stdcall, name = "CAEDataStream::Seek-istream", expect = "8B 4C 24 10 56",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "moves the OS file position")]
    pub fn data_stream_seek_istream(self, move_lo: u32, _move_hi: u32, origin: u32, pos: GPtr<u32>) -> u32 {
        let (to, method) = match origin {
            0 => (self.start_position().read().wrapping_add(move_lo), 0),
            2 => (self.length().read().wrapping_add(self.start_position().read()).wrapping_sub(move_lo), 0),
            _ => (move_lo, origin),
        };
        let cur = set_file_pointer(rd::<u32>(self.into(), 4), to, 0, method);
        self.current_position().write(cur);
        let rel = cur.wrapping_sub(self.start_position().read());
        if !pos.is_null() {
            pos.write(0);
            pos.wrapping_index(1).write(0);
            pos.write(rel);
        }
        0
    }

    /// IStream, stdcall `ret 0xC`. No `stat` or `flags != STATFLAG_NONAME` → `E_INVALIDARG`. `size =
    /// GetFileSize(handle, NULL)`; `INVALID_FILE_SIZE` → `GetLastError()` is read twice: a value ≤ 0 → the
    /// second read itself, else `HRESULT_FROM_WIN32` of a third read. Else the 0x48 bytes zeroed, type
    /// `STGTY_STREAM` (+4), `cbSize.lo` (+8) = the file size; `S_OK`.
    #[hook(addr = 0x4dc3a0, conv = stdcall, name = "CAEDataStream::Stat", expect = "56 8B 74 24 0C 85 F6",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "queries the OS file size")]
    pub fn stat(self, stat: GPtr<u32>, flags: u32) -> u32 {
        if stat.is_null() || flags != 1 {
            return 0x8007_0057;
        }
        let size = get_file_size(rd::<u32>(self.into(), 4), 0);
        if size == u32::MAX {
            if (get_last_error() as i32) <= 0 {
                return get_last_error();
            }
            return (get_last_error() & 0xFFFF) | 0x8007_0000;
        }
        for i in 0..0x12 {
            stat.wrapping_index(i).write(0);
        }
        stat.wrapping_index(1).write(2);
        stat.wrapping_index(2).write(size);
        0
    }

    /// Closed (+0xC) first, then `CloseHandle(handle)`; its result.
    #[hook(addr = 0x4dc2a0, conv = thiscall, name = "(missed by ghidra: cat7-call)", expect = "8B 41 04 50 C6 41 0C 00",
           route = "split", hazards = "none",
           note = "closes the track file handle")]
    pub fn close(self) -> u32 {
        let h = u32::from_le_bytes(self.file_handle().read());
        self.is_open().write(false);
        close_handle(h) as u32
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc4d0, conv = stdcall, name = "CAEDataStream::Write", expect = "B8 01 40 00 80 C2 10 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_write(self, _pv: GPtr<u8>, _cb: u32, _written: GPtr<u32>) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc4e0, conv = stdcall, name = "CAEDataStream::SetSize", expect = "B8 01 40 00 80 C2 0C 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_set_size(self, _size_lo: u32, _size_hi: u32) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc4f0, conv = stdcall, name = "CAEDataStream::CopyTo", expect = "B8 01 40 00 80 C2 18 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_copy_to(self, _dest: GPtr<u8>, _cb_lo: u32, _cb_hi: u32, _read: GPtr<u32>, _written: GPtr<u32>) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc500, conv = stdcall, name = "CAEDataStream::Commit", expect = "B8 01 40 00 80 C2 08 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_commit(self, _flags: u32) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc510, conv = stdcall, name = "CAEDataStream::Revert", expect = "B8 01 40 00 80 C2 04 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_revert(self) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc520, conv = stdcall, name = "CAEDataStream::LockRegion", expect = "B8 01 40 00 80 C2 18 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_lock_region(self, _off_lo: u32, _off_hi: u32, _cb_lo: u32, _cb_hi: u32, _lock_type: u32) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc530, conv = stdcall, name = "CAEDataStream::UnlockRegion", expect = "B8 01 40 00 80 C2 18 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_unlock_region(self, _off_lo: u32, _off_hi: u32, _cb_lo: u32, _cb_hi: u32, _lock_type: u32) -> u32 {
        0x8000_4001
    }

    /// IStream, stdcall: not implemented, `E_NOTIMPL`.
    #[hook(addr = 0x4dc540, conv = stdcall, name = "CAEDataStream::Clone", expect = "B8 01 40 00 80 C2 08 00",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn istream_clone(self, _out: GPtr<u32>) -> u32 {
        0x8000_4001
    }

    /// `riid` equal (16 bytes) to the IID at 0x887BBC or the one at 0x887A4C → `*out = this`, `AddRef`
    /// through the vtable, `S_OK`; else `E_NOINTERFACE` (`*out` untouched).
    #[hook(addr = 0x4dc410, conv = stdcall, name = "CAEDataStream::QueryInterface", expect = "8B 44 24 08 56 57",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn query_interface(self, riid: GPtr<u32>, out: GPtr<u32>) -> u32 {
        let eq = |iid: usize| (0..4).all(|i| riid.wrapping_index(i).read() == g::<u32>(iid + 4 * i as usize).read());
        if !eq(0x887BBC) && !eq(0x887A4C) {
            return 0x8000_4002;
        }
        out.write(self.ptr().addr() as u32);
        v_add_ref(self.into());
        0
    }

    /// The tail jump into `InterlockedIncrement(&refs)` (+0x24).
    #[hook(addr = 0x4dc460, conv = stdcall, name = "CAEDataStream::AddRef", expect = "8B 44 24 04 83 C0 24",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn add_ref(self) -> u32 {
        interlocked_increment(self.ref_count().ptr().cast())
    }

    /// `InterlockedDecrement(&refs)` non-zero → 0xBAD; else (a non-NULL `this`) the destructor inlined
    /// (vtable 0x85F0BC, an open handle closed, the name freed) and `free(this)`; 0.
    #[hook(addr = 0x4dc5b0, conv = stdcall, name = "CAEDataStream::Release", expect = "56 8B 74 24 08 8D 46 24",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "closes the OS file handle and frees the stream")]
    pub fn release(self) -> u32 {
        if interlocked_decrement(self.ref_count().ptr().cast()) != 0 {
            return 0xBAD;
        }
        if !self.is_null() {
            self.destructor();
            crt_free(self.into());
        }
        0
    }
}

#[hook]
impl AeVorbisDecoder {
    /// The data source's (+0x20) track id (+0x1C).
    #[hook(addr = 0x502460, conv = thiscall, name = "CAEVorbisDecoder::GetStreamID", expect = "8B 41 20 8B 40 1C",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn get_stream_id(self) -> i32 {
        self.data_stream_copy().get().track_id().read() as i32
    }
}

#[hook]
impl AeStreamingDecoder {
    /// Vtable 0x85F418, the stream (+4); a stream → `CAEDataStream::Initialise` (result ignored); returns
    /// `this`.
    #[hook(addr = 0x4f2810, conv = thiscall, name = "CAEStreamingDecoder::Constructor", expect = "56 8B F1 8B 4C 24 08",
           route = "split", hazards = "heap-writes", recs = "grove-walk",
           note = "opens the track file (CreateFileA)")]
    pub fn constructor(self, stream: GPtr<u8>) -> GPtr<u8> {
        self.vtable().write(0x85F418);
        self.data_stream().set(stream.into());
        if !stream.is_null() {
            AeDataStream::from(stream).initialise();
        }
        self.into()
    }
}

/// `CAEWaveDecoder`'s vtable.
const WAVE_DECODER_VTABLE: u32 = 0x862DE8;
/// 1000.0 (float, 0x858C4C): seconds to milliseconds
const K_MS_PER_S_F32: usize = 0x858C4C;
/// 44.0 (0x858FF8): the RIFF header's size, added to `SetCursor`'s byte offset
const K_HEADER_SIZE: usize = 0x858FF8;


/// An unsigned dword as the original loads it: `fild` of the signed value, 2^32 added when the sign is set.
fn fild_u32(v: u32) -> X87 {
    let x = X87::from_i32(v as i32);
    if (v as i32) < 0 { x.fadd_m(k(K_TWO_32)) } else { x }
}

/// Milliseconds of `bytes` of 16-bit stereo at the header's rate: `_ftol(bytes / (rate * 4) * 1000.0)` (x87, both
/// operands loaded unsigned).
fn wave_ms(this: GPtr<u8>, bytes: u32) -> i32 {
    let ae_wave_decoder = AeWaveDecoder::from(this);
    let frame_bytes = fild_u32(ae_wave_decoder.sample_rate().read().wrapping_shl(2));
    ftol32(fild_u32(bytes).fdiv(frame_bytes).fmul_m(k(K_MS_PER_S_F32)))
}

#[hook]
impl AeWaveDecoder {
    /// Layout: +4 the data stream (`CAEStreamingDecoder`), +8 initialised, +0xC the stream again, +0x10 the
    /// 44-byte RIFF header as read (+0x26 channels, +0x28 sample rate, +0x32 bits per sample, +0x38 the
    /// data chunk's size). The `CAEStreamingDecoder` part, +0xC = the stream, vtable 0x862DE8, not
    /// initialised; returns `this`.
    #[hook(addr = 0x503250, conv = thiscall, name = "CAEWaveDecoder::Constructor", expect = "56 57 8B 7C 24 0C",
           route = "split", hazards = "heap-writes",
           note = "the CAEStreamingDecoder part opens the track file")]
    pub fn constructor(self, stream: GPtr<u8>) -> GPtr<u8> {
        AeStreamingDecoder::from(self.ptr()).constructor(stream);
        self.data_stream_copy().set(stream.into());
        self.vtable().write(WAVE_DECODER_VTABLE);
        self.initialized().write(false);
        self.into()
    }

    /// The stream's (+0xC) track id (+0x1C).
    #[hook(addr = 0x503280, conv = thiscall, name = "CAEWaveDecoder::GetStreamID", expect = "8B 41 0C 8B 40 1C C3",
           route = "L2", hazards = "none")]
    pub fn get_stream_id(self) -> i32 {
        self.data_stream_copy().get().track_id().read() as i32
    }

    /// Vtable 0x862DE8, then the `CAEStreamingDecoder` part (0x4F2830, a tail jump).
    #[hook(addr = 0x503290, conv = thiscall, name = "CAEWaveDecoder::Destructor", expect = "C7 01 E8 2D 86 00",
           route = "split", hazards = "heap-writes",
           note = "closes the stream's file handle")]
    pub fn destructor(self) {
        self.vtable().write(WAVE_DECODER_VTABLE);
        AeStreamingDecoder::from(self.ptr()).destructor();
    }

    /// A tail jump to `CAEDataStream::FillBuffer` on the stream (+0xC); the PCM is passed through as stored
    /// (any channel count).
    #[hook(addr = 0x5032A0, conv = thiscall, name = "CAEWaveDecoder::FillBuffer", expect = "8B 49 0C E9 18 8F FD FF",
           route = "split", hazards = "heap-writes",
           note = "reads the track file into the caller's buffer")]
    pub fn fill_buffer(self, dest: GPtr<u8>, size: u32) -> u32 {
        self.data_stream_copy().get().fill_buffer(dest, size)
    }

    /// , AL. Not initialised; 0x2C bytes of the stream read into the header (+0x10): a full read of a
    /// 16-bit (+0x32) stereo (+0x26) file sets initialised, which a stream shorter than 7000 ms (virtual
    /// `GetStreamLengthMs`) clears again. No chunk is searched for: the data chunk's size is the header's
    /// dword at 0x28. Returns initialised; the upper EAX bytes are the last call's.
    #[hook(addr = 0x5032B0, conv = thiscall, name = "CAEWaveDecoder::Initialise", expect = "56 8B F1 8B 4E 0C 6A 2C",
           route = "split", hazards = "ax-al-return,heap-writes",
           note = "reads the track file's header (file position)")]
    pub fn initialise(self) -> u8 {
        self.initialized().write(false);
        if self.data_stream_copy().get().fill_buffer(self.riff_four_cc().ptr(), 0x2C) == 0x2C
            && self.bits_per_sample().read() == 0x10
            && self.channel_count().read() == 2
        {
            self.initialized().write(true);
            if v_get_stream_length_ms(self.into()) < 7000 {
                self.initialized().write(false);
            }
        }
        self.initialized().read_raw()
    }

    /// Initialised → the header's rate (+0x28), else -1.
    #[hook(addr = 0x503300, conv = thiscall, name = "CAEWaveDecoder::GetSampleRate", expect = "8A 41 08 84 C0 74 04",
           route = "L2", hazards = "none")]
    pub fn get_sample_rate(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        self.sample_rate().read() as i32
    }

    /// Initialised → the data chunk's size (+0x38) in milliseconds (`wave_ms`), else -1.
    #[hook(addr = 0x503310, conv = thiscall, name = "CAEWaveDecoder::GetStreamLengthMs", expect = "51 8A 41 08 84 C0",
           route = "L2", hazards = "none")]
    pub fn get_stream_length_ms(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        wave_ms(self.into(), self.data_chunk_size().read())
    }

    /// Initialised → the stream position less the 0x2C header bytes, in milliseconds (`wave_ms`), else -1.
    #[hook(addr = 0x503360, conv = thiscall, name = "CAEWaveDecoder::GetStreamPlayTimeMs", expect = "51 56 8B F1 8A 46 08",
           route = "split", hazards = "none",
           note = "queries the OS file position")]
    pub fn get_stream_play_time_ms(self) -> i32 {
        if !self.initialized().read() {
            return -1;
        }
        let pos = self.data_stream_copy().get().get_current_position();
        wave_ms(self.into(), pos.wrapping_sub(0x2C))
    }

    /// Initialised → `n = _ftol(ms * 0.001 * (rate * 4) + 44.0)` (x87, both loaded unsigned), rounded up to
    /// even for a positive odd `n` (`n + n % 2`, the signed remainder), then `Seek(n, SEEK_SET)` on the
    /// stream.
    #[hook(addr = 0x5033C0, conv = thiscall, name = "CAEWaveDecoder::SetCursor", expect = "56 8B F1 8A 46 08 84 C0",
           route = "split", hazards = "none",
           note = "moves the OS file position")]
    pub fn set_cursor(self, ms: u32) {
        if !self.initialized().read() {
            return;
        }
        let frame_bytes = fild_u32(self.sample_rate().read().wrapping_shl(2));
        let n = ftol32(fild_u32(ms).fmul_m(k(K_S_PER_MS)).fmul(frame_bytes).fadd_m(k(K_HEADER_SIZE)));
        self.data_stream_copy().get().data_stream_seek(n.wrapping_add(n.wrapping_rem(2)) as u32, 0);
    }

    /// `CAEWaveDecoder` scalar deleting destructor (0x503430, thiscall, `ret 4`): the destructor, `free(this)` when
    /// `flags & 1`; returns `this`.
    #[hook(addr = 0x503430, conv = thiscall, name = "CAEWaveDecoder::~CAEWaveDecoder", expect = "56 8B F1 E8 58 FE FF FF",
           route = "split", hazards = "heap-writes",
           note = "frees the decoder")]
    pub fn wave_decoder_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags as u8 & 1 != 0 {
            crt_free(self.into());
        }
        self.into()
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AE_DATA_STREAM_FILL_BUFFER,
    HOOK_AE_DATA_STREAM_GET_CURRENT_POSITION,
    HOOK_AE_DATA_STREAM_DATA_STREAM_SEEK,
    HOOK_AE_DATA_STREAM_INITIALISE,
    HOOK_AE_DATA_STREAM_DESTRUCTOR,
    HOOK_AE_STREAMING_DECODER_DESTRUCTOR,
    HOOK_STREAM_TRANSFORMER_TRANSFORM_BUFFER,
    HOOK_AE_VORBIS_DECODER_READ_CALLBACK,
    HOOK_AE_VORBIS_DECODER_SEEK_CALLBACK,
    HOOK_AE_VORBIS_DECODER_CLOSE_CALLBACK,
    HOOK_AE_VORBIS_DECODER_TELL_CALLBACK,
    HOOK_AE_VORBIS_DECODER_GET_SAMPLE_RATE,
    HOOK_AE_VORBIS_DECODER_GET_STREAM_LENGTH_MS,
    HOOK_AE_VORBIS_DECODER_GET_STREAM_PLAY_TIME_MS,
    HOOK_AE_VORBIS_DECODER_SET_CURSOR,
    HOOK_AE_VORBIS_DECODER_DESTRUCTOR,
    HOOK_AE_VORBIS_DECODER_VORBIS_DELETING_DESTRUCTOR,
    HOOK_AE_VORBIS_DECODER_FILL_BUFFER,
    HOOK_AE_VORBIS_DECODER_INITIALISE,
    HOOK_AE_VORBIS_DECODER_CONSTRUCTOR,
    HOOK_AE_TRACK_LOADER_GET_DATA_STREAM,
    HOOK_AE_DATA_STREAM_CONSTRUCTOR,
    HOOK_AE_DATA_STREAM_READ,
    HOOK_AE_DATA_STREAM_DATA_STREAM_SEEK_ISTREAM,
    HOOK_AE_DATA_STREAM_STAT,
    HOOK_AE_DATA_STREAM_CLOSE,
    HOOK_AE_DATA_STREAM_ISTREAM_WRITE,
    HOOK_AE_DATA_STREAM_ISTREAM_SET_SIZE,
    HOOK_AE_DATA_STREAM_ISTREAM_COPY_TO,
    HOOK_AE_DATA_STREAM_ISTREAM_COMMIT,
    HOOK_AE_DATA_STREAM_ISTREAM_REVERT,
    HOOK_AE_DATA_STREAM_ISTREAM_LOCK_REGION,
    HOOK_AE_DATA_STREAM_ISTREAM_UNLOCK_REGION,
    HOOK_AE_DATA_STREAM_ISTREAM_CLONE,
    HOOK_AE_DATA_STREAM_QUERY_INTERFACE,
    HOOK_AE_DATA_STREAM_ADD_REF,
    HOOK_AE_DATA_STREAM_RELEASE,
    HOOK_AE_STREAMING_DECODER_CONSTRUCTOR,
    HOOK_AE_VORBIS_DECODER_GET_STREAM_ID,
    HOOK_AE_WAVE_DECODER_CONSTRUCTOR,
    HOOK_AE_WAVE_DECODER_GET_STREAM_ID,
    HOOK_AE_WAVE_DECODER_DESTRUCTOR,
    HOOK_AE_WAVE_DECODER_FILL_BUFFER,
    HOOK_AE_WAVE_DECODER_INITIALISE,
    HOOK_AE_WAVE_DECODER_GET_SAMPLE_RATE,
    HOOK_AE_WAVE_DECODER_GET_STREAM_LENGTH_MS,
    HOOK_AE_WAVE_DECODER_GET_STREAM_PLAY_TIME_MS,
    HOOK_AE_WAVE_DECODER_SET_CURSOR,
    HOOK_AE_WAVE_DECODER_WAVE_DECODER_DELETING_DESTRUCTOR,
];
