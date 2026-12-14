//! PORT-AI-3 (`docs/arch/ai-port.md`, section PORT-AI-3): vehicle exit and dragging: `CTaskComplexLeaveCar*`, `CTaskSimpleCarGetOut`/`JumpOut`/`SetPedOut`/
//! `ForcePedOut`/`WaitToSlowDown`/`SlowDragPedOut`/`FallOut`, `CTaskComplexCarSlowBeDraggedOut*`, `CTaskComplexDragPedFromCar`.
//! Ported from the 1.0 US bytes (the EXE wins over gta-reversed and the specs). Every call to another
//! catalogued function goes through `orig!` at the original address; task objects keep their original
//! vtables and come from the original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use crate::bindings::car_drive_timed_ctor;
use crate::bindings::car_enter_exit_car_has_door_to_open;
use crate::bindings::car_enter_exit_remove_car_sit_anim;
use crate::bindings::car_wait_for_door_ctor as wait_for_door_ctor;
use crate::bindings::close_door_from_outside_dtor;
use crate::bindings::damage_4abca0 as event_damage_has_killed_ped;
use crate::bindings::damage_get_door_status_component as damage_manager_get_door_status;
use crate::bindings::damage_manager_set_door_status;
use crate::bindings::get_up_and_stand_still_ctor;
use crate::bindings::leave_boat_ctor;
use crate::bindings::line_up_ped_with_car_process_ped;
use sa_world::bindings::pause_ctor;
use sa_world::bindings::ped_placement_find_z_coor_for_ped;
use crate::bindings::ped_replace_weapon_when_exiting_vehicle;
use crate::bindings::ped_update_stat_leaving_vehicle;
use crate::bindings::simple_die_ctor as simple_die_ctor1;
use sa_anim::bindings::vehicle_anim_group_get_group;
use crate::bindings::vehicle_clear_getting_out_flags;
use sa_core::bindings::car_set_ped_out_dtor;
use sa_core::bindings::car_set_ped_out_process_ped as car_set_ped_out_process_ped_orig;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::vector_magnitude;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::is_law_enforcement_vehicle as vehicle_is_law_enforcement_vehicle;
use sa_world::bindings::ped_restart_non_partial_anims;
use sa_world::bindings::ped_set_ped_position_in_car;
use sa_world::bindings::placeable_get_heading;
use sa_world::bindings::placeable_set_heading;
use sa_world::bindings::player_on_foot_ctor;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::vehicle_change_law_enforcer_state;
use sa_world::bindings::vehicle_remove_driver;
use sa_world::bindings::vehicle_remove_passenger;
use sa_world::bindings::wander_get_wander_task_by_ped_type;
use sa_world::bindings::world_process_vertical_line;
use crate::bindings::car_set_ped_out_position_ped_out_of_collision;
use crate::bindings::close_door_from_outside_ctor;
use sa_core::bindings::car_set_ped_out_ctor;
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CEvent::GetEventType` (CEvent vtable +4)
    fn v_event_get_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CVehicle::ProcessOpenDoor(CPed*, uint32 door, uint32 group, uint32 anim, float time)` (vtable +0x70)
    fn v_vehicle_process_open_door(v: GPtr<u8>, ped: GPtr<u8>, door: u32, group: u32, anim: u32, time: u32) = thiscall vslot 0x70 => unported;
    /// `CVehicle::GetNumContactWheels` (vtable +0xDC)
    fn v_vehicle_get_num_contact_wheels(v: GPtr<u8>) -> i32 = thiscall vslot 0xDC => unported;
    /// `CVehicle::CanPedStepOutCar(bool)` (vtable +0xE4)
    fn v_vehicle_can_ped_step_out_car(v: GPtr<u8>, ignore: u32) -> u8 = thiscall vslot 0xE4 => unported;
    /// `CVehicle::CanPedJumpOutCar(CPed*)` (vtable +0xE8)
    fn v_vehicle_can_ped_jump_out_car(v: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall vslot 0xE8 => unported;
    /// `CTaskSimpleCarCloseDoorFromOutside::MakeAbortable` (0x64B020, `ret 0xC`)
    fn close_door_from_outside_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall 0x64B020 => unported;
    /// `CTaskSimpleCarWaitToSlowDown::Constructor(veh, mode)` (0x646990, `ret 8`)
    fn wait_to_slow_down_ctor(t: GPtr<u8>, veh: u32, mode: u32) -> GPtr<u8> = thiscall 0x646990 => unported;
    /// `CTaskSimpleCarGetOut::Constructor(veh, door, lineUp)` (0x6471D0, `ret 0xC`)
    fn car_get_out_ctor(t: GPtr<u8>, veh: u32, door: u32, line_up: u32) -> GPtr<u8> = thiscall 0x6471D0 => unported;
    /// `CTaskSimpleCarJumpOut::Constructor(veh, door, lineUp)` (0x64BE40, `ret 0xC`)
    fn car_jump_out_ctor(t: GPtr<u8>, veh: u32, door: u32, line_up: u32) -> GPtr<u8> = thiscall 0x64BE40 => unported;
    /// `CTaskSimpleCarForcePedOut` constructor (0x647710, `ret 8`)
    fn car_force_ped_out_ctor(t: GPtr<u8>, veh: u32, door: u32) -> GPtr<u8> = thiscall 0x647710 => unported;
    /// `CTaskComplexCarSlowBeDraggedOut::Constructor(veh, door, flag)` (0x648490, `ret 0xC`)
    fn car_slow_be_dragged_out_ctor(t: GPtr<u8>, veh: u32, door: u32, flag: u32) -> GPtr<u8> = thiscall 0x648490 => unported;
    /// `CTaskSimpleCarGetOut::ComputeAnimID_ToHook(int32* group, int32* anim)` (0x647330, `ret 8`)
    fn car_get_out_compute_anim_id(t: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>) = thiscall 0x647330 => unported;
    /// `CTaskSimpleCarGetOut::StartAnim(CPed*)` (0x64BDE0)
    fn car_get_out_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64BDE0 => unported;
    /// `CTaskSimpleCarJumpOut::ComputeAnimID_ToHook(int32* group, int32* anim)` (0x647690, `ret 8`)
    fn car_jump_out_compute_anim_id_orig(t: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>) = thiscall 0x647690 => unported;
    /// `CTaskSimpleCarJumpOut::StartAnim(CPed*)` (0x64BF00)
    fn car_jump_out_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64BF00 => unported;
    /// `CTaskComplexLeaveCar` 0x63BAB0 (`ComputeTargetDoor(CPed*)`, `ret 4`)
    fn leave_car_compute_target_door(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x63BAB0 => unported;
    /// `CGarages::IsPointWithinAnyGarage(CVector&)` (0x448990, cdecl)
    fn garages_is_point_within_any_garage(p: GPtr<u8>) -> u8 = cdecl 0x448990 => unported;
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as ent_pos;
use sa_anim::views::PedIkFlags;
use sa_world::views::PedFlags3;
use sa_world::views::PedFlags2;
use sa_world::views::VehicleFlags;
use sa_world::views::Vehicle;
use sa_core::views::PhysicalFlags;
use sa_core::views::MatrixLink;
use sa_anim::views::AnimBlendAssociation;
use sa_core::rdata::NINE_TWENTIETHS;
use sa_core::rdata::ZERO_POINT_73333335;
use crate::views::TaskSimpleCarSetPedOut;
use sa_core::views::EntityFlags;

/// `CTaskSimpleCarGetOut::FinishAnimCarGetOutCB(assoc, data)` (0x647480, cdecl): `data->+0xC = 0` (the anim),
/// `data->+8 = 1` (finished).
#[hook(addr = 0x647480, conv = cdecl, name = "CTaskSimpleCarGetOut::FinishAnimCarGetOutCB", expect = "8B 44 24 08 C7 40 0C 00 00 00 00")]
pub fn car_get_out_finish_anim_cb(_assoc: GPtr<u8>, data: GPtr<u8>) {
    wr::<u32>(data, 0xC, 0);
    wr::<u8>(data, 8, 1);
}

#[hook]
impl TaskSimpleCarGetOut {
    /// `CTaskSimpleCarGetOut::SetPedPosition(CPed*)` (0x6472F0): with an anim (+0xC) whose blend amount (+0x18)
    /// is not equal to [0x858B50] (`test ah, 0x44; jnp`: NaN counts as not equal) the line-up utility (+0x1C)
    /// runs `ProcessPed(ped, veh +0x14, anim)`; otherwise `ped->SetPedPositionInCar()`. Always true.
    #[hook(addr = 0x6472F0, conv = thiscall, name = "CTaskSimpleCarGetOut::SetPedPosition", expect = "8B 51 0C 85 D2")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        let a = self.anim().get().ptr();
        if !a.is_null() && x(AnimBlendAssociation::from(a).blend_amount().read()).fcom(x(rdata::ZERO.get())) != Cmp::Equal {
            line_up_ped_with_car_process_ped(self.task_line_up().read().into(), ped, self.veh().get().ptr(), a);
            return 1;
        }
        ped_set_ped_position_in_car(ped);
        1
    }

    /// `CTaskSimpleCarGetOut::StartAnim(CPed*)` (0x64BDE0): `RemoveCarSitAnim(ped)`; `ComputeAnimID(&group, &anim)`
    /// where `anim` is the original's ped argument slot, so it still holds the ped pointer when the door is
    /// none of 8..11 (kept); `BlendAnimation(clump, group, anim, 1000.0)` stored in +0xC with finish callback
    /// 0x647480 (data = this).
    #[hook(addr = 0x64BDE0, conv = thiscall, name = "CTaskSimpleCarGetOut::StartAnim", expect = "51 56 57 8B 7C 24 10")]
    pub fn start_anim(self, ped: Ped) {
        car_enter_exit_remove_car_sit_anim(ped.ptr());
        let mut l = [0u32, ped.ptr().addr() as u32];
        let p = buf(&mut l);
        car_get_out_compute_anim_id(self.ptr(), p, p.byte_add(4));
        let (grp, anim) = (rd::<u32>(p, 0), rd::<u32>(p, 4));
        let a = anim_blend_animation(ped.rw_object().read(), grp, anim, f32::from_bits(0x447A_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x647480, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }

    /// `CTaskSimpleCarGetOut::ProcessPed(CPed*)` (0x64DC70). No vehicle (+0x14): true. Finished (+8): when the
    /// byte [0x969164] is set, the ped is a player and the vehicle exists: vehicle +0x40 loses 0x800000 and
    /// 0x40000, +0x42A gains 0x20; true. No anim yet: `StartAnim`, `SetPedPositionInCar`,
    /// `ReplaceWeaponWhenExitingVehicle`, +9 = `CarHasDoorToOpen(veh, door +0x18)`; false. Otherwise: blend
    /// amount == [0x858624] sets ped flag 0x2000 (+0x46C); with +9 set and +0x10 clear: `ComputeAnimID(&group,
    /// &anim)` (group in the ped argument slot, anim in the slot that holds the pushed ECX = `this`, which
    /// stays when the door is none of 8..11) and `veh->ProcessOpenDoor(ped, door, group, anim, time)` with the
    /// anim id (movsx +0x2C) and time (+0x20) of the playing assoc; false.
    #[hook(addr = 0x64DC70, conv = thiscall, name = "CTaskSimpleCarGetOut::ProcessPed", expect = "51 56 8B F1 8B 46 14")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if !self.veh().is_some() {
            return 1;
        }
        if self.finished().read() {
            if g::<u8>(0x969164).read() != 0 && ped_is_player(ped.ptr()) != 0 && self.veh().is_some() {
                let v = self.veh().get();
                v.physical_flags().write(PhysicalFlags::from_bits_retain(v.physical_flags().read().bits() & 0xFF7F_FFFF));
                let v = self.veh().get();
                v.physical_flags().write(PhysicalFlags::from_bits_retain(v.physical_flags().read().bits() & 0xFFFB_FFFF));
                let v = self.veh().get();
                v.vehicle_flags().byte_insert(VehicleFlags::CAN_BE_DAMAGED);
            }
            return 1;
        }
        let a = self.anim().get().ptr();
        if a.is_null() {
            car_get_out_start_anim_orig(self.ptr(), ped.ptr());
            ped_set_ped_position_in_car(ped.ptr());
            ped_replace_weapon_when_exiting_vehicle(ped.ptr());
            let r = car_enter_exit_car_has_door_to_open(self.veh().get().ptr(), self.door().read());
            self.veh_has_door_to_open().write_raw(r);
            return 0;
        }
        if x(AnimBlendAssociation::from(a).blend_amount().read()).fcom(x(rdata::ONE.get())) == Cmp::Equal {
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x2000));
        }
        if self.veh_has_door_to_open().read() && !self.is_upside_down().read() {
            // [0] = group (the ped argument slot), [1] = anim (the slot holding the pushed ECX = this)
            let mut l = [ped.ptr().addr() as u32, self.ptr().addr() as u32];
            let p = buf(&mut l);
            car_get_out_compute_anim_id(self.ptr(), p, p.byte_add(4));
            let a = self.anim().get();
            let time = a.current_time().bits().read();
            let id = a.anim_id().read() as i32 as u32;
            let v = self.veh().get().ptr();
            v_vehicle_process_open_door(v, ped.ptr(), self.door().read(), rd::<u32>(p, 0), id, time);
        }
        0
    }
}

#[hook]
impl TaskSimpleCarJumpOut {
    /// `CTaskSimpleCarJumpOut::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x647510). Priority 2: the
    /// anim (+0xC), if any, gets blend delta -1000.0 (+0x1C); true. Priority 1 with an event of type 0x21 or
    /// 0x42 (one virtual call, a second for the 0x42 test), an anim and a ped not in a vehicle (bit 8 of
    /// +0x46C): blend delta -2.0, +8 = 1 (finished); true. Otherwise false.
    #[hook(addr = 0x647510, conv = thiscall, name = "CTaskSimpleCarJumpOut::MakeAbortable", expect = "8B 44 24 08 83 F8 02")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if priority == 2 {
            let a = self.anim().get().ptr();
            if !a.is_null() {
                AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
            }
            return 1;
        }
        if priority != 1 || event.is_null() {
            return 0;
        }
        if v_event_get_type(event) != 0x21 && v_event_get_type(event) != 0x42 {
            return 0;
        }
        let a = self.anim().get().ptr();
        if a.is_null() || ped.ped_flags().read().bits() & 0x100 != 0 {
            return 0;
        }
        AnimBlendAssociation::from(a).blend_delta().write(-2.0);
        self.finished_anim().write(true);
        1
    }

    /// `CTaskSimpleCarJumpOut::SetPedPosition(CPed*)` (0x647590). Not in a vehicle: false. Otherwise
    /// `SetPedPositionInCar`; with an anim (+0xC): a copy of the ped position goes through
    /// `CPedPlacement::FindZCoorForPed` with `CWorld::pIgnoreEntity` [0xB7CD68] = the vehicle (+0x10), reset to
    /// null after. Rate = 0.07 (0x3D8F5C29), 0.27 (0x3E8A3D71) for bikes (+0x590 == 9) or +0x594 == 2. For anims
    /// 0x180/0x181 when the found z is above the ped's z (strict; NaN skips): matrix z (+0x38, the matrix used
    /// without a null check as in the original) = `(time / rate) * (z - mz) + mz`. True.
    #[hook(addr = 0x647590, conv = thiscall, name = "CTaskSimpleCarJumpOut::SetPedPosition", expect = "83 EC 0C 56 57")]
    pub fn set_ped_position(self, ped: Ped) -> u8 {
        if ped.ped_flags().read().bits() & 0x100 == 0 {
            return 0;
        }
        ped_set_ped_position_in_car(ped.ptr());
        if !self.anim().is_some() {
            return 1;
        }
        let src = ent_pos(ped.ptr());
        let mut pos = [rd::<u32>(src, 0), rd::<u32>(src, 4), rd::<u32>(src, 8)];
        let pp = buf(&mut pos);
        g::<u32>(0xB7CD68).write(self.veh().bits().read());
        ped_placement_find_z_coor_for_ped(pp.cast::<f32>());
        g::<u32>(0xB7CD68).write(0);
        let v = self.veh().get();
        let rate = if v.kind().raw().read() == 9 || v.sub_kind().raw().read() == 2 {
            0x3E8A_3D71u32
        } else {
            0x3D8F_5C29
        };
        let a = self.anim().get().ptr();
        if a.is_null() {
            return 1;
        }
        let id = AnimBlendAssociation::from(a).anim_id().read() as u16;
        if id != 0x180 && id != 0x181 {
            return 1;
        }
        let m = ped.matrix().get();
        let pz = rd::<f32>(pp, 8);
        if x(pz).fcom(x(rd::<f32>(ent_pos(ped.ptr()), 8))) != Cmp::Greater {
            return 1;
        }
        let mz = m.pos().z().read();
        let r = x(AnimBlendAssociation::from(a).current_time().read())
            .fdiv_m(f32::from_bits(rate))
            .fmul(x(pz).fsub_m(mz))
            .fadd_m(mz);
        m.pos().z().write(f32_of(r));
        1
    }

    /// `CTaskSimpleCarJumpOut::ComputeAnimID_ToHook(int32* group, int32* anim)` (0x647690): doors 8/9 ->
    /// `*anim = 0x181`, 10/11 -> 0x180 (others leave it); `*group = vehicle (+0x10) anim group.GetGroup(*anim)`.
    #[hook(addr = 0x647690, conv = thiscall, name = "CTaskSimpleCarJumpOut::ComputeAnimID_ToHook", expect = "8B 41 18 8B 54 24 08")]
    pub fn compute_anim_id_to_hook(self, group: GPtr<u8>, anim: GPtr<u8>) {
        match (self.door().read() as i32).wrapping_sub(8) {
            0 | 1 => wr::<u32>(anim, 0, 0x181),
            2 | 3 => wr::<u32>(anim, 0, 0x180),
            _ => {}
        }
        let v = self.veh().get();
        let grp = u32::from(rd::<u8>(v.handling_data().read(), 0xDE));
        let r = vehicle_anim_group_get_group(
            GPtr::from_addr((grp * 0x94).wrapping_add(0xC1CDC0) as usize),
            rd::<u32>(anim, 0) as i32,
        ) as u32;
        wr::<u32>(group, 0, r);
    }

    /// `CTaskSimpleCarJumpOut::StartAnim(CPed*)` (0x64BF00): `ComputeAnimID(&group, &anim)` on two
    /// uninitialised locals (the anim local stays uninitialised for doors other than 8..11; zeroed here),
    /// `BlendAnimation(clump, group, anim, 8.0)` stored in +0xC with finish callback 0x647700 (data = this).
    #[hook(addr = 0x64BF00, conv = thiscall, name = "CTaskSimpleCarJumpOut::StartAnim", expect = "83 EC 08 56 8B F1")]
    pub fn start_anim(self, ped: Ped) {
        let mut l = [0u32; 2];
        let p = buf(&mut l);
        car_jump_out_compute_anim_id_orig(self.ptr(), p, p.byte_add(4));
        let (grp, anim) = (rd::<u32>(p, 0), rd::<u32>(p, 4));
        let a = anim_blend_animation(ped.rw_object().read(), grp, anim, f32::from_bits(0x4100_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x647700, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

#[hook]
impl TaskSimpleCarWaitToSlowDown {
    /// `CTaskSimpleCarWaitToSlowDown::ProcessPed(CPed*)` (0x646AD0). No vehicle (+8) or mode (+0x10) 2: true.
    /// When the vehicle has a non-player driver and the ped is that driver: vehicle +0x3D0 = 0, +0x3BA = 0
    /// (mission). Mode 0: `CanPedStepOutCar(false)` or `CanPedJumpOutCar(ped)`; mode 1: `CanPedStepOutCar(false)`
    /// (a tail call); other modes false.
    #[hook(addr = 0x646AD0, conv = thiscall, name = "CTaskSimpleCarWaitToSlowDown::ProcessPed", expect = "56 8B F1 8B 46 08")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let v = self.target_vehicle().get().ptr();
        if v.is_null() || self.slow_type().read() == 2 {
            return 1;
        }
        let d = GPtr::<u8>::from(Vehicle::from(v).driver().read());
        if !d.is_null() && ped_is_player(d) == 0 {
            let v = self.target_vehicle().get();
            if ped == GPtr::<u8>::from(v.driver().read()) {
                v.auto_pilot().cruise_speed().write(0);
                self.target_vehicle().get().auto_pilot().car_mission().write(0);
            }
        }
        match self.slow_type().read() {
            0 => {
                if v_vehicle_can_ped_step_out_car(self.target_vehicle().get().ptr(), 0) != 0 {
                    return 1;
                }
                u8::from(v_vehicle_can_ped_jump_out_car(self.target_vehicle().get().ptr(), ped) != 0)
            }
            1 => v_vehicle_can_ped_step_out_car(self.target_vehicle().get().ptr(), 0),
            _ => 0,
        }
    }
}

/// `CTaskSimpleCarSetPedOut::ProcessPed(CPed*)` (0x647D10). Clears ped bit 8 of +0x46C (in vehicle), sets bit 0
/// of +0x1C, `UpdateStatLeavingVehicle`. Unless knocked off a bike (+0x13): `PositionPedOutOfCollision(ped,
/// null, door +0xC)`. `RemoveCarSitAnim`, `RestartNonPartialAnims`. Unless +0x13, +0x12 or the target vehicle
/// (+8) has +0x594 == 5: ped move speed = 0. With a ped vehicle (+0x58C): door flags +0x14 (if any) go to the
/// target vehicle's `ClearGettingOutFlags`, +0x15 is subtracted from its +0x485; the driver is removed
/// (`RemoveDriver(!+0x10)`, entity status +0x36 = (s & 7) | 0x20, +0x4F8 5 -> 1, cop peds (+0x598 == 6) in a
/// law vehicle `ChangeLawEnforcerState(false)`), a passenger `RemovePassenger`; a ped position inside any
/// garage clears vehicle +0x4A8 bits 0x18 and +0x428 bit 0x40. Bikes (+0x590 == 9) when neither +0x12 nor
/// +0x13 and both |move x|, |move y| < 0.1 (f64 [0x86EEE0], strict, NaN skips) set +0x614 bit 0x10. New
/// primary task (slot 4): players `CTaskSimplePlayerOnFoot` (0x1C), mission peds (+0x484 == 2)
/// `CTaskSimpleStandStill(999999, true, false, 8.0)` (0x20), others `GetWanderTaskByPedType`; null when the
/// pool is full. `ReplaceWeaponWhenExitingVehicle`, +0x474 |= 8, ped state +0x530 = 1, and the target
/// vehicle's +0x40 bit 0x8000000 is copied to the ped. True.
// Not registered (PORT-AI-3): split L2 FAIL on every recording (window writes at 0x967F50, CCollision::ProcessColModels
// statics, differ), unresolved; was hooked with `addr = 0x647D10, conv = thiscall, expect = "64 A1 00 00 00 00"`.
pub fn car_set_ped_out_process_ped(this: GPtr<u8>, ped: GPtr<u8>) -> u8 {
    let task_simple_car_set_ped_out = TaskSimpleCarSetPedOut::from(this);
    let ped_view = Ped::from(ped);
    let f1c = ped_view.flags().read().bits();
    ped_view.ped_flags().update(|f| f - PedFlags::IN_VEHICLE);
    ped_view.flags().write(EntityFlags::from_bits_retain(f1c | 1));
    ped_update_stat_leaving_vehicle(ped);
    if task_simple_car_set_ped_out.knocked_off_bike().read_raw() == 0 {
        car_set_ped_out_position_ped_out_of_collision(ped, GPtr::NULL, task_simple_car_set_ped_out.target_door().read() as u32);
    }
    car_enter_exit_remove_car_sit_anim(ped);
    ped_restart_non_partial_anims(ped);
    if task_simple_car_set_ped_out.knocked_off_bike().read_raw() == 0
        && task_simple_car_set_ped_out.falling_out_of_car().read_raw() == 0
        && task_simple_car_set_ped_out.target_vehicle().get().sub_kind().raw().read() != 5
    {
        ped_view.move_speed().x().write(0.0);
        ped_view.move_speed().y().write(0.0);
        ped_view.move_speed().z().write(0.0);
    }
    if ped_view.vehicle().is_some() {
        let fl = task_simple_car_set_ped_out.door_flags_to_clear().read();
        if fl != 0 {
            vehicle_clear_getting_out_flags(GPtr::<u8>::from(task_simple_car_set_ped_out.target_vehicle().read()), u32::from(fl));
        }
        let n = task_simple_car_set_ped_out.num_getting_in_to_clear().read();
        if n != 0 {
            let t = task_simple_car_set_ped_out.target_vehicle().get();
            t.num_getting_in().write(t.num_getting_in().read().wrapping_sub(n));
        }
        let v = GPtr::<u8>::from(ped_view.vehicle().read());
        if GPtr::<u8>::from(Vehicle::from(v).driver().read()) == ped {
            vehicle_remove_driver(v, u32::from(task_simple_car_set_ped_out.switch_off_engine().read_raw() == 0));
            let v = GPtr::<u8>::from(ped_view.vehicle().read());
            wr::<u8>(v, 0x36, (rd::<u8>(v, 0x36) & 7) | 0x20);
            let v = ped_view.vehicle().get();
            if v.door_lock().read() == 5 {
                v.door_lock().write(1);
            }
            if ped_view.ped_type().read() == 6
                && vehicle_is_law_enforcement_vehicle(GPtr::<u8>::from(ped_view.vehicle().read())) != 0
            {
                vehicle_change_law_enforcer_state(GPtr::<u8>::from(ped_view.vehicle().read()), 0);
            }
        } else {
            vehicle_remove_passenger(v, ped);
        }
        let src = ent_pos(ped);
        let mut pos = [rd::<u32>(src, 0), rd::<u32>(src, 4), rd::<u32>(src, 8)];
        if garages_is_point_within_any_garage(buf(&mut pos)) != 0 {
            let v = GPtr::<u8>::from(ped_view.vehicle().read());
            wr::<u8>(v, 0x4A8, rd::<u8>(v, 0x4A8) & 0xE7);
            let v = ped_view.vehicle().get();
            v.vehicle_flags().byte_remove(VehicleFlags::LIGHTS_ON);
        }
    }
    if task_simple_car_set_ped_out.falling_out_of_car().read_raw() == 0 && task_simple_car_set_ped_out.knocked_off_bike().read_raw() == 0 {
        let v = GPtr::<u8>::from(ped_view.vehicle().read());
        if !v.is_null() && Vehicle::from(v).kind().raw().read() == 9 {
            let lim = g::<f64>(0x86EEE0).read();
            if f64::from(Vehicle::from(v).move_speed().x().read()).abs() < lim && f64::from(Vehicle::from(v).move_speed().y().read()).abs() < lim {
                wr::<u8>(v, 0x614, rd::<u8>(v, 0x614) | 0x10);
            }
        }
    }
    let tm = |p: GPtr<u8>| rd::<GPtr<u8>>(p, 0x47C).byte_add(4);
    if ped_is_player(ped) != 0 {
        let t = task_new(0x1C);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            player_on_foot_ctor(t)
        };
        TaskManager::from(tm(ped)).set_task(t.into(), 4, 0);
    } else if ped_view.created_by().read() == 2 {
        let t = task_new(0x20);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            stand_still_ctor(t, 0xF423F, 1, 0, f32::from_bits(0x4100_0000))
        };
        TaskManager::from(tm(ped)).set_task(t.into(), 4, 0);
    } else {
        let m = tm(ped);
        let t = wander_get_wander_task_by_ped_type(ped);
        TaskManager::from(m).set_task(t.into(), 4, 0);
    }
    ped_replace_weapon_when_exiting_vehicle(ped);
    ped_view.ped_flags3().update(|f| f | PedFlags3::HAS_JUST_LEFT_CAR);
    ped_view.ped_state().write(1);
    let v = GPtr::<u8>::from(task_simple_car_set_ped_out.target_vehicle().read());
    if !v.is_null() && Vehicle::from(v).physical_flags().read().bits() & 0x800_0000 != 0 {
        ped_view.physical_flags().update(|f| f | PhysicalFlags::TOUCHING_WATER);
    }
    1
}

#[hook]
impl TaskSimpleCarJumpOut {
    /// `CTaskSimpleCarJumpOut::ProcessPed(CPed*)` (0x64DD60). Finished (+8) or no vehicle (+0x10): true.
    /// Without an anim (+0xC), or when its time (+0x20) is below [0x86F0E8] on a bike (+0x590 == 9) or +0x594 == 2,
    /// or below [0x8631D0] on an automobile (+0x590 == 0) (strict; NaN skips), the factor +0x14 is multiplied by
    /// `_CIpow([0x86F0E0] f64, timestep)` (stored) and `factor * timestep` is added to ped +0x4DC. Not in a
    /// vehicle: automobile vehicles set ped +0x528 bit 8 and +0x474 bit 0x100000; returns "no anim". No anim:
    /// `StartAnim`; false. Otherwise the jump threshold is [0x858CA8], [0x858F9C] for bikes / +0x594 == 2,
    /// [0x86EC48] for +0x594 == 4. Time above it (strict): a stack `CTaskSimpleCarSetPedOut(veh, door +0x18,
    /// true)` with door flags +0x1C / getting-in count +0x1D runs `ProcessPed`; `RemoveCarSitAnim`; heading =
    /// vehicle heading (+pi [0x858CB8] through `LimitRadianAngle` when the vehicle up.z (matrix +0x28) is below
    /// [0x858B50]) into +0x55C, +0x558 and `SetHeading`; ped move speed = vehicle move speed; ped +0x128 = the
    /// vehicle (no reference); +0x470 bit 31; automobiles bump the door damage status by one when it is 0 or
    /// 2 (`GetDoorStatus` re-read each time); the stack task is destroyed; false. Otherwise automobiles
    /// call `ComputeAnimID(&group, &anim)` (anim in the ped argument slot: the ped pointer stays for doors
    /// other than 8..11) and `veh->ProcessOpenDoor(ped, door, group, anim, time)`; false.
    #[hook(addr = 0x64DD60, conv = thiscall, name = "CTaskSimpleCarJumpOut::ProcessPed", expect = "64 A1 00 00 00 00")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        if self.finished_anim().read() {
            return 1;
        }
        let v = GPtr::<u8>::from(self.veh().read());
        if v.is_null() {
            return 1;
        }
        let a = self.anim().get().ptr();
        {
            // no anim jumps straight into the factor update (0x64DD9C `je 0x64DDDA`)
            let apply = a.is_null() || {
                let t = x(AnimBlendAssociation::from(a).current_time().read());
                let bike = Vehicle::from(v).kind().raw().read() == 9 || Vehicle::from(v).sub_kind().raw().read() == 2;
                (t.fcom(x(ZERO_POINT_73333335.get())) == Cmp::Less && bike)
                    || (t.fcom(x(NINE_TWENTIETHS.get())) == Cmp::Less && Vehicle::from(v).kind().raw().read() == 0)
            };
            if apply {
                let ts = TIME_STEP.get();
                let p = sa_world::physical::shared::ci_pow(X87::from_f64_exact(g::<f64>(0x86F0E0).read()), x(ts));
                let f = p.fmul_m(self.initial_veh_speed().read());
                self.initial_veh_speed().write(f32_of(f));
                let r = f.fmul_m(ts).fadd_m(ped_view.anim_moving_shift_local().y().read());
                ped_view.anim_moving_shift_local().y().write(f32_of(r));
            }
        }
        if !ped_view.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
            let v = GPtr::<u8>::from(self.veh().read());
            if !v.is_null() && Vehicle::from(v).kind().raw().read() == 0 {
                ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
                ped_view.ped_flags3().update(|f| f | PedFlags3::FALLEN_DOWN);
            }
            return u8::from(!self.anim().is_some());
        }
        let a = self.anim().get().ptr();
        if a.is_null() {
            car_jump_out_start_anim_orig(self.ptr(), ped);
            return 0;
        }
        let v = GPtr::<u8>::from(self.veh().read());
        let ty = Vehicle::from(v).kind().raw().read();
        let c = if ty == 9 || Vehicle::from(v).sub_kind().raw().read() == 2 {
            0x858F9C
        } else if Vehicle::from(v).sub_kind().raw().read() == 4 {
            0x86EC48
        } else {
            0x858CA8
        };
        if x(g::<f32>(c).read()).fcom(x(AnimBlendAssociation::from(a).current_time().read())) == Cmp::Less {
            let mut so = [0u32; 6];
            let sp = buf(&mut so);
            car_set_ped_out_ctor(sp, GPtr::from_addr((v.addr() as u32) as usize), self.door().read(), 1);
            wr::<u8>(sp, 0x14, self.door_flags_to_clear().read());
            wr::<u8>(sp, 0x15, self.num_getting_in_to_clear().read());
            car_set_ped_out_process_ped_orig(sp, ped);
            car_enter_exit_remove_car_sit_anim(ped);
            let v = GPtr::<u8>::from(self.veh().read());
            let upz = x(rd::<f32>(GPtr::<u8>::from(Vehicle::from(v).matrix().read()), 0x28));
            let h = if upz.fcom(x(rdata::ZERO.get())) == Cmp::Less {
                let s = X87::from_f64_exact(placeable_get_heading(v)).fadd_m(rdata::PI.get());
                X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(f32_of(s).to_bits())))
            } else {
                X87::from_f64_exact(placeable_get_heading(v))
            };
            ped_view.aiming_rotation().write(f32_of(h));
            let h = ped_view.aiming_rotation().read();
            ped_view.current_rotation().write(h);
            placeable_set_heading(ped, f32::from_bits(h.to_bits()));
            let v = GPtr::<u8>::from(self.veh().read());
            for i in 0..3 {
                wr::<u32>(ped, 0x44 + i * 4, rd::<u32>(v, 0x44 + i * 4));
            }
            ped_view.entity_ignored_collision().bits().write(self.veh().bits().read());
            ped_view.ped_flags2().update(|f| f | PedFlags2::KNOCKED_OFF_BIKE);
            let v = self.veh().get();
            if v.kind().raw().read() == 0 {
                let dm = || GPtr::<u8>::from(self.veh().read()).byte_add(0x5A0);
                let door = self.door().read();
                if damage_manager_get_door_status(dm(), door) == 0
                    || damage_manager_get_door_status(dm(), self.door().read()) == 2
                {
                    let s = damage_manager_get_door_status(dm(), self.door().read());
                    damage_manager_set_door_status(dm(), self.door().read(), s.wrapping_add(1));
                }
            }
            car_set_ped_out_dtor(sp);
            return 0;
        }
        if ty != 0 {
            return 0;
        }
        // [0] = group (a local), [1] = anim (the ped argument slot)
        let mut l = [0u32, ped.addr() as u32];
        let p = buf(&mut l);
        car_jump_out_compute_anim_id_orig(self.ptr(), p, p.byte_add(4));
        let time = self.anim().get().current_time().bits().read();
        let v = GPtr::<u8>::from(self.veh().read());
        v_vehicle_process_open_door(
            v,
            ped,
            self.door().read(),
            rd::<u32>(p, 0),
            rd::<u32>(p, 4),
            time,
        );
        0
    }
}

#[hook]
impl TaskComplexLeaveCar {
    /// `CTaskComplexLeaveCar::CreateSubTask(int32 taskType, CPed*)` (0x641530; the entry is `nop; jmp` to the
    /// island 0x40181E, which loads the SEH head and jumps back to 0x641536). Allocates from the task pool and
    /// constructs (null when the pool is full; unknown types null): 0xCA `CTaskSimplePause(-1)` (0x18); 0xCE
    /// `CTaskComplexGetUpAndStandStill` (0xC); 0xD4 `CTaskSimpleDie(0, +0x24, +0x28, +0x2C)` (0x28); 0x2CC
    /// `CTaskComplexLeaveBoat(veh +0xC, 0)` (0x14); 0x2CF `CTaskSimpleCarDriveTimed(veh, +0x14)` (0x70); 0x326
    /// `CTaskSimpleCarCloseDoorFromOutside(veh, door +0x10, +0x1C)` (0x1C); 0x329 `CTaskSimpleCarWaitToSlowDown(veh,
    /// mode)` (0x14) with mode 2 when +0x1A, else with +0x18 0 for players / 1 for others (`IsPlayer` before the
    /// allocation), else 2; 0x32A `CTaskSimpleCarWaitForDoorNotToBeInUse(veh, door, null)` (0x14); 0x32D
    /// `CTaskSimpleCarGetOut(veh, door, +0x1C)` (0x20); 0x32E `CTaskSimpleCarJumpOut(veh, door, +0x1C)` (0x24);
    /// 0x32F `CTaskSimpleCarForcePedOut(veh, door)` (0x10); 0x330 `CTaskSimpleCarSetPedOut(veh, door, (u8)+0x18)`
    /// (0x18); 0x337 `CTaskComplexCarSlowBeDraggedOut(veh, door, true)` (0x1C).
    #[hook(addr = 0x641530, conv = thiscall, name = "CTaskComplexLeaveCar::CreateSubTask", expect = "90 E9 E8 02 DC FF")]
    pub fn create_sub_task(self, ty: i32, ped: GPtr<u8>) -> GPtr<u8> {
        let f = |o: isize| rd::<u32>(self.ptr(), o);
        let alloc = |size: u32, ctor: &dyn Fn(GPtr<u8>) -> GPtr<u8>| {
            let t = task_new(size);
            if t.is_null() { GPtr::NULL } else { ctor(t) }
        };
        match ty {
            0xCA => alloc(0x18, &|t| pause_ctor(t, -1i32 as u32)),
            0xCE => alloc(0xC, &get_up_and_stand_still_ctor),
            0xD4 => alloc(0x28, &|t| simple_die_ctor1(t, 0, f(0x24), f(0x28), f(0x2C))),
            0x2CC => alloc(0x14, &|t| leave_boat_ctor(t, f(0xC), 0)),
            0x2CF => alloc(0x70, &|t| car_drive_timed_ctor(t, GPtr::from_addr(f(0xC) as usize), f(0x14))),
            0x326 => alloc(0x1C, &|t| {
                close_door_from_outside_ctor(t, GPtr::from_addr(f(0xC) as usize), f(0x10), f(0x1C))
            }),
            0x329 => {
                let mode = if self.die().read() {
                    2
                } else if self.sensible_leave_car().read() {
                    if ped_is_player(ped) != 0 { 0 } else { 1 }
                } else {
                    2
                };
                alloc(0x14, &|t| wait_to_slow_down_ctor(t, f(0xC), mode))
            }
            0x32A => alloc(0x14, &|t| wait_for_door_ctor(t, GPtr::from_addr(f(0xC) as usize), f(0x10), 0)),
            0x32D => alloc(0x20, &|t| car_get_out_ctor(t, f(0xC), f(0x10), f(0x1C))),
            0x32E => alloc(0x24, &|t| car_jump_out_ctor(t, f(0xC), f(0x10), f(0x1C))),
            0x32F => alloc(0x10, &|t| car_force_ped_out_ctor(t, f(0xC), f(0x10))),
            0x330 => alloc(0x18, &|t| {
                car_set_ped_out_ctor(t, GPtr::from_addr(f(0xC) as usize), f(0x10), u32::from(self.sensible_leave_car().read_raw()))
            }),
            0x337 => alloc(0x1C, &|t| car_slow_be_dragged_out_ctor(t, f(0xC), f(0x10), 1)),
            _ => GPtr::NULL,
        }
    }
}

impl TaskComplexLeaveCar {
    /// "ClearFlags" of `CTaskComplexLeaveCar::MakeAbortable`: `veh->ClearGettingOutFlags(+0x20)`, +0x20 = 0,
    /// `veh->+0x485 -= +0x21`, +0x21 = 0.
    fn clear_flags(self) {
        vehicle_clear_getting_out_flags(self.target_vehicle().get().ptr(), u32::from(self.door_flags_set().read()));
        let v = self.target_vehicle().get();
        let n = self.num_getting_in_set().read();
        self.door_flags_set().write(0);
        v.num_getting_in().write(v.num_getting_in().read().wrapping_sub(n));
        self.num_getting_in_set().write(0);
    }
}

#[hook]
impl TaskComplexLeaveCar {
    /// `CTaskComplexLeaveCar::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x641100). No vehicle (+0xC):
    /// true. Priority 2: the sub-task is asked (result ignored); a ped still in the vehicle gets
    /// `ComputeTargetDoor` when the door (+0x10) is 0, a stack `CTaskSimpleCarCloseDoorFromOutside(veh, door,
    /// null)` asked to abort (priority 2), then a stack `CTaskSimpleCarSetPedOut(veh, door, (u8)+0x18)` runs
    /// `ProcessPed`; both are destroyed (set-ped-out first); ClearFlags; true. Priority 1 (sub-task type
    /// re-queried for each test): 0xD4 (a dead re-test against 0x2CF), or 0x329 / 0xCE with a damage event (type
    /// 9) that `HasKilledPed`: the sub-task's answer, ClearFlags when true. 0x32E with an event of type 0x21 / 0x42:
    /// type 0x21 sets +0x30; when the sub-task aborts: parachute weapon (0x2E in the current slot) + type 0x21 +
    /// no contact wheels: planes (+0x594 == 4) moving faster than [0x858CC4] blend anim 0x7D (group 0) at 8.0,
    /// otherwise non-players stop, players blend at 8.0 unless `ProcessVerticalLine(pos, -10.0, ...)` hits;
    /// else type 0x42 with move z < [0x858EE4] blends at 16.0; false in every case. A remaining event with sub-task
    /// 0x2CF returns the sub-task's answer (no ClearFlags). Everything else (also priority 0) false.
    #[hook(addr = 0x641100, conv = thiscall, name = "CTaskComplexLeaveCar::MakeAbortable", expect = "64 A1 00 00 00 00")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if !self.target_vehicle().is_some() {
            return 1;
        }
        let sub = || self.sub_task().get().ptr();
        if priority == 2 {
            v_make_abortable(sub(), ped.ptr(), 2, event);
            if ped.ped_flags().read().bits() & 0x100 != 0 {
                if self.target_door().read() as u32 == 0 {
                    leave_car_compute_target_door(self.ptr(), ped.ptr());
                }
                let mut cd = [0u32; 7];
                let cp = buf(&mut cd);
                close_door_from_outside_ctor(cp, GPtr::<u8>::from(self.target_vehicle().read()), self.target_door().read() as u32, 0);
                close_door_from_outside_make_abortable(cp, ped.ptr(), 2, event);
                let mut so = [0u32; 6];
                let sp = buf(&mut so);
                car_set_ped_out_ctor(
                    sp,
                    GPtr::<u8>::from(self.target_vehicle().read()),
                    self.target_door().read() as u32,
                    u32::from(self.sensible_leave_car().read_raw()),
                );
                car_set_ped_out_process_ped_orig(sp, ped.ptr());
                car_set_ped_out_dtor(sp);
                close_door_from_outside_dtor(cp);
            }
            self.clear_flags();
            return 1;
        }
        if priority != 1 {
            return 0;
        }
        let abort_and_clear = || {
            let r = v_make_abortable(sub(), ped.ptr(), 1, event);
            if r != 0 {
                self.clear_flags();
            }
            r
        };
        if v_get_task_type(sub()) == 0xD4 {
            if v_get_task_type(sub()) == 0x2CF {
                return 0;
            }
            return abort_and_clear();
        }
        let killed =
            || !event.is_null() && v_event_get_type(event) == 9 && event_damage_has_killed_ped(event) != 0;
        if v_get_task_type(sub()) == 0x329 && killed() {
            return abort_and_clear();
        }
        if v_get_task_type(sub()) == 0xCE && killed() {
            return abort_and_clear();
        }
        if v_get_task_type(sub()) == 0x32E {
            if event.is_null() {
                return 0;
            }
            if v_event_get_type(event) == 0x21 || v_event_get_type(event) == 0x42 {
                if v_event_get_type(event) == 0x21 {
                    self.is_in_air().write(true);
                }
                if v_make_abortable(sub(), ped.ptr(), 1, event) == 0 {
                    return 0;
                }
                let slot = ped.active_weapon_slot().read() as i32;
                let wt = rd::<i32>(ped.ptr(), (slot * 0x1C) as isize + 0x5A0);
                let speed = if wt == 0x2E
                    && v_event_get_type(event) == 0x21
                    && v_vehicle_get_num_contact_wheels(self.target_vehicle().get().ptr()) == 0
                {
                    let v = self.target_vehicle().get().ptr();
                    let fast = rd::<i32>(v, 0x594) == 4
                        && X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(v.byte_add(0x44))))
                            .fcom(x(rdata::ONE_FIFTH.get()))
                            == Cmp::Greater;
                    if fast {
                        0x4100_0000
                    } else {
                        if ped_is_player(ped.ptr()) == 0 {
                            return 0;
                        }
                        let pos = ent_pos(ped.ptr());
                        let mut cpb = [0u32; 0xB];
                        // the entity out-pointer is the original's priority argument slot (holding 1)
                        let mut ent = [1u32];
                        let hit = world_process_vertical_line(
                            pos,
                            f32::from_bits(0xC120_0000),
                            buf(&mut cpb),
                            buf(&mut ent),
                            1,
                            0,
                            0,
                            0,
                            1,
                            0,
                            GPtr::NULL,
                        );
                        if hit != 0 {
                            return 0;
                        }
                        0x4100_0000
                    }
                } else {
                    if v_event_get_type(event) != 0x42 {
                        return 0;
                    }
                    if x(ped.move_speed().z().read()).fcom(x(rdata::MINUS_THREE_TENTHS.get())) != Cmp::Less {
                        return 0;
                    }
                    0x4180_0000
                };
                anim_blend_animation(ped.rw_object().read(), 0, 0x7D, f32::from_bits(speed));
                return 0;
            }
        }
        if event.is_null() || v_get_task_type(sub()) != 0x2CF {
            return 0;
        }
        v_make_abortable(sub(), ped.ptr(), 1, event)
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CAR_GET_OUT_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_GET_OUT_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_CAR_GET_OUT_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_GET_OUT_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_COMPUTE_ANIM_ID_TO_HOOK,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_WAIT_TO_SLOW_DOWN_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_JUMP_OUT_PROCESS_PED,
    HOOK_TASK_COMPLEX_LEAVE_CAR_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_LEAVE_CAR_MAKE_ABORTABLE,
    HOOK_LEAVE_CAR_CREATE_NEXT_SUB_TASK,
];

use crate::bindings::ped_position_ped_out_of_collision;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_world::bindings::vector_add_assign;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use sa_world::bindings::world_test_sphere_against_world;
use sa_world::bindings::vector_scale;
orig! {
    /// `CEntity` vtable +0x34 (the collision test used by `PositionPedOutOfCollision`, one bool argument)
    fn v_entity_test_collision(e: GPtr<u8>, b: u32) -> u8 = thiscall vslot 0x34 => unported;
}

/// `CTaskSimpleCarSetPedOut::PositionPedOutOfCollision(CPed*, CVehicle*, int32 door)` (0x6479B0, cdecl).
/// Vehicle = the argument or the ped's (+0x58C); none: return. Heading `h` = `atan2(-fwd.x, fwd.y)` of the
/// vehicle matrix (stored f32; +0x10 without a matrix) into ped +0x55C, +0x558 and `SetRotateZOnly` (+0x10
/// without a ped matrix). Boats (+0x590 == 5): handling +0xCC bit 0x400 adds `up * [0x858B8C]` to the ped
/// matrix position (both matrices used without null checks); when the ped collides (vtable +0x34, arg 0):
/// with vehicle +0x42B bit 0x40 the ped is lowered by [0x858C24], and if it still collides raised again and
/// `CPed::PositionPedOutOfCollision(door, veh, true)`; otherwise it is moved back by `fwd * [0x858C24]` and
/// if it still collides moved forward by `0.3 * fwd` (`operator*` + `operator+=`) and
/// `PositionPedOutOfCollision(door, veh, true)`; not colliding (also after the move back): ped move speed =
/// vehicle move speed * [0x858C20], z -= [0x858B1C], +0x46C bit 0, and +0x568 = the vehicle (registered)
/// when empty. Other vehicles: `CWorld::pIgnoreEntity` [0xB7CD68] = veh; two `TestSphereAgainstWorld`
/// probes (radius 0.4) at the ped position with z -/+ [0x858CC4] count a hit other than vehicle +0xFC; a
/// blocked `GetIsLineOfSightClear(vehPos, pedPos, ...)` or a hit calls `PositionPedOutOfCollision(door,
/// veh, true)`; pIgnoreEntity = null.
// Not registered (PORT-AI-3): split L2 FAIL on every recording (window writes at 0x967F50, CCollision::ProcessColModels
// statics, differ), unresolved; was hooked with `addr = 0x6479B0, conv = cdecl, expect = "83 EC 0C 53 56"`.
pub fn car_set_ped_out_position_ped_out_of_collision_port(ped: Ped, veh: GPtr<u8>, door: u32) {
    let veh = if veh.is_null() {
        ped.vehicle().get().ptr()
    } else {
        veh
    };
    if veh.is_null() {
        return;
    }
    let vm = rd::<GPtr<u8>>(veh, 0x14);
    let h = if vm.is_null() {
        rd::<u32>(veh, 0x10)
    } else {
        f32_of(x(rd::<f32>(vm, 0x10)).fchs().fpatan(x(rd::<f32>(vm, 0x14)))).to_bits()
    };
    ped.aiming_rotation().bits().write(h);
    ped.current_rotation().bits().write(h);
    let pm = ped.matrix().get().ptr();
    if pm.is_null() {
        ped.placement().heading().bits().write(h);
    } else {
        matrix_set_rotate_z_only(pm, f32::from_bits(h));
    }
    if rd::<i32>(veh, 0x590) == 5 {
        let c5 = rdata::HALF.get();
        let c3 = rdata::THREE_TENTHS.get();
        if rd::<u32>(rd::<GPtr<u8>>(veh, 0x384), 0xCC) & 0x400 != 0 {
            let vm = rd::<GPtr<u8>>(veh, 0x14);
            let a = x(rd::<f32>(vm, 0x20)).fmul_m(c5);
            let b = x(rd::<f32>(vm, 0x24)).fmul_m(c5);
            let c = f32_of(x(rd::<f32>(vm, 0x28)).fmul_m(c5));
            let pm = ped.matrix().get();
            pm.pos().x().write(f32_of(a.fadd_m(pm.pos().x().read())));
            pm.pos().y().write(f32_of(b.fadd_m(pm.pos().y().read())));
            pm.pos().z().write(f32_of(x(c).fadd_m(pm.pos().z().read())));
        }
        if v_entity_test_collision(ped.ptr(), 0) != 0 {
            let pm = ped.matrix().get().ptr();
            if rd::<u8>(veh, 0x42B) & 0x40 != 0 {
                MatrixLink::from(pm).pos().z().write(f32_of(x(MatrixLink::from(pm).pos().z().read()).fsub_m(c3)));
                if v_entity_test_collision(ped.ptr(), 0) == 0 {
                    return;
                }
                let pm = ped.matrix().get();
                pm.pos().z().write(f32_of(x(pm.pos().z().read()).fadd_m(c3)));
                ped_position_ped_out_of_collision(ped.ptr(), door, veh, 1);
                return;
            }
            let a = x(MatrixLink::from(pm).forward().x().read()).fmul_m(c3);
            let b = x(MatrixLink::from(pm).forward().y().read()).fmul_m(c3);
            let c = f32_of(x(MatrixLink::from(pm).forward().z().read()).fmul_m(c3));
            MatrixLink::from(pm).pos().x().write(f32_of(x(MatrixLink::from(pm).pos().x().read()).fsub(a)));
            MatrixLink::from(pm).pos().y().write(f32_of(x(MatrixLink::from(pm).pos().y().read()).fsub(b)));
            MatrixLink::from(pm).pos().z().write(f32_of(x(MatrixLink::from(pm).pos().z().read()).fsub_m(c)));
            if v_entity_test_collision(ped.ptr(), 0) != 0 {
                let m = ped.matrix().get().ptr();
                let mut t = [0u32; 3];
                let r = vector_scale(buf(&mut t), f32::from_bits(0x3E99_999A), m.byte_add(0x10));
                vector_add_assign(m.byte_add(0x30), r);
                ped_position_ped_out_of_collision(ped.ptr(), door, veh, 1);
                return;
            }
        }
        let c9 = rdata::NINE_TENTHS.get();
        let mx = f32_of(x(rd::<f32>(veh, 0x44)).fmul_m(c9));
        let my = f32_of(x(rd::<f32>(veh, 0x48)).fmul_m(c9));
        let mz = f32_of(x(rd::<f32>(veh, 0x4C)).fmul_m(c9));
        ped.move_speed().x().write(mx);
        ped.move_speed().y().write(my);
        ped.move_speed().z().write(mz);
        ped.move_speed().z().write(f32_of(x(ped.move_speed().z().read()).fsub_m(rdata::ONE_TENTH.get())));
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 1));
        if !ped.standing_on_entity().is_some() {
            ped.standing_on_entity().write(veh.into());
            entity_register_reference(veh.into(), ped.standing_on_entity().ptr());
        }
        return;
    }
    g::<u32>(0xB7CD68).write(veh.addr() as u32);
    let mut hit = false;
    let dz = rdata::ONE_FIFTH.get();
    for up in [false, true] {
        let p = ent_pos(ped.ptr());
        let y = f32_of(x(rd::<f32>(p, 4))).to_bits();
        let z = x(rd::<f32>(p, 8));
        let z = f32_of(if up { z.fadd_m(dz) } else { z.fsub_m(dz) }).to_bits();
        let e = world_test_sphere_against_world(sa_math::vector::CVector::new(f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(y), f32::from_bits(z)), f32::from_bits(0x3ECC_CCCD), veh.addr() as u32, 1, 1, 0, 0, 0, 0);
        if !e.is_null() && e != rd::<GPtr<u8>>(veh, 0xFC) {
            hit = true;
        }
    }
    let pp = ent_pos(ped.ptr());
    let vp = ent_pos(veh);
    if world_get_is_line_of_sight_clear(vp, pp, 1, 0, 0, 1, 0, 0, 0) == 0 || hit {
        ped_position_ped_out_of_collision(ped.ptr(), door, veh, 1);
    }
    g::<u32>(0xB7CD68).write(0);
}

use crate::bindings::car_enter_exit_car_has_door_to_close;
use sa_world::bindings::car_enter_exit_is_room_for_ped_to_leave_car;
use crate::bindings::leave_car_create_sub_task as leave_car_create_sub_task_orig;
use sa_pop::bindings::vehicle_is_driver;
use crate::bindings::vehicle_is_passenger;
use sa_world::bindings::ped_set_ped_state;
use crate::views::TaskManager;
use crate::views::{TaskComplexLeaveCar, TaskSimpleCarWaitToSlowDown};
use sa_core::view::View;
use sa_core::rdata;
use sa_core::timer::TIME_STEP;
use sa_world::views::Ped;
use sa_world::views::PedFlags;
use crate::views::{TaskSimpleCarGetOut, TaskSimpleCarJumpOut};
orig! {
    /// 0x646CF0 (cdecl `(CVehicle*, int32 door, bool* in, bool* out)`: the door-in-use check of the leave-car task)
    fn car_door_in_use_646cf0(v: GPtr<u8>, door: u32, a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x646CF0 => unported;
    /// `CTaskComplexLeaveCar` 0x63BA00 (`SetVehicleFlags(CPed*)`, `ret 4`)
    fn leave_car_set_vehicle_flags(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x63BA00 => unported;
    /// `CTaskComplexLeaveCar` 0x63BAE0 (`CreateLineUpTask(CPed*)`, `ret 4`)
    fn leave_car_create_line_up_task(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x63BAE0 => unported;
}

/// `CTaskComplexLeaveCar::CreateNextSubTask(CPed*)` (0x6419F0). `C(x)` = `CreateSubTask(x, ped)` through the
/// original address (0x516 gives null). By the sub-task type (queried once): 0xCA, 0xD4 -> C(0x516); 0xCE ->
/// in a vehicle C(0x330) else C(0x516); 0x2CC -> +0x1A (die) ? C(0xD4) : C(0x516); 0x326 -> +0x24 = 0xF,
/// C(0x330); 0x2CF -> not in a vehicle C(0x516); neither passenger nor driver: clear bit 8 of +0x46C, C(0x516);
/// else `ComputeTargetDoor`, the door check 0x646CF0(veh, door, &in, &out) (in = the high byte of the slot
/// holding the pushed ECX, out = the low byte of the ped argument slot, both zeroed first) and unless +0x19
/// (force): out ? C(0x32A) : in ? C(0x516) : C(0x329); with force C(0x329). 0x329: the vehicle cannot step out
/// (`CanPedStepOutCar(false)`) -> flags, state 0, C(0x32E); room at the door -> OUT; else an alternative door
/// (8 -> 10, 9 -> 11, 10 -> 8, 11 -> 9, others 0; occupied seats or getting-in bits +0x486 force out, bikes
/// and handling bit 9 skip that test for 10/11), no room there or (handling bit 15, automobile, no car node
/// +0x648) -> FORCE, else door = alt and OUT. OUT: flags, state 0, +0x1A ? C(0x337) : line-up + C(0x32D).
/// FORCE: flags, state 0, line-up, C(0x32F). 0x32A -> C(0x329). 0x32D -> line-up +0x14 = 2; unless forced
/// with vehicle +0x4F8 == 1, a door to close gives C(0x326); else automobiles with a door to close bump the
/// door status when it is 0 or 2; C(0x330). 0x32E -> die: +0x24 = 0xF, +0x28 = 1000.0, +0x2C = 0.5, C(0xD4);
/// no vehicle / bike / +0x594 == 2: C(0x516); in air (+0x30) or drowning (+0x470 bit 0x80000): C(0x330); else
/// ClearFlags and C(0xCE). 0x32F -> C(0x330). 0x330 -> die ? C(0xD4) : C(0x516). 0x337 -> +0x24 = 0x24,
/// +0x28 = 1000.0, +0x2C = 0.5, vehicle +0x4F8 5 -> 1, C(0xD4). Other types: null.
#[hook(addr = 0x6419F0, conv = thiscall, name = "CTaskComplexLeaveCar::CreateNextSubTask", expect = "51 53 56 8B F1")]
pub fn leave_car_create_next_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_leave_car = TaskComplexLeaveCar::from(this);
    let c = |ty: i32| leave_car_create_sub_task_orig(this, ty, ped.ptr());
    let veh = || GPtr::<u8>::from(task_complex_leave_car.target_vehicle().read());
    let in_veh = || ped.ped_flags().read().bits() & 0x100 != 0;
    let die = || task_complex_leave_car.die().read_raw() != 0;
    let force = |this: GPtr<u8>| {
        leave_car_set_vehicle_flags(this, ped.ptr());
        ped_set_ped_state(ped.ptr(), 0);
        leave_car_create_line_up_task(this, ped.ptr());
        leave_car_create_sub_task_orig(this, 0x32F, ped.ptr())
    };
    let door_status_bump = |this: GPtr<u8>| {
        let dm = || rd::<GPtr<u8>>(this, 0xC).byte_add(0x5A0);
        if damage_manager_get_door_status(dm(), rd::<u32>(this, 0x10)) == 0
            || damage_manager_get_door_status(dm(), rd::<u32>(this, 0x10)) == 2
        {
            let s = damage_manager_get_door_status(dm(), rd::<u32>(this, 0x10));
            damage_manager_set_door_status(dm(), rd::<u32>(this, 0x10), s.wrapping_add(1));
        }
    };
    match v_get_task_type(GPtr::<u8>::from(task_complex_leave_car.sub_task().read())) {
        0xCA | 0xD4 => c(0x516),
        0xCE => c(if in_veh() { 0x330 } else { 0x516 }),
        0x2CC => c(if die() { 0xD4 } else { 0x516 }),
        0x326 => {
            task_complex_leave_car.die_anim_id().write(0xf);
            c(0x330)
        }
        0x2CF => {
            if !in_veh() {
                return c(0x516);
            }
            if vehicle_is_passenger(ped.vehicle().get().ptr(), ped.ptr()) == 0
                && vehicle_is_driver(ped.vehicle().get().ptr(), ped.ptr()) == 0
            {
                ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FEFF));
                return c(0x516);
            }
            leave_car_compute_target_door(this, ped.ptr());
            // [0] = the pushed-ECX slot (its byte 3 is `in`), [1] = the ped argument slot (its byte 0 is `out`)
            let mut l = [
                (this.addr() as u32) & 0x00FF_FFFF,
                (ped.ptr().addr() as u32) & 0xFFFF_FF00,
            ];
            let p = buf(&mut l);
            car_door_in_use_646cf0(veh(), task_complex_leave_car.target_door().read() as u32, p.byte_add(3), p.byte_add(4));
            if task_complex_leave_car.force_get_out().read_raw() != 0 {
                return c(0x329);
            }
            if rd::<u8>(p, 4) != 0 {
                return c(0x32A);
            }
            c(if rd::<u8>(p, 3) != 0 { 0x516 } else { 0x329 })
        }
        0x329 => {
            if v_vehicle_can_ped_step_out_car(veh(), 0) == 0 {
                leave_car_set_vehicle_flags(this, ped.ptr());
                ped_set_ped_state(ped.ptr(), 0);
                return c(0x32E);
            }
            if car_enter_exit_is_room_for_ped_to_leave_car(veh(), task_complex_leave_car.target_door().read() as u32 as i32, GPtr::NULL) == 0 {
                let v = veh();
                let bike_or_bit9 =
                    || rd::<i32>(v, 0x590) == 9 || (rd::<u32>(rd::<GPtr<u8>>(v, 0x384), 0xCC) >> 9) & 1 != 0;
                let busy = |seat: isize, bit: u8| rd::<u32>(v, seat) != 0 || rd::<u8>(v, 0x486) & bit != 0;
                let alt: u32 = match task_complex_leave_car.target_door().read() {
                    8 => {
                        if busy(0x460, 1) {
                            return force(this);
                        }
                        10
                    }
                    9 => {
                        if busy(0x468, 2) {
                            return force(this);
                        }
                        11
                    }
                    10 => {
                        if !bike_or_bit9() && busy(0x464, 4) {
                            return force(this);
                        }
                        8
                    }
                    11 => {
                        if !bike_or_bit9() && busy(0x46C, 8) {
                            return force(this);
                        }
                        9
                    }
                    _ => 0,
                };
                if car_enter_exit_is_room_for_ped_to_leave_car(veh(), alt as i32, GPtr::NULL) == 0 {
                    return force(this);
                }
                let v = veh();
                if rd::<u32>(rd::<GPtr<u8>>(v, 0x384), 0xCC) & 0x8000 != 0
                    && rd::<u32>(v, 0x590) == 0
                    && rd::<u32>(v, 0x648 + alt as isize * 4) == 0
                {
                    return force(this);
                }
                task_complex_leave_car.target_door().write(alt as i32);
            }
            leave_car_set_vehicle_flags(this, ped.ptr());
            ped_set_ped_state(ped.ptr(), 0);
            if die() {
                return c(0x337);
            }
            leave_car_create_line_up_task(this, ped.ptr());
            c(0x32D)
        }
        0x32A => c(0x329),
        0x32D => {
            task_complex_leave_car.task_utility_line_up_ped_with_car().get().door_open_pos_type().write(2);
            if (task_complex_leave_car.force_get_out().read_raw() == 0 || rd::<i32>(veh(), 0x4F8) != 1)
                && car_enter_exit_car_has_door_to_close(veh(), task_complex_leave_car.target_door().read() as u32) != 0
            {
                return c(0x326);
            }
            if rd::<u32>(veh(), 0x590) == 0
                && car_enter_exit_car_has_door_to_close(veh(), task_complex_leave_car.target_door().read() as u32) != 0
            {
                door_status_bump(this);
            }
            c(0x330)
        }
        0x32E => {
            if die() {
                task_complex_leave_car.die_anim_id().write(0xf);
                task_complex_leave_car.die_anim_blend_delta().write(1000.0);
                task_complex_leave_car.die_anim_speed().write(0.5);
                return c(0xD4);
            }
            let v = veh();
            if v.is_null() || rd::<i32>(v, 0x590) == 9 || rd::<i32>(v, 0x594) == 2 {
                return c(0x516);
            }
            if task_complex_leave_car.is_in_air().read_raw() != 0 || ped.ped_flags2().read().bits() & 0x8_0000 != 0 {
                return c(0x330);
            }
            TaskComplexLeaveCar::from(this).clear_flags();
            c(0xCE)
        }
        0x32F => c(0x330),
        0x330 => c(if die() { 0xD4 } else { 0x516 }),
        0x337 => {
            task_complex_leave_car.die_anim_id().write(0x24);
            task_complex_leave_car.die_anim_blend_delta().write(1000.0);
            task_complex_leave_car.die_anim_speed().write(0.5);
            let v = veh();
            if !v.is_null() && rd::<i32>(v, 0x4F8) == 5 {
                wr::<u32>(v, 0x4F8, 1);
            }
            c(0xD4)
        }
        _ => GPtr::NULL,
    }
}
