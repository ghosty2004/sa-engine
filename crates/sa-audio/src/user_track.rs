//! User radio tracks: the scan of the user's "User Tracks" folder into the track files (`WriteUserTracksThread`
//! 0x4F4A20, `WriteUserTracksFile` 0x4F4690 with its `std::vector<tUserTracksInfo*>`, `GetAudioFileType` 0x4F31F0,
//! `ResolveShortcut` 0x4F30F0) and the load of a track (FRONTIER-2 lane C turn 6: `LoadUserTrack` 0x4F35F0,
//! `GetTrackPath` 0x4F3050). Ported from the 1.0 US bytes; gta-reversed rewrites the scan with `std::filesystem`
//! (wide paths, no depth-0 rule for shortcuts, no doubled single entry), the original is kept. The track files in
//! My Documents: "sa-ufiles.dat" holds the paths back to back, "sa-utrax.dat" one 12-byte `tUserTracksInfo` per track
//! (+0 the path's offset in sa-ufiles.dat, +4 its length, +8 the decoder type). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::msvc_vector::{self, Inst};
use sa_core::{hook, orig};

use crate::audio_data_stream::{lstrcat_a, lstrcpy_a, lstrlen_a, streaming_decoder_ctor};
use crate::bindings::{data_stream_ctor, data_stream_destructor_call, data_stream_initialise, vorbis_decoder_ctor};
use crate::common::{g, rd, wr};
use crate::port4_init::co_initialize;
use sa_core::bindings::{
    crt_free, crt_free_8214bd, crt_new, crt_new_821195, file_close, file_mgr_seek, file_read, file_set_dir,
    file_set_dir_my_documents, file_write, open_file, stricmp,
};
use sa_stream::bindings::strrchr;

orig! {
    /// `CAEMFDecoder::CAEMFDecoder(const char* path, int32 track)` (0x4E7770, `ret 8`)
    fn mf_decoder_ctor(this: GPtr<u8>, path: GPtr<u8>, track: u32) -> u32 = thiscall 0x4E7770 => mf_decoder_constructor;
    /// `CAEWMADecoder::CAEWMADecoder(CAEDataStream*)` (0x502720)
    fn wma_decoder_ctor(this: GPtr<u8>, stream: GPtr<u8>) -> u32 = thiscall 0x502720 => unported;
    /// `CAEWaveDecoder::CAEWaveDecoder(CAEDataStream*)` (0x503250)
    fn wave_decoder_ctor(this: GPtr<u8>, stream: GPtr<u8>) -> GPtr<u8> = thiscall 0x503250 => crate::audio_data_stream::wave_decoder_constructor;
    /// `CAEUserRadioTrackManager::GetTrackPath(int32)` (0x4F3050)
    fn get_track_path_call(this: GPtr<u8>, track: u32) -> GPtr<u8> = thiscall 0x4F3050 => get_track_path;
    /// `CAEUserRadioTrackManager::WriteUserTracksFile(const char*, vector*, FILE*, size_t*, int32)` (0x4F4690, `ret 0x14`)
    fn write_user_tracks_file_call(this: GPtr<u8>, dir: GPtr<u8>, offsets: GPtr<u8>, file: GPtr<u8>, length: GPtr<u32>, depth: i32) -> i32 = thiscall 0x4F4690 => write_user_tracks_file;
    /// `CAEUserRadioTrackManager::GetAudioFileType(const char*)` (0x4F31F0, `ret 4`)
    fn get_audio_file_type_call(this: GPtr<u8>, name: GPtr<u8>) -> i32 = thiscall 0x4F31F0 => get_audio_file_type;
    /// `CAEUserRadioTrackManager::ResolveShortcut(const char*)` (0x4F30F0, `ret 4`)
    fn resolve_shortcut_call(this: GPtr<u8>, path: GPtr<u8>) -> GPtr<u8> = thiscall 0x4F30F0 => resolve_shortcut;
    /// `vector<tUserTracksInfo*>::push_back(const T&)` (0x4F4620, `ret 4`)
    fn offsets_push_back(v: GPtr<u8>, val: GPtr<u8>) = thiscall 0x4F4620 => offsets_push_back_port;
    /// `vector<tUserTracksInfo*>::_Xlen()` (0x4F41B0, throws `length_error`)
    fn offsets_xlen(v: GPtr<u8>) = thiscall 0x4F41B0 => unported;
    /// `vector<tUserTracksInfo*>::_Ucopy(first, last, dest)` (0x4F3CE0, `ret 0xC`)
    fn offsets_ucopy(v: GPtr<u8>, first: u32, last: u32, dest: u32) -> u32 = thiscall 0x4F3CE0 => offsets_ucopy_port;
    /// `vector<tUserTracksInfo*>::_Ufill(dest, count, const T*)` (0x4F3D80, `ret 0xC`)
    fn offsets_ufill(v: GPtr<u8>, dest: u32, n: u32, val: GPtr<u8>) -> u32 = thiscall 0x4F3D80 => offsets_ufill_port;
    /// `std::copy_backward<tUserTracksInfo**>` (0x4F3B00, iterator result through the first argument)
    fn offsets_copy_backward(out: GPtr<u8>, first: u32, last: u32, dest_last: u32) -> GPtr<u8> = cdecl 0x4F3B00 => offsets_copy_backward_port;
    /// `std::fill<tUserTracksInfo**>` (0x4F3AE0)
    fn offsets_fill(first: u32, last: u32, val: GPtr<u8>) = cdecl 0x4F3AE0 => offsets_fill_port;
    /// `uninitialized_fill_n<tUserTracksInfo**>` (0x4F3B30)
    fn offsets_fill_n(dest: u32, n: u32, val: GPtr<u8>) -> u32 = cdecl 0x4F3B30 => offsets_fill_n_port;
    /// `uninitialized_copy<tUserTracksInfo**>` (0x4F3940)
    fn offsets_copy(first: u32, last: u32, dest: u32) -> u32 = cdecl 0x4F3940 => offsets_copy_port;
    /// `vector<tUserTracksInfo*>::_Insert_n(iterator, size_t, const T&)` (0x4F4320, `ret 0xC`)
    fn offsets_insert_n(v: GPtr<u8>, at: u32, n: u32, val: GPtr<u8>) = thiscall 0x4F4320 => offsets_insert_n_port;
    /// ole32 `CoUninitialize` (IAT 0x858354)
    fn co_uninitialize() = stdcall cell 0x858354 => unported;
    /// ole32 `CoCreateInstance` (IAT 0x85834C)
    fn co_create_instance(clsid: GPtr<u8>, outer: u32, ctx: u32, iid: GPtr<u8>, out: GPtr<u32>) -> i32 = stdcall cell 0x85834C => unported;
    /// KERNEL32 `MultiByteToWideChar` (IAT 0x8580F4)
    fn multi_byte_to_wide_char(cp: u32, flags: u32, src: GPtr<u8>, n: i32, dst: GPtr<u16>, wn: i32) -> i32 = stdcall cell 0x8580F4 => unported;
    /// KERNEL32 `FindFirstFileA` (IAT 0x85810C)
    fn find_first_file_a(pattern: GPtr<u8>, data: GPtr<u8>) -> u32 = stdcall cell 0x85810C => unported;
    /// KERNEL32 `FindNextFileA` (IAT 0x858104)
    fn find_next_file_a(h: u32, data: GPtr<u8>) -> i32 = stdcall cell 0x858104 => unported;
    /// KERNEL32 `FindClose` (IAT 0x858100)
    fn find_close(h: u32) -> i32 = stdcall cell 0x858100 => unported;
    /// KERNEL32 `GetFileAttributesA` (IAT 0x858108)
    fn get_file_attributes_a(path: GPtr<u8>) -> u32 = stdcall cell 0x858108 => unported;
    /// `IUnknown::QueryInterface(iid, out)` (vtable +0)
    fn com_query_interface(obj: GPtr<u8>, iid: GPtr<u8>, out: GPtr<u32>) -> i32 = stdcall vslot 0x0 => unported;
    /// `IUnknown::Release()` (vtable +8)
    fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
    /// `IShellLinkA::GetPath(file, cch, find data, flags)` (vtable +0xC)
    fn shell_link_get_path(obj: GPtr<u8>, file: GPtr<u8>, cch: i32, data: GPtr<u8>, flags: u32) -> i32 = stdcall vslot 0xC => unported;
    /// `IPersistFile::Load(name, mode)` (vtable +0x14)
    fn persist_file_load(obj: GPtr<u8>, name: GPtr<u16>, mode: u32) -> i32 = stdcall vslot 0x14 => unported;
}

/// The empty directory string (0x858B54) `CFileMgr::SetDir` gets after the user-files work.
const EMPTY_DIR: usize = 0x858B54;
/// "sa-ufiles.dat" (0x860A98), "sa-utrax.dat" (0x860A88), "wb" (0x860ADC)
const UFILES_NAME: usize = 0x860A98;
const UTRAX_NAME: usize = 0x860A88;
const MODE_WB: usize = 0x860ADC;
/// "\User Tracks\" (0x860ACC), "\*.*" (0x860AC4), "\" (0x859F7C), ".lnk" (0x860AA8)
const USER_TRACKS_DIR: usize = 0x860ACC;
const FIND_ALL: usize = 0x860AC4;
const BACKSLASH: usize = 0x859F7C;
const LNK: usize = 0x860AA8;
/// `audioExtensionTypes` (0x8CBB28): 8 entries of 12 bytes, the extension (+0) and the decoder type (+8)
const AUDIO_EXTENSION_TYPES: usize = 0x8CBB28;
/// `CLSID_ShellLink` (0x860A68), `IID_IShellLinkA` (0x860838), `IID_IPersistFile` (0x887A1C)
const CLSID_SHELL_LINK: usize = 0x860A68;
const IID_SHELL_LINK_A: usize = 0x860838;
const IID_PERSIST_FILE: usize = 0x887A1C;
/// `FrontEndMenuManager.m_UserTrackIndex` (0xBA67F4)
const MENU_USER_TRACK_INDEX: usize = 0xBA67F4;
/// `WIN32_FIND_DATAA`: its size, the attributes (+0) and the file name (+0x2C)
const FIND_DATA_SIZE: usize = 0x140;
const FIND_NAME: isize = 0x2C;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// `CAEUserRadioTrackManager::GetTrackPath(int32 track)` (0x4F3050, thiscall, `ret 4`): 0 for `track >= (uint16) +6`.
/// Otherwise the track path file "sa-ufiles.dat" (0x860A98) opened "rb" (0x859C6C) in My Documents (`SetDirMyDocuments`,
/// `SetDir("")` after the open); a negative handle gives 0. Else a buffer of `length + 1` bytes (`operator new[]`
/// 0x821195; the 12-byte record at `[this] + 12 * track`: +0 offset, +4 length), `Seek(offset, 0)`, `Read(length)`,
/// `CloseFile`, a terminating 0; returns the buffer.
#[hook(addr = 0x4F3050, conv = thiscall, name = "CAEUserRadioTrackManager::GetTrackPath", expect = "56 8B 74 24 08 57",
       unverified = "frontier2-c12", route = "split", hazards = "heap-writes",
       note = "opens and reads the user track index file in My Documents (OS state)")]
pub fn get_track_path(this: GPtr<u8>, track: u32) -> GPtr<u8> {
    if (track as i32) >= i32::from(rd::<u16>(this, 6)) {
        return GPtr::NULL;
    }
    file_set_dir_my_documents();
    let f = open_file(GPtr::from_addr(UFILES_NAME), GPtr::from_addr(0x859C6C));
    file_set_dir(GPtr::from_addr(EMPTY_DIR));
    if (f.addr() as i32) < 0 {
        return GPtr::NULL;
    }
    let rec = (track as i32 as isize) * 12;
    let buf = crt_new_821195(rd::<u32>(g::<u8>(rd::<u32>(this, 0) as usize), rec + 4).wrapping_add(1));
    file_mgr_seek(f, rd::<i32>(g::<u8>(rd::<u32>(this, 0) as usize), rec), 0);
    file_read(f, buf, rd::<u32>(g::<u8>(rd::<u32>(this, 0) as usize), rec + 4));
    file_close(f);
    let len = rd::<u32>(g::<u8>(rd::<u32>(this, 0) as usize), rec + 4);
    wr::<u8>(buf, len as isize, 0);
    buf
}

/// `CAEUserRadioTrackManager::LoadUserTrack(int32 track)` (0x4F35F0, thiscall, `ret 4`; SEH frame for the `new`
/// expressions, not modelled): a `CAEStreamingDecoder*` or 0. Nothing unless the manager is initialised (+4), `track`
/// is in `0..(uint16) +6`, the decoder of the track's type (record `[this] + 12 * track` +8) is enabled (byte `+8 +
/// type`) and `GetTrackPath` gives a path. Type 4: a `CAEMFDecoder(path, track)` (0xC4 bytes), returned as is. Others:
/// a `CAEDataStream(track, path, 0, 0, 0)` (0x28 bytes) initialised between `SetDirMyDocuments` and `SetDir("")`; a
/// failed one is destroyed and freed. Then type 1 a `CAEVorbisDecoder(stream, true)` (0x28), 2 a `CAEWaveDecoder`
/// (0x3C), 3 a `CAEWMADecoder` (0x20038); any other type, or a failed allocation, destroys and frees the stream.
#[hook(addr = 0x4F35F0, conv = thiscall, name = "CAEUserRadioTrackManager::LoadUserTrack", expect = "6A FF 68 C7 C1 83 00",
       unverified = "frontier2-c12", route = "split", hazards = "heap-writes",
       note = "opens the user's track files (OS state, through GetTrackPath and CAEDataStream::Initialise)")]
pub fn load_user_track(this: u32, track: u32) -> u32 {
    let me = g::<u8>(this as usize);
    if rd::<u8>(me, 4) == 0 {
        return 0;
    }
    let t = track as i32;
    if t < 0 || t >= i32::from(rd::<u16>(me, 6)) {
        return 0;
    }
    let rec = t as isize * 12;
    let ty = rd::<i32>(g::<u8>(rd::<u32>(me, 0) as usize), rec + 8);
    if rd::<u8>(me, ty as isize + 8) == 0 {
        return 0;
    }
    let path = get_track_path_call(me, track);
    if path.is_null() {
        return 0;
    }
    if rd::<i32>(g::<u8>(rd::<u32>(me, 0) as usize), rec + 8) == 4 {
        let m = crt_new(0xC4);
        if m.is_null() {
            return 0;
        }
        return mf_decoder_ctor(m, path, track);
    }
    let m = crt_new(0x28);
    let stream = if m.is_null() { GPtr::NULL } else { data_stream_ctor(m, track as i32, path, 0, 0, 0) };
    if stream.is_null() {
        return 0;
    }
    file_set_dir_my_documents();
    let ok = data_stream_initialise(stream);
    file_set_dir(GPtr::from_addr(EMPTY_DIR));
    if ok == 0 {
        data_stream_destructor_call(stream);
        crt_free_8214bd(stream);
        return 0;
    }
    let dec = match rd::<i32>(g::<u8>(rd::<u32>(me, 0) as usize), rec + 8) {
        1 => {
            let d = crt_new(0x28);
            if d.is_null() { 0 } else { vorbis_decoder_ctor(d.addr() as u32, stream.addr() as u32, 1) }
        }
        2 => {
            let d = crt_new(0x3C);
            if d.is_null() { 0 } else { wave_decoder_ctor(d, stream).addr() as u32 }
        }
        3 => {
            let d = crt_new(0x20038);
            if d.is_null() { 0 } else { wma_decoder_ctor(d, stream) }
        }
        _ => 0,
    };
    if dec == 0 {
        data_stream_destructor_call(stream);
        crt_free_8214bd(stream);
    }
    dec
}

/// `CAEMFDecoder`'s vtable.
const MF_DECODER_VTABLE: u32 = 0x85_F370;

/// `CAEMFDecoder::CAEMFDecoder(char* path, int32 track)` (0x4E7770, thiscall, `ret 8`): the `CAEStreamingDecoder`
/// base without a data stream, the path (+8, owned: freed by the destructor), the vtable, not initialised (+0xC), the
/// library handles +0x10 / +0x14 cleared, the track id (+0xB4). Returns `this`.
#[hook(addr = 0x4E7770, conv = thiscall, name = "CAEMFDecoder::Constructor", expect = "56 6A 00 8B F1 E8",
       unverified = "pure1f-1", route = "L2", hazards = "heap-writes")]
pub fn mf_decoder_constructor(this: GPtr<u8>, path: GPtr<u8>, track: u32) -> u32 {
    streaming_decoder_ctor(this, GPtr::NULL);
    wr::<u32>(this, 8, path.addr() as u32);
    wr::<u32>(this, 0, MF_DECODER_VTABLE);
    wr::<u8>(this, 0xC, 0);
    wr::<u32>(this, 0x10, 0);
    wr::<u32>(this, 0x14, 0);
    wr::<u32>(this, 0xB4, track);
    this.addr() as u32
}

/// `CAEMFDecoder::GetStreamID()` (0x4E77B0, thiscall): the track id (+0xB4).
#[hook(addr = 0x4E77B0, conv = thiscall, name = "CAEMFDecoder::GetStreamID", expect = "8B 81 B4 00 00 00 C3",
       unverified = "pure1f-1", route = "L2", hazards = "none")]
pub fn mf_decoder_get_stream_id(this: GPtr<u8>) -> u32 {
    rd::<u32>(this, 0xB4)
}

/// `CAEUserRadioTrackManager::GetAudioFileType(const char* name)` (0x4F31F0, thiscall, `ret 4`): the type of the
/// first `audioExtensionTypes` entry whose extension equals (`_stricmp`) the name's last `.` onwards; 0 without a `.`
/// or a match.
#[hook(addr = 0x4F31F0, conv = thiscall, name = "CAEUserRadioTrackManager::GetAudioFileType", expect = "8B 44 24 04 55 6A 2E",
       unverified = "pure1f-3", route = "L2", hazards = "none")]
pub fn get_audio_file_type(_this: GPtr<u8>, name: GPtr<u8>) -> i32 {
    let dot = strrchr(name, i32::from(b'.'));
    if dot.is_null() {
        return 0;
    }
    for i in 0..8 {
        let entry = AUDIO_EXTENSION_TYPES + 12 * i;
        if stricmp(g(entry), dot) == 0 {
            return g::<i32>(entry + 8).read();
        }
    }
    0
}

/// `CAEUserRadioTrackManager::ResolveShortcut(const char* path)` (0x4F30F0, thiscall, `ret 4`): the target of a
/// shell link, a `new[]` buffer of `MAX_PATH` bytes, or NULL. `CoCreateInstance(CLSID_ShellLink, NULL,
/// CLSCTX_INPROC_SERVER, IID_IShellLinkA)`, its `IPersistFile` (both failures: NULL, what was created released), the
/// path widened (`MultiByteToWideChar(CP_ACP, 0, path, -1, wide, MAX_PATH)`) and loaded (a failure releases both and
/// gives NULL), the buffer allocated and filled by `GetPath(buffer, MAX_PATH, &find data, SLGP_SHORTPATH)`, both
/// released; a failed `GetPath` gives NULL (the buffer is not freed).
#[hook(addr = 0x4F30F0, conv = thiscall, name = "CAEUserRadioTrackManager::ResolveShortcut-", expect = "81 EC 50 03 00 00",
       unverified = "pure1f-3", route = "split", hazards = "heap-writes",
       note = "COM shell link (OS state)")]
pub fn resolve_shortcut(_this: GPtr<u8>, path: GPtr<u8>) -> GPtr<u8> {
    let mut link: u32 = 0;
    let mut persist: u32 = 0;
    let mut wide = [0u16; 0x104];
    let mut data = [0u8; FIND_DATA_SIZE];
    if co_create_instance(g(CLSID_SHELL_LINK), 0, 1, g(IID_SHELL_LINK_A), GPtr::from_raw(&raw mut link)) < 0 {
        return GPtr::NULL;
    }
    let link_obj = GPtr::<u8>::from_addr(link as usize);
    if com_query_interface(link_obj, g(IID_PERSIST_FILE), GPtr::from_raw(&raw mut persist)) < 0 {
        com_release(link_obj);
        return GPtr::NULL;
    }
    let persist_obj = GPtr::<u8>::from_addr(persist as usize);
    multi_byte_to_wide_char(0, 0, path, -1, GPtr::from_raw(wide.as_mut_ptr()), 0x104);
    if persist_file_load(persist_obj, GPtr::from_raw(wide.as_mut_ptr()), 0) < 0 {
        com_release(persist_obj);
        com_release(link_obj);
        return GPtr::NULL;
    }
    let target = crt_new_821195(0x104);
    let hr = shell_link_get_path(link_obj, target, 0x104, GPtr::from_raw(data.as_mut_ptr()), 1);
    com_release(persist_obj);
    com_release(link_obj);
    if hr < 0 { GPtr::NULL } else { target }
}

/// `dir + "\" + name` in a `new[]` buffer of `lstrlenA(dir) + lstrlenA(name) + 2` bytes.
fn join_path(dir: GPtr<u8>, name: GPtr<u8>) -> GPtr<u8> {
    let p = crt_new_821195(lstrlen_a(dir).wrapping_add(lstrlen_a(name)).wrapping_add(2));
    lstrcpy_a(p, dir);
    lstrcat_a(p, g(BACKSLASH));
    lstrcat_a(p, name);
    p
}

/// Whether `name`'s last `.` onwards is ".lnk" (`_stricmp`), inline in `WriteUserTracksFile`.
fn is_link(name: GPtr<u8>) -> bool {
    let dot = strrchr(name, i32::from(b'.'));
    !dot.is_null() && stricmp(dot, g(LNK)) == 0
}

/// One track: `path`'s low 16 length bits written to the path file, its `tUserTracksInfo` (`operator new(0xC)`: the
/// running length, that length, `GetAudioFileType(path)`) appended to `offsets`, the running length advanced.
/// `free_path`: the path (`new[]`) is freed right after the write.
fn add_track(this: GPtr<u8>, path: GPtr<u8>, offsets: GPtr<u8>, file: GPtr<u8>, length: GPtr<u32>, free_path: bool) {
    let len = lstrlen_a(path) & 0xFFFF;
    let mut rec = crt_new(0xC);
    wr::<u32>(rec, 0, length.read());
    wr::<u32>(rec, 4, len);
    wr::<i32>(rec, 8, get_audio_file_type_call(this, path));
    file_write(file, path, len);
    if free_path {
        crt_free(path);
    }
    offsets_push_back(offsets, GPtr::from_raw(&raw mut rec).cast());
    length.write(length.read().wrapping_add(len));
}

/// `CAEUserRadioTrackManager::WriteUserTracksFile(const char* dir, vector<tUserTracksInfo*>* offsets, FILE* file,
/// size_t* length, int32 depth)` (0x4F4690, thiscall, `ret 0x14`; the frame set-up is the moved chunk 0x401908):
/// the number of tracks found under `dir`, 0 from depth 15 on. `FindFirstFileA(dir + "\*.*")` (the pattern a `new[]`
/// buffer, freed after the call; an invalid handle gives 0); per entry, names starting with `.` skipped: a directory
/// is scanned one level deeper (`dir\name`); at depth 0 a `.lnk` file is resolved (`ResolveShortcut(dir\name)`): a
/// directory target is scanned at depth 1, a file target of a known type is added, the target freed; any other file of
/// a known type (`GetAudioFileType(name)`) is added as `dir\name` (the path freed after the write). Then
/// `FindClose`.
#[hook(addr = 0x4F4690, conv = thiscall, name = "CAEUserRadioTrackManager::WriteUserTracksFile-", expect = "90 E9 72 D2 F0 FF",
       unverified = "pure1f-3", route = "split", hazards = "heap-writes,entry-protection-read",
       note = "lists the user's track folders and writes sa-ufiles.dat (OS state); 0x156549E reads the entry bytes (keycells)")]
pub fn write_user_tracks_file(this: GPtr<u8>, dir: GPtr<u8>, offsets: GPtr<u8>, file: GPtr<u8>, length: GPtr<u32>, depth: i32) -> i32 {
    if depth >= 15 {
        return 0;
    }
    let pattern = crt_new_821195(lstrlen_a(dir).wrapping_add(6));
    lstrcpy_a(pattern, dir);
    lstrcat_a(pattern, g(FIND_ALL));
    let mut n: i32 = 0;
    let mut data = [0u8; FIND_DATA_SIZE];
    let fd = GPtr::<u8>::from_raw(data.as_mut_ptr());
    let name = fd.byte_add(FIND_NAME);
    let h = find_first_file_a(pattern, fd);
    crt_free(pattern);
    if h == 0xFFFF_FFFF {
        return n;
    }
    loop {
        if name.read() != b'.' {
            if rd::<u32>(fd, 0) & FILE_ATTRIBUTE_DIRECTORY != 0 {
                let sub = join_path(dir, name);
                n = n.wrapping_add(write_user_tracks_file_call(this, sub, offsets, file, length, depth + 1));
                crt_free(sub);
            } else if depth == 0 && is_link(name) {
                let link = join_path(dir, name);
                let target = resolve_shortcut_call(this, link);
                crt_free(link);
                if !target.is_null() {
                    let attrs = get_file_attributes_a(target);
                    if attrs != 0xFFFF_FFFF {
                        if attrs & FILE_ATTRIBUTE_DIRECTORY != 0 {
                            n = n.wrapping_add(write_user_tracks_file_call(this, target, offsets, file, length, 1));
                        } else if get_audio_file_type_call(this, target) != 0 {
                            add_track(this, target, offsets, file, length, false);
                            n = n.wrapping_add(1);
                        }
                    }
                    crt_free(target);
                }
            } else if get_audio_file_type_call(this, name) != 0 {
                add_track(this, join_path(dir, name), offsets, file, length, true);
                n = n.wrapping_add(1);
            }
        }
        if find_next_file_a(h, fd) == 0 {
            break;
        }
    }
    find_close(h);
    n
}

/// `CAEUserRadioTrackManager::WriteUserTracksThread(CAEUserRadioTrackManager*)` (0x4F4A20, stdcall thread entry,
/// `ret 4`; SEH frame for the vector, not modelled): `CoInitialize(NULL)`, then in My Documents (`SetDirMyDocuments`)
/// "sa-ufiles.dat" opened "wb"; failing that the scan state (+0x18) becomes 3 (error) and nothing else is done (no
/// `SetDir("")`, no `CoUninitialize`). Otherwise `WriteUserTracksFile(ms_dirName + "\User Tracks\", &offsets, file,
/// &length, 0)`, the path freed, the file closed, "sa-utrax.dat" opened "wb" (unchecked) and every record written
/// (12 bytes each, freed after; a single track is written twice, the extra copy first), closed, `SetDir("")`, the
/// menu's track index 0, the state 2 (complete), `CoUninitialize`. The vector's block is freed; returns 0.
#[hook(addr = 0x4F4A20, conv = stdcall, name = "CAEUserRadioTrackManager::WriteUserTracksThread", expect = "6A FF 68 68 C2 83 00",
       unverified = "pure1f-3", route = "split", hazards = "heap-writes",
       note = "the scan thread: lists the user's track folders and writes both track files (OS state)")]
pub fn write_user_tracks_thread(this: u32) -> u32 {
    let me = g::<u8>(this as usize);
    let mut length: u32 = 0;
    co_initialize(0);
    let mut offsets = [0u32; 4];
    let v = GPtr::from_raw(offsets.as_mut_ptr()).cast::<u8>();
    let first = || rd::<u32>(v, 4);
    file_set_dir_my_documents();
    let ufiles = open_file(g(UFILES_NAME), g(MODE_WB));
    if ufiles.is_null() {
        wr::<u32>(me, 0x18, 3);
    } else {
        let dir = sa_core::filemgr::DIR_NAME.ptr().cast::<u8>();
        let path = crt_new_821195(lstrlen_a(dir).wrapping_add(0xF));
        lstrcpy_a(path, dir);
        lstrcat_a(path, g(USER_TRACKS_DIR));
        let n = write_user_tracks_file_call(me, path, v, ufiles, GPtr::from_raw(&raw mut length), 0);
        crt_free(path);
        file_close(ufiles);
        let utrax = open_file(g(UTRAX_NAME), g(MODE_WB));
        let record = |i: u32| GPtr::<u8>::from_addr(g::<u32>(first() as usize + 4 * i as usize).read() as usize);
        if n == 1 {
            file_write(utrax, record(0), 0xC);
        }
        let mut i = 0;
        while first() != 0 && i < ((rd::<u32>(v, 8).wrapping_sub(first()) as i32) >> 2) as u32 {
            file_write(utrax, record(i), 0xC);
            crt_free_8214bd(record(i));
            i += 1;
        }
        file_close(utrax);
        file_set_dir(g(EMPTY_DIR));
        g::<u32>(MENU_USER_TRACK_INDEX).write(0);
        wr::<u32>(me, 0x18, 2);
        co_uninitialize();
    }
    if first() != 0 {
        crt_free_8214bd(GPtr::from_addr(first() as usize));
    }
    0
}

/// `std::vector<tUserTracksInfo*>` (the scan's track records).
const OFFSETS: Inst = Inst {
    w: 1,
    max: 0x3FFF_FFFF,
    size: None,
    xlen: offsets_xlen,
    ucopy: offsets_ucopy,
    ufill: offsets_ufill,
    copy_backward: offsets_copy_backward,
    fill: offsets_fill,
    fill_n: offsets_fill_n,
    copy: offsets_copy,
    insert_n: offsets_insert_n,
};

/// `std::vector<tUserTracksInfo*>::push_back(const T&)` (0x4F4620, thiscall, `ret 4`): `sa_core::msvc_vector`'s.
#[hook(addr = 0x4F4620, conv = thiscall, name = "FUN_004f4620", expect = "56 8B F1 8B 56 04 85 D2",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_push_back_port(v: GPtr<u8>, val: GPtr<u8>) {
    msvc_vector::push_back(&OFFSETS, v, val);
}

/// `std::vector<tUserTracksInfo*>::_Insert_n(iterator, size_t, const T&)` (0x4F4320, thiscall, `ret 0xC`, SEH frame):
/// `sa_core::msvc_vector`'s.
#[hook(addr = 0x4F4320, conv = thiscall, name = "FUN_004f4320", expect = "55 8B EC 6A FF 68 50 C2 83 00",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes,stack-residue",
       note = "the original copies the value into its own argument slot")]
pub fn offsets_insert_n_port(v: GPtr<u8>, at: u32, n: u32, val: GPtr<u8>) {
    msvc_vector::insert_n(&OFFSETS, v, at, n, val);
}

/// `uninitialized_fill_n<tUserTracksInfo**>` (0x4F3B30, cdecl; callers push two more dwords, unread).
#[hook(addr = 0x4F3B30, conv = cdecl, name = "FUN_004f3b30", expect = "8B 44 24 08 85 C0 76 1A",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_fill_n_port(dest: u32, n: u32, val: GPtr<u8>) -> u32 {
    msvc_vector::fill_n(dest, n, val)
}

/// `uninitialized_copy<tUserTracksInfo**>` (0x4F3940, cdecl; two more dwords pushed, unread).
#[hook(addr = 0x4F3940, conv = cdecl, name = "FUN_004f3940", expect = "8B 4C 24 04 8B 54 24 08 3B CA",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_copy_port(first: u32, last: u32, dest: u32) -> u32 {
    msvc_vector::copy(first, last, dest)
}

/// `vector<tUserTracksInfo*>::_Ucopy(first, last, dest)` (0x4F3CE0, thiscall, `ret 0xC`): `uninitialized_copy`
/// 0x4F3940; its result.
#[hook(addr = 0x4F3CE0, conv = thiscall, name = "FUN_004f3ce0", expect = "8B 44 24 0C 8B 54 24 08 50 51",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_ucopy_port(_v: GPtr<u8>, first: u32, last: u32, dest: u32) -> u32 {
    offsets_copy(first, last, dest)
}

/// `vector<tUserTracksInfo*>::_Ufill(dest, count, const T&)` (0x4F3D80, thiscall, `ret 0xC`): `uninitialized_fill_n`
/// 0x4F3B30, then `dest + count * 4`.
#[hook(addr = 0x4F3D80, conv = thiscall, name = "FUN_004f3d80", expect = "8B 44 24 0C 56 8B 74 24 0C 57",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_ufill_port(_v: GPtr<u8>, dest: u32, n: u32, val: GPtr<u8>) -> u32 {
    offsets_fill_n(dest, n, val);
    dest.wrapping_add(n.wrapping_mul(4))
}

/// `std::copy_backward<tUserTracksInfo**>` (0x4F3B00, cdecl): `sa_core::msvc_vector::copy_backward_ptrs`.
#[hook(addr = 0x4F3B00, conv = cdecl, name = "FUN_004f3b00", expect = "8B 54 24 08 8B 44 24 0C 3B D0",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_copy_backward_port(out: GPtr<u8>, first: u32, last: u32, dest_last: u32) -> GPtr<u8> {
    msvc_vector::copy_backward_ptrs(out, first, last, dest_last)
}

/// `std::fill<tUserTracksInfo**>` (0x4F3AE0, cdecl): `sa_core::msvc_vector::fill_ptrs`.
#[hook(addr = 0x4F3AE0, conv = cdecl, name = "FUN_004f3ae0", expect = "8B 44 24 04 8B 4C 24 08 3B C1",
       unverified = "pure1f-3", route = "L2", hazards = "heap-writes")]
pub fn offsets_fill_port(first: u32, last: u32, val: GPtr<u8>) {
    msvc_vector::fill_ptrs(first, last, val);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_GET_TRACK_PATH,
    HOOK_LOAD_USER_TRACK,
    HOOK_MF_DECODER_CONSTRUCTOR,
    HOOK_MF_DECODER_GET_STREAM_ID,
    HOOK_GET_AUDIO_FILE_TYPE,
    HOOK_RESOLVE_SHORTCUT,
    HOOK_WRITE_USER_TRACKS_FILE,
    HOOK_WRITE_USER_TRACKS_THREAD,
    HOOK_OFFSETS_PUSH_BACK_PORT,
    HOOK_OFFSETS_INSERT_N_PORT,
    HOOK_OFFSETS_FILL_N_PORT,
    HOOK_OFFSETS_COPY_PORT,
    HOOK_OFFSETS_UCOPY_PORT,
    HOOK_OFFSETS_UFILL_PORT,
    HOOK_OFFSETS_COPY_BACKWARD_PORT,
    HOOK_OFFSETS_FILL_PORT,
];
