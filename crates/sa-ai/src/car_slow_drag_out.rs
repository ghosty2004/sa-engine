//! Car-jacking ("slow" drag-out) tasks: the jacker's `CTaskSimpleCarSlowDragPedOut` and the victim's
//! `CTaskComplexCarSlowBeDraggedOutAndStandUp` → `CTaskComplexCarSlowBeDraggedOut` → `CTaskSimpleCarSlowBeDraggedOut` /
//! `CTaskSimpleCarSetPedSlowDraggedOut`, plus `SayJacking` (batch `carjack-1`). Ported from the 1.0 US bytes
//! (gta-reversed as a reading aid; the bytes win where they differ, noted per function). Unverified
//! (docs/verify/HOWTO.md). Field offsets:
//! - `CTaskSimpleCarSlowDragPedOut` (0x20): +8 anim finished, +0xC assoc, +0x10 vehicle, +0x14 door, +0x18 line-up.
//! - `CTaskSimpleCarSlowBeDraggedOut`: +8 finished, +0xC assoc, +0x10 vehicle, +0x14 door, +0x18 open-door flag,
//!   +0x19 anim flag (assoc flag 0x800), +0x1C line-up.
//! - `CTaskSimpleCarSetPedSlowDraggedOut` (0x10): +8 vehicle, +0xC door.
//! - `CTaskComplexCarSlowBeDraggedOut`: +8 sub-task, +0xC vehicle, +0x10 door, +0x14 dragged by self, +0x18 line-up.
//! - `CTaskComplexCarSlowBeDraggedOutAndStandUp`: +8 sub-task, +0xC vehicle, +0x10 door.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use crate::bindings::car_enter_exit_compute_door_flag;
use sa_world::bindings::car_enter_exit_compute_passenger_index_from_car_door as compute_passenger_index_from_car_door;
use sa_world::bindings::car_enter_exit_is_room_for_ped_to_leave_car;
use crate::bindings::car_enter_exit_remove_car_sit_anim;
use sa_core::bindings::clump_get_association as rp_anim_blend_clump_get_association;
use crate::bindings::damage_get_door_status_component as damage_manager_get_door_status;
use crate::bindings::damage_manager_set_door_status;
use crate::bindings::line_up_ped_with_car_ctor as line_up_ctor;
use sa_world::bindings::ped_placement_find_z_coor_for_ped;
use crate::bindings::ped_position_ped_out_of_collision;
use crate::bindings::ped_replace_weapon_when_exiting_vehicle;
use crate::bindings::ped_set_radio_station;
use crate::bindings::ped_update_stat_leaving_vehicle;
use crate::bindings::say_jacked;
use crate::bindings::slow_be_dragged_out_compute_anim_id;
use sa_anim::bindings::vehicle_anim_group_get_group;
use sa_core::bindings::find_player_ped;
use sa_stream::bindings::ped_is_player;
use sa_anim::bindings::anim_door_offsets as vehicle_anim_group_compute_anim_door_offsets;
use sa_world::bindings::get_vehicle_type_for_audio as vehicle_audio_get_vehicle_type_for_audio;
use sa_world::bindings::is_law_enforcement_vehicle as vehicle_is_law_enforcement_vehicle;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::ped_audio_add_audio_event;
use sa_world::bindings::ped_restart_non_partial_anims;
use sa_world::bindings::ped_say;
use sa_world::bindings::player_on_foot_ctor;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::vehicle_audio_player_about_to_exit_as_driver;
use sa_world::bindings::vehicle_change_law_enforcer_state;
use sa_world::bindings::vehicle_remove_driver;
use sa_world::bindings::vehicle_remove_passenger;
use sa_world::bindings::wander_get_wander_task_by_ped_type;
use crate::bindings::say_jacking_o;
use crate::bindings::slow_drag_ped_out_compute_anim_id as slow_drag_ped_out_compute_anim_id_o;
use sa_core::bindings::car_set_ped_out_ctor;
use sa_core::bindings::crt_new as operator_new;
use sa_world::views::PedFlags3;
use sa_world::views::PedFlags;
use sa_core::views::EntityFlags;
use sa_core::views::MatrixLink;
use sa_anim::views::AnimBlendAssociation;
orig! {
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CVehicle::ProcessOpenDoor(CPed*, uint32 door, uint32 group, uint32 anim, float time)` (vtable +0x70)
    fn v_vehicle_process_open_door(v: GPtr<u8>, ped: GPtr<u8>, door: u32, group: u32, anim: u32, time: u32) = thiscall vslot 0x70 => unported;
    /// `CPed::SetMoveAnim` (vtable +0x5C)
    fn v_ped_set_move_anim(p: GPtr<u8>) = thiscall vslot 0x5C => unported;
    /// `CTaskSimpleCarSlowDragPedOut::StartAnim(const CPed*)` (0x64C010, `ret 4`)
    fn slow_drag_ped_out_start_anim(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64C010 => unported;
    /// `CTaskSimpleCarSlowBeDraggedOut::StartAnim(const CPed*)` (0x64C190, `ret 4`)
    fn slow_be_dragged_out_start_anim_o(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64C190 => slow_be_dragged_out_start_anim;
    /// `CAEPedSpeechAudioEntity` vtable +0x1C (the jacked ped's speech entity, a bool)
    fn v_speech_1c(s: GPtr<u8>) -> u8 = thiscall vslot 0x1C => unported;

    /// `CTaskSimpleCarSlowBeDraggedOut::Constructor(veh, door, lineUp, flag)` (0x648230, `ret 0x10`)
    fn slow_be_dragged_out_ctor(t: GPtr<u8>, veh: u32, door: u32, line_up: u32, flag: u32) -> GPtr<u8> = thiscall 0x648230 => unported;
    /// `CTaskSimpleCarSetPedSlowDraggedOut::Constructor(veh, door)` (0x6483B0, `ret 8`)
    fn set_ped_slow_dragged_out_ctor(t: GPtr<u8>, veh: u32, door: u32) -> GPtr<u8> = thiscall 0x6483B0 => unported;
    /// `CTaskSimpleCarFallOut::Constructor(veh, door, lineUp)` (0x648D60, `ret 0xC`)
    fn car_fall_out_ctor(t: GPtr<u8>, veh: u32, door: u32, line_up: u32) -> GPtr<u8> = thiscall 0x648D60 => unported;
    /// `CTaskComplexCarSlowBeDraggedOut::CreateSubTask(int32 type)` (0x64C6A0, `ret 4`)
    fn complex_slow_be_dragged_out_create_sub_task_o(t: GPtr<u8>, ty: u32) -> GPtr<u8> = thiscall 0x64C6A0 => complex_slow_be_dragged_out_create_sub_task;
    /// `CTaskComplexCarSlowBeDraggedOutAndStandUp::CreateSubTask(int32 type, CPed*)` (0x648710, `ret 8`)
    fn stand_up_create_sub_task(t: GPtr<u8>, ty: u32, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x648710 => unported;
    /// `CPed::CalculateNewOrientation` (0x5E52E0)
    fn ped_calculate_new_orientation(p: GPtr<u8>) = thiscall 0x5E52E0 => unported;
}

/// `CVehicleAnimGroup` array (`CVehicleAnimGroupData::m_vehicleAnimGroups`, 0x94 bytes each).
const VEH_ANIM_GROUPS: usize = 0xC1CDC0;
/// `CCarEnterExit::ms_vecPedGetUpAnimOffset` (CVector)
const PED_GET_UP_ANIM_OFFSET: usize = 0xC18C3C;
/// The be-dragged-out time after which the line-up utility stops (1.7)
const BE_DRAGGED_OUT_LINE_UP_TIME: usize = 0x859B58;
/// `TARGET_DOOR_DRIVER` / `TARGET_DOOR_FRONT_RIGHT`
const DOOR_DRIVER: u32 = 10;
const DOOR_FRONT_RIGHT: u32 = 8;

use sa_core::field::ptr_of as buf;
use crate::views::TaskManager;
use crate::views::{TaskComplexCarSlowBeDraggedOut, TaskSimpleCarSlowDragPedOut};
use sa_core::view::View;
use sa_world::views::{Ped, Vehicle};
use crate::views::{TaskComplexCarSlowBeDraggedOutAndStandUp, TaskSimpleCarSetPedSlowDraggedOut, TaskSimpleCarSlowBeDraggedOut};

/// The vehicle's anim group byte: handling (+0x384) +0xDE.
fn anim_group_byte(veh: Vehicle) -> u32 {
    u32::from(rd::<u8>(veh.handling_data().read(), 0xDE))
}

/// The vehicle's `CVehicleAnimGroup`.
fn anim_group(veh: GPtr<u8>) -> GPtr<u8> {
    GPtr::from_addr(VEH_ANIM_GROUPS + anim_group_byte(veh.into()) as usize * 0x94)
}

/// Coach (0x67), tank (0x70), or bus (0x68) through the front-right door: nobody is dragged out of these
/// (`anim group byte + 0x58` compared, as the originals do).
fn no_drag_out(veh: GPtr<u8>, door: u32) -> bool {
    let g = anim_group_byte(veh.into()) + 0x58;
    g == 0x67 || g == 0x70 || door == DOOR_FRONT_RIGHT && g == 0x68
}

/// `CTaskSimpleCarSlowDragPedOut::ComputeAnimID_Wrapper(int32* group, int32* anim)` (0x648100, `ret 8`): by door
/// (+0x14) 8/9 → anim 0x16D, 10/11 → 0x16C, 18 → 0x16E, any other door leaves `*anim` as it is; then `*group =
/// GetGroup(*anim)` of the vehicle's (+0x10) anim group.
#[hook(addr = 0x648100, conv = thiscall, name = "CTaskSimpleCarSlowDragPedOut::ComputeAnimID_Wrapper", expect = "8B 41 14 8B 54 24 08",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn slow_drag_ped_out_compute_anim_id(this: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>) {
    let task_simple_car_slow_drag_ped_out = TaskSimpleCarSlowDragPedOut::from(this);
    match task_simple_car_slow_drag_ped_out.target_door().read() as u32 {
        8 | 9 => wr::<u32>(anim, 0, 0x16D),
        10 | 11 => wr::<u32>(anim, 0, 0x16C),
        18 => wr::<u32>(anim, 0, 0x16E),
        _ => {}
    }
    let veh = GPtr::<u8>::from(task_simple_car_slow_drag_ped_out.vehicle().read());
    let gid = vehicle_anim_group_get_group(anim_group(veh), rd::<u32>(anim, 0) as i32) as u32;
    wr::<u32>(group, 0, gid);
}

/// `CTaskSimpleCarSlowDragPedOut::FinishAnimCarSlowDragPedOutCB(CAnimBlendAssociation*, void* task)` (0x648180,
/// cdecl): +8 = 1, +0xC = NULL; with a vehicle: `ComputeAnimID(&group, &anim)` (anim in the task argument slot,
/// so it stays the task pointer for a door outside the table; group in the slot of the pushed ECX, always
/// written) and `veh->ProcessOpenDoor(NULL, door, group, anim, 1.0)`; then an automobile (+0x590 == 0) whose
/// door status (damage manager +0x5A0) is 0 or 2 gets status + 1.
#[hook(addr = 0x648180, conv = cdecl, name = "CTaskSimpleCarSlowDragPedOut::FinishAnimCarSlowDragPedOutCB", expect = "51 56 8B 74 24 10",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn slow_drag_ped_out_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    wr::<u8>(task, 8, 1);
    wr::<u32>(task, 0xC, 0);
    if !rd::<GPtr<u8>>(task, 0x10).is_null() {
        let mut l = [0u32, task.addr() as u32];
        let p = buf(&mut l);
        slow_drag_ped_out_compute_anim_id_o(task, p, p.byte_add(4));
        let v = rd::<GPtr<u8>>(task, 0x10);
        v_vehicle_process_open_door(v, GPtr::NULL, rd::<u32>(task, 0x14), l[0], l[1], 0x3F80_0000);
    }
    let v = rd::<GPtr<u8>>(task, 0x10);
    if v.is_null() || rd::<u32>(v, 0x590) != 0 {
        return;
    }
    let dm = |t: GPtr<u8>| rd::<GPtr<u8>>(t, 0x10).byte_add(0x5A0);
    let st = damage_manager_get_door_status(dm(task), rd::<u32>(task, 0x14));
    if st == 0 || damage_manager_get_door_status(dm(task), rd::<u32>(task, 0x14)) == 2 {
        let st = damage_manager_get_door_status(dm(task), rd::<u32>(task, 0x14));
        damage_manager_set_door_status(dm(task), rd::<u32>(task, 0x14), st.wrapping_add(1));
    }
}

#[hook]
impl TaskSimpleCarSlowDragPedOut {
    /// `CTaskSimpleCarSlowDragPedOut::ProcessPed(CPed*)` (0x64E060). Finished (+8) or no vehicle: true; a vehicle nobody
    /// is dragged out of (coach, tank, bus by the front-right door): true. Without an assoc: `StartAnim(ped)`; then the
    /// jacked ped (the driver for door 10, else the passenger of `ComputePassengerIndexFromCarDoor`) and `rand() &
    /// 0x3FF` (call site 0x64E0EF): above 0x200 `SayJacking(ped, jacked, veh, 0)`, failing that `SayJacked(jacked, veh,
    /// 0)`; else the other way round. Always: `ComputeAnimID(&group, &anim)` (anim in the ped argument slot, group in
    /// the pushed-ECX slot = `this`) and `veh->ProcessOpenDoor(ped, door, group, anim, assoc time +0x20)`; false.
    #[hook(addr = 0x64E060, conv = thiscall, name = "CTaskSimpleCarSlowDragPedOut::ProcessPed", expect = "51 56 8B F1 8A 46 08",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "carjack")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        if self.anim_finished().read() {
            return 1;
        }
        let veh = self.vehicle().get().ptr();
        if veh.is_null() || no_drag_out(veh, self.target_door().read() as u32) {
            return 1;
        }
        if !self.anim_assoc().is_some() {
            slow_drag_ped_out_start_anim(self.ptr(), ped);
            let veh = self.vehicle().get().ptr();
            if !veh.is_null() {
                let door = self.target_door().read() as u32;
                let jacked = if door == DOOR_DRIVER {
                    GPtr::<u8>::from(Vehicle::from(veh).driver().read())
                } else {
                    let i = compute_passenger_index_from_car_door(veh, door as i32);
                    let v = self.vehicle().get().ptr();
                    rd::<GPtr<u8>>(v, (0x464 + i.wrapping_mul(4)) as isize)
                };
                if !jacked.is_null() {
                    if at_site(0x64E0EF, rand) & 0x3FF > 0x200 {
                        if say_jacking_o(ped, jacked, self.vehicle().get().ptr(), 0) == 0 {
                            say_jacked(jacked, self.vehicle().get().ptr(), 0);
                        }
                    } else if say_jacked(jacked, self.vehicle().get().ptr(), 0) == 0 {
                        say_jacking_o(ped, jacked, self.vehicle().get().ptr(), 0);
                    }
                }
            }
        }
        // [0] = group (the pushed-ECX slot = this), [1] = anim (the ped argument slot)
        let mut l = [self.ptr().addr() as u32, ped.addr() as u32];
        let p = buf(&mut l);
        slow_drag_ped_out_compute_anim_id_o(self.ptr(), p, p.byte_add(4));
        let time = self.anim_assoc().get().current_time().bits().read();
        let v = self.vehicle().get().ptr();
        v_vehicle_process_open_door(v, ped, self.target_door().read() as u32, l[0], l[1], time);
        0
    }
}

/// `SayJacking(CPed* jacker, CPed* jacked, CVehicle*, uint32 offset)` (0x6497F0, cdecl): by the vehicle's audio type
/// (`GetVehicleTypeForAudio`, 16 bits, asked twice): 1 → the jacker says 0x79; 0 → 0x7A when the jacked ped's speech
/// entity (+0x294) answers true through its vtable +0x1C, else 0x7B; others → 0x7C (`Say(id, offset, 1.0, 0, 0,
/// 0)`). True when `Say` returned other than -1 (16 bits).
#[hook(addr = 0x6497F0, conv = cdecl, name = "SayJacking", expect = "56 8B 74 24 10",
       route = "L2", hazards = "ax-al-return", recs = "carjack")]
pub fn say_jacking(jacker: GPtr<u8>, jacked: GPtr<u8>, veh: GPtr<u8>, offset: u32) -> u8 {
    let audio = veh.byte_add(0x138);
    let id = if vehicle_audio_get_vehicle_type_for_audio(audio) as u16 == 1 {
        0x79
    } else if vehicle_audio_get_vehicle_type_for_audio(audio) as u16 == 0 {
        if v_speech_1c(jacked.byte_add(0x294)) != 0 { 0x7A } else { 0x7B }
    } else {
        0x7C
    };
    u8::from((ped_say(jacker, id, offset, f32::from_bits(0x3F80_0000), 0, 0, 0) as u32) as u16 != 0xFFFF)
}

/// `CTaskSimpleCarSlowBeDraggedOut::StartAnim(const CPed*)` (0x64C190): `RemoveCarSitAnim(ped)`; `ComputeAnimID(&group,
/// &anim)` (anim in the ped argument slot, group in the pushed-ECX slot = `this`); +0xC = `BlendAnimation(clump,
/// group, anim, 1000.0)` with finish callback 0x6483A0 (data = this); +0x19 = assoc flag 0x800 (+0x2E).
#[hook(addr = 0x64C190, conv = thiscall, name = "CTaskSimpleCarSlowBeDraggedOut::StartAnim", expect = "51 56 57 8B 7C 24 10",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn slow_be_dragged_out_start_anim(this: GPtr<u8>, ped: Ped) {
    let task_simple_car_slow_be_dragged_out = TaskSimpleCarSlowBeDraggedOut::from(this);
    car_enter_exit_remove_car_sit_anim(ped.ptr());
    let mut l = [this.addr() as u32, ped.ptr().addr() as u32];
    let p = buf(&mut l);
    slow_be_dragged_out_compute_anim_id(this, p, p.byte_add(4));
    let a = anim_blend_animation(ped.rw_object().read(), l[0], l[1], f32::from_bits(0x447A_0000));
    task_simple_car_slow_be_dragged_out.anim().set_raw(a);
    anim_set_finish_callback(a, 0x6483A0, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
    let f = task_simple_car_slow_be_dragged_out.anim().get().flags().read().bits();
    task_simple_car_slow_be_dragged_out.front_anim().write_raw(((f >> 11) & 1) as u8);
}

#[hook]
impl TaskSimpleCarSlowBeDraggedOut {
    /// `CTaskSimpleCarSlowBeDraggedOut::ProcessPed(CPed*)` (0x64E180). No vehicle (+0x10): true. Finished (+8): true when
    /// the ped's clump already plays anim 0x27 or 0x24; else blends (group 0) 0x27 when +0x19 is set, else 0x24 (delta
    /// 1000.0); false. No assoc yet: `StartAnim(ped)`; false. A ped no longer in a vehicle (+0x46C bit 8): true. Else:
    /// assoc time > [0x859B58] (fcomp, NaN not) sets the line-up's (+0x1C) +0x14 to 2; with +0x18: `ComputeAnimID(&group,
    /// &anim)` (group in the pushed-ECX slot = `this`, anim in the ped argument slot) and `veh->ProcessOpenDoor(ped,
    /// door, group, anim, time)`; false.
    #[hook(addr = 0x64E180, conv = thiscall, name = "CTaskSimpleCarSlowBeDraggedOut::ProcessPed", expect = "51 56 8B F1 8B 46 10",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "carjack")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if !self.vehicle().is_some() {
            return 1;
        }
        if self.has_anim_finished().read() {
            if !rp_anim_blend_clump_get_association(ped.rw_object().read(), 0x27).is_null()
                || !rp_anim_blend_clump_get_association(ped.rw_object().read(), 0x24).is_null()
            {
                return 1;
            }
            let id = if self.front_anim().read() { 0x27 } else { 0x24 };
            anim_blend_animation(ped.rw_object().read(), 0, id, f32::from_bits(0x447A_0000));
            return 0;
        }
        let a = self.anim().get().ptr();
        if a.is_null() {
            slow_be_dragged_out_start_anim_o(self.ptr(), ped.ptr());
            return 0;
        }
        if ped.ped_flags().read().bits() & 0x100 == 0 {
            return 1;
        }
        if x(AnimBlendAssociation::from(a).current_time().read()).fcom(x(g::<f32>(BE_DRAGGED_OUT_LINE_UP_TIME).read())) == Cmp::Greater {
            wr::<u32>(self.line_up_utility().read().into(), 0x14, 2);
        }
        if self.is_dragged_by_self().read() {
            let mut l = [self.ptr().addr() as u32, ped.ptr().addr() as u32];
            let p = buf(&mut l);
            slow_be_dragged_out_compute_anim_id(self.ptr(), p, p.byte_add(4));
            let time = self.anim().get().current_time().bits().read();
            let v = GPtr::<u8>::from(self.vehicle().read());
            v_vehicle_process_open_door(v, ped.ptr(), self.door().read() as u32, l[0], l[1], time);
        }
        0
    }
}

#[hook]
impl TaskSimpleCarSetPedSlowDraggedOut {
    /// `CTaskSimpleCarSetPedSlowDraggedOut::ProcessPed(CPed*)` (0x64C220). No ped vehicle (+0x58C) or no task vehicle
    /// (+8): true. `ComputeDoorFlag(veh, door, true)` (result unused). The driver (+0x460): `RemoveDriver(true)`, door
    /// lock (+0x4F8) 5 → 1, a cop (+0x598 == 6) in a law-enforcement vehicle → `ChangeLawEnforcerState(false)`; else every
    /// passenger seat (+0x464, count byte +0x488) holding the ped → `RemovePassenger(ped)`. The ped leaves the vehicle
    /// (+0x46C bit 8 cleared) and gets a primary default task: a player → `CTaskSimplePlayerOnFoot`, created-by (+0x484)
    /// 2 → `CTaskSimpleStandStill(999999, true, false, 8.0)`, else `GetWanderTaskByPedType`. `RestartNonPartialAnims`,
    /// +0x1C |= 1, `UpdateStatLeavingVehicle`, `ReplaceWeaponWhenExitingVehicle`. Placement: `offset =
    /// (ComputeAnimDoorOffsets(6 for doors 8/9, else 5).xy - ms_vecPedGetUpAnimOffset.xy, 0)`, `Multiply3x3(ped
    /// matrix, offset)` + ped position, `FindZCoorForPed`, the move speed (+0x44) zeroed, the position written (matrix
    /// or placement). Heading: the *vehicle's* (`atan2(-fwd.x, fwd.y)` of its matrix, else its placement +0x10; gta-reversed
    /// reads the ped's) into +0x55C and +0x558, `CalculateNewOrientation`. No room to leave (`IsRoomForPedToLeaveCar(veh,
    /// door, &offset)`) → `PositionPedOutOfCollision(door, veh, true)`. +0x474 |= 8, state (+0x530) and move state
    /// (+0x538) 1, `SetMoveAnim` (vtable +0x5C); true.
    #[hook(addr = 0x64C220, conv = thiscall, name = "CTaskSimpleCarSetPedSlowDraggedOut::ProcessPed", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "ax-al-return,heap-writes,x87-transcendental", recs = "carjack")]
    #[allow(clippy::too_many_lines)]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        if ped_view.vehicle().bits().read() == 0 || !self.vehicle().is_some() {
            return 1;
        }
        car_enter_exit_compute_door_flag(GPtr::<u8>::from(self.vehicle().read()), self.door().read() as u32, 1);
        let veh = GPtr::<u8>::from(self.vehicle().read());
        if GPtr::<u8>::from(Vehicle::from(veh).driver().read()) == ped {
            vehicle_remove_driver(veh, 1);
            let v = self.vehicle().get();
            if v.door_lock().read() as u32 == 5 {
                v.door_lock().write(1);
            }
            if ped_view.ped_type().read() as u32 == 6 && vehicle_is_law_enforcement_vehicle(GPtr::<u8>::from(self.vehicle().read())) != 0 {
                vehicle_change_law_enforcer_state(GPtr::<u8>::from(self.vehicle().read()), 0);
            }
        } else if Vehicle::from(veh).max_passengers().read() != 0 {
            let mut i = 0u32;
            let mut v = veh;
            loop {
                if rd::<GPtr<u8>>(v, (0x464 + i * 4) as isize) == ped {
                    vehicle_remove_passenger(v, ped);
                }
                v = GPtr::<u8>::from(self.vehicle().read());
                i += 1;
                if i >= u32::from(Vehicle::from(v).max_passengers().read()) {
                    break;
                }
            }
        }
        ped_view.ped_flags().update(|f| f - PedFlags::IN_VEHICLE);
        // the intelligence (+0x47C) is read after the task is built, except on the wander path (read before it)
        let (task, intel) = if ped_is_player(ped) != 0 {
            let t = task_new(0x1C);
            let t = if t.is_null() { t } else { player_on_foot_ctor(t) };
            (t, ped_view.intelligence().read())
        } else if ped_view.created_by().read() == 2 {
            let t = task_new(0x20);
            let t = if t.is_null() { t } else { stand_still_ctor(t, 999_999, 1, 0, f32::from_bits(0x4100_0000)) };
            (t, ped_view.intelligence().read())
        } else {
            let intel = ped_view.intelligence().read();
            (wander_get_wander_task_by_ped_type(ped), intel)
        };
        TaskManager::from(intel.byte_add(4)).set_task(task.into(), 4, 0);
        ped_restart_non_partial_anims(ped);
        ped_view.flags().update(|f| f | EntityFlags::USES_COLLISION);
        ped_update_stat_leaving_vehicle(ped);
        ped_replace_weapon_when_exiting_vehicle(ped);

        let gx = g::<f32>(PED_GET_UP_ANIM_OFFSET).read();
        let gy = g::<f32>(PED_GET_UP_ANIM_OFFSET + 4).read();
        let pm = GPtr::<u8>::from(ped_view.matrix().read());
        let door = self.door().read() as u32;
        let mut door_off = [0u32; 3];
        vehicle_anim_group_compute_anim_door_offsets(
            anim_group(GPtr::<u8>::from(self.vehicle().read())),
            buf(&mut door_off),
            if door == 8 || door == 9 { 6 } else { 5 },
        );
        // offset = (door.x - getup.x, door.y - getup.y, 0)
        let mut offset = [
            f32_of(x(f32::from_bits(door_off[0])).fsub_m(gx)).to_bits(),
            f32_of(x(f32::from_bits(door_off[1])).fsub_m(gy)).to_bits(),
            0,
        ];
        let mut pos = [0u32; 3];
        multiply3x3(buf(&mut pos), pm, buf(&mut offset));
        let base = if ped_view.matrix().is_some() { GPtr::<u8>::from(ped_view.matrix().read()).byte_add(0x30) } else { ped.byte_add(4) };
        for (i, c) in pos.iter_mut().enumerate() {
            *c = f32_of(x(f32::from_bits(*c)).fadd_m(rd::<f32>(base, i as isize * 4))).to_bits();
        }
        ped_placement_find_z_coor_for_ped(GPtr::<u8>::cast::<f32>(buf(&mut pos)));
        ped_view.move_speed().x().write(0.0);
        ped_view.move_speed().y().write(0.0);
        ped_view.move_speed().z().write(0.0);
        let m = GPtr::<u8>::from(ped_view.matrix().read());
        if m.is_null() {
            ped_view.placement().posn().x().bits().write(pos[0]);
            ped_view.placement().posn().y().bits().write(pos[1]);
            ped_view.placement().posn().z().bits().write(pos[2]);
        } else {
            MatrixLink::from(m).pos().x().bits().write(pos[0]);
            ped_view.matrix().get().pos().y().bits().write(pos[1]);
            ped_view.matrix().get().pos().z().bits().write(pos[2]);
        }
        let veh = self.vehicle().get();
        let vm = GPtr::<u8>::from(veh.matrix().read());
        let h = if vm.is_null() {
            x(veh.placement().heading().read())
        } else {
            x(rd::<f32>(vm, 0x10)).fchs().fpatan(x(rd::<f32>(vm, 0x14)))
        };
        ped_view.aiming_rotation().write(f32_of(h));
        ped_view.current_rotation().write(f32_of(h));
        ped_calculate_new_orientation(ped);
        if car_enter_exit_is_room_for_ped_to_leave_car(GPtr::<u8>::from(self.vehicle().read()), (self.door().read() as u32) as i32, buf(&mut offset)) == 0 {
            ped_position_ped_out_of_collision(ped, self.door().read() as u32, GPtr::<u8>::from(self.vehicle().read()), 1);
        }
        ped_view.ped_flags3().update(|f| f | PedFlags3::HAS_JUST_LEFT_CAR);
        ped_view.ped_state().write(1);
        ped_view.swimming_move_state().write(1);
        v_ped_set_move_anim(ped);
        1
    }
}

#[hook]
impl TaskComplexCarSlowBeDraggedOut {
    /// `CTaskComplexCarSlowBeDraggedOut::CreateTaskUtilityLineUpPedWithCar(CPed*)` (0x648520): +0x18 = `new` (CRT, 0x1C)
    /// `CTaskUtilityLineUpPedWithCar((0, 0, 0), 0, 0, door +0x10)` (NULL when the allocation fails; the previous one is
    /// not freed, as the original).
    #[hook(addr = 0x648520, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOut::CreateTaskUtilityLineUpPedWithCar", expect = "6A FF 68 0B 29 84 00",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn create_task_utility_line_up_ped_with_car(self, _ped: GPtr<u8>) {
        let mut zero = [0u32; 3];
        let u = operator_new(0x1C);
        let r = if u.is_null() { u } else { line_up_ctor(u, buf(&mut zero), 0, 0, self.door().read() as u32) };
        wr::<GPtr<u8>>(self.ptr(), 0x18, r);
    }

    /// `CTaskComplexCarSlowBeDraggedOut::PrepareVehicleForPedExit(CPed*)` (0x6485A0): door 10 only: the vehicle's
    /// status bits (+0x36, high 5 bits) become 9 (`STATUS_FORCED_STOP`) when its driver exists and is a player, else 4
    /// (`STATUS_ABANDONED`).
    #[hook(addr = 0x6485A0, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOut::PrepareVehicleForPedExit", expect = "56 8B F1 83 7E 10 0A",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn prepare_vehicle_for_ped_exit(self, _ped: GPtr<u8>) {
        if self.door().read() as u32 != DOOR_DRIVER {
            return;
        }
        let d = GPtr::<u8>::from(self.vehicle().get().driver().read());
        let bits = if !d.is_null() && ped_is_player(d) != 0 { 0x48 } else { 0x20 };
        let v = GPtr::<u8>::from(self.vehicle().read());
        wr::<u8>(v, 0x36, (rd::<u8>(v, 0x36) & 7) | bits);
    }
}

/// `CTaskComplexCarSlowBeDraggedOut::CreateSubTask(int32 type)` (0x64C6A0, `ret 4`; entry `nop; jmp` into the
/// protection's relocated `mov eax, fs:[0]`): 0x335 → `CTaskSimpleCarSlowBeDraggedOut(veh, door, lineUp, flag +0x14)`,
/// 0x330 → `CTaskSimpleCarSetPedOut(veh, door, flag == 0)`, 0x336 → `CTaskSimpleCarSetPedSlowDraggedOut(veh, door)`,
/// 0x342 → `CTaskSimpleCarFallOut(veh, door, lineUp)`; 0x516 and a failed allocation → NULL; any other type → 0.
#[hook(addr = 0x64C6A0, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOut::CreateSubTask", expect = "90 E9 B7 70 DB FF",
       route = "L2", hazards = "heap-writes", recs = "carjack")]
pub fn complex_slow_be_dragged_out_create_sub_task(this: GPtr<u8>, ty: u32) -> GPtr<u8> {
    let task_complex_car_slow_be_dragged_out = TaskComplexCarSlowBeDraggedOut::from(this);
    let veh = task_complex_car_slow_be_dragged_out.vehicle().bits().read();
    let door = task_complex_car_slow_be_dragged_out.door().read() as u32;
    let alloc = |size: u32, ctor: &dyn Fn(GPtr<u8>) -> GPtr<u8>| {
        let t = task_new(size);
        if t.is_null() { t } else { ctor(t) }
    };
    match ty {
        0x335 => alloc(0x20, &|t| {
            slow_be_dragged_out_ctor(t, veh, door, rd::<u32>(this, 0x18), u32::from(task_complex_car_slow_be_dragged_out.is_dragged_by_self().read_raw()))
        }),
        0x330 => alloc(0x18, &|t| car_set_ped_out_ctor(t, GPtr::from_addr(veh as usize), door, u32::from(task_complex_car_slow_be_dragged_out.is_dragged_by_self().read_raw() == 0))),
        0x336 => alloc(0x10, &|t| set_ped_slow_dragged_out_ctor(t, veh, door)),
        0x342 => alloc(0x1C, &|t| car_fall_out_ctor(t, veh, door, rd::<u32>(this, 0x18))),
        _ => GPtr::NULL,
    }
}

#[hook]
impl TaskComplexCarSlowBeDraggedOut {
    /// `CTaskComplexCarSlowBeDraggedOut::CreateNextSubTask(CPed*)` (0x64C810): NULL unless the ped is in a vehicle
    /// (+0x46C bit 8 and +0x58C); by the sub-task's type: 0x330 and 0x336 → `CreateSubTask(0x516)` (gta-reversed sends
    /// 0x330 to 0x336; the bytes finish), 0x335 → 0x336, 0x342 → 0x330, others NULL.
    #[hook(addr = 0x64C810, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOut::CreateNextSubTask", expect = "8B 44 24 04 56 8B F1",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped.ped_flags().read().bits() & 0x100 == 0 || !ped.vehicle().is_some() {
            return GPtr::NULL;
        }
        let next = match v_get_task_type(self.sub_task().get().ptr()) {
            0x330 | 0x336 => 0x516,
            0x335 => 0x336,
            0x342 => 0x330,
            _ => return GPtr::NULL,
        };
        complex_slow_be_dragged_out_create_sub_task_o(self.ptr(), next)
    }
}

#[hook]
impl TaskComplexCarSlowBeDraggedOutAndStandUp {
    /// `CTaskComplexCarSlowBeDraggedOutAndStandUp::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x6486F0):
    /// priority 2 → the sub-task's (+8, not NULL-checked) `MakeAbortable(ped, 2, event)` (tail jump); else false.
    #[hook(addr = 0x6486F0, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOutAndStandUp::MakeAbortable", expect = "83 7C 24 08 02 75 10",
           route = "L2", hazards = "ax-al-return", recs = "carjack")]
    pub fn make_abortable(self, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 {
        self.urgent_only_make_abortable(ped, priority, event)
    }
}

impl TaskComplexCarSlowBeDraggedOutAndStandUp {
    /// The `MakeAbortable` body shared by the complex tasks that only give way to an urgent abort: priority 2 → the
    /// sub-task's (+8, not NULL-checked) `MakeAbortable(ped, 2, event)` (a tail jump in the originals); else false.
    pub(crate) fn urgent_only_make_abortable(self, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 {
        if priority != 2 {
            return 0;
        }
        v_make_abortable(self.sub_task().get().ptr(), ped, 2, event)
    }
}

#[hook]
impl TaskComplexCarSlowBeDraggedOutAndStandUp {
    /// `CTaskComplexCarSlowBeDraggedOutAndStandUp::CreateFirstSubTask(CPed*)` (0x648A10). The player
    /// (`FindPlayerPed(0)`) with a vehicle → its audio's `PlayerAboutToExitVehicleAsDriver`; anyone else who drives the
    /// vehicle (+0x58C, read unchecked) → `SetRadioStation`. Coach/tank, or bus through door 8 → `CreateSubTask(0x2C0)`
    /// (leave car). Else by the vehicle's anim group byte (≤ 0x1C, the table at 0x648B54): group 0 → audio event 0x45
    /// (door 10) / 0x46 (door 8), 1 → 0x47, 2 → 0x49 (`AddAudioEvent(id, 0, 1.0)` on the ped's audio +0x138); then
    /// `CreateSubTask(0x337)` (be dragged out).
    #[hook(addr = 0x648A10, conv = thiscall, name = "CTaskComplexCarSlowBeDraggedOutAndStandUp::CreateFirstSubTask", expect = "56 57 6A 00 8B F9",
           route = "L2", hazards = "heap-writes", recs = "carjack")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let player = find_player_ped(0);
        let veh = ped.vehicle().get().ptr();
        if ped.ptr() == player {
            if !veh.is_null() {
                vehicle_audio_player_about_to_exit_as_driver(veh.byte_add(0x138));
            }
        } else if GPtr::<u8>::from(Vehicle::from(veh).driver().read()) == ped.ptr() {
            ped_set_radio_station(ped.ptr());
        }
        let veh = ped.vehicle().get().ptr();
        if !veh.is_null() && no_drag_out(veh, self.door().read() as u32) {
            return stand_up_create_sub_task(self.ptr(), 0x2C0, ped.ptr());
        }
        const GROUP_CASE: [u8; 29] = [0, 1, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 0, 0, 3, 3, 2, 0, 0, 3, 3, 0, 0, 3, 3, 3, 3, 0];
        let b = anim_group_byte(veh.into());
        let ev = match GROUP_CASE.get(b as usize).copied().unwrap_or(3) {
            0 => match self.door().read() as u32 {
                DOOR_DRIVER => Some(0x45),
                DOOR_FRONT_RIGHT => Some(0x46),
                _ => None,
            },
            1 => Some(0x47),
            2 => Some(0x49),
            _ => None,
        };
        if let Some(ev) = ev {
            ped_audio_add_audio_event(ped.ped_audio().ptr(), ev, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, 0, 0);
        }
        stand_up_create_sub_task(self.ptr(), 0x337, ped.ptr())
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_SLOW_DRAG_PED_OUT_COMPUTE_ANIM_ID,
    HOOK_SLOW_DRAG_PED_OUT_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_SLOW_DRAG_PED_OUT_PROCESS_PED,
    HOOK_SAY_JACKING,
    HOOK_SLOW_BE_DRAGGED_OUT_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_SLOW_BE_DRAGGED_OUT_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_SET_PED_SLOW_DRAGGED_OUT_PROCESS_PED,
    HOOK_TASK_COMPLEX_CAR_SLOW_BE_DRAGGED_OUT_CREATE_TASK_UTILITY_LINE_UP_PED_WITH_CAR,
    HOOK_TASK_COMPLEX_CAR_SLOW_BE_DRAGGED_OUT_PREPARE_VEHICLE_FOR_PED_EXIT,
    HOOK_COMPLEX_SLOW_BE_DRAGGED_OUT_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_CAR_SLOW_BE_DRAGGED_OUT_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_CAR_SLOW_BE_DRAGGED_OUT_AND_STAND_UP_MAKE_ABORTABLE,
    HOOK_TASK_COMPLEX_CAR_SLOW_BE_DRAGGED_OUT_AND_STAND_UP_CREATE_FIRST_SUB_TASK,
];
