//! SAVE-1: the save game core of gta_sa.exe 1.0 US: `C_PcSave` (`SaveSlot`, `GenerateGameFilename`,
//! `DeleteSlot`), `CGenericGameStorage` (file and work-buffer handling, `GenericSave` / `GenericLoad`, the
//! checks, the before-save / after-load steps), `CSimpleVariablesSaveStructure` (block 0) and the small
//! helpers the save path reaches (`TextCopy`, the `CPad::UpdatePads` thunk 0x541E50).
//!
//! Ported from the bytes (objdump of the exe; `docs/re/specs/SAVE/*.md`; gta-reversed
//! `GenericGameStorage.cpp` / `C_PcSave.cpp` / `SimpleVariablesSaveStructure.cpp` as a reading aid). Where
//! gta-reversed differs, the bytes win (each case is in the function's doc and in docs/arch/save-port.md):
//! the block tag is written / read inline against the literal 0xC800 (`SaveDataToWorkBuffer` compares with
//! 0xC800 too, `LoadDataFromWorkBuffer` with `ms_WorkBufferSize` but splits at `0xC800 - pos`),
//! `GenericLoad` never checks the version number (it calls `GetCurrentVersionNumber` and drops the result),
//! leaves `ms_bLoading` set when a block tag cannot be read, and writes its out flag only once (false).
//!
//! The save file is a 202,748-byte image of the work buffer stream plus a 4-byte checksum (sa-formats
//! `save.rs`). Its block 0 is a `CSimpleVariablesSaveStructure` built in an uninitialised 0x138-byte local of
//! `GenericSave`: the bytes `Construct` never writes are the stack residue the callers of `GenericSave` left
//! there. The port takes them from its footprint wrapper's entry snapshot (ADR-001 §5b), which is exactly the
//! original's residue whenever `GenericSave`'s caller chain is original code (L2 / split); with the callers on
//! Rust the residue is theirs (docs/arch/save-port.md, ledger).

use crate::abi::footprint_residue_u8;
use crate::mem::GPtr;
use crate::shared_globals::NUM_CHEATS;
use crate::view::Array;
use crate::views::{SimpleVariablesSaveStructure, Vector};
use crate::{hook, native, orig};


/// The cheats a save restores (`CCheat` indices).
const CHEAT_PROSTITUTES_PAY_YOU: usize = 0x5A;
const CHEAT_ALL_TAXIS_NITRO: usize = 0x5B;

/// The work buffer's size as the code spells it (`cmp ecx, 0xC800`, `mov esi, 0xC800`).
const BUFFER_SIZE: u32 = 0xC800;
/// `SIZE_OF_ONE_GAME_IN_BYTES` (`cmp eax, 0x317FC`).
const SIZE_OF_ONE_GAME: u32 = 0x317FC;
/// The footprint window of `GenericSave` (bytes below its entry ESP; ADR-001 §5b).
const GENERIC_SAVE_WINDOW: u32 = 0x1000;

// .rdata strings pushed by address

use crate::field::g;

fn set_error(e: u32) {
    PC_SAVE_HELPER.set(e);
}

fn failed() -> bool {
    FAILED.get() != 0
}

fn work_buffer() -> GPtr<u8> {
    WORK_BUFFER.get()
}

/// `operator delete(ms_WorkBuffer); ms_WorkBuffer = nullptr` when it is set (inlined in several places).
fn free_work_buffer() {
    let b = work_buffer();
    if !b.is_null() {
        call::free(b);
        WORK_BUFFER.ptr().cast::<u32>().write(0);
    }
}

fn file_handle() -> GPtr<u8> {
    FILE_HANDLE.get()
}

pub mod call {
    use super::*;
    pub use crate::bindings::crt_free as free;
    pub use crate::bindings::crt_strncpy as strncpy;
    pub use crate::bindings::file_close as close_file;
    pub use crate::bindings::file_get_total_size as get_total_size;
    pub use crate::bindings::file_read as read;
    pub use crate::bindings::file_write as write;
    pub use crate::bindings::init_user_directories;
    pub use crate::bindings::open_file;
    pub use crate::bindings::strncmp;
    pub use crate::bindings::get_key;
    pub use crate::bindings::crt_new_821195 as operator_new;
    orig! {
        /// CRT `sprintf(buf, fmt, char*, int, char*)` (0x821BB5)
        pub fn sprintf_sis(buf: GPtr<u8>, fmt: GPtr<u8>, a: GPtr<u8>, n: i32, b: GPtr<u8>) -> i32 = cdecl 0x821BB5 => unported;
        /// CRT `sprintf(buf, fmt, char*, int)` (0x821BB5)
        pub fn sprintf_si(buf: GPtr<u8>, fmt: GPtr<u8>, a: GPtr<u8>, n: i32) -> i32 = cdecl 0x821BB5 => unported;
        /// CRT `sprintf(buf, fmt, char*, char*)` (0x821BB5)
        pub fn sprintf_ss(buf: GPtr<u8>, fmt: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) -> i32 = cdecl 0x821BB5 => unported;
        /// `CFileMgr::GetErrorReadWrite` (0x538A50)
        pub fn get_error_read_write(f: GPtr<u8>) -> u32 = cdecl 0x538A50 => crate::filemgr::get_error_read_write;
        /// KERNEL32 `DeleteFileA` at 0x619103 (C_PcSave::DeleteSlot)
        pub fn delete_file_a(path: GPtr<u8>) -> i32 = stdcall site 0x619103 => unported;
        /// KERNEL32 `GetLocalTime` at 0x5D1E54 (determinism mode redirects this site to the virtual clock)
        pub fn get_local_time(out: GPtr<u8>) = stdcall site 0x5D1E54 => unported;
    }
    pub use crate::bindings::pad_update_pads as update_pads;
    pub use crate::bindings::check_data_not_corrupt;
    pub use crate::bindings::load_data_from_work_buffer as load_data;
    pub use crate::bindings::save_data_to_work_buffer as save_data;
    orig! {
        /// `CGenericGameStorage::OpenFileForReading(name, slot)` (0x5D0D20)
        pub fn open_file_for_reading(name: GPtr<u8>, slot: i32) -> u8 = cdecl 0x5D0D20 => super::open_file_for_reading;
        /// `CGenericGameStorage::OpenFileForWriting()` (0x5D0DD0)
        pub fn open_file_for_writing() -> u8 = cdecl 0x5D0DD0 => super::open_file_for_writing;
        /// `CGenericGameStorage::CloseFile()` (0x5D0E30)
        pub fn storage_close_file() -> u8 = cdecl 0x5D0E30 => super::close_file;
        /// `CGenericGameStorage::MakeValidSaveName(slot)` (0x5D0E90)
        pub fn make_valid_save_name(slot: i32) = cdecl 0x5D0E90 => super::make_valid_save_name;
        /// `CGenericGameStorage::GetCurrentVersionNumber()` (0x5D0F50)
        pub fn get_current_version_number() -> u32 = cdecl 0x5D0F50 => super::get_current_version_number;
        /// `CGenericGameStorage::SaveWorkBuffer(bool)` (0x5D0F80)
        pub fn save_work_buffer(checksum: u32) -> u8 = cdecl 0x5D0F80 => super::save_work_buffer;
        /// `CGenericGameStorage::LoadWorkBuffer()` (0x5D10B0)
        pub fn load_work_buffer() -> u8 = cdecl 0x5D10B0 => super::load_work_buffer;
        /// `CGenericGameStorage::GenericSave()` (0x5D13E0)
        pub fn generic_save() -> u8 = cdecl 0x5D13E0 => super::generic_save;
        /// `CGenericGameStorage::ReportError(block, error)` (0x5D08C0)
        pub fn report_error(block: i32, error: i32) = cdecl 0x5D08C0 => super::report_error;
        /// `CSimpleVariablesSaveStructure::Construct()` (0x5D1B80)
        pub fn simple_vars_construct(this: GPtr<u8>) = thiscall 0x5D1B80 => super::simple_vars_construct;
        /// `CSimpleVariablesSaveStructure::Extract(uint32& version)` (0x5D1EA0)
        pub fn simple_vars_extract(this: GPtr<u8>, version: GPtr<u32>) = thiscall 0x5D1EA0 => super::simple_vars_extract;
        /// `CGenericGameStorage::DoGameSpecificStuffAfterSucessLoad()` (0x618E90)
        pub fn after_success_load() = cdecl 0x618E90 => super::do_game_specific_stuff_after_success_load;
        /// `CGenericGameStorage::DoGameSpecificStuffBeforeSave()` (0x618F50)
        pub fn before_save() = cdecl 0x618F50 => super::do_game_specific_stuff_before_save;
        /// `C_PcSave::GenerateGameFilename(slot, out)` (0x6190A0)
        pub fn generate_game_filename(this: GPtr<u8>, slot: i32, out: GPtr<u8>) = thiscall 0x6190A0 => super::generate_game_filename;
        /// `TextCopy(GxtChar* dst, const GxtChar* src)` (0x69F910)
        pub fn text_copy(dst: GPtr<u8>, src: GPtr<u8>) = cdecl 0x69F910 => super::text_copy;
        /// `CPad::UpdatePads()` through its thunk (0x541E50)
        pub fn update_pads_thunk() = cdecl 0x541E50 => super::update_pads_thunk;
    }
    // GenericSave / GenericLoad block functions (eBlocks order), and the steps around them.
    pub use crate::bindings::cheat_reset_cheats;
    pub use crate::bindings::call_delete_all_rw_objects as streaming_delete_all_rw_objects;
    pub use crate::bindings::script_connect_lods as script_connect_lods_function;
    orig! {
        pub fn scripts_save() -> u8 = cdecl 0x5D4C40 => unported;
        pub fn scripts_load() -> u8 = cdecl 0x5D4FD0 => unported;
        pub fn pools_save() -> u8 = cdecl 0x5D0880 => crate::pools::save;
        pub fn pools_load() -> u8 = cdecl 0x5D0890 => crate::pools::load;
        pub fn scripts_setup_after_pools_have_loaded() = cdecl 0x5D3390 => super::do_script_setup_after_pools_have_loaded;
        pub fn garages_save() -> u8 = cdecl 0x5D3160 => unported;
        pub fn garages_load() -> u8 = cdecl 0x5D3270 => unported;
        pub fn game_logic_save() -> u8 = cdecl 0x5D33C0 => unported;
        pub fn game_logic_load() -> u8 = cdecl 0x5D3440 => unported;
        pub fn path_find_save(this: GPtr<u8>) -> u8 = thiscall 0x5D34C0 => unported;
        pub fn path_find_load(this: GPtr<u8>) -> u8 = thiscall 0x5D3500 => unported;
        pub fn pickups_save() -> u8 = cdecl 0x5D3540 => unported;
        pub fn pickups_load() -> u8 = cdecl 0x5D35A0 => unported;
        pub fn restart_save() -> u8 = cdecl 0x5D3620 => unported;
        pub fn restart_load() -> u8 = cdecl 0x5D3770 => unported;
        pub fn radar_save() -> u8 = cdecl 0x5D5860 => unported;
        pub fn radar_load() -> u8 = cdecl 0x5D53C0 => unported;
        pub fn zones_save() -> u8 = cdecl 0x5D2E60 => unported;
        pub fn zones_load() -> u8 = cdecl 0x5D2F40 => unported;
        pub fn gangs_save() -> u8 = cdecl 0x5D3A60 => unported;
        pub fn gangs_load() -> u8 = cdecl 0x5D3A90 => unported;
        pub fn car_generators_save() -> u8 = cdecl 0x5D38C0 => unported;
        pub fn car_generators_load() -> u8 = cdecl 0x5D39B0 => unported;
        pub fn player_info_save(this: GPtr<u8>) -> u8 = thiscall 0x5D3AC0 => unported;
        pub fn player_info_load(this: GPtr<u8>) -> u8 = thiscall 0x5D3B00 => unported;
        pub fn stats_save() -> u8 = cdecl 0x5D3B40 => unported;
        pub fn stats_load() -> u8 = cdecl 0x5D3BF0 => unported;
        pub fn set_pieces_save() -> u8 = cdecl 0x5D3C70 => unported;
        pub fn set_pieces_load() -> u8 = cdecl 0x5D3CA0 => unported;
        pub fn streaming_save() -> u8 = cdecl 0x5D29A0 => unported;
        pub fn streaming_load() -> u8 = cdecl 0x5D29E0 => unported;
        pub fn ped_type_save() -> u8 = cdecl 0x5D3CD0 => unported;
        pub fn ped_type_load() -> u8 = cdecl 0x5D3D10 => unported;
        pub fn tag_manager_save() -> u8 = cdecl 0x5D3D60 => unported;
        pub fn tag_manager_load() -> u8 = cdecl 0x5D3DA0 => unported;
        pub fn ipl_store_save() -> u8 = cdecl 0x5D5420 => unported;
        pub fn ipl_store_load() -> u8 = cdecl 0x5D54A0 => unported;
        pub fn shopping_save() -> u8 = cdecl 0x5D3DE0 => unported;
        pub fn shopping_load() -> u8 = cdecl 0x5D3E40 => unported;
        pub fn gang_wars_save() -> u8 = cdecl 0x5D5530 => unported;
        pub fn gang_wars_load() -> u8 = cdecl 0x5D3EB0 => unported;
        pub fn stunt_jumps_save() -> u8 = cdecl 0x5D5570 => unported;
        pub fn stunt_jumps_load() -> u8 = cdecl 0x5D5920 => unported;
        pub fn entry_exits_save() -> u8 = cdecl 0x5D5970 => unported;
        pub fn entry_exits_load() -> u8 = cdecl 0x5D55C0 => unported;
        pub fn radio_tracks_save() -> u8 = cdecl 0x5D3EE0 => unported;
        pub fn radio_tracks_load() -> u8 = cdecl 0x5D40E0 => unported;
        pub fn user_3d_markers_save() -> u8 = cdecl 0x5D4300 => unported;
        pub fn user_3d_markers_load() -> u8 = cdecl 0x5D42E0 => unported;
    }
    // DoGameSpecificStuffBeforeSave / AfterSucessLoad callees
    pub use crate::bindings::camera_fade;
    pub use crate::bindings::clear_specific_zones_to_trigger_gang_war as gang_wars_clear_specific_zones_to_trigger_gang_war;
    pub use crate::bindings::clothes_rebuild_player;
    pub use crate::bindings::collision_sort_out_collision_after_load;
    pub use crate::bindings::end_gang_war as gang_wars_end_gang_war;
    pub use crate::bindings::find_player_ped;
    pub use crate::bindings::game_logic_pass_time;
    pub use crate::bindings::game_tidy_up_memory;
    pub use crate::bindings::load_all_requested_models as streaming_load_all_requested_models;
    pub use crate::bindings::player_ped_reset_sprint_energy;
    pub use crate::bindings::pop_cycle_update;
    pub use crate::bindings::ropes_shutdown;
    pub use crate::bindings::scripts_process;
    pub use crate::bindings::set_wanted_level as player_ped_set_wanted_level;
    pub use crate::bindings::stats_increment_stat;
    pub use crate::bindings::streaming_load_scene;
    pub use crate::bindings::streaming_load_scene_collision;
    pub use crate::bindings::streaming_remove_inappropriate_ped_models;
    pub use crate::bindings::text_load;
    pub use crate::bindings::zones_fill_zones_with_gang_colours;
    orig! {
        pub fn pickups_remove_pickup_objects() = cdecl 0x455470 => unported;
        pub fn tag_manager_update_num_tagged() = cdecl 0x49CDE0 => unported;
    }
    // CSimpleVariablesSaveStructure
    pub use crate::bindings::get_pad;
    pub use crate::bindings::text_get;
    pub use crate::bindings::ascii_to_gxt_char;
    pub use crate::bindings::gxt_char_strlen;
    pub use crate::bindings::matrix_set_translate;
    orig! {
        /// the cheat function `CCheat::m_aCheatFunctions` entry at 0x8A5CC4 (+0x135 of the structure)
        pub fn cheat_fn_8a5cc4() = cdecl cell 0x8A5CC4 => unported;
        /// the cheat function entry at 0x8A5CC0 (+0x136 of the structure)
        pub fn cheat_fn_8a5cc0() = cdecl cell 0x8A5CC0 => unported;
    }
}

// ---------------------------------------------------------------------------- files ---------------

/// `CGenericGameStorage::ReportError(eBlocks, eSaveLoadError)` (0x5D08C0): copies the block's name into a
/// local (jump table 0x5D0CAC; a block above 0x1B leaves it uninitialised) and, for error 0 / 1 / 2,
/// `sprintf`s "Saving error: %s" / "Loading error: %s" / "Loading sync error: %s" into a second local. Nothing
/// is output or stored: the port has no observable effect (the message stays a local). The name copy runs
/// through a protection chunk (`jmp 0x40A405`, which reloads the error argument and jumps back to 0x5D0C46).
#[hook(addr = 0x5D08C0, conv = cdecl, name = "CGenericGameStorage::ReportError", expect = "8B 44 24 04 81 EC 8C 00 00 00",
       route = "L3-only", hazards = "none",
       note = "error paths only (a corrupt or truncated save); no observable effect")]
pub fn report_error(_block: i32, _error: i32) {}

/// `CGenericGameStorage::OpenFileForReading(const char* name, int32 slot)` (0x5D0D20): with a name, it is
/// copied to `ms_LoadFileName` and `ms_LoadFileNameWithPath = sprintf("%s%i%s", DefaultPCSaveFileName, slot +
/// 1, ".b")` (the file opened is `ms_LoadFileName`, either way). `CFileMgr::OpenFile(ms_LoadFileName, "rb")`;
/// failure: error 4, false. Else size, `ms_WorkBufferSize = ms_WorkBufferPos = 0xC800`, `ms_FilePos = 0`, the
/// work buffer allocated (0xC801) if missing; true.
#[hook(addr = 0x5D0D20, conv = cdecl, name = "CGenericGameStorage::OpenFileForReading", expect = "8B 44 24 04 85 C0 74 34",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn open_file_for_reading(name: GPtr<u8>, slot: i32) -> u8 {
    if !name.is_null() {
        crate::filemgr::strcpy(LOAD_FILE_NAME.ptr().cast(), name);
        call::sprintf_sis(LOAD_FILE_NAME_WITH_PATH.ptr().cast(), FMT_S_I_S.ptr().cast(), crate::psinit::DEFAULT_PC_SAVE_FILE_NAME.ptr().cast(), slot.wrapping_add(1), STR_DOT_B.ptr().cast());
    }
    let h = call::open_file(LOAD_FILE_NAME.ptr().cast(), crate::game::STR_RB.ptr().cast());
    FILE_HANDLE.set(h);
    if h.is_null() {
        set_error(4);
        return 0;
    }
    let size = call::get_total_size(h);
    FILE_SIZE.set(size);
    WORK_BUFFER_SIZE.set(BUFFER_SIZE);
    WORK_BUFFER_POS.set(BUFFER_SIZE);
    FILE_POS.set(0);
    if work_buffer().is_null() {
        let b = call::operator_new(BUFFER_SIZE + 1);
        WORK_BUFFER.set(b);
    }
    1
}

/// `CGenericGameStorage::OpenFileForWriting()` (0x5D0DD0): `OpenFile(ms_SaveFileName, "wb")`; failure: error
/// 4, false. Else `ms_FilePos = ms_WorkBufferPos = 0` and the work buffer allocated if missing
/// (`ms_WorkBufferSize` is not reset); true.
#[hook(addr = 0x5D0DD0, conv = cdecl, name = "CGenericGameStorage::OpenFileForWriting", expect = "68 DC 0A 86 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn open_file_for_writing() -> u8 {
    let h = call::open_file(SAVE_FILE_NAME.ptr().cast(), crate::rdata::MODE_WRITE_BINARY.ptr().cast());
    FILE_HANDLE.set(h);
    if h.is_null() {
        set_error(4);
        return 0;
    }
    FILE_POS.set(0);
    WORK_BUFFER_POS.set(0);
    if work_buffer().is_null() {
        let b = call::operator_new(BUFFER_SIZE + 1);
        WORK_BUFFER.set(b);
    }
    1
}

/// `CGenericGameStorage::CloseFile()` (0x5D0E30): frees the work buffer, `CFileMgr::CloseFile`; true when
/// that returned 0.
#[hook(addr = 0x5D0E30, conv = cdecl, name = "CGenericGameStorage::CloseFile", expect = "A1 E8 6E C1 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn close_file() -> u8 {
    free_work_buffer();
    u8::from(call::close_file(file_handle()) == 0)
}

/// Replaces every '?' by ' ' from `s` up to the first NUL or '\n' (inlined in `MakeValidSaveName`).
fn question_marks_to_spaces(s: GPtr<u8>) {
    let mut p = s;
    loop {
        let c = p.read();
        if c == 0 || c == b'\n' {
            break;
        }
        if c == b'?' {
            p.write(b' ');
        }
        p = p.byte_add(1);
    }
}

/// `CGenericGameStorage::MakeValidSaveName(int32 slot)` (0x5D0E90): `buf[0] = 0`, `sprintf(buf, "%s%i",
/// DefaultPCSaveFileName, slot + 1)`; a name of 0x101+ characters is cut at 0x101; ".b" appended; copied to
/// `ms_SaveFileName`, whose '?' become ' ' up to the first NUL or '\n'.
#[hook(addr = 0x5D0E90, conv = cdecl, name = "CGenericGameStorage::MakeValidSaveName", expect = "81 EC 04 01 00 00",
       route = "split", hazards = "none", recs = "save-load")]
pub fn make_valid_save_name(slot: i32) {
    let mut buf = [0u8; 0x104];
    let b = GPtr::<u8>::from_raw(buf.as_mut_ptr());
    call::sprintf_si(b, FMT_S_I.ptr().cast(), crate::psinit::DEFAULT_PC_SAVE_FILE_NAME.ptr().cast(), slot.wrapping_add(1));
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len >= 0x101 {
        buf[0x101] = 0;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    buf[end..end + 3].copy_from_slice(b".b\0");
    crate::filemgr::strcpy(SAVE_FILE_NAME.ptr().cast(), GPtr::from_raw(buf.as_mut_ptr()));
    question_marks_to_spaces(SAVE_FILE_NAME.ptr().cast());
}

/// `CGenericGameStorage::GetNameOfSavedGame(int32 slot)` (0x5D0F40): `ms_SlotFileName + 0x104 * slot`.
#[hook(addr = 0x5D0F40, conv = cdecl, name = "CGenericGameStorage::GetNameOfSavedGame", expect = "8B 44 24 04 69 C0 04 01 00 00",
       route = "L1-pure", hazards = "none")]
pub fn get_name_of_saved_game(slot: i32) -> u32 {
    (SLOT_FILE_NAME.ptr().addr() as u32).wrapping_add((slot as u32).wrapping_mul(0x104))
}

/// `CGenericGameStorage::GetCurrentVersionNumber()` (0x5D0F50): `CKeyGen::GetKey(sprintf("%s%s", "Apr 28
/// 2005", "10:28:55"))`.
#[hook(addr = 0x5D0F50, conv = cdecl, name = "CGenericGameStorage::GetCurrentVersionNumber", expect = "83 EC 28 68 FC BA 86 00",
       route = "split", hazards = "none", recs = "save-load")]
pub fn get_current_version_number() -> u32 {
    let mut buf = [0u8; 0x28];
    let b = GPtr::<u8>::from_raw(buf.as_mut_ptr());
    call::sprintf_ss(b, FMT_S_S.ptr().cast(), STR_BUILD_DATE.ptr().cast(), STR_BUILD_TIME.ptr().cast());
    call::get_key(b)
}

/// The failure tail of `SaveWorkBuffer` (0x5D104B): error 0xB, the buffer freed, `CloseFile` (error 6 when
/// it fails), `strncpy(ms_SaveFileNameJustSaved, ms_SaveFileName, 0x103)`, `ms_bFailed = 1`.
fn save_work_buffer_fail() -> u8 {
    set_error(0xB);
    free_work_buffer();
    if call::close_file(file_handle()) != 0 {
        set_error(6);
    }
    call::strncpy(SAVE_FILE_NAME_JUST_SAVED.ptr().cast(), SAVE_FILE_NAME.ptr().cast(), 0x103);
    FAILED.set(1);
    0
}

/// `CGenericGameStorage::SaveWorkBuffer(bool includeChecksum)` (0x5D0F80): false when failed; true at once
/// for an empty buffer. Adds every buffered byte to `ms_CheckSum`; with the checksum flag, a buffer above
/// 0xC7FC is flushed first by a recursive `SaveWorkBuffer(false)` (its bytes are summed twice, original bug)
/// and the checksum dword is appended. `CFileMgr::Write`; an I/O error or a short write fails (see
/// [`save_work_buffer_fail`]); else `ms_FilePos += pos`, `pos = 0`, true.
#[hook(addr = 0x5D0F80, conv = cdecl, name = "CGenericGameStorage::SaveWorkBuffer", expect = "A0 FC 6E C1 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn save_work_buffer(include_checksum: u32) -> u8 {
    if failed() {
        return 0;
    }
    let n = WORK_BUFFER_POS.get();
    if n == 0 {
        return 1;
    }
    let buf = work_buffer();
    let mut i = 0u32;
    while i < n {
        let s = CHECKSUM.get().wrapping_add(u32::from(buf.byte_add(i as isize).read()));
        CHECKSUM.set(s);
        i += 1;
    }
    let (mut pos, mut buf) = (n, buf);
    if include_checksum as u8 != 0 {
        if pos > 0xC7FC {
            call::save_work_buffer(0);
            pos = WORK_BUFFER_POS.get();
            buf = work_buffer();
        }
        buf.byte_add(pos as isize).cast::<u32>().write(CHECKSUM.get());
        pos = WORK_BUFFER_POS.get().wrapping_add(4);
        buf = work_buffer();
        WORK_BUFFER_POS.set(pos);
    }
    let w = call::write(file_handle(), buf, pos);
    if call::get_error_read_write(file_handle()) != 0 {
        return save_work_buffer_fail();
    }
    let pos = WORK_BUFFER_POS.get();
    if w != pos {
        return save_work_buffer_fail();
    }
    FILE_POS.set(FILE_POS.get().wrapping_add(pos));
    WORK_BUFFER_POS.set(0);
    1
}

/// `CGenericGameStorage::LoadWorkBuffer()` (0x5D10B0): false when failed. `size = ms_FilePos + 0xC800 >
/// ms_FileSize ? ms_FileSize - ms_FilePos : 0xC800` (unsigned); 0 or not a multiple of 4: false without any
/// error. `CFileMgr::Read`; an I/O error or a short read: error 5, `CloseFile()` (error 6 when it fails),
/// `ms_bFailed = 1`, false. Else `ms_FilePos += size`, `ms_WorkBufferSize = size`, `pos = 0`, true.
#[hook(addr = 0x5D10B0, conv = cdecl, name = "CGenericGameStorage::LoadWorkBuffer", expect = "A0 FC 6E C1 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn load_work_buffer() -> u8 {
    if failed() {
        return 0;
    }
    let pos = FILE_POS.get();
    let total = FILE_SIZE.ptr().cast::<u32>().read();
    let size = if pos.wrapping_add(BUFFER_SIZE) > total { total.wrapping_sub(pos) } else { BUFFER_SIZE };
    if size == 0 || size != size.wrapping_add(3) & 0xFFFF_FFFC {
        return 0;
    }
    let r = call::read(file_handle(), work_buffer(), size);
    if call::get_error_read_write(file_handle()) != 0 || r != size {
        set_error(5);
        if call::storage_close_file() == 0 {
            set_error(6);
        }
        FAILED.set(1);
        return 0;
    }
    FILE_POS.set(FILE_POS.get().wrapping_add(size));
    WORK_BUFFER_SIZE.set(size);
    WORK_BUFFER_POS.set(0);
    1
}

/// `CGenericGameStorage::CheckDataNotCorrupt(int32 slot, const char* name)` (0x5D1170): `ms_bFailed = 0`;
/// `OpenFileForReading(name, slot)` or false; every chunk `LoadWorkBuffer` reads is summed (u8 each). Then
/// an error code, or a last chunk shorter than 4 bytes: buffer freed, file closed, false. Else the stored
/// dword (the last 4 bytes of the last chunk) is compared with the sum minus those 4 bytes; buffer freed,
/// file closed (result ignored).
#[hook(addr = 0x5D1170, conv = cdecl, name = "CGenericGameStorage::CheckDataNotCorrupt", expect = "51 8B 44 24 08",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn check_data_not_corrupt(slot: i32, name: GPtr<u8>) -> u8 {
    FAILED.set(0);
    if call::open_file_for_reading(name, slot) == 0 {
        return 0;
    }
    let mut sum = 0u32;
    while call::load_work_buffer() != 0 {
        let n = WORK_BUFFER_SIZE.get();
        let buf = work_buffer();
        let mut i = 0u32;
        while i < n {
            sum = sum.wrapping_add(u32::from(buf.byte_add(i as isize).read()));
            i += 1;
        }
    }
    let n = WORK_BUFFER_SIZE.get();
    if n < 4 || PC_SAVE_HELPER.get() != 0 {
        free_work_buffer();
        call::close_file(file_handle());
        return 0;
    }
    let buf = work_buffer();
    let tail = buf.byte_add(n as isize - 4);
    let stored = tail.cast::<u32>().read();
    let mut t = 0u32;
    for k in 0..4 {
        t = t.wrapping_add(u32::from(tail.byte_add(k).read()));
    }
    sum = sum.wrapping_sub(t);
    free_work_buffer();
    call::close_file(file_handle());
    u8::from(sum == stored)
}

/// `CGenericGameStorage::SaveDataToWorkBuffer(void*, int32)` (0x5D1270): false when failed; true for a size
/// <= 0. A block that does not fit (`pos + size > 0xC800`) is split: `SaveDataToWorkBuffer(data, 0xC800 -
/// pos)`, `SaveWorkBuffer(false)`, the rest copied. Copy, `pos += size`, true.
#[hook(addr = 0x5D1270, conv = cdecl, name = "CGenericGameStorage::SaveDataToWorkBuffer-org", expect = "A0 FC 6E C1 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn save_data_to_work_buffer(data: GPtr<u8>, size: i32) -> u8 {
    if failed() {
        return 0;
    }
    if size <= 0 {
        return 1;
    }
    let (mut src, mut n) = (data, size as u32);
    let pos = WORK_BUFFER_POS.get();
    if pos.wrapping_add(n) > BUFFER_SIZE {
        let k = BUFFER_SIZE.wrapping_sub(pos);
        if call::save_data(src, k as i32) == 0 {
            return 0;
        }
        n = n.wrapping_sub(k);
        src = src.byte_add(k as isize);
        if call::save_work_buffer(0) == 0 {
            return 0;
        }
    }
    let pos = WORK_BUFFER_POS.get();
    copy(work_buffer().byte_add(pos as isize), src, n);
    WORK_BUFFER_POS.set(WORK_BUFFER_POS.get().wrapping_add(n));
    1
}

/// `CGenericGameStorage::LoadDataFromWorkBuffer(void*, int32)` (0x5D1300): false when failed; true for a size
/// <= 0. A block past the buffered data (`pos + size > ms_WorkBufferSize`) is split at `0xC800 - pos` (the
/// literal, not the buffered size): `LoadDataFromWorkBuffer(data, 0xC800 - pos)`, `LoadWorkBuffer()`, the
/// rest copied. Copy, `pos += size`, true.
#[hook(addr = 0x5D1300, conv = cdecl, name = "CGenericGameStorage::LoadDataFromWorkBuffer-org", expect = "A0 FC 6E C1 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn load_data_from_work_buffer(data: GPtr<u8>, size: i32) -> u8 {
    if failed() {
        return 0;
    }
    if size <= 0 {
        return 1;
    }
    let (mut dst, mut n) = (data, size as u32);
    let pos = WORK_BUFFER_POS.get();
    if pos.wrapping_add(n) > WORK_BUFFER_SIZE.get() {
        let k = BUFFER_SIZE.wrapping_sub(pos);
        if call::load_data(dst, k as i32) == 0 {
            return 0;
        }
        n = n.wrapping_sub(k);
        dst = dst.byte_add(k as isize);
        if call::load_work_buffer() == 0 {
            return 0;
        }
    }
    let pos = WORK_BUFFER_POS.get();
    copy(dst, work_buffer().byte_add(pos as isize), n);
    WORK_BUFFER_POS.set(WORK_BUFFER_POS.get().wrapping_add(n));
    1
}

/// `memcpy` as `rep movsd; rep movsb` does it (forward, dwords then bytes).
fn copy(dst: GPtr<u8>, src: GPtr<u8>, n: u32) {
    let mut i = 0isize;
    while i + 4 <= n as isize {
        dst.byte_add(i).cast::<u32>().write(src.byte_add(i).cast::<u32>().read());
        i += 4;
    }
    while i < n as isize {
        dst.byte_add(i).write(src.byte_add(i).read());
        i += 1;
    }
}

/// `CGenericGameStorage::CheckSlotDataValid(int32 slot)` (0x5D1380): `C_PcSave::GenerateGameFilename` into a
/// local; `CheckDataNotCorrupt(slot, name)`: `CStreaming::DeleteAllRwObjects()`, true; else error 7, false.
#[hook(addr = 0x5D1380, conv = cdecl, name = "CGenericGameStorage::CheckSlotDataValid", expect = "81 EC 04 01 00 00",
       route = "split", hazards = "heap-writes", recs = "save-load")]
pub fn check_slot_data_valid(slot: i32) -> u8 {
    let mut name = [0u8; 0x104];
    let n = GPtr::<u8>::from_raw(name.as_mut_ptr());
    call::generate_game_filename(PC_SAVE_HELPER.ptr().cast(), slot, n);
    if call::check_data_not_corrupt(slot, n) != 0 {
        call::streaming_delete_all_rw_objects();
        return 1;
    }
    set_error(7);
    0
}

/// The block tag write of `GenericSave` (0x5D1410..0x5D148C, an inlined `SaveDataToWorkBuffer` against the
/// literal 0xC800): false when the split write or the flush fails.
fn save_block_tag() -> bool {
    let (mut src, mut n) = (BLOCK_TAG.ptr(), 5u32);
    let pos = WORK_BUFFER_POS.get();
    if pos.wrapping_add(5) > BUFFER_SIZE {
        let k = BUFFER_SIZE.wrapping_sub(pos);
        if call::save_data(BLOCK_TAG.ptr().cast(), k as i32) == 0 {
            return false;
        }
        n = n.wrapping_sub(k);
        src = src.byte_add(k as isize);
        if call::save_work_buffer(0) == 0 {
            return false;
        }
    }
    let pos = WORK_BUFFER_POS.get();
    copy(work_buffer().byte_add(pos as isize), src, n);
    WORK_BUFFER_POS.set(WORK_BUFFER_POS.get().wrapping_add(n));
    true
}

/// The failure exits of `GenericSave` (0x5D1628 / 0x5D1660): buffer freed, `CFileMgr::CloseFile`, false.
fn generic_save_fail() -> u8 {
    free_work_buffer();
    call::close_file(file_handle());
    0
}

/// `CGenericGameStorage::GenericSave()` (0x5D13E0): `ms_bFailed = 0`; `OpenFileForWriting()` or false;
/// `ms_CheckSum = 0`. For each of the 28 blocks: failed -> fail; the tag ([`save_block_tag`]); block 0 is a
/// `CSimpleVariablesSaveStructure` local (0x138 bytes, `Construct`, `ms_bFailed = !SaveDataToWorkBuffer`),
/// the others call their subsystem's `Save` (7, 13, 14 nothing; `ThePaths.Save()`, the focused player's
/// `CPlayerInfo::Save()`); failed -> fail. Then the stream is padded to 0x317FC bytes with whatever the work
/// buffer still holds (whole-buffer flushes while `0x317FC - pos - filePos` would not fit), `SaveWorkBuffer(true)`
/// (failure: buffer freed, file closed, false), buffer freed, `CFileMgr::CloseFile`,
/// `strncpy(ms_SaveFileNameJustSaved, ms_SaveFileName, 0x103)`; a failed close returns false, else
/// `CPad::UpdatePads()` (thunk 0x541E50) and true.
///
/// The structure's bytes `Construct` leaves unwritten are the original's stack residue at entry ESP -0x138..0
/// (the footprint snapshot; see the module doc).
#[hook(addr = 0x5D13E0, conv = cdecl, name = "CGenericGameStorage::GenericSave", expect = "81 EC 38 01 00 00",
       route = "split", hazards = "heap-writes,uninit-locals", recs = "save-load",
       footprint = 0x1000, note = "writes the save file; block 0 carries stack residue (L2, ledger SAVE-1: the save bytes differ only in uninitialised-stack residue, state after load identical)")]
pub fn generic_save() -> u8 {
    FAILED.set(0);
    if call::open_file_for_writing() == 0 {
        return 0;
    }
    CHECKSUM.set(0);
    for block in 0..28u32 {
        if failed() || !save_block_tag() {
            return generic_save_fail();
        }
        match block {
            0 => {
                let mut vars = [0u8; 0x138];
                for (k, b) in vars.iter_mut().enumerate() {
                    *b = footprint_residue_u8(k as i32 - 0x138, GENERIC_SAVE_WINDOW);
                }
                let v = GPtr::<u8>::from_raw(vars.as_mut_ptr());
                call::simple_vars_construct(v);
                let ok = call::save_data(v, 0x138);
                FAILED.set(u8::from(ok == 0));
            }
            1 => {
                call::scripts_save();
            }
            2 => {
                call::pools_save();
            }
            3 => {
                call::garages_save();
            }
            4 => {
                call::game_logic_save();
            }
            5 => {
                call::path_find_save(g(crate::game::THE_PATHS as usize));
            }
            6 => {
                call::pickups_save();
            }
            8 => {
                call::restart_save();
            }
            9 => {
                call::radar_save();
            }
            10 => {
                call::zones_save();
            }
            11 => {
                call::gangs_save();
            }
            12 => {
                call::car_generators_save();
            }
            15 => {
                call::player_info_save(focused_player_info());
            }
            16 => {
                call::stats_save();
            }
            17 => {
                call::set_pieces_save();
            }
            18 => {
                call::streaming_save();
            }
            19 => {
                call::ped_type_save();
            }
            20 => {
                call::tag_manager_save();
            }
            21 => {
                call::ipl_store_save();
            }
            22 => {
                call::shopping_save();
            }
            23 => {
                call::gang_wars_save();
            }
            24 => {
                call::stunt_jumps_save();
            }
            25 => {
                call::entry_exits_save();
            }
            26 => {
                call::radio_tracks_save();
            }
            27 => {
                call::user_3d_markers_save();
            }
            _ => {}
        }
        if failed() {
            return generic_save_fail();
        }
    }
    // padding (0x5D15C2)
    let total = |pos: u32| pos.wrapping_add(FILE_POS.get());
    if total(WORK_BUFFER_POS.get()) < SIZE_OF_ONE_GAME {
        loop {
            let pos = WORK_BUFFER_POS.get();
            let rem = SIZE_OF_ONE_GAME.wrapping_sub(pos).wrapping_sub(FILE_POS.get());
            if pos.wrapping_add(rem) < BUFFER_SIZE {
                WORK_BUFFER_POS.set(pos.wrapping_add(rem));
                break;
            }
            WORK_BUFFER_POS.set(BUFFER_SIZE);
            if call::save_work_buffer(0) == 0 {
                return generic_save_fail();
            }
            if total(WORK_BUFFER_POS.get()) >= SIZE_OF_ONE_GAME {
                break;
            }
        }
    }
    if call::save_work_buffer(1) == 0 {
        return generic_save_fail();
    }
    free_work_buffer();
    let closed = call::close_file(file_handle()) == 0;
    call::strncpy(SAVE_FILE_NAME_JUST_SAVED.ptr().cast(), SAVE_FILE_NAME.ptr().cast(), 0x103);
    if !closed {
        return 0;
    }
    call::update_pads_thunk();
    1
}

/// `&CWorld::Players[CWorld::PlayerInFocus]`.
fn focused_player_info() -> GPtr<u8> {
    let i = u32::from(crate::shared_globals::PLAYER_IN_FOCUS.get());
    crate::pools::PLAYER0_PED.ptr().cast::<u8>().byte_add((i * 0x190) as isize).cast()
}

/// The block tag read of `GenericLoad` (0x5D1800..0x5D1889): an inlined `LoadDataFromWorkBuffer` of 5 bytes
/// into `tag` (split at `0xC800 - pos` when `pos + 5 > ms_WorkBufferSize`), then `strncmp(tag, "BLOCK", 5)`.
/// `None`: the read failed; `Some(true)`: the tag matches.
fn load_block_tag(tag: &mut [u8; 8]) -> Option<bool> {
    let t = GPtr::<u8>::from_raw(tag.as_mut_ptr());
    let (mut dst, mut n) = (t, 5u32);
    let pos = WORK_BUFFER_POS.get();
    if pos.wrapping_add(5) > WORK_BUFFER_SIZE.get() {
        let k = BUFFER_SIZE.wrapping_sub(pos);
        if call::load_data(t, k as i32) == 0 {
            return None;
        }
        n = n.wrapping_sub(k);
        dst = t.byte_add(k as isize);
        if call::load_work_buffer() == 0 {
            return None;
        }
    }
    let pos = WORK_BUFFER_POS.get();
    copy(dst, work_buffer().byte_add(pos as isize), n);
    WORK_BUFFER_POS.set(WORK_BUFFER_POS.get().wrapping_add(n));
    Some(call::strncmp(t, BLOCK_TAG.ptr().cast(), 5) == 0)
}

/// `CGenericGameStorage::GenericLoad(bool& outVariablesLoaded)` (0x5D17B0): `*out = 0` (never set again),
/// `ms_bFailed = 0`, `ms_CheckSum = 0`, `CCheat::ResetCheats()`; `OpenFileForReading(nullptr, 0)` or false;
/// `ms_bLoading = 1`. For each block: the tag ([`load_block_tag`]): unreadable -> buffer freed, file closed,
/// false (`ms_bLoading` stays set); not "BLOCK" -> `ReportError(block - 1, 2)` for a block > 0, the backup
/// `Extract`ed for block 1, buffer freed, file closed, `ms_bLoading = 0`, false. Block 0: a backup `Construct`ed,
/// the structure read (`ms_bFailed = !LoadDataFromWorkBuffer`; failure exits below), `Extract`ed, and
/// `GetCurrentVersionNumber()` called with its result ignored (1.0 checks no version). The others call their
/// subsystem's `Load` (`CPools::Load()` success also `CTheScripts::DoScriptSetupAfterPoolsHaveLoaded()`).
/// Failed -> `ReportError(block, 1)`, buffer freed, file closed, `ms_bLoading = 0`, false. After the loop
/// `ms_bLoading = 0`, buffer freed, `CFileMgr::CloseFile`: non-zero -> false; else
/// `DoGameSpecificStuffAfterSucessLoad()`, true.
#[hook(addr = 0x5D17B0, conv = cdecl, name = "CGenericGameStorage::GenericLoad", expect = "8B 44 24 04 81 EC 7C 02 00 00",
       route = "split", hazards = "heap-writes", recs = "save-load",
       note = "reads the save file; restarts the world from it")]
pub fn generic_load(out_variables_loaded: GPtr<u8>) -> u8 {
    out_variables_loaded.write(0);
    FAILED.set(0);
    CHECKSUM.set(0);
    call::cheat_reset_cheats();
    if call::open_file_for_reading(GPtr::NULL, 0) == 0 {
        return 0;
    }
    LOADING.set(1);
    let mut backup = [0u8; 0x138];
    let mut vars = [0u8; 0x138];
    let mut version = 0u32;
    let bk = GPtr::<u8>::from_raw(backup.as_mut_ptr());
    let vp = GPtr::<u8>::from_raw(vars.as_mut_ptr());
    let ver = GPtr::<u32>::from_raw(&mut version);
    for block in 0..28u32 {
        let mut tag = [0u8; 8];
        let ok = if failed() { None } else { load_block_tag(&mut tag) };
        match ok {
            None => {
                free_work_buffer();
                call::close_file(file_handle());
                return 0;
            }
            Some(false) => {
                if block as i32 > 0 {
                    call::report_error(block as i32 - 1, 2);
                }
                if block == 1 {
                    call::simple_vars_extract(bk, ver);
                }
                free_work_buffer();
                call::close_file(file_handle());
                LOADING.set(0);
                return 0;
            }
            Some(true) => {}
        }
        match block {
            0 => {
                call::simple_vars_construct(bk);
                let ok = call::load_data(vp, 0x138);
                FAILED.set(u8::from(ok == 0));
                if ok != 0 {
                    call::simple_vars_extract(vp, ver);
                    call::get_current_version_number();
                }
            }
            1 => {
                call::scripts_load();
            }
            2 => {
                if call::pools_load() != 0 {
                    call::scripts_setup_after_pools_have_loaded();
                }
            }
            3 => {
                call::garages_load();
            }
            4 => {
                call::game_logic_load();
            }
            5 => {
                call::path_find_load(g(crate::game::THE_PATHS as usize));
            }
            6 => {
                call::pickups_load();
            }
            8 => {
                call::restart_load();
            }
            9 => {
                call::radar_load();
            }
            10 => {
                call::zones_load();
            }
            11 => {
                call::gangs_load();
            }
            12 => {
                call::car_generators_load();
            }
            15 => {
                call::player_info_load(focused_player_info());
            }
            16 => {
                call::stats_load();
            }
            17 => {
                call::set_pieces_load();
            }
            18 => {
                call::streaming_load();
            }
            19 => {
                call::ped_type_load();
            }
            20 => {
                call::tag_manager_load();
            }
            21 => {
                call::ipl_store_load();
            }
            22 => {
                call::shopping_load();
            }
            23 => {
                call::gang_wars_load();
            }
            24 => {
                call::stunt_jumps_load();
            }
            25 => {
                call::entry_exits_load();
            }
            26 => {
                call::radio_tracks_load();
            }
            27 => {
                call::user_3d_markers_load();
            }
            _ => {}
        }
        if failed() {
            call::report_error(block as i32, 1);
            free_work_buffer();
            call::close_file(file_handle());
            LOADING.set(0);
            return 0;
        }
    }
    LOADING.set(0);
    free_work_buffer();
    if call::close_file(file_handle()) != 0 {
        return 0;
    }
    call::after_success_load();
    1
}

// ------------------------------------------------------------ CSimpleVariablesSaveStructure ----

use crate::field::{rd, wr};

crate::globals! {
    list GLOBALS;
    /// `s_PcSaveHelper` (`C_PcSave`: its error code)
    pub static PC_SAVE_HELPER @ 0xC17034: u32 = 0;
    /// `CGenericGameStorage::ms_SaveFileNameJustSaved`
    pub static SAVE_FILE_NAME_JUST_SAVED @ 0xC16030: [u8; 260] = [0; 260];
    /// `CGenericGameStorage::ms_SlotSaveDate` (eight 0x46-byte dates)
    pub static SLOT_SAVE_DATE @ 0xC16138: [u8; 8 * 0x46] = [0; 8 * 0x46];
    /// `CGenericGameStorage::ms_SlotFileName` (eight 0x104-byte names)
    pub static SLOT_FILE_NAME @ 0xC16368: [u8; 8 * 0x104] = [0; 8 * 0x104];
    /// The "..." a long save name ends with (5 bytes copied)
    pub static STR_ELLIPSIS @ 0x86BB14: [u8; 5] = *b"...'\0";
    /// The save name's text key in a mission pack
    pub static KEY_MPACKID @ 0x86BB1C: [u8; 8] = *b"MPACKID\0";
    /// The save name's text key before any mission is passed
    pub static KEY_ITBEG @ 0x8663B0: [u8; 6] = *b"ITBEG\0";
    /// "%s%i%s"
    pub static FMT_S_I_S @ 0x86BAD4: [u8; 7] = *b"%s%i%s\0";
    /// ".b"
    pub static STR_DOT_B @ 0x86BADC: [u8; 3] = *b".b\0";
    /// "%s%i"
    pub static FMT_S_I @ 0x86BAE0: [u8; 5] = *b"%s%i\0";
    /// "%s%s"
    pub static FMT_S_S @ 0x86BAE8: [u8; 5] = *b"%s%s\0";
    /// "Apr 28 2005"
    pub static STR_BUILD_DATE @ 0x86BAF0: [u8; 12] = *b"Apr 28 2005\0";
    /// "10:28:55"
    pub static STR_BUILD_TIME @ 0x86BAFC: [u8; 9] = *b"10:28:55\0";
    /// "%s%i.b"
    pub static FMT_S_I_DOT_B @ 0x86D2F4: [u8; 7] = *b"%s%i.b\0";
    /// `Camera::gbCineyCamMessageDisplayed`
    pub static CINEY_CAM_MESSAGE_DISPLAYED @ 0x8CC381: u8 = 2;
    /// `ms_BlockTagName` ("BLOCK", 5 bytes written / compared)
    pub static BLOCK_TAG @ 0x8D2BD8: u8 = 66;
    /// `ms_WorkBufferSize` (.data, image value 0xC800)
    pub static WORK_BUFFER_SIZE @ 0x8D2BE0: u32 = 51200;
    /// `Clock::bClockHasBeenStored`
    pub static CLOCK_HAS_BEEN_STORED @ 0xB70144: u8 = 0;
    /// `Game::currLevel`
    pub static CURR_LEVEL @ 0xB7290C: u32 = 0;
    /// `Game::bMissionPackGame`
    pub static MISSION_PACK_GAME @ 0xB72910: u8 = 0;
    /// `Game::gbLARiots`
    pub static LA_RIOTS @ 0xB72958: u8 = 0;
    /// `Game::gbLARiots_NoPoliceCars`
    pub static LA_RIOTS_NO_POLICE_CARS @ 0xB72959: u8 = 0;
    /// `Stats::LastMissionPassedName`
    pub static LAST_MISSION_PASSED_NAME @ 0xB78A00: [u8; 8] = [0; 8];
    /// `PlayerPed::bHasDisplayedPlayerQuitEnterCarHelpText`
    pub static HAS_DISPLAYED_PLAYER_QUIT_ENTER_CAR_HELP_TEXT @ 0xC0BC15: u8 = 0;
    /// `GenericGameStorage::ms_LoadFileNameWithPath`
    pub static LOAD_FILE_NAME_WITH_PATH @ 0xC15F60: [u8; 104] = [0; 104];
    /// `ms_LoadFileName` / `ms_LoadFileNameWithPath`
    pub static LOAD_FILE_NAME @ 0xC15FC8: [u8; 104] = [0; 104];
    /// `ms_CheckSum`
    pub static CHECKSUM @ 0xC16134: u32 = 0;
    /// `ms_SaveFileName` / `ms_SaveFileNameJustSaved`
    pub static SAVE_FILE_NAME @ 0xC16DB8: [u8; 256] = [0; 256];
    /// `CGenericGameStorage::ms_WorkBuffer` (u8*, `operator new(0xC801)`)
    pub static WORK_BUFFER @ 0xC16EE8: GPtr<u8> = GPtr::NULL;
    /// `ms_WorkBufferPos`
    pub static WORK_BUFFER_POS @ 0xC16EEC: u32 = 0;
    /// `ms_FileHandle`
    pub static FILE_HANDLE @ 0xC16EF0: GPtr<u8> = GPtr::NULL;
    /// `ms_FilePos`
    pub static FILE_POS @ 0xC16EF4: u32 = 0;
    /// `ms_FileSize`
    pub static FILE_SIZE @ 0xC16EF8: i32 = 0;
    /// `ms_bFailed`
    pub static FAILED @ 0xC16EFC: u8 = 0;
    /// `ms_bLoading`
    pub static LOADING @ 0xC16EFD: u8 = 0;
}

/// `CSimpleVariablesSaveStructure::Construct()` (0x5D1B80, thiscall): +4 the save name (`TheText.Get` of the
/// last mission's key 0xB78A00, or "MPACKID" in a mission pack, else "ITBEG"), cut at 0x16 characters with
/// "..." (the 5 ASCII bytes at 0x86BB14 through `AsciiToGxtChar`, the 4th made NUL) when longer, +0x1B = 0;
/// +0 the version; then the simple globals (+0x68..+0x136, in the bytes' order; +0x11E `GetLocalTime`
/// through the call site 0x5D1E54). The other bytes are not written.
#[hook(addr = 0x5D1B80, conv = thiscall, name = "CSimpleVariablesSaveStructure::Construct", expect = "A0 00 8A B7 00",
       this = "CSimpleVariablesSaveStructure",
       route = "split", hazards = "none", recs = "save-load")]
pub fn simple_vars_construct(this: GPtr<u8>) {
    let vars = SimpleVariablesSaveStructure::from(this);
    let key: GPtr<u8> = if LAST_MISSION_PASSED_NAME.ptr().cast::<u8>().read() != 0 {
        LAST_MISSION_PASSED_NAME.ptr().cast()
    } else if MISSION_PACK_GAME.get() != 0 {
        KEY_MPACKID.ptr().cast()
    } else {
        KEY_ITBEG.ptr().cast()
    };
    let name = call::text_get(crate::shared_globals::THE_TEXT.ptr().cast(), key);
    let mut ascii = [0u8; 8];
    ascii[..4].copy_from_slice(&STR_ELLIPSIS.ptr().cast::<u32>().read().to_le_bytes());
    ascii[4] = STR_ELLIPSIS.ptr().cast::<u8>().byte_add(4).read();
    let mut dots = [0u8; 8];
    let dp = GPtr::<u8>::from_raw(dots.as_mut_ptr());
    call::ascii_to_gxt_char(GPtr::from_raw(ascii.as_mut_ptr()), dp);
    dp.byte_add(3).write(0);
    let save_name = vars.save_name().ptr().cast::<u8>();
    call::text_copy(save_name, name);
    let len = call::gxt_char_strlen(save_name) as i32;
    save_name.byte_add(len as isize).write(0);
    if len > 0x16 {
        call::text_copy(save_name.byte_add(0x12), dp);
    }
    save_name.byte_add(0x17).write(0);
    vars.version_id().write(call::get_current_version_number());
    vars.mission_pack_game().write_raw(MISSION_PACK_GAME.get());
    vars.curr_level().write(CURR_LEVEL.get() as i32);
    let cam = Vector::from(crate::shared_globals::CAMERA_POSITION.ptr().cast::<u8>());
    vars.cam_posn().x().bits().write(cam.x().bits().read());
    vars.cam_posn().y().bits().write(cam.y().bits().read());
    vars.cam_posn().z().bits().write(cam.z().bits().read());
    vars.ms_per_minute().write(crate::shared_globals::MS_PER_MINUTE.get());
    vars.last_clock_tick().write(crate::shared_globals::LAST_TICK.get());
    vars.game_month().write(crate::shared_globals::MONTH.get());
    vars.game_days().write(crate::shared_globals::DAY.get());
    vars.game_hours().write(crate::light::CLOCK_HOURS.get());
    vars.game_minutes().write(crate::light::CLOCK_MINUTES.get());
    vars.game_day_of_week().write(crate::shared_globals::WEEKDAY.get());
    vars.stored_game_month().write(crate::shared_globals::STORED_CLOCK_MONTHS.get());
    vars.stored_game_month_day().write(crate::shared_globals::STORED_CLOCK_DAYS.get());
    vars.stored_game_hours().write(crate::shared_globals::STORED_CLOCK_HOURS.get());
    vars.stored_game_minutes().write(crate::shared_globals::STORED_CLOCK_MINUTES.get());
    vars.clock_has_been_stored().write_raw(CLOCK_HAS_BEEN_STORED.get());
    let pad = call::get_pad(0);
    vars.pad_mode().write(rd::<i16>(pad, 0x10A));
    vars.has_player_cheated().write(crate::shared_globals::HAS_PLAYER_CHEATED.get() != 0);
    vars.time_in_milliseconds().write(crate::timer::TIME_MS.get());
    vars.time_scale().bits().write(crate::timer::TIME_SCALE.ptr().cast::<u32>().read());
    vars.time_step().bits().write(crate::timer::TIME_STEP.ptr().cast::<u32>().read());
    vars.time_step_non_clipped().bits().write(crate::timer::TIME_STEP_NON_CLIPPED.ptr().cast::<u32>().read());
    vars.frame_counter().write(crate::timer::FRAME_COUNTER.get());
    vars.old_weather_type().write(crate::shared_globals::OLD_WEATHER_TYPE.get() as u16);
    vars.new_weather_type().write(crate::shared_globals::NEW_WEATHER_TYPE.get() as u16);
    vars.forced_weather_type().write(crate::shared_globals::FORCED_WEATHER_TYPE.get() as u16);
    vars.weather_interpolation_value().bits().write(crate::shared_globals::INTERPOLATION_VALUE.ptr().cast::<u32>().read());
    vars.weather_type_in_list().write(crate::shared_globals::WEATHER_TYPE_IN_LIST.get() as u32);
    vars.weather_rain().bits().write(crate::shared_globals::RAIN.ptr().cast::<u32>().read());
    vars.camera_car_zoom().write(g::<u32>(0xB6F0DC).read());
    vars.camera_ped_zoom().write(g::<u32>(0xB6F0F0).read());
    vars.ciney_cam_message_displayed().write_raw(CINEY_CAM_MESSAGE_DISPLAYED.get());
    vars.curr_area().write(crate::game::CURR_AREA.get());
    vars.invert_look4_pad().write(crate::shared_globals::INVERT_LOOK_4_PAD.get() != 0);
    vars.extra_colour().write(crate::shared_globals::EXTRA_COLOUR.get());
    vars.extra_colour_on().write(crate::shared_globals::EXTRA_COLOUR_ON.get() != 0);
    vars.extra_colour_inter().bits().write(crate::shared_globals::EXTRA_COLOUR_INTER.get());
    vars.extra_colour_weather_type().write(crate::shared_globals::EXTRA_COLOUR_WEATHER_TYPE.get());
    vars.water_configuration().write(crate::shared_globals::WATER_CONFIGURATION.get());
    vars.la_riots().write_raw(LA_RIOTS.get());
    vars.la_riots_no_police_car().write_raw(LA_RIOTS_NO_POLICE_CARS.get());
    vars.maximum_wanted_level().write(crate::shared_globals::MAXIMUM_WANTED_LEVEL.get());
    vars.max_chaos().write(crate::shared_globals::MAXIMUM_CHAOS_LEVEL.get() as u32);
    vars.german_game().write_raw(crate::shared_globals::GERMAN_GAME.get());
    vars.french_game().write_raw(crate::shared_globals::FRENCH_GAME.get());
    vars.nasty_game().write_raw(crate::shared_globals::NASTY_GAME.get());
    call::get_local_time(vars.system_time().ptr().cast());
    vars.target_blip_index().write(g::<i32>(0xBA6774).read());
    vars.has_displayed_player_quit_enter_car_help_text().write_raw(HAS_DISPLAYED_PLAYER_QUIT_ENTER_CAR_HELP_TEXT.get());
    vars.all_taxis_nitro().write(cheat_active(CHEAT_ALL_TAXIS_NITRO).read() != 0);
    vars.prostitutes_pay_you().write(cheat_active(CHEAT_PROSTITUTES_PAY_YOU).read() != 0);
}

/// `CCheat::m_aCheatsActive[cheat]`.
fn cheat_active(cheat: usize) -> crate::view::Field<u8> {
    crate::shared_globals::CHEATS_ACTIVE.place::<Array<crate::view::Field<u8>, NUM_CHEATS>>().at(cheat)
}

/// Runs a cheat restored from a save: its function when it has one, else its flag toggled.
fn restore_cheat(cheat: usize, run: fn()) {
    if crate::shared_globals::CHEAT_FUNCTIONS.place::<Array<crate::view::Field<u32>, NUM_CHEATS>>().at(cheat).read() != 0 {
        run();
    } else {
        let flag = cheat_active(cheat);
        let v = flag.read();
        flag.write(u8::from(v == 0));
    }
}

/// `CSimpleVariablesSaveStructure::Extract(uint32& version)` (0x5D1EA0, thiscall, `ret 4`): the inverse of
/// `Construct` in the bytes' order: the camera position through `CMatrix::SetTranslate(0xB6F99C, x, y, z)`,
/// the extra-colour flag widened to a dword, the game clock also forced to 1 together with the last clock tick
/// when above 0xF6C36300 (unsigned); the all-taxis-nitro and prostitutes-pay-you entries run their cheat
/// functions (their flags toggled when the entry is null).
#[hook(addr = 0x5D1EA0, conv = thiscall, name = "CSimpleVariablesSaveStructure::Extract", expect = "56 8B F1 8B 06",
       this = "CSimpleVariablesSaveStructure",
       route = "split", hazards = "none", recs = "save-load")]
pub fn simple_vars_extract(this: GPtr<u8>, version: GPtr<u32>) {
    let vars = SimpleVariablesSaveStructure::from(this);
    version.write(vars.version_id().read());
    MISSION_PACK_GAME.set(vars.mission_pack_game().read_raw());
    CURR_LEVEL.set(vars.curr_level().read() as u32);
    let cam = vars.cam_posn();
    call::matrix_set_translate(g(0xB6F99C), cam.x().read(), cam.y().read(), cam.z().read());
    crate::shared_globals::MS_PER_MINUTE.set(vars.ms_per_minute().read());
    crate::shared_globals::LAST_TICK.set(vars.last_clock_tick().read());
    crate::shared_globals::MONTH.set(vars.game_month().read());
    crate::shared_globals::DAY.set(vars.game_days().read());
    crate::light::CLOCK_HOURS.set(vars.game_hours().read());
    crate::light::CLOCK_MINUTES.set(vars.game_minutes().read());
    crate::shared_globals::WEEKDAY.set(vars.game_day_of_week().read());
    crate::shared_globals::STORED_CLOCK_MONTHS.set(vars.stored_game_month().read());
    crate::shared_globals::STORED_CLOCK_DAYS.set(vars.stored_game_month_day().read());
    crate::shared_globals::STORED_CLOCK_HOURS.set(vars.stored_game_hours().read());
    crate::shared_globals::STORED_CLOCK_MINUTES.set(vars.stored_game_minutes().read());
    CLOCK_HAS_BEEN_STORED.set(u8::from(vars.clock_has_been_stored().read_raw() != 0));
    let pad = call::get_pad(0);
    wr::<i16>(pad, 0x10A, vars.pad_mode().read());
    crate::shared_globals::HAS_PLAYER_CHEATED.set(vars.has_player_cheated().read_raw());
    let time = vars.time_in_milliseconds();
    crate::timer::TIME_MS.set(time.read());
    if time.read() > 0xF6C3_6300 {
        crate::shared_globals::LAST_TICK.set(1);
        crate::timer::TIME_MS.set(1);
    }
    crate::timer::TIME_SCALE.ptr().cast::<u32>().write(vars.time_scale().bits().read());
    crate::timer::TIME_STEP.ptr().cast::<u32>().write(vars.time_step().bits().read());
    crate::timer::TIME_STEP_NON_CLIPPED.ptr().cast::<u32>().write(vars.time_step_non_clipped().bits().read());
    crate::timer::FRAME_COUNTER.set(vars.frame_counter().read());
    crate::shared_globals::OLD_WEATHER_TYPE.set(vars.old_weather_type().read() as i16);
    crate::shared_globals::NEW_WEATHER_TYPE.set(vars.new_weather_type().read() as i16);
    crate::shared_globals::FORCED_WEATHER_TYPE.set(vars.forced_weather_type().read() as i16);
    crate::shared_globals::INTERPOLATION_VALUE.ptr().cast::<u32>().write(vars.weather_interpolation_value().bits().read());
    crate::shared_globals::WEATHER_TYPE_IN_LIST.set(vars.weather_type_in_list().read() as i32);
    crate::shared_globals::RAIN.ptr().cast::<u32>().write(vars.weather_rain().bits().read());
    g::<u32>(0xB6F0DC).write(vars.camera_car_zoom().read());
    g::<u32>(0xB6F0F0).write(vars.camera_ped_zoom().read());
    CINEY_CAM_MESSAGE_DISPLAYED.set(vars.ciney_cam_message_displayed().read_raw());
    crate::game::CURR_AREA.set(vars.curr_area().read());
    crate::shared_globals::INVERT_LOOK_4_PAD.set(vars.invert_look4_pad().read_raw());
    crate::shared_globals::EXTRA_COLOUR.set(vars.extra_colour().read());
    crate::shared_globals::EXTRA_COLOUR_ON.set(u32::from(vars.extra_colour_on().read_raw()));
    crate::shared_globals::EXTRA_COLOUR_INTER.set(vars.extra_colour_inter().bits().read());
    crate::shared_globals::EXTRA_COLOUR_WEATHER_TYPE.set(vars.extra_colour_weather_type().read());
    crate::shared_globals::WATER_CONFIGURATION.set(vars.water_configuration().read());
    LA_RIOTS.set(vars.la_riots().read_raw());
    LA_RIOTS_NO_POLICE_CARS.set(vars.la_riots_no_police_car().read_raw());
    crate::shared_globals::MAXIMUM_WANTED_LEVEL.set(vars.maximum_wanted_level().read());
    crate::shared_globals::MAXIMUM_CHAOS_LEVEL.set(vars.max_chaos().read() as i32);
    crate::shared_globals::GERMAN_GAME.set(vars.german_game().read_raw());
    crate::shared_globals::FRENCH_GAME.set(vars.french_game().read_raw());
    crate::shared_globals::NASTY_GAME.set(vars.nasty_game().read_raw());
    g::<i32>(0xBA6774).write(vars.target_blip_index().read());
    HAS_DISPLAYED_PLAYER_QUIT_ENTER_CAR_HELP_TEXT.set(vars.has_displayed_player_quit_enter_car_help_text().read_raw());
    if vars.all_taxis_nitro().read_raw() != 0 {
        restore_cheat(CHEAT_ALL_TAXIS_NITRO, call::cheat_fn_8a5cc4);
    }
    if vars.prostitutes_pay_you().read_raw() != 0 {
        restore_cheat(CHEAT_PROSTITUTES_PAY_YOU, call::cheat_fn_8a5cc0);
    }
}

// -------------------------------------------------------------- around the save / load ----------

/// `GetSavedGameDateAndTime(int32 slot)` (0x618D00): `ms_SlotSaveDate + 0x46 * slot`.
#[hook(addr = 0x618D00, conv = cdecl, name = "CGenericGameStorage::GetSavedGameDateAndTime", expect = "8B 44 24 04 6B C0 46",
       route = "L1-pure", hazards = "none")]
pub fn get_saved_game_date_and_time(slot: i32) -> u32 {
    (SLOT_SAVE_DATE.ptr().addr() as u32).wrapping_add((slot as u32).wrapping_mul(0x46))
}

/// `CGenericGameStorage::InitRadioStationPositionList()` (0x618E70): empty (`ret`). Not hookable (a lone
/// `ret`).
#[native(addr = 0x618E70, conv = cdecl, name = "CGenericGameStorage::InitRadioStationPositionList")]
pub fn init_radio_station_position_list() {}

/// `CGenericGameStorage::RestoreForStartLoad()` (0x619000): `xor al, al; ret` (3 bytes before the next
/// function's padding). Not hookable; phase B entry.
#[native(addr = 0x619000, conv = cdecl, name = "CGenericGameStorage::RestoreForStartLoad")]
pub fn restore_for_start_load() -> u8 {
    0
}

/// `TheCamera.GetPosition()` as the bytes inline it: the matrix's +0x30 when `m_matrix` is set, else the
/// placement position (0xB6F02C).
fn camera_position() -> GPtr<u8> {
    let m = crate::shared_globals::CAM_ENTITY.ptr().cast::<u32>().read();
    if m != 0 { g((m + 0x30) as usize) } else { crate::shared_globals::CAM_VECTOR.ptr().cast() }
}

/// `CGenericGameStorage::DoGameSpecificStuffAfterSucessLoad()` (0x618E90): `TheText.Load(false)`,
/// `CCollision::SortOutCollisionAfterLoad()`, `LoadSceneCollision` / `LoadScene` of the camera position
/// (re-read for each), `LoadAllRequestedModels(false)`, `CGame::TidyUpMemory(true, false)`,
/// `JustLoadedDontFadeInYet = StillToFadeOut = 1`, `TheCamera.Fade(0, 0)`, `CTheScripts::Process()`,
/// `CTagManager::UpdateNumTagged()`, `CClothes::RebuildPlayer(Players[0].m_pPed, false)`,
/// `CPopCycle::Update()`, `CStreaming::RemoveInappropriatePedModels()`,
/// `CGangWars::ClearSpecificZonesToTriggerGangWar()`, then `bTrainingMission = 0` and
/// `CTheZones::FillZonesWithGangColours(bGangWarsActive)` (read before the store).
#[hook(addr = 0x618E90, conv = cdecl, name = "CGenericGameStorage::DoGameSpecificStuffAfterSucessLoad", expect = "6A 00 B9 40 B3 C1 00",
       route = "L3-only", hazards = "heap-writes", recs = "save-load",
       note = "calls the scripts, streaming and the scene load: one call per load, verified by the trace")]
pub fn do_game_specific_stuff_after_success_load() {
    call::text_load(crate::shared_globals::THE_TEXT.ptr().cast(), 0);
    call::collision_sort_out_collision_after_load();
    call::streaming_load_scene_collision(camera_position());
    call::streaming_load_scene(GPtr::<u8>::cast::<u32>(camera_position()));
    call::streaming_load_all_requested_models(0);
    call::game_tidy_up_memory(1, 0);
    crate::game::JUST_LOADED_DONT_FADE_IN_YET.ptr().cast::<u8>().write(1);
    crate::game::STILL_TO_FADE_OUT.ptr().cast::<u8>().write(1);
    call::camera_fade(g(crate::game::THE_CAMERA as usize), 0.0, 0);
    call::scripts_process();
    call::tag_manager_update_num_tagged();
    call::clothes_rebuild_player(crate::pools::PLAYER0_PED.get(), 0);
    call::pop_cycle_update();
    call::streaming_remove_inappropriate_ped_models();
    call::gang_wars_clear_specific_zones_to_trigger_gang_war();
    let active = u32::from(crate::shared_globals::GANG_WARS_ACTIVE.get());
    crate::shared_globals::TRAINING_MISSION.set(0);
    call::zones_fill_zones_with_gang_colours(active as u8);
}

/// `CGenericGameStorage::DoGameSpecificStuffBeforeSave()` (0x618F50): `CRopes::Shutdown()`,
/// `CPickups::RemovePickupObjects()`, `Players[0].m_pPed->m_fHealth = min(Players[0] max health byte (+0x14F),
/// 200)` (`fild`), `CGangWars::EndGangWar(false)`, `CStats::IncrementStat(0x88, 1.0)`,
/// `CGameLogic::PassTime(360)`, the focused player's +0x144 word = 0, `ResetSprintEnergy` and
/// `SetWantedLevel(0)` on `FindPlayerPed(-1)` (fetched for each), `CGame::TidyUpMemory(true, false)`.
#[hook(addr = 0x618F50, conv = cdecl, name = "CGenericGameStorage::DoGameSpecificStuffBeforeSave", expect = "51 E8 BA DB F3 FF",
       route = "L3-only", hazards = "heap-writes", recs = "save-load",
       note = "one call per save, verified by the trace and the save bytes")]
pub fn do_game_specific_stuff_before_save() {
    call::ropes_shutdown();
    call::pickups_remove_pickup_objects();
    let h = crate::pools::PLAYER0_PED.ptr().cast::<u8>().byte_add(0x14F).read().min(200);
    let ped = crate::pools::PLAYER0_PED.get();
    wr::<f32>(ped, 0x540, h as f32);
    call::gang_wars_end_gang_war(0);
    call::stats_increment_stat(0x88, 1.0);
    call::game_logic_pass_time(360);
    let i = u32::from(crate::shared_globals::PLAYER_IN_FOCUS.get());
    g::<u16>((0xB7CEDCu32 + i * 0x190) as usize).write(0);
    call::player_ped_reset_sprint_energy(call::find_player_ped(-1));
    call::player_ped_set_wanted_level(call::find_player_ped(-1), 0);
    call::game_tidy_up_memory(1, 0);
}

// ------------------------------------------------------------------------------ C_PcSave ---------

/// `C_PcSave::SaveSlot(int32 slot)` (0x619060, thiscall, `ret 4`): `MakeValidSaveName((int8)slot)`, error =
/// 0, `InitUserDirectories()`, `DoGameSpecificStuffBeforeSave()`, `GenericSave()`; EAX = 0 on success, else 2.
#[hook(addr = 0x619060, conv = thiscall, name = "C_PcSave::SaveSlot", expect = "0F BE 44 24 04 50",
       route = "L3-only", hazards = "heap-writes", recs = "save-load",
       note = "one call per save; the save bytes and the trace check it (L2, ledger SAVE-1: the save bytes differ only in uninitialised-stack residue, state after load identical)")]
pub fn save_slot(_this: GPtr<u8>, slot: i32) -> u32 {
    call::make_valid_save_name(i32::from(slot as i8));
    set_error(0);
    call::init_user_directories();
    call::before_save();
    if call::generic_save() != 0 { 0 } else { 2 }
}

/// `C_PcSave::GenerateGameFilename(int32 slot, char* out)` (0x6190A0, thiscall, `ret 8`): `sprintf(out,
/// "%s%i%s", DefaultPCSaveFileName, slot + 1, ".b")`.
#[hook(addr = 0x6190A0, conv = thiscall, name = "C_PcSave::GenerateGameFilename", expect = "8B 44 24 04 8B 4C 24 08",
       route = "split", hazards = "none", recs = "save-load")]
pub fn generate_game_filename(_this: GPtr<u8>, slot: i32, out: GPtr<u8>) {
    call::sprintf_sis(out, FMT_S_I_S.ptr().cast(), crate::psinit::DEFAULT_PC_SAVE_FILE_NAME.ptr().cast(), slot.wrapping_add(1), STR_DOT_B.ptr().cast());
}

/// `C_PcSave::DeleteSlot(int32 slot)` (0x6190D0, thiscall, `ret 4`): error = 0, `sprintf(path, "%s%i.b",
/// DefaultPCSaveFileName, (int8)slot + 1)`, `DeleteFileA(path)`; then the file is probed with `OpenFile(path,
/// "rb")`: still there -> closed, false; gone -> true.
#[hook(addr = 0x6190D0, conv = thiscall, name = "C_PcSave::DeleteSlot", expect = "0F BE 44 24 04 81 EC 04 01 00 00",
       route = "split", hazards = "none",
       note = "deletes a save file; no corpus recording deletes one")]
pub fn delete_slot(_this: GPtr<u8>, slot: i32) -> u8 {
    let mut path = [0u8; 0x104];
    let p = GPtr::<u8>::from_raw(path.as_mut_ptr());
    set_error(0);
    call::sprintf_si(p, FMT_S_I_DOT_B.ptr().cast(), crate::psinit::DEFAULT_PC_SAVE_FILE_NAME.ptr().cast(), i32::from(slot as i8).wrapping_add(1));
    call::delete_file_a(p);
    let f = call::open_file(p, crate::game::STR_RB.ptr().cast());
    if !f.is_null() {
        call::close_file(f);
        return 0;
    }
    1
}

// ------------------------------------------------------------------------------- helpers ---------

/// `TextCopy(GxtChar* dst, const GxtChar* src)` (0x69F910): copies up to and including the NUL (an empty
/// source writes the NUL only).
#[hook(addr = 0x69F910, conv = cdecl, name = "TextCopy", expect = "8B 4C 24 08 8A 01",
       route = "split", hazards = "none", recs = "save-load")]
pub fn text_copy(dst: GPtr<u8>, src: GPtr<u8>) {
    let mut i = 0isize;
    loop {
        let c = src.byte_add(i).read();
        dst.byte_add(i).write(c);
        if c == 0 {
            break;
        }
        i += 1;
    }
}

/// 0x541E50: `jmp CPad::UpdatePads` (0x541DD0), the thunk `GenericSave` calls after a successful save. Not
/// hookable in phase A (a `jmp` outside `.HOODLUM` is no inline entry sa-hook can relocate as a stub): phase B
/// entry; in phase A the thunk runs `CPad::UpdatePads`' own hook.
#[native(addr = 0x541E50, conv = cdecl, name = "thunk_FUN_00541dd0")]
pub fn update_pads_thunk() {
    call::update_pads();
}

/// `CTheScripts::DoScriptSetupAfterPoolsHaveLoaded()` (0x5D3390): every LOD link pair (10 x 8 at 0xA44800)
/// with neither side -1 is reconnected (`CTheScripts::ScriptConnectLodsFunction(a, b)`). Not hookable in
/// phase A (its loop branches back to 0x5D3393, inside the patched entry): phase B entry.
#[native(addr = 0x5D3390, conv = cdecl, name = "CTheScripts::DoScriptSetupAfterPoolsHaveLoaded")]
pub fn do_script_setup_after_pools_have_loaded() {
    for k in 0..10usize {
        let a = g::<i32>(0xA44800 + 8 * k).read();
        if a == -1 {
            continue;
        }
        let b = g::<i32>(0xA44804 + 8 * k).read();
        if b == -1 {
            continue;
        }
        call::script_connect_lods_function(a as u32, b as u32);
    }
}

pub const HOOKS: &[crate::abi::HookReg] = &[
    HOOK_REPORT_ERROR,
    HOOK_OPEN_FILE_FOR_READING,
    HOOK_OPEN_FILE_FOR_WRITING,
    HOOK_CLOSE_FILE,
    HOOK_MAKE_VALID_SAVE_NAME,
    HOOK_GET_NAME_OF_SAVED_GAME,
    HOOK_GET_CURRENT_VERSION_NUMBER,
    HOOK_SAVE_WORK_BUFFER,
    HOOK_LOAD_WORK_BUFFER,
    HOOK_CHECK_DATA_NOT_CORRUPT,
    HOOK_SAVE_DATA_TO_WORK_BUFFER,
    HOOK_LOAD_DATA_FROM_WORK_BUFFER,
    HOOK_CHECK_SLOT_DATA_VALID,
    HOOK_GENERIC_SAVE,
    HOOK_GENERIC_LOAD,
    HOOK_SIMPLE_VARS_CONSTRUCT,
    HOOK_SIMPLE_VARS_EXTRACT,
    HOOK_GET_SAVED_GAME_DATE_AND_TIME,
    HOOK_DO_GAME_SPECIFIC_STUFF_AFTER_SUCCESS_LOAD,
    HOOK_DO_GAME_SPECIFIC_STUFF_BEFORE_SAVE,
    HOOK_SAVE_SLOT,
    HOOK_GENERATE_GAME_FILENAME,
    HOOK_DELETE_SLOT,
    HOOK_TEXT_COPY,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_tables() {
        assert_eq!(get_name_of_saved_game(0), 0xC16368);
        assert_eq!(get_name_of_saved_game(7), 0xC16368 + 7 * 0x104);
        assert_eq!(get_saved_game_date_and_time(3), 0xC16138 + 3 * 0x46);
        assert_eq!(restore_for_start_load(), 0);
    }
}
