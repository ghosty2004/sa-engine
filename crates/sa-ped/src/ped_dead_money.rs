//! `CPed::CreateDeadPedMoney` (INTRO-2: the peds the intro's drive-by kills drop their money). Ported from the 1.0
//! US bytes (stub 0x4590F0 → `.HOODLUM` 0x1564140); gta-reversed `Ped.cpp` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use sa_world::bindings::create_some_money as pickups_create_some_money;
orig! {
    /// `CLocalisation::StealFromDeadPed()` (0x56D2B0)
    fn localisation_steal_from_dead_ped() -> u8 = cdecl 0x56D2B0 => unported;
}

use sa_core::field::rd;
use sa_world::views::PedFlags2;
use sa_world::views::PedFlags;
use sa_world::views::Ped;

/// `CPed::CreateDeadPedMoney()` (stub 0x4590F0 → 0x1564140, thiscall).
///
/// Nothing unless `CLocalisation::StealFromDeadPed()`; nothing for ped types (+0x598) 6, 0x12, 0x13, for mission
/// peds (+0x484 == 2) without flag 0x20000 of +0x470, in a vehicle (+0x46C bit 8), or with less than 10 money (u16
/// +0x756). Else `CPickups::CreateSomeMoney(position, money)` and money 0. The call is return-address obfuscated:
/// target `~[0x15604E4] ^ [0x64E4B7]` = 0x458970 (decoded from the image), returning to 0x15641E6.
#[hook(addr = 0x4590F0, conv = thiscall, name = "CPed::CreateDeadPedMoney", expect = "E9 4B B0 10 01",
       route = "L2", hazards = "heap-writes", recs = "intro",
       note = "CreateSomeMoney reached through a decoded return-address-obfuscated call (0x458970)")]
pub fn ped_create_dead_ped_money(ped: GPtr<u8>) {
    let ped_view = Ped::from(ped);
    if localisation_steal_from_dead_ped() == 0 {
        return;
    }
    if matches!(ped_view.ped_type().read() as u32, 6 | 0x12 | 0x13) {
        return;
    }
    if ped_view.created_by().read() == 2 && !ped_view.ped_flags2().read().contains(PedFlags2::MONEY_HAS_BEEN_GIVEN_BY_SCRIPT) {
        return;
    }
    if ped_view.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
        return;
    }
    let money = ped_view.money_count().read() as u16;
    if money < 10 {
        return;
    }
    let m = GPtr::<u8>::from(ped_view.matrix().read());
    let p = if m.is_null() { ped.byte_add(4) } else { m.byte_add(0x30) };
    pickups_create_some_money(f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)), u32::from(money));
    ped.byte_add(0x756).cast::<u16>().write(0);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PED_CREATE_DEAD_PED_MONEY];
