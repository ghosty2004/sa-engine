//! `CTaskSimpleCarOpenDoorFromOutside::MakeAbortable` (0x64AD00, batch `carjack-1`): reached when a ped's door-opening
//! task is flushed (e.g. CJ teleported or knocked away while opening a door to jack). Ported from the 1.0 US bytes
//! (gta-reversed as a reading aid). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::compute_anim_id;
use sa_core::bindings::find_player_ped;
orig! {
    /// `CVehicle::ProcessOpenDoor(CPed*, uint32 door, uint32 group, uint32 anim, float time)` (vtable +0x70)
    fn v_vehicle_process_open_door(v: GPtr<u8>, ped: Ped, door: u32, group: u32, anim: u32, time: u32) = thiscall vslot 0x70 => unported;
}

use sa_core::field::ptr_of as buf;
use sa_world::views::Ped;
use crate::views::TaskSimpleCarOpenDoorFromOutside;
use sa_anim::views::AnimBlendAssociation;

/// `CTaskSimpleCarOpenDoorFromOutside::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x64AD00, `ret 0xC`).
/// Priority 2 only (else false): the assoc (+0xC), if any, gets blend delta -1000.0; with a vehicle (+0x10)
/// `ComputeAnimID(&group, &anim)` (group in the pushed-ECX slot = `this`, anim in the priority slot = 2, kept for a
/// door outside the table) and `veh->ProcessOpenDoor(ped, door +0x14, group, anim, 1.0)`; when +0x19 is set it is
/// cleared and `FindPlayerPed(-1)` +0x474 gains 0x4000000; true.
#[hook(addr = 0x64AD00, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::MakeAbortable", expect = "51 83 7C 24 0C 02",
       route = "L2", hazards = "ax-al-return,heap-writes", recs = "carjack")]
pub fn open_door_from_outside_make_abortable(this: GPtr<u8>, ped: Ped, priority: i32, _event: GPtr<u8>) -> u8 {
    let task_simple_car_open_door_from_outside = TaskSimpleCarOpenDoorFromOutside::from(this);
    if priority != 2 {
        return 0;
    }
    let a = GPtr::<u8>::from(task_simple_car_open_door_from_outside.anim().read());
    if !a.is_null() {
        AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
    }
    if !GPtr::<u8>::from(task_simple_car_open_door_from_outside.veh().read()).is_null() {
        let mut l = [this.addr() as u32, 2];
        let p = buf(&mut l);
        compute_anim_id(this, p, p.byte_add(4));
        let v = GPtr::<u8>::from(task_simple_car_open_door_from_outside.veh().read());
        v_vehicle_process_open_door(v, ped, task_simple_car_open_door_from_outside.door().read() as u32, l[0], l[1], 0x3F80_0000);
    }
    if task_simple_car_open_door_from_outside.has_set_player_can_exit_car_flag().read_raw() != 0 {
        task_simple_car_open_door_from_outside.has_set_player_can_exit_car_flag().write_raw(0);
        let p = find_player_ped(-1);
        wr::<u32>(p, 0x474, rd::<u32>(p, 0x474) | 0x400_0000);
    }
    1
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[HOOK_OPEN_DOOR_FROM_OUTSIDE_MAKE_ABORTABLE];
