//! PORT-AI-3 (`docs/arch/ai-port.md`, section PORT-AI-3): vehicle entry: `CTaskComplexEnterCar*`, `CTaskSimpleCarAlign`/`OpenDoorFromOutside`/`GetIn`/`CloseDoor*`,
//! `CTaskSimpleCarSetPedInAsDriver`/`Passenger`, `CTaskComplexGoToCarDoorAndStandStill`, `CTaskUtilityLineUpPedWithCar`.
//! Ported from the 1.0 US bytes (the EXE wins over gta-reversed and the specs). Every call to another
//! catalogued function goes through `orig!` at the original address; task objects keep their original
//! vtables and come from the original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use crate::bindings::car_enter_exit_car_has_door_to_open;
use crate::bindings::car_enter_exit_compute_door_flag;
use sa_world::bindings::car_enter_exit_compute_passenger_index_from_car_door;
use sa_world::bindings::car_enter_exit_get_position_to_open_car_door;
use crate::bindings::close_door_inside_compute_anim_id as close_inside_compute_anim_id_orig;
use crate::bindings::close_door_outside_compute_anim_id as close_outside_compute_anim_id_orig;
use crate::bindings::compute_anim_id as open_door_compute_anim_id_orig;
use crate::bindings::damage_get_door_status_component;
use crate::bindings::damage_manager_set_door_status as damage_set_door_status_component;
use crate::bindings::event_cop_car_being_stolen_ctor;
use crate::bindings::event_cop_car_being_stolen_dtor;
use crate::bindings::line_up_ped_with_car_ctor;
use crate::bindings::line_up_ped_with_car_process_ped as line_up_process_ped;
use sa_world::bindings::ped_placement_find_z_coor_for_ped;
use sa_anim::bindings::vehicle_anim_group_get_group;
use crate::bindings::vehicle_clear_getting_in_flags;
use sa_core::bindings::car_set_ped_out_ctor;
use sa_core::bindings::car_set_ped_out_dtor;
use sa_core::bindings::car_set_ped_out_process_ped;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::add_passenger_auto as vehicle_add_passenger_auto;
use sa_world::bindings::compute_target_door_to_exit as car_enter_exit_compute_target_door_to_exit;
use sa_world::bindings::event_group_event_ctor;
use sa_world::bindings::event_group_event_dtor;
use sa_world::bindings::event_leader_entered_car_as_driver_ctor;
use sa_world::bindings::get_engine_status as damage_get_engine_status;
use sa_world::bindings::get_event_global_group;
use crate::bindings::group_intelligence_add_event;
use sa_world::bindings::intel_get_task_duck as intelligence_get_task_duck;
use sa_world::bindings::is_law_enforcement_vehicle as vehicle_is_law_enforcement;
use sa_world::bindings::membership_is_leader as group_membership_is_leader;
use sa_world::bindings::pad_get_target;
use crate::bindings::ped_groups_get_peds_group;
use sa_world::bindings::ped_update_stat_entering_vehicle;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
use sa_world::bindings::placeable_get_top_direction;
use sa_world::bindings::player_ped_clear_adrenaline;
use sa_world::bindings::report_crime as crime_report_crime;
use sa_world::bindings::simple_car_drive_ctor as car_drive_simple_ctor;
use sa_world::bindings::vector_scale;
use crate::bindings::car_enter_exit_car_has_openable_door;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_world::bindings::add_animation as anim_add_animation;
use sa_world::bindings::ped_remove_weapon_when_entering_vehicle;
use sa_world::bindings::ped_set_move_state;
use sa_world::bindings::ped_set_ped_state;
use sa_core::bindings::crt_new as operator_new;
use sa_core::views::EntityFlags;
use sa_world::views::VehicleFlags2;
use sa_world::views::VehicleFlags;
use sa_core::views::PhysicalFlags;
use sa_anim::views::AnimFlags;
use sa_anim::views::AnimBlendAssociation;
use sa_core::rdata::FOUR_POINT_4;
orig! {
    // ---- CVehicle virtual slots ----
    /// `CVehicle::OpenDoor(CPed*, int32 component, eDoors door, float ratio, bool playSound)` (vtable +0x6C)
    fn v_veh_open_door(v: GPtr<u8>, ped: GPtr<u8>, component: u32, door: u32, ratio: f32, sound: u32) = thiscall vslot 0x6C => unported;
    /// `CVehicle::ProcessOpenDoor(CPed*, uint32 door, uint32 group, uint32 anim, float time)` (vtable +0x70)
    fn v_veh_process_open_door(v: GPtr<u8>, ped: GPtr<u8>, door: u32, group: u32, anim: u32, t: f32) = thiscall vslot 0x70 => unported;
    /// `CVehicle::GetDooorAngleOpenRatio(uint32 door)` (vtable +0x74, result in ST0)
    fn v_veh_get_door_angle_open_ratio(v: GPtr<u8>, door: u32) -> f64 = thiscall vslot 0x74 => unported;
    /// `CVehicle` vtable +0x8C (bool, door argument)
    fn v_veh_slot_8c(v: GPtr<u8>, door: u32) -> u8 = thiscall vslot 0x8C => unported;
    /// `CVehicle` vtable +0x94 (bool, door argument)
    fn v_veh_slot_94(v: GPtr<u8>, door: u32) -> u8 = thiscall vslot 0x94 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CVehicle::SetGettingInFlags(uint8)` (0x6D3000, reads the low byte of its argument)
    fn vehicle_set_getting_in_flags(v: GPtr<u8>, f: u32) = thiscall 0x6D3000 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CPed` vtable +0x5C (no arguments, result unused)
    fn v_ped_slot_5c(ped: GPtr<u8>) = thiscall vslot 0x5C => unported;
    /// `CCarEnterExit::RemoveGetInAnims(CPed*)` (0x64F6E0, cdecl)
    fn car_enter_exit_remove_get_in_anims(ped: GPtr<u8>) = cdecl 0x64F6E0 => unported;
    /// `CCarEnterExit::AddInCarAnim(CVehicle*, CPed*, bool asDriver)` (0x64F720, cdecl)
    fn car_enter_exit_add_in_car_anim(veh: GPtr<u8>, ped: GPtr<u8>, driver: u32) = cdecl 0x64F720 => unported;
    /// `CVehicle::SetDriver(CPed*)` (0x6D16A0)
    fn vehicle_set_driver(v: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x6D16A0 => unported;
    /// `CVehicle::AddPassenger-Fixed-Seat(CPed*, uint8 seat)` (0x6D14D0)
    fn vehicle_add_passenger_fixed(v: GPtr<u8>, ped: GPtr<u8>, seat: i32) -> u8 = thiscall 0x6D14D0 => unported;

    // ---- this family (called through the original entries) ----
    /// `CTaskSimpleCarAlign::FixHeading(CPed*)` (0x645CB0)
    fn car_align_fix_heading_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x645CB0 => unported;
    /// `CTaskSimpleCarAlign::StartAnim(CPed*)` (0x64AC00)
    fn car_align_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64AC00 => unported;
    /// `CTaskSimpleCarOpenDoorFromOutside::StartAnim(CPed*)` (0x64AD90)
    fn open_door_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64AD90 => unported;
    /// `CTaskSimpleCarCloseDoorFromInside::StartAnim(CPed*)` (0x64AFB0)
    fn close_inside_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64AFB0 => unported;
    /// `CTaskSimpleCarCloseDoorFromOutside::StartAnim(CPed*)` (0x64B080)
    fn close_outside_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64B080 => unported;
    /// `CTaskSimpleCarGetIn::StartAnim(CPed*)` (0x64B2D0)
    fn get_in_start_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x64B2D0 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `flt_8D2ED0`
    pub(crate) static FLT_8_D2_ED0 @ 0x8D2ED0: f32 = 0.01;
    /// `flt_8D2ED4`
    pub(crate) static FLT_8_D2_ED4 @ 0x8D2ED4: f32 = 10.0;
}

/// The vehicle's anim group record: `0xC1CDC0 + 0x94 * (byte +0xDE of the model info +0x384)`.
fn veh_anim_group(veh: Vehicle) -> GPtr<u8> {
    let grp = u32::from(rd::<u8>(veh.handling_data().read(), 0xDE));
    GPtr::from_addr((grp.wrapping_mul(0x94)).wrapping_add(0xC1CDC0) as usize)
}

use sa_core::field::ptr_of as slot;
use crate::views::{EventGroup, TaskManager};
use crate::views::{TaskComplexEnterCar, TaskComplexGoToCarDoorAndStandStill, TaskSimpleCarGetIn, TaskSimpleCarSetPedInAsDriver, TaskSimpleCarSetPedInAsPassenger};
use sa_core::view::View;
use sa_core::rdata;
use sa_core::timer::TIME_STEP;
use sa_world::views::{Ped, Vehicle};
use sa_world::views::PedFlags;
use crate::views::{TaskSimpleCarAlign, TaskSimpleCarCloseDoorFromInside, TaskSimpleCarCloseDoorFromOutside, TaskSimpleCarOpenDoorFromOutside};

/// The shared `ComputeAnimID` body: `*anim` by door (+0x14) 8/9/10/11 (other doors leave `*anim`),
/// `*group = vehicle anim group.GetGroup(*anim)`.
fn compute_anim_id_by_door(this: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>, ids: [u32; 4]) {
    match rd::<i32>(this, 0x14).wrapping_sub(8) {
        0 => wr::<u32>(anim, 0, ids[0]),
        1 => wr::<u32>(anim, 0, ids[1]),
        2 => wr::<u32>(anim, 0, ids[2]),
        3 => wr::<u32>(anim, 0, ids[3]),
        _ => {}
    }
    let a = rd::<u32>(anim, 0);
    let r = vehicle_anim_group_get_group(veh_anim_group((rd::<GPtr<u8>>(this, 0x10)).into()), a as i32) as u32;
    wr::<u32>(group, 0, r);
}

// ---------------------------------------------------------------------------------------------
// SetPedPosition / finish-anim callbacks / ComputeAnimID
// ---------------------------------------------------------------------------------------------

#[hook]
impl TaskSimpleCarAlign {
    /// `CTaskSimpleCarAlign::SetPedPosition(CPed*)` (0x645C70): `GetPositionToOpenCarDoor(local, veh +0x10,
    /// door +0x20)` (the result is never read), then the line-up utility (+0x24) `ProcessPed(ped, veh +0x10,
    /// anim +0xC)`; true.
    #[hook(addr = 0x645C70, conv = thiscall, name = "CTaskSimpleCarAlign::SetPedPosition", expect = "83 EC 0C 56 8B F1")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        let mut v = [0u32; 3];
        car_enter_exit_get_position_to_open_car_door(
            slot(&mut v),
            self.veh().get().ptr(),
            self.door().read() as i32,
        );
        line_up_process_ped(
            self.line_up_task().read().into(),
            ped,
            self.veh().get().ptr(),
            self.anim().get().ptr(),
        );
        1
    }
}

/// `CTaskSimpleCarAlign::FinishAnimCarAlignCB(CAnimBlendAssociation*, void* task)` (0x645E40, cdecl):
/// task anim (+0xC) = null, finished (+8) = 1.
#[hook(addr = 0x645E40, conv = cdecl, name = "CTaskSimpleCarAlign::FinishAnimCarAlignCB", expect = "8B 44 24 08 C7 40 0C 00 00 00 00")]
pub fn car_align_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 8, 1);
}

#[hook]
impl TaskSimpleCarOpenDoorFromOutside {
    /// `CTaskSimpleCarOpenDoorFromOutside::SetPedPosition(CPed*)` (0x645F80): line-up utility (+0x1C)
    /// `ProcessPed(ped, veh +0x10, anim +0xC)`; true.
    #[hook(addr = 0x645F80, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::SetPedPosition", expect = "8B 41 0C 8B 51 10")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        line_up_process_ped(
            self.line_up_task().read().into(),
            ped,
            self.veh().get().ptr(),
            self.anim().get().ptr(),
        );
        1
    }

    /// `CTaskSimpleCarOpenDoorFromOutside::ComputeAnimID_ToHook(int32* group, int32* anim)` (0x645FA0): door
    /// (+0x14) 8/9/10/11 -> anim 0x164/0x166/0x163/0x165 (jump table 0x646004; other doors leave `*anim`),
    /// `*group = vehicle anim group.GetGroup(*anim)`.
    #[hook(addr = 0x645FA0, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::ComputeAnimID_ToHook", expect = "8B 41 14 8B 54 24 08")]
    pub fn compute_anim_id_to_hook(self, group: GPtr<u8>, anim: GPtr<u8>) {
        compute_anim_id_by_door(self.ptr(), group, anim, [0x164, 0x166, 0x163, 0x165]);
    }
}

/// `CTaskSimpleCarOpenDoorFromOutside::FinishAnimCarOpenDoorFromOutsideCB(assoc, void* task)` (0x646020,
/// cdecl): anim (+0xC) = null, finished (+8) = 1, `ComputeAnimID(&group, &anim)` and the vehicle's
/// `ProcessOpenDoor(null, door +0x14, group, anim, 1.0)` (vtable +0x70). The anim out-slot is the
/// callback's own `task` argument slot: for doors outside 8..11 the anim id is the task pointer.
#[hook(addr = 0x646020, conv = cdecl, name = "CTaskSimpleCarOpenDoorFromOutside::FinishAnimCarOpenDoorFromOutsideCB", expect = "51 56 8B 74 24 10")]
pub fn open_door_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    let mut group = 0u32;
    let mut anim = task.addr() as u32;
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 8, 1);
    open_door_compute_anim_id_orig(task, slot(&mut group), slot(&mut anim));
    v_veh_process_open_door(
        rd::<GPtr<u8>>(task, 0x10),
        GPtr::NULL,
        rd::<u32>(task, 0x14),
        group,
        anim,
        1.0,
    );
}

#[hook]
impl TaskSimpleCarCloseDoorFromInside {
    /// `CTaskSimpleCarCloseDoorFromInside::SetPedPosition(CPed*)` (0x6463F0): line-up utility (+0x18)
    /// `ProcessPed(ped, veh +0x10, anim +0xC)`; true.
    #[hook(addr = 0x6463F0, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromInside::SetPedPosition", expect = "8B 41 0C 8B 51 10")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        line_up_process_ped(
            self.line_up_task().read().into(),
            ped,
            self.veh().get().ptr(),
            self.anim().get().ptr(),
        );
        1
    }

    /// `CTaskSimpleCarCloseDoorFromInside::ComputeAnimID(int32* group, int32* anim)` (0x646410): door (+0x14)
    /// 8/9/10/11 -> anim 0x170/0x172/0x16F/0x171 (jump table 0x646474; other doors leave `*anim`),
    /// `*group = vehicle anim group.GetGroup(*anim)`.
    #[hook(addr = 0x646410, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromInside::ComputeAnimID", expect = "8B 41 14 8B 54 24 08")]
    pub fn compute_anim_id(self, group: GPtr<u8>, anim: GPtr<u8>) {
        compute_anim_id_by_door(self.ptr(), group, anim, [0x170, 0x172, 0x16F, 0x171]);
    }
}

/// `CTaskSimpleCarCloseDoorFromInside::FinishAnimCarCloseDoorFromInsideCB(assoc, void* task)` (0x646490,
/// cdecl): finished (+8) = 1; with a vehicle (+0x10): `ComputeAnimID(&group, &anim)` (anim out-slot = the
/// `task` argument slot, so the task pointer for doors outside 8..11) and `ProcessOpenDoor(null, door
/// +0x14, group, anim, 1.0)`. Then the anim (+0xC), if any, gets blend delta -1000.0; +0xC = null.
#[hook(addr = 0x646490, conv = cdecl, name = "CTaskSimpleCarCloseDoorFromInside::FinishAnimCarCloseDoorFromInsideCB", expect = "51 56 8B 74 24 10")]
pub fn close_inside_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    let veh = rd::<GPtr<u8>>(task, 0x10);
    wr::<u8>(task, 8, 1);
    if !veh.is_null() {
        let mut group = 0u32;
        let mut anim = task.addr() as u32;
        close_inside_compute_anim_id_orig(task, slot(&mut group), slot(&mut anim));
        v_veh_process_open_door(
            rd::<GPtr<u8>>(task, 0x10),
            GPtr::NULL,
            rd::<u32>(task, 0x14),
            group,
            anim,
            1.0,
        );
    }
    let a = rd::<GPtr<u8>>(task, 0xC);
    if !a.is_null() {
        wr::<u32>(a, 0x1C, 0xC47A_0000);
    }
    wr::<u32>(task, 0xC, 0);
}

#[hook]
impl TaskSimpleCarCloseDoorFromOutside {
    /// `CTaskSimpleCarCloseDoorFromOutside::SetPedPosition(CPed*)` (0x6465E0): line-up utility (+0x18)
    /// `ProcessPed(ped, veh +0x10, anim +0xC)`; true.
    #[hook(addr = 0x6465E0, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromOutside::SetPedPosition", expect = "8B 41 0C 8B 51 10")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        line_up_process_ped(
            self.line_up_task().read().into(),
            ped,
            self.veh().get().ptr(),
            self.anim().get().ptr(),
        );
        1
    }
}

/// `CTaskSimpleCarCloseDoorFromOutside::FinishAnimCarCloseDoorFromOutsideCB(assoc, void* task)` (0x646680,
/// cdecl): anim (+0xC) = null, finished (+8) = 1.
#[hook(addr = 0x646680, conv = cdecl, name = "CTaskSimpleCarCloseDoorFromOutside::FinishAnimCarCloseDoorFromOutsideCB", expect = "8B 44 24 08 C7 40 0C 00 00 00 00")]
pub fn close_outside_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 8, 1);
}

#[hook]
impl TaskSimpleCarGetIn {
    /// `CTaskSimpleCarGetIn::SetPedPosition(CPed*)` (0x6467A0): line-up utility (+0x20) `ProcessPed(ped,
    /// veh +0x18, anim +0xC)`; true.
    #[hook(addr = 0x6467A0, conv = thiscall, name = "CTaskSimpleCarGetIn::SetPedPosition", expect = "8B 41 0C 8B 51 18")]
    pub fn set_ped_position(self, ped: GPtr<u8>) -> u8 {
        line_up_process_ped(
            self.line_up_task().read().into(),
            ped,
            self.veh().get().ptr(),
            self.anim().get().ptr(),
        );
        1
    }
}

/// `CTaskSimpleCarGetIn::FinishAnimCarGetInCB(assoc, void* task)` (0x6467F0, cdecl): finished (+8) = 1;
/// the anim (+0xC), if any, gets blend delta -1000.0; +0xC = null.
#[hook(addr = 0x6467F0, conv = cdecl, name = "CTaskSimpleCarGetIn::FinishAnimCarGetInCB", expect = "8B 44 24 08 8B 48 0C")]
pub fn get_in_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    let a = rd::<GPtr<u8>>(task, 0xC);
    wr::<u8>(task, 8, 1);
    if !a.is_null() {
        wr::<u32>(a, 0x1C, 0xC47A_0000);
    }
    wr::<u32>(task, 0xC, 0);
}

#[hook]
impl TaskSimpleCarAlign {
    /// `CTaskSimpleCarAlign::FixHeading(CPed*)` (0x645CB0). Automobiles only (vehicle +0x10, +0x590 == 0):
    /// `v` = the vehicle matrix right row (no null check), times [0x858C1C] (-1.0) for doors (+0x20) 10/11.
    /// With `d = (v.z*t.z + v.y*t.y) + v.x*t.x` against the ped's top direction `t`, only 0 < d < [0x858B1C]
    /// (0.1) goes on (`GetTopDirection` is called twice there, the first result unused): with the new `d`,
    /// `w = (v.x*d, v.y*d, v.z)` (z is not scaled in the original), a third `GetTopDirection`, and the
    /// heading `LimitRadianAngle(GetRadianAngleBetweenPoints(t.x - w.x - w.x, t.y - w.y - w.y, 0, 0))` (the
    /// angle rounded to f32 on the way) goes to ped +0x55C and +0x558.
    #[hook(addr = 0x645CB0, conv = thiscall, name = "CTaskSimpleCarAlign::FixHeading", expect = "8B 41 10 83 EC 18")]
    pub fn fix_heading(self, ped: Ped) {
        let veh = self.veh().get().ptr();
        if veh.is_null() || Vehicle::from(veh).kind().raw().read() as u32 != 0 {
            return;
        }
        let door = self.door().read() as i32;
        let m = GPtr::<u8>::from(Vehicle::from(veh).matrix().read());
        let mut v = [rd::<f32>(m, 0), rd::<f32>(m, 4), rd::<f32>(m, 8)];
        if door == 0xA || door == 0xB {
            let k = rdata::MINUS_ONE.get();
            for c in v.iter_mut() {
                *c = f32_of(x(*c).fmul_m(k));
            }
        }
        let mut tl = [0f32; 3];
        let dot = |v: &[f32; 3], t: GPtr<u8>| {
            x(v[2])
                .fmul_m(rd::<f32>(t, 8))
                .fadd(x(v[1]).fmul_m(rd::<f32>(t, 4)))
                .fadd(x(v[0]).fmul_m(rd::<f32>(t, 0)))
        };
        let t = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.ptr(), GPtr::<u8>::cast::<f32>(slot(&mut tl))));
        let d = dot(&v, t);
        if d.fcom(x(rdata::ZERO.get())).test_any(0x41) {
            return;
        }
        if d.fcom(x(rdata::ONE_TENTH.get())).test_parity(5) {
            return;
        }
        placeable_get_top_direction(ped.ptr(), GPtr::<u8>::cast::<f32>(slot(&mut tl)));
        let t = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.ptr(), GPtr::<u8>::cast::<f32>(slot(&mut tl))));
        let d = dot(&v, t);
        let w = [f32_of(x(v[0]).fmul(d)), f32_of(x(v[1]).fmul(d)), v[2]];
        let t = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.ptr(), GPtr::<u8>::cast::<f32>(slot(&mut v))));
        let a = f32_of(x(rd::<f32>(t, 0)).fsub_m(w[0]).fsub_m(w[0]));
        let b = f32_of(x(rd::<f32>(t, 4)).fsub_m(w[1]).fsub_m(w[1]));
        let ang = f32_of(X87::from_f64_exact(general_get_radian_angle_between_points(
            a, b, 0.0, 0.0,
        ).to_f64()));
        let h = f32_of(X87::from_f64_exact(general_limit_radian_angle(ang)));
        ped.aiming_rotation().write(h);
        ped.current_rotation().write(h);
    }
}

// ---------------------------------------------------------------------------------------------
// StartAnim
// ---------------------------------------------------------------------------------------------

#[hook]
impl TaskSimpleCarAlign {
    /// `CTaskSimpleCarAlign::StartAnim(CPed*)` (0x64AC00): `dz = door position z (GetPositionToOpenCarDoor(veh
    /// +0x10, door +0x20)) - ped z` (matrix +0x38, else +0xC), clamped below at [0x858B50] (0.0; a NaN is kept).
    /// Doors 10/11: dz > [0x86EC44] (4.4) -> anim 0x161, else 0x15F; other doors: > 4.4 -> 0x162, else 0x160.
    /// `BlendAnimation(clump, group of anim, anim, 4.0)` into +0xC, finish callback 0x645E40.
    #[hook(addr = 0x64AC00, conv = thiscall, name = "CTaskSimpleCarAlign::StartAnim", expect = "83 EC 0C 53 56")]
    pub fn start_anim(self, ped: Ped) {
        let mut v = [0f32; 3];
        car_enter_exit_get_position_to_open_car_door(
            slot(&mut v),
            self.veh().get().ptr(),
            self.door().read() as i32,
        );
        let m = ped.matrix().get().ptr();
        let pos = if m.is_null() {
            ped.placement().ptr()
        } else {
            m.byte_add(0x30)
        };
        let zero = rdata::ZERO.get();
        let mut dz = x(v[2]).fsub_m(rd::<f32>(pos, 8));
        if !dz.fcom(x(zero)).test_parity(5) {
            dz = x(zero);
        }
        let high = !dz.fcom(x(FOUR_POINT_4.get())).test_any(0x41);
        let door = self.door().read() as i32;
        let anim = if door == 0xA || door == 0xB {
            if high { 0x161 } else { 0x15F }
        } else if high {
            0x162
        } else {
            0x160
        };
        let group = vehicle_anim_group_get_group(veh_anim_group((self.veh().get().ptr()).into()), anim as i32) as u32;
        let a = anim_blend_animation(ped.rw_object().read(), group, anim, f32::from_bits(0x4080_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x645E40, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

#[hook]
impl TaskSimpleCarOpenDoorFromOutside {
    /// `CTaskSimpleCarOpenDoorFromOutside::StartAnim(CPed*)` (0x64AD90): `ComputeAnimID(&group, &anim)`,
    /// `BlendAnimation(clump, group, anim, 4.0)` into +0xC, finish callback 0x646020. The anim local is
    /// uninitialised in the original for doors outside 8..11 (zeroed here).
    #[hook(addr = 0x64AD90, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::StartAnim", expect = "83 EC 08 56 8B F1")]
    pub fn start_anim(self, ped: Ped) {
        let mut anim = 0u32;
        let mut group = 0u32;
        open_door_compute_anim_id_orig(self.ptr(), slot(&mut group), slot(&mut anim));
        let a = anim_blend_animation(ped.rw_object().read(), group, anim, f32::from_bits(0x4080_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x646020, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

#[hook]
impl TaskSimpleCarCloseDoorFromInside {
    /// `CTaskSimpleCarCloseDoorFromInside::StartAnim(CPed*)` (0x64AFB0): `ComputeAnimID(&group, &anim)`,
    /// `BlendAnimation(clump, group, anim, 1000.0)` into +0xC, finish callback 0x646490. The anim local is
    /// uninitialised in the original for doors outside 8..11 (zeroed here).
    #[hook(addr = 0x64AFB0, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromInside::StartAnim", expect = "83 EC 08 56 8B F1")]
    pub fn start_anim(self, ped: Ped) {
        let mut anim = 0u32;
        let mut group = 0u32;
        close_inside_compute_anim_id_orig(self.ptr(), slot(&mut group), slot(&mut anim));
        let a = anim_blend_animation(ped.rw_object().read(), group, anim, f32::from_bits(0x447A_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x646490, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

#[hook]
impl TaskSimpleCarCloseDoorFromOutside {
    /// `CTaskSimpleCarCloseDoorFromOutside::StartAnim(CPed*)` (0x64B080). The ped position (matrix +0x30, else
    /// +4) copied to a local goes through `FindZCoorForPed`; when `ped z - [0x858624]` (1.0) is above the found
    /// z the task just finishes (+8 = 1). Otherwise the vehicle (+0x10) gets +0xB8 = 0 and its move speed
    /// (+0x44..) and turn speed (+0x50..) each += [0x858CDC] (0.001). A player whose pad (`GetPad(0/1)` by
    /// +0x598; for other values the pad pointer is the ped itself: the original reuses its argument slot) has
    /// no input (+0x10E word clear and vehicle +0x4F8 != 6 and no `GetTarget` and words +0/+2/+0x10..+0x16
    /// clear, or the +0x10E/+0x4F8 test fails), with no vehicle +0x490 and no damaged engine (automobile,
    /// `GetEngineStatus` >= 0xE1), gets the anim; all other players finish at once, an automobile first
    /// stepping the door (+0x14) status to status + 1 when it is 0 or 2. The anim: `ComputeAnimID(&group,
    /// &anim)` (anim out-slot = the ped argument slot), `AddAnimation(clump, group, anim)` into +0xC, finish
    /// callback 0x646680. Non-players always get the anim.
    #[hook(addr = 0x64B080, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromOutside::StartAnim", expect = "83 EC 10 55 8B 6C 24 18")]
    pub fn start_anim(self, ped: Ped) {
        let ped_pos = || {
            let m = ped.matrix().get().ptr();
            if m.is_null() {
                ped.placement().ptr()
            } else {
                m.byte_add(0x30)
            }
        };
        let p = ped_pos();
        let mut v = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
        ped_placement_find_z_coor_for_ped(GPtr::<u8>::cast::<f32>(slot(&mut v)));
        let p = ped_pos();
        let d = x(rd::<f32>(p, 8)).fsub_m(rdata::ONE.get());
        if !d.fcom(x(f32::from_bits(v[2]))).test_any(0x41) {
            self.has_finished().write(true);
            return;
        }
        let veh = self.veh().get().ptr();
        Vehicle::from(veh).fake_physics().write(0);
        let k = rdata::ONE_THOUSANDTH.get();
        for off in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
            let veh = self.veh().get().ptr();
            wr::<f32>(veh, off, f32_of(x(rd::<f32>(veh, off)).fadd_m(k)));
        }
        let mut anim = ped.ptr().addr() as u32;
        if ped_is_player(ped.ptr()) != 0 {
            let pad = match ped.ped_type().read() {
                0 => pad_get_pad(0),
                1 => pad_get_pad(1),
                _ => ped.ptr(),
            };
            let veh = self.veh().get().ptr();
            let mut engine_bad = false;
            if Vehicle::from(veh).kind().raw().read() as u32 == 0 && damage_get_engine_status(veh.byte_add(0x5A0)) >= 0xE1 {
                engine_bad = true;
            }
            let input = if rd::<u16>(pad, 0x10E) != 0 || self.veh().get().door_lock().read() == 6 {
                false
            } else {
                pad_get_target(pad) != 0
                    || [0isize, 2, 0x10, 0x12, 0x14, 0x16]
                        .iter()
                        .any(|&o| rd::<u16>(pad, o) != 0)
            };
            let finish = input || self.veh().get().fire().bits().read() != 0 || engine_bad;
            if finish {
                let veh = self.veh().get();
                if veh.kind().raw().read() as u32 == 0 {
                    let dm = |t: GPtr<u8>| rd::<GPtr<u8>>(t, 0x10).byte_add(0x5A0);
                    let door = self.door().read();
                    if damage_get_door_status_component(dm(self.ptr()), door) == 0
                        || damage_get_door_status_component(dm(self.ptr()), self.door().read()) == 2
                    {
                        let s = damage_get_door_status_component(dm(self.ptr()), self.door().read());
                        damage_set_door_status_component(dm(self.ptr()), self.door().read(), s.wrapping_add(1));
                    }
                }
                self.has_finished().write(true);
                return;
            }
        }
        let gp = slot(&mut v).byte_add(4);
        close_outside_compute_anim_id_orig(self.ptr(), gp, slot(&mut anim));
        let a = anim_add_animation(ped.rw_object().read(), rd::<u32>(gp, 0), anim);
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x646680, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

#[hook]
impl TaskSimpleCarGetIn {
    /// `CTaskSimpleCarGetIn::StartAnim(CPed*)` (0x64B2D0): door (+0x1C) 8/9/10/11/18 -> anim 0x168/0x16A/
    /// 0x167/0x169/0x16B (byte table 0x64B3B4, jump table 0x64B39C); for other doors the anim id is the ped
    /// pointer (the original reads its argument slot). `group = vehicle (+0x18) anim group.GetGroup(anim)`;
    /// group 0x6B with door 10 becomes 0x58 when the vehicle's vtable +0x94 (10) is true or its vtable +0x8C
    /// (door) is false. `BlendAnimation(clump, group, anim, 4.0)` into +0xC, finish callback 0x6467F0.
    #[hook(addr = 0x64B2D0, conv = thiscall, name = "CTaskSimpleCarGetIn::StartAnim", expect = "53 56 8B F1 8B 46 1C")]
    pub fn start_anim(self, ped: Ped) {
        let anim = match (self.door().read() as i32).wrapping_sub(8) {
            0 => 0x168,
            1 => 0x16A,
            2 => 0x167,
            3 => 0x169,
            10 => 0x16B,
            _ => ped.ptr().addr() as u32,
        };
        let mut group = vehicle_anim_group_get_group(veh_anim_group(self.veh().get().ptr().into()), anim as i32) as u32;
        if group == 0x6B
            && (self.door().read() as i32) == 0xA
            && (v_veh_slot_94(self.veh().get().ptr(), 0xA) != 0
                || v_veh_slot_8c(self.veh().get().ptr(), self.door().read()) == 0)
        {
            group = 0x58;
        }
        let a = anim_blend_animation(ped.rw_object().read(), group, anim, f32::from_bits(0x4080_0000));
        self.anim().write(a.into());
        anim_set_finish_callback(a, 0x6467F0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

// ---------------------------------------------------------------------------------------------
// ProcessPed of the simple entry tasks
// ---------------------------------------------------------------------------------------------

#[hook]
impl TaskSimpleCarAlign {
    /// `CTaskSimpleCarAlign::ProcessPed(CPed*)` (0x64D6D0): true when finished (+8) or without a vehicle
    /// (+0x10); without an anim (+0xC): `FixHeading(ped)` then `StartAnim(ped)`; false.
    #[hook(addr = 0x64D6D0, conv = thiscall, name = "CTaskSimpleCarAlign::ProcessPed", expect = "56 8B F1 8A 46 08")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        if self.has_finished().read() || !self.veh().is_some() {
            return 1;
        }
        if !self.anim().is_some() {
            car_align_fix_heading_orig(self.ptr(), ped);
            car_align_start_anim_orig(self.ptr(), ped);
        }
        0
    }
}

#[hook]
impl TaskSimpleCarOpenDoorFromOutside {
    /// `CTaskSimpleCarOpenDoorFromOutside::ProcessPed(CPed*)` (0x64D710). True when finished (+8) or without a
    /// vehicle (+0x10). When bit 6 of the anim group's flags (+8 of the record) is set the door is opened at
    /// once: `ComputeAnimID`, `ProcessOpenDoor(ped, door +0x14, group, anim, 1.0)`, true (anim local zeroed
    /// where the original's is uninitialised). Otherwise: on the first call (+0xC null) +0x20 = the door's
    /// open ratio (vtable +0x74), `StartAnim`, and when the driver of the vehicle is a player, +0x18 is set,
    /// and the ped's +0x598 is 6: driver +0x474 bit 26 cleared, +0x19 = 1. Then with anim time (+0x20) below
    /// the group's open time (record +0x20), on an automobile: `OpenDoor(ped, door, component, (1 - t/T) *
    /// +0x20, false)` (component 3/5/2/4 for doors 8..11; for other doors the original passes the time's
    /// bits, read from its reused argument slot); else `ProcessOpenDoor(ped, door, GetGroup(anim id), anim
    /// id, time)`. False.
    #[hook(addr = 0x64D710, conv = thiscall, name = "CTaskSimpleCarOpenDoorFromOutside::ProcessPed", expect = "83 EC 08 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.finished().read() {
            return 1;
        }
        let veh = self.veh().get().ptr();
        if veh.is_null() {
            return 1;
        }
        if rd::<u32>(veh_anim_group(veh.into()), 8) & 0x40 != 0 {
            let mut anim = 0u32;
            let mut group = 0u32;
            open_door_compute_anim_id_orig(self.ptr(), slot(&mut group), slot(&mut anim));
            v_veh_process_open_door(
                self.veh().get().ptr(),
                ped.ptr(),
                self.door().read() as u32,
                group,
                anim,
                1.0,
            );
            return 1;
        }
        if !self.anim().is_some() {
            let r = v_veh_get_door_angle_open_ratio(veh, self.door().read() as u32);
            self.door_open_angle_ratio().write(f32_of(X87::from_f64_exact(r)));
            open_door_start_anim_orig(self.ptr(), ped.ptr());
            let v = self.veh().get().ptr();
            if !v.is_null() {
                let d = GPtr::<u8>::from(Vehicle::from(v).driver().read());
                if !d.is_null()
                    && ped_is_player(d) != 0
                    && self.disallow_player_driver_to_exit_car().read()
                    && !ped.is_null()
                    && ped.ped_type().read() == 6
                {
                    let d = GPtr::<u8>::from(self.veh().get().driver().read());
                    wr::<u32>(d, 0x474, rd::<u32>(d, 0x474) & 0xFBFF_FFFF);
                    self.has_set_player_can_exit_car_flag().write(true);
                }
            }
        }
        let veh = self.veh().get().ptr();
        let rec = veh_anim_group(veh.into());
        let a = self.anim().get();
        let total = rd::<f32>(rec, 0x20);
        let t = a.current_time().read();
        if !x(t).fcom(x(total)).test_parity(5) && Vehicle::from(veh).kind().raw().read() as u32 == 0 {
            let door = self.door().read() as u32;
            let comp = match (door as i32).wrapping_sub(8) {
                0 => 3,
                1 => 5,
                2 => 2,
                3 => 4,
                _ => t.to_bits(),
            };
            let r = x(t)
                .fdiv_m(total)
                .fsubr_m(rdata::ONE.get())
                .fmul_m(self.door_open_angle_ratio().read());
            v_veh_open_door(veh, ped.ptr(), door, comp, f32_of(r), 0);
            return 0;
        }
        let id = a.anim_id().read() as i32 as u32;
        let group = vehicle_anim_group_get_group(rec, id as i32) as u32;
        let a = self.anim().get();
        let t = f32_of(x(a.current_time().read()));
        v_veh_process_open_door(
            self.veh().get().ptr(),
            ped.ptr(),
            self.door().read() as u32,
            group,
            a.anim_id().read() as i32 as u32,
            t,
        );
        0
    }
}

#[hook]
impl TaskSimpleCarCloseDoorFromInside {
    /// `CTaskSimpleCarCloseDoorFromInside::ProcessPed(CPed*)` (0x64D9A0). True when finished (+8) or without
    /// a vehicle (+0x10). When bit 1 of the anim group's flags (record +8) is set: `ComputeAnimID`,
    /// `ProcessOpenDoor(ped, door +0x14, group, anim, 1.0)`, true (anim local zeroed where the original's is
    /// uninitialised). Otherwise without an anim: true for a ped in state 0x3F (+0x530), else `StartAnim`;
    /// then `ProcessOpenDoor(ped, door, GetGroup(anim id), anim id, anim time)`; false.
    #[hook(addr = 0x64D9A0, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromInside::ProcessPed", expect = "83 EC 08 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.has_finished().read() {
            return 1;
        }
        let veh = self.veh().get().ptr();
        if veh.is_null() {
            return 1;
        }
        if rd::<u32>(veh_anim_group(veh.into()), 8) & 2 != 0 {
            let mut anim = 0u32;
            let mut group = 0u32;
            close_inside_compute_anim_id_orig(self.ptr(), slot(&mut group), slot(&mut anim));
            v_veh_process_open_door(
                self.veh().get().ptr(),
                ped.ptr(),
                self.door().read(),
                group,
                anim,
                1.0,
            );
            return 1;
        }
        if !self.anim().is_some() {
            if ped.ped_state().read() == 0x3F {
                return 1;
            }
            close_inside_start_anim_orig(self.ptr(), ped.ptr());
        }
        self.process_open_door_from_anim(ped.ptr());
        0
    }
}

impl TaskSimpleCarCloseDoorFromInside {
    /// The common tail: `ProcessOpenDoor(ped, door +0x14, GetGroup(anim id), anim id, anim time)` with the anim
    /// at +0xC (id = word +0x2C sign-extended, time +0x20) and the vehicle at +0x10.
    fn process_open_door_from_anim(self, ped: GPtr<u8>) {
        let id = self.anim().get().anim_id().read() as i32 as u32;
        let group = vehicle_anim_group_get_group(veh_anim_group((self.veh().get().ptr()).into()), id as i32) as u32;
        let a = self.anim().get();
        let t = f32_of(x(a.current_time().read()));
        v_veh_process_open_door(
            self.veh().get().ptr(),
            ped,
            self.door().read(),
            group,
            a.anim_id().read() as i32 as u32,
            t,
        );
    }
}

#[hook]
impl TaskSimpleCarCloseDoorFromOutside {
    /// `CTaskSimpleCarCloseDoorFromOutside::ProcessPed(CPed*)` (0x64DA90). True when finished (+8), without a
    /// vehicle (+0x10) or when bit 0 of the anim group's flags (record +8) is set. Without an anim:
    /// `StartAnim`, true when it still has none. Then `ComputeAnimID(&group, &anim)` (anim out-slot = the ped
    /// argument slot) and `ProcessOpenDoor(ped, door +0x14, group, anim, anim time)`; false.
    #[hook(addr = 0x64DA90, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromOutside::ProcessPed", expect = "51 56 8B F1 8A 46 08")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        if self.has_finished().read() {
            return 1;
        }
        let veh = self.veh().get().ptr();
        if veh.is_null() || rd::<u8>(veh_anim_group(veh.into()), 8) & 1 != 0 {
            return 1;
        }
        if !self.anim().is_some() {
            close_outside_start_anim_orig(self.ptr(), ped);
            if !self.anim().is_some() {
                return 1;
            }
        }
        let mut group = 0u32;
        let mut anim = ped.addr() as u32;
        close_outside_compute_anim_id_orig(self.ptr(), slot(&mut group), slot(&mut anim));
        let t = f32_of(x(self.anim().get().current_time().read()));
        v_veh_process_open_door(
            self.veh().get().ptr(),
            ped,
            self.door().read(),
            group,
            anim,
            t,
        );
        0
    }
}

#[hook]
impl TaskSimpleCarGetIn {
    /// `CTaskSimpleCarGetIn::ProcessPed(CPed*)` (0x64DB30). True without a vehicle (+0x18). Finished (+8):
    /// `RemoveWeaponWhenEnteringVehicle(0)`; when [0x969164] is set and the ped is a player, the vehicle gets
    /// +0x40 |= 0x800000 and 0x40000 and +0x42A bit 5 cleared; true. Running: `StartAnim` without an anim;
    /// on a vehicle of class 10 (+0x594) whose anim (+0xC) is running (bit 0 of +0x2E) with id 0x167..0x16A
    /// and time (+0x20) past [0x8D2ED4] * [0x858F10] (10 * 1/30), applies the move force
    /// `(timestep [0xB7CB5C] * mass +0x8C * [0x8D2ED0]) * matrix +0x10` (`operator*` 0x40FE90). False.
    #[hook(addr = 0x64DB30, conv = thiscall, name = "CTaskSimpleCarGetIn::ProcessPed", expect = "83 EC 0C 56 8B F1")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        if !self.veh().is_some() {
            return 1;
        }
        if self.finished().read() {
            ped_remove_weapon_when_entering_vehicle(ped, 0);
            if g::<u8>(0x969164).read() != 0 && ped_is_player(ped) != 0 {
                let v = self.veh().get().ptr();
                if !v.is_null() {
                    Vehicle::from(v).physical_flags().write(PhysicalFlags::from_bits_retain(Vehicle::from(v).physical_flags().read().bits() | 0x80_0000));
                    let v = self.veh().get();
                    v.physical_flags().write(PhysicalFlags::from_bits_retain(v.physical_flags().read().bits() | 0x4_0000));
                    let v = self.veh().get();
                    v.vehicle_flags().byte_remove(VehicleFlags::CAN_BE_DAMAGED);
                }
            }
            return 1;
        }
        if !self.anim().is_some() {
            get_in_start_anim_orig(self.ptr(), ped);
        }
        let veh = self.veh().get().ptr();
        if Vehicle::from(veh).sub_kind().raw().read() != 0xA {
            return 0;
        }
        let a = self.anim().get().ptr();
        if a.is_null() || !AnimBlendAssociation::from(a).flags().byte_intersects(AnimFlags::IS_PLAYING) {
            return 0;
        }
        if !matches!(AnimBlendAssociation::from(a).anim_id().read() as u16, 0x167..=0x16A) {
            return 0;
        }
        let lim = x(FLT_8_D2_ED4.get()).fmul_m(rdata::ONE_THIRTIETH.get());
        if lim.fcom(x(AnimBlendAssociation::from(a).current_time().read())).test_parity(5) {
            return 0;
        }
        let f = x(TIME_STEP.get())
            .fmul_m(Vehicle::from(veh).mass().read())
            .fmul_m(FLT_8_D2_ED0.get());
        let mut out = [0u32; 3];
        let r = vector_scale(
            slot(&mut out),
            f32_of(f),
            GPtr::<u8>::from(Vehicle::from(veh).matrix().read()).byte_add(0x10),
        );
        physical_apply_move_force(veh, sa_math::vector::CVector::new(f32::from_bits(rd::<u32>(r, 0)), f32::from_bits(rd::<u32>(r, 4)), f32::from_bits(rd::<u32>(r, 8))));
        0
    }
}

// ---------------------------------------------------------------------------------------------
// CTaskSimpleCarSetPedInAsDriver / AsPassenger
// ---------------------------------------------------------------------------------------------

/// Shared start of both set-ped-in tasks: `ped->m_pVehicle` (+0x58C) is re-pointed at the task's vehicle
/// (+0x10): `CleanUpOldReference` on the old one (if any), store, `RegisterReference`.
fn set_ped_vehicle_ref(this: GPtr<u8>, ped: GPtr<u8>) {
    let r = ped.byte_add(0x58C);
    let old = rd::<GPtr<u8>>(r, 0);
    if !old.is_null() {
        entity_clean_up_old_reference(old.into(), r.cast::<u8>());
    }
    let v = rd::<GPtr<u8>>(this, 0x10);
    wr::<GPtr<u8>>(r, 0, v);
    entity_register_reference(v.into(), r);
}

/// The occupant of the seat being taken (read again through `occ` before every use, as the original
/// does) is thrown out unless it is the ped or has an active task 0x2C0, 0x338, 0x2C1 or 0x33A: a stack
/// `CTaskSimpleCarSetPedOut(veh, ComputeTargetDoorToExit(veh, occupant), true)` (0x18 bytes, zeroed
/// here) with +0x11 = 1 is run once on the occupant and destroyed.
fn throw_out_occupant(this: GPtr<u8>, ped: GPtr<u8>, occ: impl Fn() -> GPtr<u8>) {
    let o = occ();
    if o == ped || o.is_null() {
        return;
    }
    for ty in [0x2C0, 0x338, 0x2C1, 0x33A] {
        if TaskManager::from(rd::<GPtr<u8>>(occ(), 0x47C).byte_add(4)).find_active_task_by_type((ty as u32) as i32).is_some() {
            return;
        }
    }
    let door = car_enter_exit_compute_target_door_to_exit(rd::<GPtr<u8>>(this, 0x10), occ()) as u32;
    let mut so = [0u32; 6];
    let sp = slot(&mut so);
    car_set_ped_out_ctor(sp, rd::<GPtr<u8>>(this, 0x10), door, 1);
    wr::<u8>(sp, 0x11, 1);
    car_set_ped_out_process_ped(sp, occ());
    car_set_ped_out_dtor(sp);
}

/// Warp: the ped's position (matrix +0x30.., else +4..) = the vehicle's (matrix +0x30.., else +4..).
fn warp_ped_to_vehicle(this: GPtr<u8>, ped: Ped) {
    let v = rd::<GPtr<u8>>(this, 0x10);
    let vm = rd::<GPtr<u8>>(v, 0x14);
    let src = if vm.is_null() {
        v.byte_add(4)
    } else {
        vm.byte_add(0x30)
    };
    let p = [rd::<f32>(src, 0), rd::<f32>(src, 4), rd::<f32>(src, 8)];
    for (i, c) in (0isize..).zip(p) {
        let pm = ped.matrix().get().ptr();
        let c = f32_of(x(c));
        if pm.is_null() {
            wr::<f32>(ped.ptr(), 4 + i * 4, c);
        } else {
            wr::<f32>(pm, 0x30 + i * 4, c);
        }
    }
}

/// Player bookkeeping shared by both tasks: players clear adrenaline (+0x480 -> +0x8D = 1); a player
/// entering a vehicle without bit 1 of +0x42A sets it and reports crime 6 (`FindPlayerPed(-1)`).
fn set_ped_in_player_bits(this: GPtr<u8>, ped: Ped) {
    if ped_is_player(ped.ptr()) != 0 {
        wr::<u8>(ped.player_data().read(), 0x8D, 1);
        player_ped_clear_adrenaline(ped.ptr());
    }
    if ped_is_player(ped.ptr()) != 0 {
        let v = rd::<GPtr<u8>>(this, 0x10);
        let b = rd::<u8>(v, 0x42A);
        if b & 2 == 0 {
            wr::<u8>(v, 0x42A, b | 2);
            let p = find_player_ped(-1);
            crime_report_crime(6, rd::<GPtr<u8>>(this, 0x10), p);
        }
    }
}

/// Ped state shared by both tasks after the seat is taken: `UpdateStatEnteringVehicle`,
/// `SetMoveState(0)`, ped vtable +0x5C, +0x1C bit 0 cleared, vehicle +0x45C word 0xFFFF -> 15000.
fn set_ped_in_ped_state(this: GPtr<u8>, ped: GPtr<u8>) {
    let ped_view = Ped::from(ped);
    ped_update_stat_entering_vehicle(ped);
    ped_set_move_state(ped, 0);
    v_ped_slot_5c(ped);
    ped_view.flags().update(|f| f - EntityFlags::USES_COLLISION);
    let v = rd::<GPtr<u8>>(this, 0x10);
    if rd::<u16>(v, 0x45C) == 0xFFFF {
        wr::<u16>(v, 0x45C, 0x3A98);
    }
}

#[hook]
impl TaskSimpleCarSetPedInAsDriver {
    /// `CTaskSimpleCarSetPedInAsDriver::ProcessPed(CPed*)` (0x64B950). Re-points the ped's vehicle (+0x58C),
    /// throws out another driver (+0x460, see `throw_out_occupant`), +0x55C = +0x558, warps when +0x18 is set.
    /// A group leader with no group +0x34 tells its group (`CEventLeaderEnteredCarAsDriver(veh)`, 0x18-byte
    /// event, wrapped in a stack `CEventGroupEvent` passed to `AddEvent`). `SetDriver`, ped +0x46C |= 0x100,
    /// player bits, ped state, vehicle +0x428 bit 4 = !(+0x42D bit 1), `SetPedState(0x32)`. Vehicle status
    /// (+0x36 bits 3..7): players 0; other peds 7 (vehicle class +0x594 == 6) or 3, except when it is 2 and
    /// ped +0x484 != 2. +0x19 -> `ClearGettingInFlags`, +0x1A subtracted from vehicle +0x485,
    /// `RemoveGetInAnims`, `AddInCarAnim(veh, ped, true)`, `RemoveWeaponWhenEnteringVehicle(0)`; ped +0x46C
    /// bit 13 cleared when vehicle +0x429 bit 1 is set and the model (+0x22) is not 0x1AF, else set. Primary
    /// task 4 = `CTaskSimpleCarDrive(veh, +0x14 or 0 when warping, 0)` (0x60 bytes, null when the pool is full).
    /// A player taking a law-enforcement vehicle adds a stack `CEventCopCarBeingStolen(ped, veh)` to the global
    /// event group. True.
    #[hook(addr = 0x64B950, conv = thiscall, name = "CTaskSimpleCarSetPedInAsDriver::ProcessPed", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        set_ped_vehicle_ref(self.ptr(), ped.ptr());
        throw_out_occupant(self.ptr(), ped.ptr(), || GPtr::<u8>::from(self.target_vehicle().get().driver().read()));
        ped.aiming_rotation().bits().write(ped.current_rotation().bits().read());
        if self.warping_in_to_car().read() {
            warp_ped_to_vehicle(self.ptr(), ped);
        }
        let grp = GPtr::from_addr(ped_groups_get_peds_group(ped.ptr().addr() as u32) as usize);
        if !grp.is_null() && group_membership_is_leader(grp.byte_add(8), ped.ptr()) != 0 && rd::<u32>(grp, 0x34) == 0 {
            let e = event_new(0x18);
            let ev = if e.is_null() {
                GPtr::NULL
            } else {
                event_leader_entered_car_as_driver_ctor(e, self.target_vehicle().get().ptr())
            };
            let mut ge = [0u32; 6];
            let gp = slot(&mut ge);
            event_group_event_ctor(gp, ped.ptr(), ev);
            group_intelligence_add_event(grp.byte_add(0x30).into(), gp);
            event_group_event_dtor(gp);
        }
        vehicle_set_driver(self.target_vehicle().get().ptr(), ped.ptr());
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x100));
        set_ped_in_player_bits(self.ptr(), ped);
        set_ped_in_ped_state(self.ptr(), ped.ptr());
        let v = self.target_vehicle().get().ptr();
        let b = rd::<u8>(v, 0x428);
        wr::<u8>(
            v,
            0x428,
            if !Vehicle::from(v).vehicle_flags2().byte_intersects(VehicleFlags2::ENGINE_BROKEN) {
                b | 0x10
            } else {
                b & 0xEF
            },
        );
        ped_set_ped_state(ped.ptr(), 0x32);
        let player = ped_is_player(ped.ptr()) != 0;
        let v = self.target_vehicle().get().ptr();
        let st = rd::<u8>(v, 0x36);
        if player {
            wr::<u8>(v, 0x36, st & 7);
        } else if st & 0xF8 != 0x10 || ped.created_by().read() == 2 {
            wr::<u8>(
                v,
                0x36,
                (st & 7) | if Vehicle::from(v).sub_kind().raw().read() == 6 { 0x38 } else { 0x18 },
            );
        }
        let f = self.door_flags_to_clear().read();
        if f != 0 {
            vehicle_clear_getting_in_flags(self.target_vehicle().get().ptr(), u32::from(f));
        }
        let n = self.num_getting_in_to_clear().read();
        if n != 0 {
            let v = self.target_vehicle().get();
            v.num_getting_in().write(v.num_getting_in().read().wrapping_sub(n));
        }
        car_enter_exit_remove_get_in_anims(ped.ptr());
        car_enter_exit_add_in_car_anim(self.target_vehicle().get().ptr(), ped.ptr(), 1);
        ped_remove_weapon_when_entering_vehicle(ped.ptr(), 0);
        let v = self.target_vehicle().get().ptr();
        let fl = ped.ped_flags().read().bits();
        if Vehicle::from(v).vehicle_flags().byte_intersects(VehicleFlags::IS_BUS) && Vehicle::from(v).model_index().read() != 0x1AF {
            ped.ped_flags().write(PedFlags::from_bits_retain(fl & 0xFFFF_DFFF));
        } else {
            ped.ped_flags().write(PedFlags::from_bits_retain(fl | 0x2000));
        }
        let t = task_new(0x60);
        let t = if t.is_null() {
            GPtr::NULL
        } else if !self.warping_in_to_car().read() {
            car_drive_simple_ctor(t, self.target_vehicle().get().ptr(), GPtr::<u8>::from(self.utility().read()), 0)
        } else {
            car_drive_simple_ctor(t, self.target_vehicle().get().ptr(), GPtr::NULL, 0)
        };
        TaskManager::from(ped.intelligence().read().byte_add(4)).set_task(t.into(), 4, 0);
        if ped_is_player(ped.ptr()) != 0 {
            let v = self.target_vehicle().get().ptr();
            if !v.is_null() && vehicle_is_law_enforcement(v) != 0 {
                let mut ev = [0u32; 8];
                let ep = slot(&mut ev);
                event_cop_car_being_stolen_ctor(ep, ped.ptr(), self.target_vehicle().get().ptr());
                let g = get_event_global_group();
                EventGroup::from(g).add(ep.into(), 0);
                event_cop_car_being_stolen_dtor(ep);
            }
        }
        1
    }
}

#[hook]
impl TaskSimpleCarSetPedInAsPassenger {
    /// `CTaskSimpleCarSetPedInAsPassenger::ProcessPed(CPed*)` (0x64B5D0, entry `push -1; nop; jmp 0x401DB5`, a
    /// protection island that loads `fs:[0]` and jumps back to 0x64B5D8). A ped already in a vehicle (+0x46C
    /// bit 8) with a parent task (+4) makes one `GetTaskType` call on it (result unused). Re-points the ped's
    /// vehicle, +0x46C |= 0x100, +0x55C = +0x558, player bits. Unless vehicle +0x429 bit 1 is set, the seat
    /// is `ComputePassengerIndexFromCarDoor(veh, door +0x14)` and its occupant (+0x464 + 4 * seat) is thrown
    /// out (`throw_out_occupant`); warps when +0x1C is set; `AddPassenger(ped, seat)` for a seat, else the
    /// auto-seat `AddPassenger(ped)`. Ped state, `SetPedState(0x32)`, +0x1D -> `ClearGettingInFlags`, +0x1E
    /// subtracted from vehicle +0x485, `RemoveWeaponWhenEnteringVehicle(0)`, ped +0x46C bit 13 cleared when
    /// vehicle +0x429 bit 1 is set (no model test here), else set; `RemoveGetInAnims`, `AddInCarAnim(veh,
    /// ped, false)`; without warp the line-up utility (+0x18) `ProcessPed(ped, veh, null)`. Primary task 4 =
    /// `CTaskSimpleCarDrive(veh, +0x18, 0)` (0x60 bytes, null when the pool is full). True.
    #[hook(addr = 0x64B5D0, conv = thiscall, name = "CTaskSimpleCarSetPedInAsPassenger::ProcessPed", expect = "6A FF 90 E9 DD 67 DB FF")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            let parent = self.parent().get().ptr();
            if !parent.is_null() {
                v_get_task_type(parent);
            }
        }
        set_ped_vehicle_ref(self.ptr(), ped.ptr());
        let fl = ped.ped_flags().read().bits();
        ped.aiming_rotation().bits().write(ped.current_rotation().bits().read());
        ped.ped_flags().write(PedFlags::from_bits_retain(fl | 0x100));
        set_ped_in_player_bits(self.ptr(), ped);
        let v = self.target_vehicle().get().ptr();
        let seat = if Vehicle::from(v).vehicle_flags().byte_intersects(VehicleFlags::IS_BUS) {
            -1
        } else {
            let s = car_enter_exit_compute_passenger_index_from_car_door(v, (self.target_door().read() as u32) as i32);
            if s != -1 {
                let off = (s as isize).wrapping_mul(4).wrapping_add(0x464);
                throw_out_occupant(self.ptr(), ped.ptr(), || rd::<GPtr<u8>>(self.target_vehicle().get().ptr(), off));
            }
            s
        };
        if self.warping_in_to_car().read() {
            warp_ped_to_vehicle(self.ptr(), ped);
        }
        if seat != -1 {
            vehicle_add_passenger_fixed(self.target_vehicle().get().ptr(), ped.ptr(), seat);
        } else {
            vehicle_add_passenger_auto(self.target_vehicle().get().ptr(), ped.ptr());
        }
        set_ped_in_ped_state(self.ptr(), ped.ptr());
        ped_set_ped_state(ped.ptr(), 0x32);
        let f = self.door_flags_to_clear().read();
        if f != 0 {
            vehicle_clear_getting_in_flags(self.target_vehicle().get().ptr(), u32::from(f));
        }
        let n = self.num_getting_in_to_clear().read();
        if n != 0 {
            let v = self.target_vehicle().get();
            v.num_getting_in().write(v.num_getting_in().read().wrapping_sub(n));
        }
        ped_remove_weapon_when_entering_vehicle(ped.ptr(), 0);
        let bit = self.target_vehicle().get().vehicle_flags().byte_intersects(VehicleFlags::IS_BUS);
        let fl = ped.ped_flags().read().bits();
        ped.ped_flags().write(PedFlags::from_bits_retain(if bit { fl & 0xFFFF_DFFF } else { fl | 0x2000 }));
        car_enter_exit_remove_get_in_anims(ped.ptr());
        car_enter_exit_add_in_car_anim(self.target_vehicle().get().ptr(), ped.ptr(), 0);
        if !self.warping_in_to_car().read() {
            line_up_process_ped(
                self.utility().read().into(),
                ped.ptr(),
                self.target_vehicle().get().ptr(),
                GPtr::NULL,
            );
        }
        let t = task_new(0x60);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            car_drive_simple_ctor(t, self.target_vehicle().get().ptr(), GPtr::<u8>::from(self.utility().read()), 0)
        };
        TaskManager::from(ped.intelligence().read().byte_add(4)).set_task(t.into(), 4, 0);
        1
    }
}

// ---------------------------------------------------------------------------------------------
// CTaskComplexEnterCar helpers, CTaskComplexGoToCarDoorAndStandStill::IsVehicleInRange
// ---------------------------------------------------------------------------------------------

#[hook]
impl TaskComplexEnterCar {
    /// `CTaskComplexEnterCar::SetVehicleFlags(CPed*)` (0x63AB90): `f = ComputeDoorFlag(veh +0xC, door +0x14,
    /// true)`, `SetGettingInFlags(f)`, +0x44 = f (byte), +0x28 = 1, vehicle +0x485 += 1. With a second door
    /// (+0x18): its flag (low byte stored over the ped argument slot) differs from `f` -> `SetGettingInFlags`
    /// gets that whole slot dword (flag byte + the upper three bytes of the ped pointer; the callee reads the
    /// low byte) and +0x44 |= flag.
    #[hook(addr = 0x63AB90, conv = thiscall, name = "CTaskComplexEnterCar::SetVehicleFlags", expect = "51 53 56 8B F1")]
    pub fn set_vehicle_flags(self, ped: GPtr<u8>) {
        let f = car_enter_exit_compute_door_flag(self.car().get().ptr(), self.target_door().read() as u32, 1);
        vehicle_set_getting_in_flags(self.car().get().ptr(), f);
        let v = self.car().get();
        self.door_flags_set().write(f as u8);
        self.num_getting_in_set().write(1);
        v.num_getting_in().write(v.num_getting_in().read().wrapping_add(1));
        let d2 = self.target_door_opposite_to_flag().read() as u32;
        if d2 == 0 {
            return;
        }
        let f2 = car_enter_exit_compute_door_flag(self.car().get().ptr(), d2, 1) as u8;
        if u32::from(f2) == f {
            return;
        }
        let s = ((ped.addr() as u32) & 0xFFFF_FF00) | u32::from(f2);
        vehicle_set_getting_in_flags(self.car().get().ptr(), s);
        self.door_flags_set().write(self.door_flags_set().read() | f2);
    }

    /// `CTaskComplexEnterCar::PrepareVehicleForPedEnter(CPed*)` (0x63AC10): a non-zero vehicle (+0xC) byte
    /// +0x3D0 is copied to +0x48 as a float (`fild`). Then +0x3D0 = 0, except for a player when the door
    /// (+0x14) is one to open (`CarHasDoorToOpen`) but not openable (`CarHasOpenableDoor(veh, door, ped)`).
    #[hook(addr = 0x63AC10, conv = thiscall, name = "CTaskComplexEnterCar::PrepareVehicleForPedEnter", expect = "51 56 8B F1 8B 46 0C")]
    pub fn prepare_vehicle_for_ped_enter(self, ped: GPtr<u8>) {
        let b = self.car().get().auto_pilot().cruise_speed().read();
        if b != 0 {
            self.cruise_speed().write(f32_of(xi(i32::from(b))));
        }
        if ped_is_player(ped) != 0
            && car_enter_exit_car_has_door_to_open(self.car().get().ptr(), self.target_door().read() as u32) != 0
            && car_enter_exit_car_has_openable_door(self.car().get().ptr(), self.target_door().read() as u32, ped) == 0
        {
            return;
        }
        self.car().get().auto_pilot().cruise_speed().write(0);
    }

    /// `CTaskComplexEnterCar::PreparePedForVehicleEnter(CPed*)` (0x63AC80, `this` unused): ped +0x1C bit 0
    /// cleared; with a duck task (`GetTaskDuck(true)` on +0x47C) a second `GetTaskDuck(true)` is asked to
    /// abort (`MakeAbortable(ped, 1, null)`).
    #[hook(addr = 0x63AC80, conv = thiscall, name = "CTaskComplexEnterCar::PreparePedForVehicleEnter", expect = "56 8B 74 24 08")]
    pub fn prepare_ped_for_vehicle_enter(self, ped: GPtr<u8>) {
        let ped_view = Ped::from(ped);
        ped_view.flags().update(|f| f - EntityFlags::USES_COLLISION);
        if intelligence_get_task_duck(ped_view.intelligence().read(), 1).is_null() {
            return;
        }
        let d = intelligence_get_task_duck(ped_view.intelligence().read(), 1);
        v_make_abortable(d, ped, 1, GPtr::NULL);
    }

    /// `CTaskComplexEnterCar::CreateTaskUtilityLineUpPedWithCar(CPed*)` (0x63ACC0): `offset =
    /// GetPositionToOpenCarDoor(veh +0xC, door +0x14) - ped position` (matrix +0x30, else +4; each component
    /// rounded to f32), +0x38 = a CRT-heap (`operator new(0x1C)`) `CTaskUtilityLineUpPedWithCar(offset, 600,
    /// 0, door)`, null when the allocation fails.
    #[hook(addr = 0x63ACC0, conv = thiscall, name = "CTaskComplexEnterCar::CreateTaskUtilityLineUpPedWithCar", expect = "64 A1 00 00 00 00")]
    pub fn create_task_utility_line_up_ped_with_car(self, ped: Ped) {
        let m = ped.matrix().get().ptr();
        let pp = if m.is_null() {
            ped.placement().ptr()
        } else {
            m.byte_add(0x30)
        };
        let mut out = [0u32; 3];
        let r = car_enter_exit_get_position_to_open_car_door(
            slot(&mut out),
            self.car().get().ptr(),
            (self.target_door().read() as u32) as i32,
        );
        let mut off = [0f32; 3];
        for (i, o) in (0isize..).zip(off.iter_mut()) {
            *o = f32_of(x(rd::<f32>(r, i * 4)).fsub_m(rd::<f32>(pp, i * 4)));
        }
        let t = operator_new(0x1C);
        let u = if t.is_null() {
            GPtr::NULL
        } else {
            line_up_ped_with_car_ctor(t, slot(&mut off), 0x258, 0, self.target_door().read() as u32)
        };
        self.line_up_utility().write(u.into());
    }
}

#[hook]
impl TaskComplexGoToCarDoorAndStandStill {
    /// `CTaskComplexGoToCarDoorAndStandStill::IsVehicleInRange(CPed*)` (0x6458A0): with `d` = vehicle (+0xC)
    /// position - ped position (matrix +0x30, else +4; kept in x87 precision), true when `r * r >
    /// (dz*dz + dx*dx) + dy*dy` for the range `r` at +0x20 (false for NaN). Returns 0/1 in EAX.
    #[hook(addr = 0x6458A0, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::IsVehicleInRange", expect = "8B 41 0C 8B 50 14", preserve = "ecx")]
    pub fn is_vehicle_in_range(self, ped: Ped) -> u32 {
        let v = self.vehicle().get().ptr();
        let vm = GPtr::<u8>::from(Vehicle::from(v).matrix().read());
        let vp = if vm.is_null() {
            v.byte_add(4)
        } else {
            vm.byte_add(0x30)
        };
        let pm = ped.matrix().get().ptr();
        let pp = if pm.is_null() {
            ped.placement().ptr()
        } else {
            pm.byte_add(0x30)
        };
        let dx = x(rd::<f32>(vp, 0)).fsub_m(rd::<f32>(pp, 0));
        let dy = x(rd::<f32>(vp, 4)).fsub_m(rd::<f32>(pp, 4));
        let dz = x(rd::<f32>(vp, 8)).fsub_m(rd::<f32>(pp, 8));
        let r = x(self.max_seek_dist().read());
        let s = dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy));
        u32::from(!r.fmul(r).fcom(s).test_any(0x41))
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_CAR_ALIGN_SET_PED_POSITION,
    HOOK_CAR_ALIGN_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_COMPUTE_ANIM_ID_TO_HOOK,
    HOOK_OPEN_DOOR_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_INSIDE_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_INSIDE_COMPUTE_ANIM_ID,
    HOOK_CLOSE_INSIDE_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_OUTSIDE_SET_PED_POSITION,
    HOOK_CLOSE_OUTSIDE_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_GET_IN_SET_PED_POSITION,
    HOOK_GET_IN_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_CAR_ALIGN_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_INSIDE_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_OUTSIDE_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_GET_IN_START_ANIM,
    HOOK_TASK_SIMPLE_CAR_ALIGN_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_OPEN_DOOR_FROM_OUTSIDE_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_INSIDE_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_CLOSE_DOOR_FROM_OUTSIDE_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_GET_IN_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_SET_PED_IN_AS_DRIVER_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_SET_PED_IN_AS_PASSENGER_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_ALIGN_FIX_HEADING,
    HOOK_TASK_COMPLEX_ENTER_CAR_SET_VEHICLE_FLAGS,
    HOOK_TASK_COMPLEX_ENTER_CAR_PREPARE_VEHICLE_FOR_PED_ENTER,
    HOOK_TASK_COMPLEX_ENTER_CAR_PREPARE_PED_FOR_VEHICLE_ENTER,
    HOOK_TASK_COMPLEX_ENTER_CAR_CREATE_TASK_UTILITY_LINE_UP_PED_WITH_CAR,
    HOOK_TASK_COMPLEX_GO_TO_CAR_DOOR_AND_STAND_STILL_IS_VEHICLE_IN_RANGE,
];
