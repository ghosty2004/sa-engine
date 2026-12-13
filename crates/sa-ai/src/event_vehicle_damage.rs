//! `CEventVehicleDamage` (vtable 0x85B588; batch `attr-4`): the destructor, `AffectsPed`, `IsCriminalEvent` and
//! `ReportCriminalEvent`. Layout: +0x14 the vehicle, +0x18 the attacker (registered references), +0x1C the weapon type.
//! Ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::ped_type_police_dont_care as police_dont_care;
use crate::bindings::vehicle_is_passenger;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::ped_is_alive;
use sa_stream::bindings::find_player_wanted;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::wanted_register_crime;
use crate::views::EventVehicleDamage;
use sa_core::view::View;
use sa_world::views::Ped;
use sa_core::views::Entity;
orig! {
    /// `CEvent::IsCriminalEvent()` (vtable slot 0x1C)
    fn is_criminal_event_v(e: GPtr<u8>) -> u8 = thiscall vslot 0x1C => unported;
}

/// `CEventVehicleDamage::~CEventVehicleDamage()` (0x4B1990, thiscall, SEH frame): vtable 0x85B588,
/// `CleanUpOldReference` on the vehicle (+0x14) and the attacker (+0x18) when set, then the `CEvent` vtable 0x85AB38.
#[hook(addr = 0x4B1990, conv = thiscall, name = "FUN_004b1990", expect = "6A FF 68 58 A1 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_vehicle_damage_dtor(this: GPtr<u8>) {
    let event_vehicle_damage = EventVehicleDamage::from(this);
    event_vehicle_damage.vtable().write(0x85B588);
    let v = GPtr::<u8>::from(event_vehicle_damage.vehicle().read());
    if !v.is_null() {
        entity_clean_up_old_reference(v.into(), this.byte_add(0x14));
    }
    let a = GPtr::<u8>::from(event_vehicle_damage.attacker().read());
    if !a.is_null() {
        entity_clean_up_old_reference(a.into(), this.byte_add(0x18));
    }
    event_vehicle_damage.vtable().write(0x85AB38);
}

#[hook]
impl EventVehicleDamage {
    /// `CEventVehicleDamage::AffectsPed(CPed*)` (0x4B1A00, thiscall, `ret 4`): false for a dead ped or without an attacker,
    /// and for a ped in a car (+0x46C bit 8, vehicle +0x58C) as its passenger while the car has a driver; otherwise true
    /// when the damaged vehicle is the ped's vehicle.
    #[hook(addr = 0x4B1A00, conv = thiscall, name = "CEventVehicleDamage::AffectsPed", expect = "56 8B 74 24 08 57 8B F9",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn affects_ped(self, ped: Ped) -> u8 {
        if ped_is_alive(ped.ptr()) as u8 == 0 || !self.attacker().is_some() {
            return 0;
        }
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            let v = ped.vehicle().get().ptr();
            if !v.is_null() && vehicle_is_passenger(v, ped.ptr()) != 0 && ped.vehicle().get().driver().is_some() {
                return 0;
            }
        }
        let v = self.vehicle().bits().read();
        (v != 0 && ped.vehicle().bits().read() == v) as u8
    }

    /// `CEventVehicleDamage::IsCriminalEvent()` (0x4B1A90, thiscall): an attacker ped (type 3) that is the player, or an
    /// attacker vehicle (type 2) whose driver is `FindPlayerPed(-1)`.
    #[hook(addr = 0x4B1A90, conv = thiscall, name = "CEventVehicleDamage::IsCriminalEvent", expect = "56 8B F1 8B 4E 18 85 C9",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn is_criminal_event(self) -> u8 {
        let a = self.attacker().get().ptr();
        if a.is_null() {
            return 0;
        }
        if Entity::from(a).info().kind().get() == 3 && ped_is_player(a) != 0 {
            return 1;
        }
        if self.attacker().get().info().kind().get() != 2 {
            return 0;
        }
        let p = find_player_ped(-1);
        (rd::<GPtr<u8>>(self.attacker().get().ptr(), 0x460) == p) as u8
    }

    /// `CEventVehicleDamage::ReportCriminalEvent(CPed*)` (0x4B50B0, thiscall, `ret 4`): for a criminal event with an
    /// attacker, `PoliceDontCareAboutCrimesAgainstPedType(ped type +0x598)`; a cop (type 6) registers crime 8 at the
    /// attacker's position with the player's wanted. The flag is written into the low byte of the ped argument's stack
    /// slot and that whole dword is pushed (the upper three bytes are the ped pointer's), as in the original.
    #[hook(addr = 0x4B50B0, conv = thiscall, name = "CEventVehicleDamage::ReportCriminalEvent", expect = "56 8B F1 8B 06 FF 50 1C",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn report_criminal_event(self, ped: Ped) {
        if is_criminal_event_v(self.ptr()) == 0 || !self.attacker().is_some() {
            return;
        }
        let flag = police_dont_care((ped.ped_type().read() as u32) as i32);
        if ped.ped_type().read() as u32 != 6 {
            return;
        }
        let a = self.attacker().get().ptr();
        let m = GPtr::<u8>::from(Entity::from(a).matrix().read());
        let pos = if m.is_null() { a.byte_add(4) } else { m.byte_add(0x30) };
        let slot = (ped.ptr().addr() as u32 & 0xFFFF_FF00) | flag as u32;
        wanted_register_crime(find_player_wanted(-1), 8, pos.cast::<f32>(), GPtr::from_addr((ped.ptr().addr() as u32) as usize), slot as u8);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_EVENT_VEHICLE_DAMAGE_DTOR,
    HOOK_EVENT_VEHICLE_DAMAGE_AFFECTS_PED,
    HOOK_EVENT_VEHICLE_DAMAGE_IS_CRIMINAL_EVENT,
    HOOK_EVENT_VEHICLE_DAMAGE_REPORT_CRIMINAL_EVENT,
];
