//! `CWorld` leaves that do not touch `CPhysical`: the sector and list accessors, the scan-code reset and the
//! line-test options. The `FindPlayer*` family reads `CPlayerInfo` and lives in sa-ped (`players`).

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::Field;

use super::common::{g, rd, wr};
use crate::views::{Ped, PedFlags};

sa_core::globals! {
    list GLOBALS;
    /// `CWorld::fWeaponSpreadRate`
    pub static WEAPON_SPREAD_RATE @ 0xB7CD64: f32 = 0.0;
    /// `CWorld::pIgnoreEntity`
    pub static IGNORE_ENTITY @ 0xB7CD68: GPtr<u8> = GPtr::NULL;
    /// `CWorld::bIncludeBikers`
    pub static INCLUDE_BIKERS @ 0xB7CD6F: u8 = 0;
    /// `CWorld::bIncludeCarTyres`
    pub static INCLUDE_CAR_TYRES @ 0xB7CD70: u8 = 0;
    /// `CWorld::bIncludeDeadPeds`
    pub static INCLUDE_DEAD_PEDS @ 0xB7CD71: u8 = 0;
    /// `CWorld::PlayerInFocus`
    pub static PLAYER_IN_FOCUS @ 0xB7CD74: u8 = 0;
    /// `CWorld::ms_nCurrentScanCode`
    pub static CURRENT_SCAN_CODE @ 0xB7CD78: u16 = 0;
    /// `CWorld::Players` (`CPlayerInfo[2]`: sa-ped's `players()` is the typed view)
    pub static PLAYER_SLOTS @ 0xB7CD98: [u8; 2 * 0x190] = [0; 2 * 0x190];
}

/// The address and slot size of `CWorld::Players` as numbers, for code that indexes the slots by hand.
pub const PLAYERS: usize = 0xB7CD98;
pub const PLAYER_INFO_SIZE: usize = 0x190;
/// `CWorld::ms_aSectors` (`CSector[120][120]`, 8 bytes: buildings, dummies lists)
pub const SECTORS: usize = 0xB7D0B8;
/// `CWorld::ms_aRepeatSectors` (`CRepeatSector[16][16]`, 12 bytes: vehicles, peds, objects lists)
pub const REPEAT_SECTORS: usize = 0xB992B8;
/// `CWorld::ms_aLodPtrLists` (`CPtrListSingleLink[30][30]`)
pub const LOD_PTR_LISTS: usize = 0xB99EB8;

/// `CWorld::Players[i]`'s ped and money, for the ports below sa-ped (whose `PlayerInfo` is the view of the
/// whole slot).
pub fn player_ped(i: usize) -> Field<Option<Ped>> {
    Field::at(PLAYER_SLOTS.ptr().cast::<u8>().byte_add((i * PLAYER_INFO_SIZE) as isize))
}

pub fn player_money(i: usize) -> Field<i32> {
    Field::at(PLAYER_SLOTS.ptr().cast::<u8>().byte_add((i * PLAYER_INFO_SIZE) as isize + 0xB8))
}

/// `&CWorld::Players[i]`, the `this` of the `CPlayerInfo` methods.
pub fn player_info(i: usize) -> GPtr<u8> {
    PLAYER_SLOTS.ptr().cast::<u8>().byte_add((i * PLAYER_INFO_SIZE) as isize)
}

pub fn in_vehicle(ped: impl Into<Ped>) -> bool {
    ped.into().ped_flags().read().contains(PedFlags::IN_VEHICLE)
}

/// `CWorld::GetCurrentScanCode` (0x407250).
#[hook(addr = 0x407250, conv = cdecl, name = "CWorld::GetCurrentScanCode", expect = "66 A1 78 CD B7 00")]
pub fn get_current_scan_code() -> u16 {
    CURRENT_SCAN_CODE.get()
}

/// `CWorld::GetSector(int32 x, int32 y)` (stub 0x407260 → 0x1566820): both clamped to 0..119 (negative
/// → 0, `>= 0x77` → 0x77).
#[hook(addr = 0x407260, conv = cdecl, name = "CWorld::GetSector", expect = "E9 BB F5 15 01")]
pub fn get_sector(x: i32, y: i32) -> GPtr<u8> {
    let c = |v: i32| {
        let v = if v <= 0 { 0 } else { v };
        if v >= 0x77 { 0x77 } else { v }
    };
    g::<u8>(SECTORS.wrapping_add(((c(y) * 0x78 + c(x)) * 8) as usize))
}

/// `CWorld::GetRepeatSector(int32 x, int32 y)` (stub 0x4072A0 → 0x156C6B0): `(y & 15) * 16 + (x & 15)`.
#[hook(addr = 0x4072A0, conv = cdecl, name = "CWorld::GetRepeatSector", expect = "E9 0B 54 16 01")]
pub fn get_repeat_sector(x: i32, y: i32) -> GPtr<u8> {
    g::<u8>(REPEAT_SECTORS.wrapping_add((((y & 0xF) * 16 + (x & 0xF)) * 12) as usize))
}

/// `CWorld::GetLodPtrList(int32 x, int32 y)` (0x4072C0): `y * 30 + x`, unchecked.
#[hook(addr = 0x4072C0, conv = cdecl, name = "CWorld::GetLodPtrList", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn get_lod_ptr_list(x: i32, y: i32) -> GPtr<u8> {
    g::<u8>(LOD_PTR_LISTS.wrapping_add((y.wrapping_mul(0x1E).wrapping_add(x) as u32).wrapping_mul(4) as usize))
}

/// `CWorld::ResetLineTestOptions` (0x5631C0).
#[hook(addr = 0x5631C0, conv = cdecl, name = "CWorld::ResetLineTestOptions", expect = "33 C0 A2 71 CD B7 00")]
pub fn reset_line_test_options() {
    INCLUDE_DEAD_PEDS.set(0);
    INCLUDE_CAR_TYRES.set(0);
    INCLUDE_BIKERS.set(0);
    IGNORE_ENTITY.set(GPtr::NULL);
    WEAPON_SPREAD_RATE.set(f32::from_bits(0));
}

/// Clears the scan code (+0x2C) of every entity in a `CPtrList` (node: +0 item, +4 next).
fn clear_list(list: GPtr<u8>) {
    let mut n = rd::<GPtr<u8>>(list, 0);
    while !n.is_null() {
        wr::<u16>(rd::<GPtr<u8>>(n, 0), 0x2C, 0);
        n = rd::<GPtr<u8>>(n, 4);
    }
}

/// `CWorld::ClearScanCodes` (stub 0x563470 → 0x408258): every sector's two lists, then every repeat
/// sector's three lists.
// Not hooked: the protection code at 0x4013A2 reads the entry dword 0x563470 as data (`add eax, [0x563470]`).
// Ported, unhookable.
pub fn clear_scan_codes() {
    let mut s = SECTORS;
    while s < REPEAT_SECTORS {
        clear_list(g(s));
        clear_list(g(s + 4));
        s += 8;
    }
    let mut r = REPEAT_SECTORS;
    while r < LOD_PTR_LISTS {
        clear_list(g(r));
        clear_list(g(r + 4));
        clear_list(g(r + 8));
        r += 12;
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_GET_CURRENT_SCAN_CODE,
    HOOK_GET_SECTOR,
    HOOK_GET_REPEAT_SECTOR,
    HOOK_GET_LOD_PTR_LIST,
    HOOK_RESET_LINE_TEST_OPTIONS,
];
