//! Two event constructors the real-time walk reaches (batch `std13-ai-1`): `CEventVehicleDamage` (0x4B18D0) and the
//! event with vtable 0x86C6D0 (0x5F6190, catalogue `FUN_005f6190`). Ported from the 1.0 US bytes. Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::event_base_dtor as event_dtor;
use crate::bindings::event_ctor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use crate::views::EventVehicleDamage;

/// `CEventVehicleDamage::CEventVehicleDamage(CVehicle*, CEntity* attacker, eWeaponType)` (0x4B18D0, thiscall, `ret
/// 0xC`; entry `push -1; jmp 0x407A45`, the protection fragment pushes the SEH handler). The `CEventEditableResponse`
/// part inlined: +4 = 0, +8 = 0, +0xC = 1, +0xE = 200, +0x10 = -1; vtable 0x85B588; +0x14 vehicle, +0x18 attacker
/// (each a registered reference when non-null), +0x1C weapon type.
#[hook(addr = 0x4B18D0, conv = thiscall, name = "CEventVehicleDamage::Constructor", expect = "6A FF E9 6E 61 F5 FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "entry `push -1; jmp` into the protection fragment 0x407A45")]
pub fn event_vehicle_damage_ctor(this: GPtr<u8>, vehicle: GPtr<u8>, attacker: GPtr<u8>, weapon: u32) -> GPtr<u8> {
    let event_vehicle_damage = EventVehicleDamage::from(this);
    event_vehicle_damage.time_active().write(0);
    event_vehicle_damage.valid().write_raw(0);
    event_vehicle_damage.add_to_event_group().write_raw(1);
    event_vehicle_damage.task_id().write(200);
    event_vehicle_damage.facial_expression_type().write(0xFFFF);
    event_vehicle_damage.attacker().set_raw(attacker);
    event_vehicle_damage.vtable().write(0x85B588);
    event_vehicle_damage.vehicle().set_raw(vehicle);
    event_vehicle_damage.weapon_type().write(weapon as i32);
    if !vehicle.is_null() {
        entity_register_reference(vehicle.into(), this.byte_add(0x14));
    }
    let a = GPtr::<u8>::from(event_vehicle_damage.attacker().read());
    if !a.is_null() {
        entity_register_reference(a.into(), this.byte_add(0x18));
    }
    this
}

/// `FUN_005f6190` (0x5F6190, thiscall, `ret 0x10`, SEH frame): `CEvent()`, +0xC = the first argument, +0x10 = the
/// entity (a registered reference when non-null), +0x14 = the third argument's low byte, +0x18 = the fourth; vtable
/// 0x86C6D0.
#[hook(addr = 0x5F6190, conv = thiscall, name = "FUN_005f6190", expect = "6A FF 68 18 DE 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_5f6190_ctor(this: GPtr<u8>, a: u32, entity: GPtr<u8>, flag: u32, d: u32) -> GPtr<u8> {
    let event_vehicle_damage = EventVehicleDamage::from(this);
    event_ctor(this);
    wr::<u32>(this, 0xC, a);
    wr::<u8>(this, 0x14, flag as u8);
    event_vehicle_damage.vtable().write(0x86C6D0);
    wr::<GPtr<u8>>(this, 0x10, entity);
    event_vehicle_damage.attacker().bits().write(d);
    if !entity.is_null() {
        entity_register_reference(entity.into(), this.byte_add(0x10));
    }
    this
}

/// `FUN_005f6200` (0x5F6200, thiscall, SEH frame): the destructor of the 0x86C6D0 event: vtable,
/// `CleanUpOldReference(+0x10)` on the entity when there is one, `CEvent::~CEvent`.
#[hook(addr = 0x5F6200, conv = thiscall, name = "FUN_005f6200", expect = "6A FF 68 38 DE 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_5f6190_dtor(this: GPtr<u8>) {
    let event_vehicle_damage = EventVehicleDamage::from(this);
    event_vehicle_damage.vtable().write(0x86C6D0);
    let e = rd::<GPtr<u8>>(this, 0x10);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), this.byte_add(0x10));
    }
    event_dtor(this);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_VEHICLE_DAMAGE_CTOR, HOOK_EVENT_5F6190_CTOR, HOOK_EVENT_5F6190_DTOR];
