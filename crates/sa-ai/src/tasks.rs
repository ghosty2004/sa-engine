//! Hand-ported `CTask*` bodies (PORT-AI-1, helper A): task constructors, `Clone`, `MakeAbortable`,
//! sub-task creation/control, `CTaskManager` / `CTaskCategories` leaves and task static helpers.
//! Ported from the 1.0 US bytes (the EXE wins over gta-reversed). Every call to another catalogued function
//! goes through `orig!` at the original address; task objects keep their original vtables and come from the
//! original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_stream::bindings::anim_blend_animation_hier;
use sa_anim::bindings::anim_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use crate::bindings::attractor_get_head_of_queue;
use crate::bindings::be_in_couple_abort_arm_ik as be_in_couple_abort_arm_ik_orig;
use crate::bindings::car_drive_create_sub_task;
use crate::bindings::car_drive_timed_ctor as car_drive_timed_ctor_orig;
use sa_core::bindings::clump_get_association;
use crate::bindings::dtor_669d20 as wander_dtor_669d20;
use crate::bindings::event_group_remove_invalid_events;
use crate::bindings::event_group_reorganise;
use crate::bindings::event_leader_exited_car_as_driver_ctor;
use sa_anim::bindings::ik_abort_look_at;
use crate::bindings::ik_abort_point_arm;
use crate::bindings::ik_is_arm_pointing;
use crate::bindings::leave_boat_ctor;
use crate::bindings::leave_car_create_sub_task;
use crate::bindings::line_up_dtor as line_up_ped_with_car_dtor;
use crate::bindings::line_up_ped_with_car_process_ped;
use crate::bindings::partner_dtor;
use sa_world::bindings::pause_ctor as simple_pause_ctor;
use crate::bindings::ped_set_radio_station;
use crate::bindings::play_hand_signal_anim_ctor as play_hand_signal_anim_ctor_orig;
use crate::bindings::run_timed_anim_ctor2;
use crate::bindings::task_complex_dtor;
use crate::bindings::task_timer_is_out_of_time;
use sa_anim::bindings::vehicle_anim_group_get_group;
use crate::bindings::vehicle_clear_getting_out_flags;
use crate::bindings::wander_create_first_sub_task;
use sa_core::bindings::atexit as crt_atexit;
use sa_core::bindings::car_set_ped_out_ctor;
use sa_core::bindings::car_set_ped_out_dtor;
use sa_core::bindings::car_set_ped_out_process_ped;
use sa_core::bindings::crt_free_8214bd as crt_free;
use sa_core::bindings::eh_vector_ctor as crt_eh_vector_ctor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::general_random_int_in_range;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_stream::bindings::streaming_request_model;
use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_core::bindings::get_animation_block_index as anim_get_block_index;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::are_friends as ped_intelligence_are_friends;
use sa_world::bindings::compute_target_door_to_exit as car_enter_exit_compute_target_door_to_exit;
use sa_world::bindings::crt_printf as crt_debug_printf;
use sa_world::bindings::event_group_event_ctor;
use sa_world::bindings::event_group_event_dtor;
use sa_world::bindings::get_pad_from_player as player_get_pad_from_player;
use sa_world::bindings::get_ped_attractor_manager;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::matrix_copy_ctor;
use sa_world::bindings::membership_is_leader as group_membership_is_leader;
use sa_world::bindings::multiply3x3 as multiply_3x3;
use sa_world::bindings::pad_get_sprint;
use sa_core::bindings::ped_get_bone_position;
use crate::bindings::ped_groups_get_peds_group;
use sa_world::bindings::ped_set_ped_position_in_car;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_simple_dtor;
use sa_world::bindings::tm_find_task_by_type as task_manager_find_task_by_type;
use sa_world::bindings::upside_down_car_check_is_car_upside_down;
use sa_world::bindings::vehicle_audio_player_about_to_exit_as_driver;
use sa_world::bindings::wander_ctor as wander_ctor_66f450;
use sa_world::bindings::wander_standard_ctor;
use crate::bindings::create_sub_task_o as play_hand_signal_create_sub_task;
use crate::bindings::facial_get_anim_id;
use crate::bindings::gang_hassle_ped_ctor;
use crate::bindings::go_to_vehicle_and_lean_ctor;
use crate::bindings::is_gang_ped_type as ped_type_5fe9c0;
use crate::bindings::partner_deal_ctor;
use crate::bindings::run_anim_ctor2;
use sa_anim::bindings::assoc_set_current_time as anim_set_current_time;
use crate::bindings::group_intelligence_add_event;
use sa_world::bindings::ped_say;
use sa_world::bindings::run_named_anim_ctor;
use sa_world::bindings::seek_entity_standard_ctor;
use sa_world::bindings::simple_car_drive_ctor as car_drive_simple_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::gang_follower_ctor;
use crate::bindings::should_load_gang_anims;
use crate::views::EventGroup;
use crate::views::{PedAttractorManager, PedIntelligence, TaskComplex, TaskComplexBeInCouple, TaskComplexCarDrive, TaskComplexEvasiveStep, TaskComplexGangFollower, TaskComplexGoToAttractor, TaskComplexGoToPointAndStandStill, TaskComplexLeaveCar, TaskComplexObserveTrafficLights, TaskComplexPartner, TaskComplexPartnerChat, TaskComplexPartnerDeal, TaskComplexPlayHandSignalAnim, TaskComplexPlayHandSignalAnimFlags, TaskComplexSequence, TaskComplexSmartFleeEntity, TaskComplexWanderCop, TaskComplexWanderFlags, TaskComplexWanderGang, TaskComplexWanderStandard, TaskGangHasslePed, TaskGoToVehicleAndLean, TaskSimpleAchieveHeading, TaskSimpleAchieveHeadingFlags, TaskSimpleAnim, TaskSimpleAnimFlags, TaskSimpleCarDrive, TaskSimpleCarDriveFlags, TaskSimpleCarDriveTimed, TaskSimpleCarSetPedInAsPassenger, TaskSimpleEvasiveStep, TaskSimpleFacial, TaskSimpleInAir, TaskSimpleLand, TaskSimpleLandFlags, TaskSimplePlayHandSignalAnim, TaskSimpleRunNamedAnim, TaskSimpleStandStill, TaskUtilityLineUpPedWithCar};
use sa_anim::views::AnimFlags;
use sa_world::views::{Ped, PedFlags, PedFlags3};
use sa_core::view::View;
use crate::views::PedGroupIntelligence;
use sa_core::rdata;
use sa_world::views::Vehicle;
use crate::views::TaskSimpleCarGetOut;
use crate::views::TaskSimpleCarCloseDoorFromOutside;
use crate::views::TaskComplexWanderCriminal;
use crate::views::TaskComplexObserveTrafficLightsAndAchieveHeading;
use crate::views::TaskComplexCarDriveWander;
use sa_world::views::PedFlags4;
use sa_core::rdata::ONE_AT_86FC2C;
use sa_pop::globals::WANDER_ARG;
use crate::views::TaskSimpleSitIdle;
use crate::views::TaskSimpleSay;
use crate::views::TaskSimpleChat;
use crate::views::TaskComplexWanderProstitute;
use crate::views::PedGroup;
orig! {
    // ---- virtual slots (CTask / CTaskComplex vtable layout) ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateNextSubTask(CPed*)` (vtable +0x20)
    fn v_create_next_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x20 => unported;
    /// `CTaskComplexPartner::CreateFirstSubTask(CPed*)` (0x681F20)
    fn partner_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall 0x681F20 => unported;
    /// `CTask` virtual destructor (vtable +0, called with the deleting flag)
    fn v_delete(t: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CTrafficLights::LightForPeds()` (0x49D400)
    fn traffic_lights_light_for_peds() -> u8 = cdecl 0x49D400 => unported;
    /// `CAEPedSpeechAudioEntity::ReleasePedConversation()` (0x4E52A0, static)
    fn release_ped_conversation() = cdecl 0x4E52A0 => unported;
    /// `CTaskSimpleCarDrive::ProcessPed(CPed*)` (0x644470)
    fn car_drive_process_ped(t: GPtr<u8>, ped: Ped) -> u8 = thiscall 0x644470 => unported;
    /// `CEvent::HasEditableResponse` (CEvent vtable +0x24)
    fn v_event_has_editable_response(e: GPtr<u8>) -> u8 = thiscall vslot 0x24 => unported;
    /// `CEvent::GetEventType` (CEvent vtable +4)
    fn v_event_get_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `FUN_005f6450`: `CPedGroupDefaultTaskAllocatorFollowAnyMeans` constructor (vtable only)
    fn alloc_ctor_5f6450(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F6450 => unported;
    /// `FUN_005f6480`: `CPedGroupDefaultTaskAllocatorFollowLimited` constructor
    fn alloc_ctor_5f6480(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F6480 => unported;
    /// `FUN_005f64b0`: `CPedGroupDefaultTaskAllocatorStandStill` constructor
    fn alloc_ctor_5f64b0(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F64B0 => unported;
    /// `FUN_005f64e0`: `CPedGroupDefaultTaskAllocatorChat` constructor
    fn alloc_ctor_5f64e0(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F64E0 => unported;
    /// `FUN_005f6510`: `CPedGroupDefaultTaskAllocatorRandom` constructor
    fn alloc_ctor_5f6510(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F6510 => unported;
    /// `FUN_005f6540`: `CPedGroupDefaultTaskAllocatorSitInLeaderCar` constructor
    fn alloc_ctor_5f6540(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x5F6540 => unported;
    /// `FUN_00694850`: the formation offsets constructor
    fn formation_offsets_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x694850 => unported;
    /// `CTaskComplexWander::GetWanderType` (vtable +0x2C)
    fn v_get_wander_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x2C => unported;
    /// `CTask::GetSubTask` (vtable +8)
    fn v_get_sub_task(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x8 => unported;
    /// `RpAnimBlend::RpAnimBlendClumpGetAssociation-Hier(RpClump*, bool, CAnimBlendHierarchy*)` (0x4D68E0)
    fn clump_get_association_hier(clump: u32, b: u32, hier: u32) -> GPtr<u8> = cdecl 0x4D68E0 => unported;
    impl TaskComplexEvasiveStep {
    }
    impl TaskComplexSequence {
        /// `CTaskComplexSequence::CreateNextSubTask-Internal(CPed*, int32* progress, int32* repeat)` (0x632C70)
        pub fn create_next_sub_task_internal(self, ped: Ped, progress: GPtr<u8>, repeat: GPtr<u8>) -> GPtr<u8> = thiscall 0x632C70 => unported;
    }
    impl TaskComplexCarDrive {
        /// `CTaskComplexCarDrive::Constructor_1` (0x63C940, `ret 0x10`)
        pub fn constructor_1(self, a0: u32, a1: u32, a2: i32, a3: u32) -> GPtr<u8> = thiscall 0x63C940 => unported;
    }
    impl PedAttractorManager {
        /// `CPedAttractorManager::BroadcastArrival-(CPed*, CPedAttractor*)` (0x5EFE20, `ret 8`)
        pub fn broadcast_arrival(self, ped: Ped, attr: GPtr<u8>) -> u8 = thiscall 0x5EFE20 => unported;
    }
    impl TaskSimpleEvasiveStep {
    }
    impl TaskSimpleRunNamedAnim {
        /// `CTaskSimpleRunNamedAnim::OffsetPedPosition(CPed*)` (0x61AB00, `ret 4`)
        pub fn offset_ped_position(self, ped: Ped) = thiscall 0x61AB00 => unported;
    }
    impl TaskUtilityLineUpPedWithCar {
        /// `CTaskUtilityLineUpPedWithCar::GetLocalPositionToOpenCarDoor(CVector* out, CVehicle*, float, assoc)`
        /// (0x64FC10, `ret 0x10`)
        pub fn get_local_position_to_open_car_door(self, out: GPtr<u8>, veh: GPtr<u8>, t: u32, a: u32) -> GPtr<u8> = thiscall 0x64FC10 => unported;
    }
}

/// `CTaskComplexWanderGang::ScanForStuff(CPed*)` (0x66F640): `ret 4`.
/// Not hookable: the body up to its `ret` is shorter than the 5-byte patch.
#[sa_core::native(addr = 0x66F640, conv = thiscall, name = "CTaskComplexWanderGang::ScanForStuff")]
pub fn wander_gang_scan_for_stuff(_this: GPtr<u8>, _ped: GPtr<u8>) {}

/// `CTaskComplexWanderProstitute::CreateFirstSubTask(CPed*)` (0x674920): tail jump to
/// `CTaskComplexWander::CreateFirstSubTask`.
#[hook(addr = 0x674920, conv = thiscall, name = "CTaskComplexWanderProstitute::CreateFirstSubTask", expect = "E9 BB F7 FF FF 90")]
pub fn wander_prostitute_create_first_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    wander_create_first_sub_task(this, ped.into())
}

#[hook]
impl TaskComplexPartnerDeal {
    /// `CTaskComplexPartnerDeal::CreateFirstSubTask(CPed*)` (0x6823B0): tail jump to
    /// `CTaskComplexPartner::CreateFirstSubTask`.
    #[hook(addr = 0x6823B0, conv = thiscall, name = "CTaskComplexPartnerDeal::CreateFirstSubTask", expect = "E9 6B FB FF FF 90")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        partner_create_first_sub_task(self.into(), ped)
    }
}

#[hook]
impl TaskComplexObserveTrafficLights {
    /// `CTaskComplexObserveTrafficLights::CreateFirstSubTask(CPed*)` (0x6318D0): tail jump to the virtual
    /// `CreateNextSubTask(ped)` (vtable +0x20).
    #[hook(addr = 0x6318D0, conv = thiscall, name = "CTaskComplexObserveTrafficLights::CreateFirstSubTask", expect = "8B 01 FF 60 20")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        v_create_next_sub_task(self.into(), ped)
    }
}

#[hook]
impl TaskComplexEvasiveStep {
    /// `CTaskComplexEvasiveStep::CreateFirstSubTask(CPed*)` (0x653540): overwrites its argument with 0x386
    /// and tail-jumps to `CreateSubTask(0x386)`.
    #[hook(addr = 0x653540, conv = thiscall, name = "CTaskComplexEvasiveStep::CreateFirstSubTask", expect = "C7 44 24 04 86 03 00 00")]
    pub fn create_first_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        self.create_sub_task(0x386)
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::CreateFirstSubTask(CPed*)` (0x6837E0): tail jump to the virtual
    /// `CreateNextSubTask(ped)` (vtable +0x20).
    #[hook(addr = 0x6837E0, conv = thiscall, name = "CTaskComplexBeInCouple::CreateFirstSubTask", expect = "8B 01 FF 60 20")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        v_create_next_sub_task(self.into(), ped)
    }
}

#[hook]
impl TaskComplex {
    /// `CTaskComplex::MakeAbortable(CPed*, int32, const CEvent*)` (0x4211B0): tail jump to the sub-task's
    /// virtual `MakeAbortable` (vtable +0x18) with the same arguments.
    #[hook(addr = 0x4211B0, conv = thiscall, name = "CTaskComplex::MakeAbortable", expect = "8B 49 08 8B 01")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        v_make_abortable(self.sub_task().read().into(), ped, priority, event)
    }
}

/// `CTaskSimpleAnim::FinishRunAnimCB(CAnimBlendAssociation*, void* task)` (0x61A8A0, cdecl): sets bit 0 of
/// the task's flags byte (+0xC), then clears its anim pointer (+8).
#[hook(addr = 0x61A8A0, conv = cdecl, name = "CTaskSimpleAnim::FinishRunAnimCB", expect = "8B 44 24 08 80 48 0C 01")]
pub fn task_simple_anim_finish_run_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    wr::<u8>(task, 0xC, rd::<u8>(task, 0xC) | 1);
    wr::<u32>(task, 8, 0);
}

/// `CTaskComplexCarDriveWander::CreateSubTaskCannotGetInCar(CPed*)` (0x643240):
/// `CTaskComplexCarDrive::CreateSubTask(0x390, ped)`.
#[hook(addr = 0x643240, conv = thiscall, name = "CTaskComplexCarDriveWander::CreateSubTaskCannotGetInCar", expect = "8B 44 24 04 50")]
pub fn car_drive_wander_create_sub_task_cannot_get_in_car(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    car_drive_create_sub_task(this, 0x390, ped.into())
}

/// `CTaskCategories::IsFollowPedTask` (0x698610, cdecl): only clears the two output bytes (arguments 2 and
/// 3); the task argument is not read.
#[hook(addr = 0x698610, conv = cdecl, name = "CTaskCategories::IsFollowPedTask", expect = "8B 44 24 08 8B 4C 24 0C")]
pub fn task_categories_is_follow_ped_task(_task: GPtr<u8>, out_a: GPtr<u8>, out_b: GPtr<u8>) {
    wr::<u8>(out_a, 0, 0);
    wr::<u8>(out_b, 0, 0);
}

#[hook]
impl TaskComplexSequence {
    /// `CTaskComplexSequence::CreateNextSubTask-V(CPed*)` (0x638A40): the internal helper with
    /// `&m_nCurrentTaskIndex` (+0xC) and `&m_nRepeatedCount`-like counter at +0x34.
    #[hook(addr = 0x638A40, conv = thiscall, name = "CTaskComplexSequence::CreateNextSubTask-V", expect = "8D 41 34 50 8B 44 24 08")]
    pub fn create_next_sub_task_v(self, ped: Ped) -> GPtr<u8> {
        self.create_next_sub_task_internal(ped, self.ptr().byte_add(0xC), self.ptr().byte_add(0x34))
    }
}

/// `CTaskComplexObserveTrafficLightsAndAchieveHeading::CTaskComplexObserveTrafficLightsAndAchieveHeading`
/// (0x631910): `CTaskComplex` base, +0xC = a0, vtable 0x86DFC4, +0x10 = a1.
#[hook(addr = 0x631910, conv = thiscall, name = "CTaskComplexObserveTrafficLightsAndAchieveHeading::CTaskComplexObserveTrafficLightsAndAchieveHeading", expect = "56 8B F1 E8 98 8A FE FF")]
pub fn observe_traffic_lights_and_achieve_heading_ctor(this: GPtr<u8>, a0: u32, a1: u32) -> GPtr<u8> {
    let task_complex_observe_traffic_lights_and_achieve_heading = TaskComplexObserveTrafficLightsAndAchieveHeading::from(this);
    task_complex_ctor(this.addr() as u32);
    task_complex_observe_traffic_lights_and_achieve_heading.duration_in_ms().write(a0 as i32);
    task_complex_observe_traffic_lights_and_achieve_heading.vtable().write(0x86DFC4);
    task_complex_observe_traffic_lights_and_achieve_heading.target_heading().bits().write(a1);
    this
}

/// `CTaskSimpleEvasiveStep::FinishAnimEvasiveStepCB(CAnimBlendAssociation*, void* task)` (0x653290, cdecl):
/// sets bit 2 of byte +0x2E of the task's anim (+0x10); when that anim's float +0x1C is not below the
/// constant at 0x858B50 (unordered counts as below), it becomes -4.0; then +0xC = 1 and +0x10 = null.
#[hook(addr = 0x653290, conv = cdecl, name = "CTaskSimpleEvasiveStep::FinishAnimEvasiveStepCB", expect = "8B 4C 24 08 8B 41 10")]
pub fn evasive_step_finish_anim_cb(_anim: GPtr<u8>, task: GPtr<u8>) {
    let a = rd::<GPtr<u8>>(task, 0x10);
    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 4);
    let a = rd::<GPtr<u8>>(task, 0x10);
    if !x(rd::<f32>(a, 0x1C))
        .fcom(x(rdata::ZERO.get()))
        .test_any(0x01)
    {
        wr::<u32>(a, 0x1C, 0xC080_0000);
    }
    wr::<u8>(task, 0xC, 1);
    wr::<u32>(task, 0x10, 0);
}

/// `CTaskComplexCarDriveWander::CTaskComplexCarDriveWander(veh, a1, a2)` (0x63CB10):
/// `CTaskComplexCarDrive::Constructor_1(veh, a2, -1, a1)`, then vtable 0x86E96C.
#[hook(addr = 0x63CB10, conv = thiscall, name = "CTaskComplexCarDriveWander::CTaskComplexCarDriveWander", expect = "8B 44 24 08 8B 54 24 04")]
pub fn car_drive_wander_ctor(this: GPtr<u8>, a0: u32, a1: u32, a2: u32) -> GPtr<u8> {
    let task_complex_car_drive_wander = TaskComplexCarDriveWander::from(this);
    TaskComplexCarDrive::from(this).constructor_1(a0, a2, -1, a1);
    task_complex_car_drive_wander.vtable().write(0x86E96C);
    this
}

/// `CTaskComplexWanderProstitute::CTaskComplexWanderProstitute(a0, a1, a2)` (0x672690):
/// `CTaskComplexWanderStandard(a0, a1, a2)`, vtable 0x870148, +0x38 = 0.
#[hook(addr = 0x672690, conv = thiscall, name = "CTaskComplexWanderProstitute::CTaskComplexWanderProstitute", expect = "8B 44 24 0C 8B 54 24 04")]
pub fn wander_prostitute_ctor(this: GPtr<u8>, a0: u32, a1: u32, a2: u32) -> GPtr<u8> {
    let task_complex_wander_prostitute = TaskComplexWanderProstitute::from(this);
    wander_standard_ctor(this, a0, a1, a2);
    task_complex_wander_prostitute.vtable().write(0x870148);
    task_complex_wander_prostitute.start_time_in_ms().write(0);
    this
}

/// `CTaskCategories::IsKillPedTask(CTask*, bool*, bool*)` (0x6985E0, cdecl): clears both outputs, then sets
/// the first when `task->GetTaskType()` is in 0x3FB..=0x3FD.
#[hook(addr = 0x6985E0, conv = cdecl, name = "CTaskCategories::IsKillPedTask", expect = "8B 44 24 0C 8B 4C 24 04")]
pub fn task_categories_is_kill_ped_task(task: GPtr<u8>, out_a: GPtr<u8>, out_b: GPtr<u8>) {
    wr::<u8>(out_a, 0, 0);
    wr::<u8>(out_b, 0, 0);
    let t = v_get_task_type(task);
    if (0x3FB..=0x3FD).contains(&t) {
        wr::<u8>(out_a, 0, 1);
    }
}

/// `CTaskSimpleChat::CTaskSimpleChat(a0)` (0x5F65A0): `CTaskSimpleRunTimedAnim::Constructor-2(0, 0xC, 4.0,
/// -4.0, a0, 0x1A0, 0x86C7B4, 0)`, then vtable 0x86C78C.
#[hook(addr = 0x5F65A0, conv = thiscall, name = "CTaskSimpleChat::CTaskSimpleChat", expect = "8B 44 24 04 56")]
pub fn simple_chat_ctor(this: GPtr<u8>, a0: u32) -> GPtr<u8> {
    let task_simple_chat = TaskSimpleChat::from(this);
    run_timed_anim_ctor2(this, 0, 0xC, 0x4080_0000, 0xC080_0000, a0, 0x1A0, 0x86C7B4, 0);
    task_simple_chat.vtable().write(0x86C78C);
    this
}

#[hook]
impl TaskSimpleAchieveHeading {
    /// `CTaskSimpleAchieveHeading::CTaskSimpleAchieveHeading(heading, a1, a2)` (0x667E20): `CTaskSimple` base,
    /// clears bit 0 of byte +0x14, +8 = heading, vtable 0x86FD74, +0xC = a1, +0x10 = a2.
    #[hook(addr = 0x667E20, conv = thiscall, name = "CTaskSimpleAchieveHeading::CTaskSimpleAchieveHeading", expect = "56 8B F1 E8 68 25 FB FF")]
    pub fn constructor(self, a0: u32, a1: u32, a2: u32) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.flags_14().byte_remove(TaskSimpleAchieveHeadingFlags::IS_DOING_IK);
        self.desired_heading_rad().write(f32::from_bits(a0));
        self.vtable().write(0x86FD74);
        self.heading_change_rate().write(f32::from_bits(a1));
        self.heading_tolerance_rad().write(f32::from_bits(a2));
        self.into()
    }
}

/// `CTaskSimpleFacial` constructor (0x690C70, `(a0, a1)`): `CTaskSimple` base, vtable 0x870AB8, +8 = +0xC =
/// 0, bytes +0x10/+0x11 = 0, +0x18 = a1, +0x14 = a0.
#[hook(addr = 0x690C70, conv = thiscall, name = "CTaskSimpleFacial", expect = "56 8B F1 E8 18 97 F8 FF")]
pub fn simple_facial_ctor(this: GPtr<u8>, a0: u32, a1: u32) -> GPtr<u8> {
    let task_simple_facial = TaskSimpleFacial::from(this);
    task_simple_ctor(this);
    task_simple_facial.vtable().write(0x870AB8);
    task_simple_facial.timer().start_time().write(0);
    task_simple_facial.timer().interval().write(0);
    task_simple_facial.timer().started().write_raw(0);
    task_simple_facial.timer().stopped().write_raw(0);
    task_simple_facial.duration().write(a1 as i32);
    task_simple_facial.type_().write(a0 as i32);
    this
}

/// `CTaskSimpleSay::Constructor(a0, a1)` (0x48E360, body in `.HOODLUM` at 0x15655E0): `CTaskSimple` base,
/// +8 = a0, vtable 0x85A1DC, +0xC = a1, +0x10 = +0x14 = 0, bytes +0x18/+0x19 = 0.
#[hook(addr = 0x48E360, conv = thiscall, name = "CTaskSimpleSay::Constructor", expect = "E9 7B 72 0D 01")]
pub fn simple_say_ctor(this: GPtr<u8>, a0: u32, a1: u32) -> GPtr<u8> {
    let task_simple_say = TaskSimpleSay::from(this);
    task_simple_ctor(this);
    task_simple_say.global_speech_context().write(a0 as i32);
    task_simple_say.vtable().write(0x85A1DC);
    task_simple_say.duration().write(a1 as i32);
    task_simple_say.timer().start_time().write(0);
    task_simple_say.timer().interval().write(0);
    task_simple_say.timer().started().write_raw(0);
    task_simple_say.timer().stopped().write_raw(0);
    this
}

/// `CPedGroupDefaultTaskAllocators::Get(int32)` (0x5F7200, cdecl): the allocator object for 0..=5 through
/// the jump table at 0x5F7238 (note: 4 -> 0xC0991C, 5 -> 0xC09918), else null.
#[hook(addr = 0x5F7200, conv = cdecl, name = "CPedGroupDefaultTaskAllocators::Get", expect = "8B 4C 24 04 33 C0", preserve = "edx")]
pub fn default_task_allocators_get(i: u32) -> u32 {
    match i {
        0 => 0xC09908,
        1 => 0xC0990C,
        2 => 0xC09910,
        3 => 0xC09914,
        4 => 0xC0991C,
        5 => 0xC09918,
        _ => 0,
    }
}

/// `CTaskComplex::SetSubTask(CTask*)` (0x61A430): when the sub-task changes, deletes the old one through its
/// virtual destructor (flag 1), stores the new one at +8 and sets its parent (+4) to `this` when non-null.
#[hook(addr = 0x61A430, conv = thiscall, name = "CTaskComplex::SetSubTask", expect = "56 8B F1 8B 4E 08")]
pub fn task_complex_set_sub_task(this: GPtr<u8>, sub: GPtr<u8>) {
    let task_complex = TaskComplex::from(this);
    let old = GPtr::<u8>::from(task_complex.sub_task().read());
    if old == sub {
        return;
    }
    if !old.is_null() {
        v_delete(old, 1);
    }
    task_complex.sub_task().set_raw(sub);
    if !sub.is_null() {
        wr::<GPtr<u8>>(sub, 4, this);
    }
}

#[hook]
impl TaskSimpleCarDriveTimed {
    /// `CTaskSimpleCarDriveTimed::CTaskSimpleCarDriveTimed(veh, time)` (0x5FF940):
    /// `CTaskSimpleCarDrive::Constructor(veh, 0, 0)`, vtable 0x859E50, +0x60 = time, +0x64 = +0x68 = 0,
    /// bytes +0x6C/+0x6D = 0.
    #[hook(addr = 0x5FF940, conv = thiscall, name = "CTaskSimpleCarDriveTimed::CTaskSimpleCarDriveTimed", expect = "8B 44 24 04 53")]
    pub fn constructor(self, veh: u32, time: u32) -> GPtr<u8> {
        car_drive_simple_ctor(self.into(), GPtr::from_addr(veh as usize), GPtr::NULL, 0);
        self.vtable().write(0x859E50);
        self.time().write(time as i32);
        self.timer().start_time().write(0);
        self.timer().interval().write(0);
        self.timer().started().write_raw(0);
        self.timer().stopped().write_raw(0);
        self.into()
    }
}

#[hook]
impl TaskComplexObserveTrafficLights {
    /// `CTaskComplexObserveTrafficLights::ControlSubTask(CPed*)` (0x6318E0): while the pedestrian light is not
    /// on, asks the sub-task to abort (`MakeAbortable(ped, 0, null)`) and returns null if it agrees; otherwise
    /// the sub-task.
    #[hook(addr = 0x6318E0, conv = thiscall, name = "CTaskComplexObserveTrafficLights::ControlSubTask", expect = "56 8B F1 E8 18 BB E6 FF")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        if traffic_lights_light_for_peds() == 0
            && v_make_abortable(self.sub_task().read().into(), ped, 0, GPtr::NULL) != 0
        {
            return GPtr::NULL;
        }
        self.sub_task().read().into()
    }
}

#[hook]
impl TaskComplexGoToAttractor {
    /// `CTaskComplexGoToAttractor::CreateNextSubTask(CPed*)` (0x66B6C0): broadcasts the arrival at the attractor
    /// (+0xC); when the ped's flag 0x200000 (+0x474) is set and the ped is not the head of the attractor's queue,
    /// clears that flag. Returns null.
    #[hook(addr = 0x66B6C0, conv = thiscall, name = "CTaskComplexGoToAttractor::CreateNextSubTask", expect = "56 8B 74 24 08")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let attr = self.attractor().get();
        let m = get_ped_attractor_manager();
        PedAttractorManager::from(m).broadcast_arrival(ped, attr.into());
        if ped.ped_flags3().read().bits() & 0x200000 != 0 && attractor_get_head_of_queue(self.attractor().read().into()) != ped.ptr()
        {
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() & 0xFFDF_FFFF));
        }
        GPtr::NULL
    }
}

/// `CTaskComplexWanderCriminal::CTaskComplexWanderCriminal(a0, a1, a2)` (0x48E610, body in `.HOODLUM` at
/// 0x156F300): base constructor 0x66F450(a0, a1, a2, [0x86FCB0]), vtable 0x85A23C, +0x28 = +0x2C = 0,
/// bytes +0x30/+0x31 = 0, +0x34 = 0.
#[hook(addr = 0x48E610, conv = thiscall, name = "CTaskComplexWanderCriminal::CTaskComplexWanderCriminal", expect = "E9 EB 0C 0E 01")]
pub fn wander_criminal_ctor(this: GPtr<u8>, a0: u32, a1: u32, a2: u32) -> GPtr<u8> {
    let task_complex_wander_criminal = TaskComplexWanderCriminal::from(this);
    let k = WANDER_ARG.get();
    wander_ctor_66f450(this, a0, a1, a2, k);
    task_complex_wander_criminal.vtable().write(0x85A23C);
    task_complex_wander_criminal.task_timer().start_time().write(0);
    task_complex_wander_criminal.task_timer().interval().write(0);
    task_complex_wander_criminal.task_timer().started().write_raw(0);
    task_complex_wander_criminal.task_timer().stopped().write_raw(0);
    task_complex_wander_criminal.min_next_scan_time().write(0);
    this
}

/// `CTaskSimpleCarCloseDoorFromOutside::ComputeAnimID(int32* group, int32* anim)` (0x646600): door
/// (+0x14) 8/9/10/11 -> anim 0x17D/0x17F/0x17C/0x17E (jump table at 0x646664; other doors leave `*anim`
/// as it is), then `*group = ms_vehicleAnimGroups[veh->m_pHandling->animGroup].GetGroup(*anim)` for the
/// vehicle at +0x10.
#[hook(addr = 0x646600, conv = thiscall, name = "CTaskSimpleCarCloseDoorFromOutside::ComputeAnimID", expect = "8B 41 14 8B 54 24 08")]
pub fn car_close_door_from_outside_compute_anim_id(this: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>) {
    let task_simple_car_close_door_from_outside = TaskSimpleCarCloseDoorFromOutside::from(this);
    match (task_simple_car_close_door_from_outside.door().read() as i32).wrapping_sub(8) {
        0 => wr::<u32>(anim, 0, 0x17D),
        1 => wr::<u32>(anim, 0, 0x17F),
        2 => wr::<u32>(anim, 0, 0x17C),
        3 => wr::<u32>(anim, 0, 0x17E),
        _ => {}
    }
    let veh = task_simple_car_close_door_from_outside.veh().get();
    let a = rd::<u32>(anim, 0);
    let grp = u32::from(rd::<u8>(veh.handling_data().read(), 0xDE));
    let r = vehicle_anim_group_get_group(GPtr::from_addr((grp * 0x94).wrapping_add(0xC1CDC0) as usize), a as i32) as u32;
    wr::<u32>(group, 0, r);
}

#[hook]
impl TaskComplexWanderCop {
    /// 0x460D80 (catalogued as `CTaskComplexWanderCop::CTaskComplexWanderCop`, actually its destructor):
    /// vtable 0x859C80, deletes the task at +0x28 (virtual destructor, flag 1), then the base destructor 0x669D20.
    #[hook(addr = 0x460D80, conv = thiscall, name = "CTaskComplexWanderCop::CTaskComplexWanderCop", expect = "6A FF 68 88 7B 83 00")]
    pub fn constructor(self) {
        self.vtable().write(0x859C80);
        let t = self.go_to_point_and_stand_still_task().get();
        if !t.is_null() {
            v_delete(t.into(), 1);
        }
        wander_dtor_669d20(self.into());
    }
}

#[hook]
impl TaskSimplePlayHandSignalAnim {
    /// `CTaskSimplePlayHandSignalAnim::CTaskSimplePlayHandSignalAnim(a0, a1, bool a2, bool a3)` (0x61AE50):
    /// `CTaskSimple` base; byte +0xC = (old & 0xF8) | ((a3 & 1) << 2); +0x10 = a0; +8 = +0x1C = +0x20 = 0;
    /// vtable 0x86D5B8; +0x14 = a1; byte +0x18 = (a2 != 0).
    #[hook(addr = 0x61AE50, conv = thiscall, name = "CTaskSimplePlayHandSignalAnim::CTaskSimplePlayHandSignalAnim", expect = "56 8B F1 E8 38 F5 FF FF")]
    pub fn constructor(self, a0: u32, a1: u32, a2: u8, a3: u8) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.flags().write(TaskSimpleAnimFlags::from_bits_retain(((a3 & 1) << 2) | (self.flags().read().bits() & 0xF8)));
        self.player_idles_anim_block_id().write(a0 as i32);
        self.anim().clear();
        self.left_hand().clear();
        self.right_hand().clear();
        self.vtable().write(0x86D5B8);
        self.anim_blen_delta().write(f32::from_bits(a1));
        self.do_use_fat_hands().write_raw(u8::from(a2 != 0));
        self.into()
    }
}

/// Destructor shape `vtbl = V; if (ref) ref->CleanUpOldReference(&ref); base dtor`.
fn dtor_with_ref(this: GPtr<u8>, vtbl: u32, off: isize, simple: bool) {
    wr::<u32>(this, 0, vtbl);
    let e = rd::<GPtr<u8>>(this, off);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), this.byte_add(off));
    }
    if simple {
        task_simple_dtor(this);
    } else {
        task_complex_dtor(this);
    }
}

#[hook]
impl TaskSimpleCarSetPedInAsPassenger {
    /// `CTaskSimpleCarSetPedInAsPassenger::~CTaskSimpleCarSetPedInAsPassenger` (0x647080): vtable 0x86EE04,
    /// releases the vehicle reference at +0x10, `CTaskSimple` destructor.
    #[hook(addr = 0x647080, conv = thiscall, name = "CTaskSimpleCarSetPedInAsPassenger::~CTaskSimpleCarSetPedInAsPassenger", expect = "6A FF 68 C8 26 84 00")]
    pub fn destructor(self) {
        dtor_with_ref(self.into(), 0x86EE04, 0x10, true);
    }
}

#[hook]
impl TaskComplexEvasiveStep {
    /// `CTaskComplexEvasiveStep::~CTaskComplexEvasiveStep` (0x653350): vtable 0x86F218, releases the entity
    /// reference at +0x18, `CTaskComplex` destructor.
    #[hook(addr = 0x653350, conv = thiscall, name = "CTaskComplexEvasiveStep::~CTaskComplexEvasiveStep", expect = "6A FF 68 D8 33 84 00")]
    pub fn destructor(self) {
        dtor_with_ref(self.into(), 0x86F218, 0x18, false);
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::~CTaskComplexBeInCouple` (0x683780): vtable 0x870724, releases the partner
    /// reference at +0x10, `CTaskComplex` destructor.
    #[hook(addr = 0x683780, conv = thiscall, name = "CTaskComplexBeInCouple::~CTaskComplexBeInCouple", expect = "6A FF 68 38 68 84 00")]
    pub fn destructor(self) {
        dtor_with_ref(self.into(), 0x870724, 0x10, false);
    }
}

#[hook]
impl TaskSimpleLand {
    /// `CTaskSimpleLand::~CTaskSimpleLand` (0x678EE0): vtable 0x8704FC; when the anim (+8) is set, resets its
    /// finish callback to 0x4D1390 (`CDefaultAnimCallback::DefaultAnimCB`) with null data; `CTaskSimple`
    /// destructor.
    #[hook(addr = 0x678EE0, conv = thiscall, name = "CTaskSimpleLand::~CTaskSimpleLand", expect = "6A FF 68 08 60 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x8704FC);
        let a = self.anim().get();
        if !a.is_null() {
            anim_set_finish_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        task_simple_dtor(self.into());
    }
}

#[hook]
impl TaskComplexPlayHandSignalAnim {
    /// `CTaskComplexPlayHandSignalAnim::GetAnimIdForPed(CPed*)` (0x61B460, `ret 4`, `this` unused): by the
    /// ped's weapon-slot word at +0x598: 7 -> 0x140, 8 -> 0x141, 9 -> 0x142, 0xB -> 0x144, 0xE -> 0x143, else -1.
    #[hook(addr = 0x61B460, conv = thiscall, name = "CTaskComplexPlayHandSignalAnim::GetAnimIdForPed", expect = "8B 44 24 04 8B 80 98 05 00 00", preserve = "edx")]
    pub fn get_anim_id_for_ped(self, ped: Ped) -> i32 {
        match ped.ped_type().read() {
            7 => 0x140,
            8 => 0x141,
            9 => 0x142,
            0xB => 0x144,
            0xE => 0x143,
            _ => -1,
        }
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::AbortArmIK(CPed*)` (0x6837F0): for arm 0 then arm 1 of `g_ikChainMan`
    /// (0xC15448), aborts the point-arm IK (blend 250) when it is pointing.
    #[hook(addr = 0x6837F0, conv = thiscall, name = "CTaskComplexBeInCouple::AbortArmIK", expect = "56 8B 74 24 08")]
    pub fn abort_arm_ik(self, ped: Ped) {
        let m = GPtr::<u8>::from_addr(0xC15448);
        for arm in 0..2 {
            if ik_is_arm_pointing(m, arm, ped.into()) != 0 {
                ik_abort_point_arm(m, arm, ped.into(), 0xFA);
            }
        }
    }
}

#[hook]
impl TaskComplexPartnerChat {
    /// `CTaskComplexPartnerChat::~CTaskComplexPartnerChat` (0x684320): vtable 0x8707C4; when bytes +0x74 and
    /// +0x76 are set, `ReleasePedConversation()`; then `CTaskComplexPartner`'s destructor.
    #[hook(addr = 0x684320, conv = thiscall, name = "CTaskComplexPartnerChat::~CTaskComplexPartnerChat", expect = "6A FF 68 88 69 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x8707C4);
        if self.conversation_enabled().read_raw() != 0 && self.ped_conversation_loaded().read_raw() != 0 {
            release_ped_conversation();
        }
        partner_dtor(self.into());
    }
}

#[hook]
impl TaskComplexEvasiveStep {
    /// `CTaskComplexEvasiveStep::CreateNextSubTask(CPed*)` (0x6534F0): after sub-task type 0x1F5 ->
    /// `CreateSubTask(0x516)`, after 0x386 -> `CreateSubTask(0x1F5)`, else null.
    #[hook(addr = 0x6534F0, conv = thiscall, name = "CTaskComplexEvasiveStep::CreateNextSubTask", expect = "56 8B F1 8B 4E 08")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        match v_get_task_type(self.sub_task().read().into()) {
            0x1F5 => self.create_sub_task(0x516),
            0x386 => self.create_sub_task(0x1F5),
            _ => GPtr::NULL,
        }
    }
}

#[hook]
impl TaskComplexPartnerChat {
    /// `CTaskComplexPartnerChat::MakeAbortable(CPed*, int32, const CEvent*)` (0x682C60): forwards to the
    /// sub-task; when it agrees and bytes +0x74 and +0x76 are set, releases the conversation and clears +0x76.
    #[hook(addr = 0x682C60, conv = thiscall, name = "CTaskComplexPartnerChat::MakeAbortable", expect = "8B 54 24 0C 56")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if v_make_abortable(self.sub_task().read().into(), ped, priority, event) == 0 {
            return 0;
        }
        if self.conversation_enabled().read_raw() != 0 && self.ped_conversation_loaded().read_raw() != 0 {
            release_ped_conversation();
            self.ped_conversation_loaded().write_raw(0);
        }
        1
    }
}

#[hook]
impl TaskSimpleCarDriveTimed {
    /// `CTaskSimpleCarDriveTimed::ProcessPed(CPed*)` (0x46F610): starts the timer on the first call (+0x64 =
    /// now, +0x68 = duration +0x60, +0x6C = 1), restarts it when +0x6D is set; done (true) once
    /// `now >= start + duration` (unsigned), else `CTaskSimpleCarDrive::ProcessPed`.
    #[hook(addr = 0x46F610, conv = thiscall, name = "CTaskSimpleCarDriveTimed::ProcessPed", expect = "8A 41 6C 84 C0")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let now = || g::<u32>(0xB7CB84).read();
        if self.timer().started().read_raw() == 0 {
            let d = self.time().read() as u32;
            self.timer().start_time().write(now());
            self.timer().interval().write(d as i32);
            self.timer().started().write_raw(1);
            if self.timer().started().read_raw() == 0 {
                return car_drive_process_ped(self.into(), ped);
            }
        }
        if self.timer().stopped().read_raw() != 0 {
            self.timer().start_time().write(now());
            self.timer().stopped().write_raw(0);
        }
        let end = (self.timer().interval().read() as u32).wrapping_add(self.timer().start_time().read());
        if now() >= end {
            return 1;
        }
        car_drive_process_ped(self.into(), ped)
    }
}

#[hook]
impl TaskSimpleEvasiveStep {
    /// `CTaskSimpleEvasiveStep::CTaskSimpleEvasiveStep(CEntity*)` (0x653160): `CTaskSimple` base, vtable
    /// 0x86F1F4, +8 = entity, byte +0xC = 0, +0x10 = 0, registers the reference at +8 when non-null.
    #[hook(addr = 0x653160, conv = thiscall, name = "CTaskSimpleEvasiveStep::CTaskSimpleEvasiveStep", expect = "6A FF 68 78 33 84 00")]
    pub fn constructor(self, ent: GPtr<u8>) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.vtable().write(0x86F1F4);
        self.entity().write(ent.into());
        self.finished().write_raw(0);
        self.assoc().clear();
        if !ent.is_null() {
            entity_register_reference(ent.into(), self.ptr().byte_add(8));
        }
        self.into()
    }
}

/// `CTaskSimpleScratchHead::Clone` (0x48DF60): a 0x20-byte task, `CTaskSimpleRunAnim::Constructor2(0, 0x87,
/// 4.0, 0x1A5, 0x85A128, 0)`, vtable 0x85A100; null when the pool is full.
#[hook(addr = 0x48DF60, conv = thiscall, name = "CTaskSimpleScratchHead::Clone", expect = "6A FF 68 FB 84 83 00")]
pub fn scratch_head_clone(_this: GPtr<u8>) -> GPtr<u8> {
    let t = task_new(0x20);
    if t.is_null() {
        return t;
    }
    run_anim_ctor2(t, 0, 0x87, 0x4080_0000, 0x1A5, 0x85A128, 0);
    wr::<u32>(t, 0, 0x85A100);
    t
}

#[hook]
impl TaskSimpleEvasiveStep {
    /// `CTaskSimpleEvasiveStep::~CTaskSimpleEvasiveStep` (0x6531D0): vtable 0x86F1F4; resets the anim's (+0x10)
    /// finish callback to 0x4D1390 / null; releases the entity reference at +8; `CTaskSimple` destructor.
    #[hook(addr = 0x6531D0, conv = thiscall, name = "CTaskSimpleEvasiveStep::~CTaskSimpleEvasiveStep", expect = "6A FF 68 98 33 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x86F1F4);
        let a = self.assoc().get();
        if !a.is_null() {
            anim_set_finish_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        let e = self.entity().get();
        if !e.is_null() {
            entity_clean_up_old_reference(e, self.ptr().byte_add(8));
        }
        task_simple_dtor(self.into());
    }
}

#[hook]
impl TaskSimpleInAir {
    /// `CTaskSimpleInAir::~CTaskSimpleInAir` (0x678D50): vtable 0x8704D8; resets the anim's (+0x1C) delete
    /// callback to 0x4D1390 / null; releases the entity reference at +0x38; `CTaskSimple` destructor.
    #[hook(addr = 0x678D50, conv = thiscall, name = "CTaskSimpleInAir::~CTaskSimpleInAir", expect = "6A FF 68 E8 5F 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x8704D8);
        let a = self.anim().get();
        if !a.is_null() {
            anim_set_delete_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        let e = self.climb_entity().get();
        if !e.is_null() {
            entity_clean_up_old_reference(e, self.ptr().byte_add(0x38));
        }
        task_simple_dtor(self.into());
    }
}

#[hook]
impl TaskGoToVehicleAndLean {
    /// `CTaskGoToVehicleAndLean::Clone` (0x6621B0): a 0x24-byte task built by `Constructor(+0xC, +0x10)`
    /// (its return value is returned); null when the pool is full.
    #[hook(addr = 0x6621B0, conv = thiscall, name = "CTaskGoToVehicleAndLean::Clone", expect = "6A FF 68 0B 4A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x24);
        if t.is_null() {
            return GPtr::NULL;
        }
        go_to_vehicle_and_lean_ctor(t, GPtr::<u8>::from(self.vehicle().read()), self.lean_anim_duration_in_ms().read() as u32)
    }
}

#[hook]
impl TaskComplexWanderGang {
    /// `CTaskComplexWanderGang::CTaskComplexWanderGang(a0, uint8 a1, a2, bool a3, a4)` (0x66F5C0):
    /// `CTaskComplex` base, +0xC = a0, byte +0x10 = a1, +0x14 = a4, words +0x18/+0x1C = 0xFFFF, +0x20 = 0,
    /// vtable 0x8700D4, byte +0x24 = (old & 0xF0) | (a3 & 1), then the inlined wander timer (+0x28/+0x2C/+0x30/
    /// +0x31 cleared, +0x34 = a2) started (+0x2C = a2, +0x28 = now, +0x30 = 1).
    #[hook(addr = 0x66F5C0, conv = thiscall, name = "CTaskComplexWanderGang::CTaskComplexWanderGang", expect = "56 8B F1 E8 E8 AD FA FF")]
    pub fn constructor(self, a0: u32, a1: u8, a2: u32, a3: u8, a4: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.move_state().write(a0 as i32);
        self.dir().write(a1);
        self.target_radius().write(f32::from_bits(a4));
        self.last_node().area_id().write(0xFFFF);
        self.next_node().area_id().write(0xFFFF);
        let f = self.flags().read().bits();
        self.last_update_dir_frame_count().write(0);
        self.vtable().write(0x8700D4);
        self.flags().write(TaskComplexWanderFlags::from_bits_retain((f & 0xF0) | (a3 & 1)));
        self.task_timer().start_time().write(0);
        self.task_timer().interval().write(0);
        self.task_timer().started().write_raw(0);
        self.task_timer().stopped().write_raw(0);
        self.next_scan_time().write(a2);
        let now = g::<u32>(0xB7CB84).read();
        self.task_timer().interval().write(a2 as i32);
        self.task_timer().start_time().write(now);
        self.task_timer().started().write_raw(1);
        self.into()
    }
}

#[hook]
impl TaskSimpleEvasiveStep {
    /// `CTaskSimpleEvasiveStep::ProcessPed(CPed*)` (0x657A60): done when finished (+0xC) or without an entity
    /// (+8); while no anim (+0x10) is playing: says 0x4A when the entity is a vehicle (type 2) and starts the anim.
    #[hook(addr = 0x657A60, conv = thiscall, name = "CTaskSimpleEvasiveStep::ProcessPed", expect = "56 8B F1 8A 46 0C")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.finished().read_raw() != 0 {
            return 1;
        }
        let e = self.entity().get();
        if e.is_null() {
            return 1;
        }
        if !self.assoc().get().is_null() {
            return 0;
        }
        if rd::<u8>(e.ptr(), 0x36) & 7 == 2 {
            ped_say(ped.into(), 0x4A, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        }
        self.start_anim(ped);
        0
    }
}

#[hook]
impl TaskComplexGangFollower {
    /// `CTaskComplexGangFollower::Destructor` (0x65EBB0): vtable 0x86F938; releases the leader reference at
    /// +0x10; when bit 0 of +0x3D is set, removes the reference on the anim block named at 0x86F92C and clears
    /// the bit; `CTaskComplex` destructor.
    #[hook(addr = 0x65EBB0, conv = thiscall, name = "CTaskComplexGangFollower::Destructor", expect = "6A FF 68 08 44 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x86F938);
        let e = self.leader().get();
        if !e.is_null() {
            entity_clean_up_old_reference(e.into(), self.ptr().byte_add(0x10));
        }
        if self.flags().read() & 1 != 0 {
            let i = anim_get_block_index(GPtr::from_addr(0x86F92C));
            anim_remove_block_ref(i as u32);
            self.flags().write(self.flags().read() & 0xFE);
        }
        task_complex_dtor(self.into());
    }
}

/// `CTaskCategories::ComputeTaskCategory(CTask*)` (0x698680, cdecl): starts at `task != null` (1/0), then
/// three `GetTaskType` calls each test 0x3FB..=0x3FD (-> 4, -> 2, -> 4 as the result).
#[hook(addr = 0x698680, conv = cdecl, name = "CTaskCategories::ComputeTaskCategory", expect = "53 56 8B 74 24 0C")]
pub fn task_categories_compute_task_category(task: GPtr<u8>) -> u8 {
    let kill = |t: i32| (0x3FB..=0x3FD).contains(&t);
    let mut bl = u8::from(!task.is_null());
    if kill(v_get_task_type(task)) {
        bl = 4;
    }
    if kill(v_get_task_type(task)) {
        bl = 2;
    }
    if kill(v_get_task_type(task)) { 4 } else { bl }
}

/// `CTaskComplexCarDriveWander::Clone` (0x63DD00): a 0x24-byte task, `CTaskComplexCarDrive::Constructor_1(
/// +0xC, (float)+0x10, -1, +0x18)`, vtable 0x86E96C; null when the pool is full.
#[hook(addr = 0x63DD00, conv = thiscall, name = "CTaskComplexCarDriveWander::Clone", expect = "6A FF 68 BB 1B 84 00")]
pub fn car_drive_wander_clone(this: GPtr<u8>) -> GPtr<u8> {
    let task_complex_car_drive_wander = TaskComplexCarDriveWander::from(this);
    let t = task_new(0x24);
    if t.is_null() {
        return t;
    }
    let a3 = task_complex_car_drive_wander.car_driving_style().read() as u32;
    let f = f32_of(x(task_complex_car_drive_wander.cruise_speed().read())).to_bits();
    TaskComplexCarDrive::from(t).constructor_1(task_complex_car_drive_wander.veh().bits().read(), f, -1, a3);
    wr::<u32>(t, 0, 0x86E96C);
    t
}

#[hook]
impl TaskComplexGangFollower {
    /// `CTaskComplexGangFollower::MakeAbortable(CPed*, int32, const CEvent*)` (0x65EC30): without a sub-task, or
    /// when the sub-task agrees, clears ped flags 0x400000 (+0x474) and 0x10000 (+0x478) and returns true.
    #[hook(addr = 0x65EC30, conv = thiscall, name = "CTaskComplexGangFollower::MakeAbortable", expect = "8B 49 08 85 C9")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        let sub = self.sub_task().get();
        if !sub.is_null() {
            if v_make_abortable(sub.into(), ped, priority, event) == 0 {
                return 0;
            }
            let b = ped.ped_flags4().read().bits() & 0xFFFE_FFFF;
            let a = ped.ped_flags3().read().bits() & 0xFFBF_FFFF;
            ped.ped_flags3().write(PedFlags3::from_bits_retain(a));
            ped.ped_flags4().write(PedFlags4::from_bits_retain(b));
        } else {
            let b = ped.ped_flags4().read().bits() & 0xFFFE_FFFF;
            let a = ped.ped_flags3().read().bits() & 0xFFBF_FFFF;
            ped.ped_flags4().write(PedFlags4::from_bits_retain(b));
            ped.ped_flags3().write(PedFlags3::from_bits_retain(a));
        }
        1
    }
}

#[hook]
impl TaskGangHasslePed {
    /// `CTaskGangHasslePed::Clone` (0x6620D0): a 0x2C-byte task built by `Constructor(+0xC, +0x10, +0x14,
    /// +0x18)` (its return value is returned); null when the pool is full.
    #[hook(addr = 0x6620D0, conv = thiscall, name = "CTaskGangHasslePed::Clone", expect = "6A FF 68 CB 49 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x2C);
        if t.is_null() {
            return GPtr::NULL;
        }
        gang_hassle_ped_ctor(
            t,
            GPtr::<u8>::from(self.ped().read()),
            self.dword10().read() as u32,
            self.rnd_min().read() as u32,
            self.rnd_max().read() as u32,
        )
    }
}

/// `CTaskSimpleSitIdle::StartAnim(CPed*)` (0x631260): +0x14 = now, +0x18 = +0xC, +0x1C = 1; blends anim
/// (0x35, 0x136) when +8 is set, else (0, 0x96), delta 256.0, into +0x10; when one was created its speed
/// (+0x24) = rand() * [0x858C7C] * [0x858CC8] + [0x858C20] (rand call returns to 0x6312B6).
#[hook(addr = 0x631260, conv = thiscall, name = "CTaskSimpleSitIdle::StartAnim", expect = "56 8B F1 8B 46 0C")]
pub fn sit_idle_start_anim(this: GPtr<u8>, ped: Ped) {
    let task_simple_sit_idle = TaskSimpleSitIdle::from(this);
    let d = task_simple_sit_idle.duration_ms().read() as u32;
    task_simple_sit_idle.started_timer().start_time().write(g::<u32>(0xB7CB84).read());
    task_simple_sit_idle.started_timer().interval().write(d as i32);
    task_simple_sit_idle.started_timer().started().write_raw(1);
    let clump = ped.rw_object().bits().read();
    let a = if task_simple_sit_idle.sit_after_step().read_raw() != 0 {
        anim_blend_animation(GPtr::from_addr(clump as usize), 0x35, 0x136, f32::from_bits(0x4380_0000))
    } else {
        anim_blend_animation(GPtr::from_addr(clump as usize), 0, 0x96, f32::from_bits(0x4380_0000))
    };
    task_simple_sit_idle.anim().set_raw(a);
    if a.is_null() {
        return;
    }
    let r = sa_core::orig::at_site(0x6312B6, rand);
    let v = xi(r)
        .fmul_m(rdata::ONE_OVER_32767.get())
        .fmul_m(rdata::THREE_FIFTHS.get())
        .fadd_m(rdata::NINE_TENTHS.get());
    task_simple_sit_idle.anim().get().speed().write(f32_of(v));
}

#[hook]
impl TaskComplexPartner {
    /// `CTaskComplexPartner::StreamRequiredAnims` (0x682310): unless already done (+0x6E): when the block name
    /// at +0x5E starts with the byte at 0x858B54 (one-byte `repe cmpsb`), just marks done; otherwise, when the
    /// block is loaded (`ms_aAnimBlocks[i].bLoaded == 1`) adds a reference and marks done, else requests model
    /// `i + 0x63E7` with flags 8.
    #[hook(addr = 0x682310, conv = thiscall, name = "CTaskComplexPartner::StreamRequiredAnims", expect = "55 8B E9 8A 45 6E")]
    pub fn stream_required_anims(self) {
        if self.required_anims_streamed_in().read_raw() != 0 {
            return;
        }
        if rd::<u8>(self.ptr(), 0x5E) != g::<u8>(0x858B54).read() {
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            if rd::<u8>(GPtr::from_addr(0xB5D4B0), (i as isize).wrapping_mul(32)) != 1 {
                streaming_request_model(i.wrapping_add(0x63E7), 8);
                return;
            }
            anim_add_block_ref(i);
        }
        self.required_anims_streamed_in().write_raw(1);
    }
}

#[hook]
impl TaskComplexGoToPointAndStandStill {
    /// `CTaskComplexGoToPointAndStandStill::SelectMoveState(goTo, CPed*, float walkRadius, float runRadius)`
    /// (0x668250, thiscall with `this` unused, `ret 0x10`): 2D squared distance from the ped (matrix position,
    /// else +4) to the go-to task's target (+0xC/+0x10); `goTo->+8` = 4 when strictly below walkRadius²,
    /// else 6 when strictly below runRadius², else 7 (equal/NaN take the larger state).
    #[hook(addr = 0x668250, conv = thiscall, name = "CTaskComplexGoToPointAndStandStill::SelectMoveState", expect = "8B 4C 24 08 8B 41 14", preserve = "edx")]
    pub fn select_move_state(self, go_to: GPtr<u8>, ped: Ped, walk: f32, run: f32) {
        let m = ped.matrix().get();
        let pos = if m.is_null() {
            ped.ptr().byte_add(4)
        } else {
            m.ptr().byte_add(0x30)
        };
        let dx = x(rd::<f32>(pos, 0)).fsub_m(rd::<f32>(go_to, 0xC));
        let dy = x(rd::<f32>(pos, 4)).fsub_m(rd::<f32>(go_to, 0x10));
        let d2 = dx.fmul(dx).fadd(dy.fmul(dy));
        let state = if d2.fcom(x(walk).fmul_m(walk)) == sa_math::x87::Cmp::Less {
            4
        } else if d2.fcom(x(run).fmul_m(run)) == sa_math::x87::Cmp::Less {
            6
        } else {
            7
        };
        wr::<u32>(go_to, 8, state);
    }
}

#[hook]
impl TaskSimplePlayHandSignalAnim {
    /// `CTaskSimplePlayHandSignalAnim::Clone` (0x61B980): a 0x24-byte task built by the constructor
    /// `(+0x10, +0x14, byte +0x18, (byte +0xC & 4) >> 2)` (its return value is returned); null when the pool is
    /// full.
    #[hook(addr = 0x61B980, conv = thiscall, name = "CTaskSimplePlayHandSignalAnim::Clone", expect = "6A FF 68 9B F2 83 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x24);
        if t.is_null() {
            return GPtr::NULL;
        }
        let a3 = u32::from((self.flags().read().bits() & 4) >> 2);
        let a2 = u32::from(self.do_use_fat_hands().read_raw());
        play_hand_signal_anim_ctor_orig(t, self.player_idles_anim_block_id().read() as u32, self.anim_blen_delta().read().to_bits(), a2, a3)
    }
}

#[hook]
impl TaskComplexSmartFleeEntity {
    /// `CTaskComplexSmartFleeEntity::Constructor(entity, bool a1, a2, a3, a4, a5)` (0x65C430): `CTaskComplex`
    /// base, +0xC = entity, +0x1C = a3, +0x20 = a2, byte +0x24 = a1, +0x28 = a4, +0x2C = a5, vtable 0x86F784,
    /// +0x30 = 7, +0x34 = +0x38 = 0, bytes +0x3C/+0x3D = 0; registers the entity reference when non-null.
    #[hook(addr = 0x65C430, conv = thiscall, name = "CTaskComplexSmartFleeEntity::Constructor", expect = "6A FF 68 28 40 84 00")]
    pub fn constructor(self, a0: u32, a1: u8, a2: u32, a3: u32, a4: u32, a5: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.flee_from().bits().write(a0);
        self.time().write(a3 as i32);
        self.safe_distance().write(f32::from_bits(a2));
        self.ped_scream().write_raw(a1);
        self.pos_check_period().write(a4 as i32);
        self.pos_change_tolerance().write(f32::from_bits(a5));
        self.vtable().write(0x86F784);
        self.move_state().write(7);
        self.pos_check_timer().start_time().write(0);
        self.pos_check_timer().interval().write(0);
        self.pos_check_timer().started().write_raw(0);
        self.pos_check_timer().stopped().write_raw(0);
        let e = self.flee_from().get();
        if !e.is_null() {
            entity_register_reference(e, self.ptr().byte_add(0xC));
        }
        self.into()
    }
}

#[hook]
impl TaskComplexPartnerDeal {
    /// `CTaskComplexPartnerDeal::StreamRequiredAnims` (0x6823C0): not yet streamed (+0x6E == 0): when gang anims
    /// should load, adds a reference to the block named at +0x5E if loaded (and marks +0x6E) or requests it
    /// (model `i + 0x63E7`, flags 8). Streamed: when they should no longer load, removes the reference and
    /// clears +0x6E.
    #[hook(addr = 0x6823C0, conv = thiscall, name = "CTaskComplexPartnerDeal::StreamRequiredAnims", expect = "56 8B F1 8A 46 6E")]
    pub fn stream_required_anims(self) {
        if self.required_anims_streamed_in().read_raw() == 0 {
            if should_load_gang_anims() == 0 {
                return;
            }
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            if rd::<u8>(GPtr::from_addr(0xB5D4B0), (i as isize).wrapping_mul(32)) != 1 {
                streaming_request_model(i.wrapping_add(0x63E7), 8);
                return;
            }
            anim_add_block_ref(i);
            self.required_anims_streamed_in().write_raw(1);
        } else if should_load_gang_anims() == 0 {
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            anim_remove_block_ref(i as u32);
            self.required_anims_streamed_in().write_raw(0);
        }
    }
}

#[hook]
impl TaskSimpleAnim {
    /// `CTaskSimpleAnim::~CTaskSimpleAnim` (0x61A6F0): vtable 0x86D504; with an anim (+8): finish callback reset
    /// to 0x4D1390 / null, flag word +0x2E |= 4; unless bit 2 of +0xC is set, when blendAmount (+0x18) > the
    /// constant at 0x858B50 and blendDelta (+0x1C) is not below it, blendDelta = -4.0; then +8 = null;
    /// `CTaskSimple` destructor.
    #[hook(addr = 0x61A6F0, conv = thiscall, name = "CTaskSimpleAnim::~CTaskSimpleAnim", expect = "6A FF 68 08 F1 83 00")]
    pub fn destructor(self) {
        self.vtable().write(0x86D504);
        let a = self.anim().get();
        if !a.is_null() {
            anim_set_finish_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
            let a = self.anim().get();
            a.flags().write(AnimFlags::from_bits_retain(a.flags().read().bits() | 4));
            if self.flags().read().bits() & 4 == 0 {
                let a = self.anim().get();
                let k = x(rdata::ZERO.get());
                if !x(a.blend_amount().read()).fcom(k).test_any(0x41) && !x(a.blend_delta().read()).fcom(k).test_any(0x01)
                {
                    a.blend_delta().write(f32::from_bits(0xC080_0000));
                }
            }
            self.anim().clear();
        }
        task_simple_dtor(self.into());
    }
}

#[hook]
impl TaskComplexLeaveCar {
    /// `CTaskComplexLeaveCar::~CTaskComplexLeaveCar` (0x63B970): vtable 0x86E828; with a vehicle (+0xC): clears
    /// its getting-out flags for door bits +0x20, subtracts byte +0x21 from the vehicle's byte +0x485 and releases
    /// the reference; destroys and frees the line-up utility (+0x1C, CRT heap); `CTaskComplex` destructor.
    #[hook(addr = 0x63B970, conv = thiscall, name = "CTaskComplexLeaveCar::~CTaskComplexLeaveCar", expect = "6A FF 68 38 16 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x86E828);
        let v = self.target_vehicle().get();
        if !v.is_null() {
            vehicle_clear_getting_out_flags(v.into(), u32::from(self.door_flags_set().read()));
            let v = self.target_vehicle().get();
            v.num_getting_in().write(v.num_getting_in().read().wrapping_sub(self.num_getting_in_set().read()));
            entity_clean_up_old_reference(GPtr::<u8>::from(self.target_vehicle().read()).into(), self.ptr().byte_add(0xC));
        }
        let u = self.task_utility_line_up_ped_with_car().get();
        if !u.is_null() {
            line_up_ped_with_car_dtor(u.into());
            crt_free(u.into());
        }
        task_complex_dtor(self.into());
    }
}

#[hook]
impl TaskComplexPartner {
    /// `CTaskComplexPartner::~CTaskComplexPartner` (0x683A40): vtable 0x870664; releases the partner reference
    /// at +0x38; when the anims were streamed (+0x6E), removes the block reference unless the block name at +0x5E
    /// starts with the byte at 0x858B54, and clears +0x6E; `CTaskComplex` destructor.
    #[hook(addr = 0x683A40, conv = thiscall, name = "CTaskComplexPartner::~CTaskComplexPartner", expect = "6A FF 68 B8 68 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x870664);
        let e = self.partner().get();
        if !e.is_null() {
            entity_clean_up_old_reference(e.into(), self.ptr().byte_add(0x38));
        }
        if self.required_anims_streamed_in().read_raw() != 0 {
            if rd::<u8>(self.ptr(), 0x5E) != g::<u8>(0x858B54).read() {
                let i = anim_get_block_index(self.ptr().byte_add(0x5E));
                anim_remove_block_ref(i as u32);
            }
            self.required_anims_streamed_in().write_raw(0);
        }
        task_complex_dtor(self.into());
    }
}

#[hook]
impl TaskComplexWanderStandard {
    /// `CTaskComplexWanderStandard::WillChat(CPed* a, CPed* b)` (0x66AED0): false when either ped type (+0x598)
    /// is 0x14 or 6, either ped is a player, or `FUN_005fe9c0` holds for either type; else `AreFriends(a, b)`.
    #[hook(addr = 0x66AED0, conv = thiscall, name = "CTaskComplexWanderStandard::WillChat", expect = "56 57 8B 7C 24 0C")]
    pub fn will_chat(self, a: GPtr<u8>, b: GPtr<u8>) -> u8 {
        let ta = rd::<i32>(a, 0x598);
        if ta == 0x14 {
            return 0;
        }
        let tb = rd::<i32>(b, 0x598);
        if tb == 0x14 || ta == 6 || tb == 6 {
            return 0;
        }
        if ped_is_player(a) != 0 || ped_is_player(b) != 0 {
            return 0;
        }
        if ped_type_5fe9c0(rd::<i32>(a, 0x598) as u32) != 0 || ped_type_5fe9c0(rd::<i32>(b, 0x598) as u32) != 0 {
            return 0;
        }
        u8::from(ped_intelligence_are_friends(a, b) != 0)
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::MakeAbortable(CPed*, int32, const CEvent*)` (0x6847C0): does not ask the
    /// sub-task. With a partner (+0x10) and an event whose `HasEditableResponse` holds: with the event's +0xC byte
    /// cleared meanwhile, events of type 9, 0x1F or 0xF (one virtual call per test) are added to the partner's
    /// event group (intelligence +0x68, `Add(event, false)`); the byte is restored. Then `AbortArmIK(ped)`; true.
    #[hook(addr = 0x6847C0, conv = thiscall, name = "CTaskComplexBeInCouple::MakeAbortable", expect = "57 8B F9 8B 47 10")]
    pub fn make_abortable(self, ped: Ped, _priority: i32, event: GPtr<u8>) -> u8 {
        if !self.partner().get().is_null() && !event.is_null() && v_event_has_editable_response(event) != 0
        {
            let bl = rd::<u8>(event, 0xC);
            wr::<u8>(event, 0xC, 0);
            if v_event_get_type(event) == 9 || v_event_get_type(event) == 0x1F || v_event_get_type(event) == 0xF {
                let intel = PedIntelligence::from(self.partner().get().intelligence().read());
                EventGroup::from(intel.ptr().byte_add(0x68)).add(event.into(), 0);
            }
            wr::<u8>(event, 0xC, bl);
        }
        be_in_couple_abort_arm_ik_orig(self.into(), ped.into());
        1
    }
}

#[hook]
impl TaskComplexPlayHandSignalAnim {
    /// `CTaskComplexPlayHandSignalAnim::CreateFirstSubTask(CPed*)` (0x61B4F0): null while arm 1 is pointing;
    /// resolves the anim id (+0xC) through `GetAnimIdForPed` when -1 (null if still -1); bit 3 of +0x14 = ped
    /// model (+0x22, signed word) is 0x67, 0x69 or 0x6B; then `CreateSubTask(0xCB)`.
    #[hook(addr = 0x61B4F0, conv = thiscall, name = "CTaskComplexPlayHandSignalAnim::CreateFirstSubTask", expect = "56 57 8B 7C 24 0C")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ik_is_arm_pointing(GPtr::from_addr(0xC15448), 1, ped.into()) != 0 {
            return GPtr::NULL;
        }
        if self.animation_id().read() == -1 {
            let a = self.get_anim_id_for_ped(ped);
            self.animation_id().write(a);
            if a == -1 {
                return GPtr::NULL;
            }
        }
        let m = i32::from(ped.model_index().read() as i16);
        if m == 0x67 || m == 0x69 || m == 0x6B {
            self.flags_14().byte_insert(TaskComplexPlayHandSignalAnimFlags::DO_USE_FAT_HANDS);
        } else {
            self.flags_14().byte_remove(TaskComplexPlayHandSignalAnimFlags::DO_USE_FAT_HANDS);
        }
        play_hand_signal_create_sub_task(self.into(), 0xCB)
    }
}

#[hook]
impl TaskComplexPartnerDeal {
    /// `CTaskComplexPartnerDeal::Clone` (0x684D10): a 0x74-byte task built by `Constructor(this + 0x14, +0x38,
    /// byte +0x58, +0x3C, CVector +0x40)` (its return value is returned); null when the pool is full.
    #[hook(addr = 0x684D10, conv = thiscall, name = "CTaskComplexPartnerDeal::Clone", expect = "6A FF 68 6B 6A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x74);
        if t.is_null() {
            return GPtr::NULL;
        }
        let (vx, vy, vz) = (
            self.point().x().read().to_bits(),
            self.point().y().read().to_bits(),
            self.point().z().read().to_bits(),
        );
        let a3 = self.distance_multiplier().read().to_bits();
        let a2 = u32::from(self.lead_speaker().read_raw());
        let a1 = self.partner().bits().read();
        partner_deal_ctor(t, self.ptr().byte_add(0x14), GPtr::from_addr(a1 as usize), a2, a3, vx, vy, vz)
    }
}

#[hook]
impl TaskComplexGangFollower {
    /// `CTaskComplexGangFollower::Clone` (0x65ECB0): a 0x4C-byte task built by `Constructor(+0xC, +0x10,
    /// byte +0x3C, CVector +0x20, +0x38)`; then copies bit 2 of byte +0x3D into the result (also when the pool was
    /// full and the result is null: the original writes through null there).
    #[hook(addr = 0x65ECB0, conv = thiscall, name = "CTaskComplexGangFollower::Clone", expect = "6A FF 68 2B 44 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x4C);
        let r = if t.is_null() {
            GPtr::NULL
        } else {
            let a6 = self.dword38().read().to_bits();
            let (vx, vy, vz) = (
                self.dword20().x().read().to_bits(),
                self.dword20().y().read().to_bits(),
                self.dword20().z().read().to_bits(),
            );
            let a2 = u32::from(self.byte3_c().read());
            gang_follower_ctor(t, GPtr::<u8>::from(self.ped_group().read()), self.leader().bits().read(), a2, vx, vy, vz, a6)
        };
        let cl = rd::<u8>(r, 0x3D);
        let dl = (self.flags().read() ^ cl) & 4;
        wr::<u8>(r, 0x3D, cl ^ dl);
        r
    }
}

#[hook]
impl TaskComplexWanderStandard {
    /// `CTaskComplexWanderStandard::Clone` (0x48E530): a 0x38-byte task, `CTaskComplexWander::Constructor(+0xC,
    /// byte +0x10, byte +0x24 & 1, [0x86FCB0])`, vtable 0x85A200, the wander timer fields (+0x28..+0x34) cleared;
    /// null when the pool is full.
    #[hook(addr = 0x48E530, conv = thiscall, name = "CTaskComplexWanderStandard::Clone", expect = "6A FF 68 DB 85 83 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x38);
        if t.is_null() {
            return GPtr::NULL;
        }
        let k = WANDER_ARG.get();
        let a2 = u32::from(self.flags().read().bits()) & 0xFFFF_FF01;
        let a1 = u32::from(self.dir().read());
        wander_ctor_66f450(t, self.move_state().read() as u32, a1, a2, k);
        wr::<u32>(t, 0, 0x85A200);
        wr::<u32>(t, 0x28, 0);
        wr::<u32>(t, 0x2C, 0);
        wr::<u8>(t, 0x30, 0);
        wr::<u8>(t, 0x31, 0);
        wr::<u32>(t, 0x34, 0);
        t
    }
}

/// `__init_CTaskSimpleGoTo__ms_fLookAtThresholdDotProduct` (0x852840): `fcos` of the double at 0x870190,
/// stored as f32 at 0xC18D48 (static initialiser).
#[hook(addr = 0x852840, conv = cdecl, name = "__init_CTaskSimpleGoTo__ms_fLookAtThresholdDotProduct", expect = "DD 05 90 01 87 00")]
pub fn init_simple_go_to_look_at_threshold() {
    let v = X87::from_f64_exact(g::<f64>(0x870190).read()).fcos();
    g::<f32>(0xC18D48).write(f32_of(v));
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_FollowAnyMeansAllocator` (0x851270): ctor 0x5F6450 on
/// 0xC09908, register 0x856800; returns `_atexit`'s result.
#[hook(addr = 0x851270, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_FollowAnyMeansAllocator", expect = "B9 08 99 C0 00")]
pub fn init_allocator_follow_any_means() -> i32 {
    alloc_ctor_5f6450(GPtr::from_addr(0xC09908));
    crt_atexit(0x856800)
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_FollowLimitedAllocator` (0x851290): ctor 0x5F6480 on
/// 0xC0990C, register 0x856810.
#[hook(addr = 0x851290, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_FollowLimitedAllocator", expect = "B9 0C 99 C0 00")]
pub fn init_allocator_follow_limited() -> i32 {
    alloc_ctor_5f6480(GPtr::from_addr(0xC0990C));
    crt_atexit(0x856810)
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_StandStillAllocator` (0x8512B0): ctor 0x5F64B0 on 0xC09910,
/// register 0x856820.
#[hook(addr = 0x8512B0, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_StandStillAllocator", expect = "B9 10 99 C0 00")]
pub fn init_allocator_stand_still() -> i32 {
    alloc_ctor_5f64b0(GPtr::from_addr(0xC09910));
    crt_atexit(0x856820)
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_ChatAllocator` (0x8512D0): ctor 0x5F64E0 on 0xC09914,
/// register 0x856830.
#[hook(addr = 0x8512D0, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_ChatAllocator", expect = "B9 14 99 C0 00")]
pub fn init_allocator_chat() -> i32 {
    alloc_ctor_5f64e0(GPtr::from_addr(0xC09914));
    crt_atexit(0x856830)
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_RandomAllocator` (0x8512F0): ctor 0x5F6510 on 0xC09918,
/// register 0x856840.
#[hook(addr = 0x8512F0, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_RandomAllocator", expect = "B9 18 99 C0 00")]
pub fn init_allocator_random() -> i32 {
    alloc_ctor_5f6510(GPtr::from_addr(0xC09918));
    crt_atexit(0x856840)
}

/// `__init_CPedGroupDefaultTaskAllocators__ms_SitInLeaderCarAllocator` (0x851310): ctor 0x5F6540 on
/// 0xC0991C, register 0x856850.
#[hook(addr = 0x851310, conv = cdecl, name = "__init_CPedGroupDefaultTaskAllocators__ms_SitInLeaderCarAllocator", expect = "B9 1C 99 C0 00")]
pub fn init_allocator_sit_in_leader_car() -> i32 {
    alloc_ctor_5f6540(GPtr::from_addr(0xC0991C));
    crt_atexit(0x856850)
}

/// `__init_CTaskComplexFollowLeaderInFormation__ms_offsets` (0x852F10): ctor 0x694850 on 0xC196E8,
/// register 0x8569B0.
#[hook(addr = 0x852F10, conv = cdecl, name = "__init_CTaskComplexFollowLeaderInFormation__ms_offsets", expect = "B9 E8 96 C1 00")]
pub fn init_follow_leader_in_formation_offsets() -> i32 {
    formation_offsets_ctor(GPtr::from_addr(0xC196E8));
    crt_atexit(0x8569B0)
}

/// `__init_CPedScriptedTaskRecord__ms_scriptedTasks` (0x851680): 0x80 records of 0x14 bytes at 0xC0B1E8
/// (ctor 0x608330, dtor 0x6082E0), register 0x8568B0.
#[hook(addr = 0x851680, conv = cdecl, name = "__init_CPedScriptedTaskRecord__ms_scriptedTasks", expect = "68 E0 82 60 00")]
pub fn init_ped_scripted_task_record() -> i32 {
    crt_eh_vector_ctor(GPtr::from_addr(0xC0B1E8), 0x14, 0x80, 0x608330, 0x6082E0);
    crt_atexit(0x8568B0)
}

/// `__init_CTaskSequences__ms_taskSequence` (0x8520E0): 0x40 sequences of 0x40 bytes at 0xC178F0
/// (ctor 0x632BD0, dtor 0x6389F0), register 0x856920.
#[hook(addr = 0x8520E0, conv = cdecl, name = "__init_CTaskSequences__ms_taskSequence", expect = "68 F0 89 63 00")]
pub fn init_task_sequences() -> i32 {
    crt_eh_vector_ctor(GPtr::from_addr(0xC178F0), 0x40, 0x40, 0x632BD0, 0x6389F0);
    crt_atexit(0x856920)
}

/// `__init_CScriptedBrainTaskStore__ms_entries` (0x852110): 0x30 entries of 0x10 bytes at 0xC188F0
/// (ctor 0x62EC40, dtor 0x62EC50), register 0x856900.
#[hook(addr = 0x852110, conv = cdecl, name = "__init_CScriptedBrainTaskStore__ms_entries", expect = "68 50 EC 62 00")]
pub fn init_scripted_brain_task_store() -> i32 {
    crt_eh_vector_ctor(GPtr::from_addr(0xC188F0), 0x10, 0x30, 0x62EC40, 0x62EC50);
    crt_atexit(0x856900)
}

/// `CTask::IsGoToTask(CTask*)` (0x61A360, cdecl; tail at 0x61A371 reached through the protection island
/// 0x4011AF, plain code): true when `GetTaskType()` is 0x384, else when a second `GetTaskType()` is 0x39E.
#[hook(addr = 0x61A360, conv = cdecl, name = "CTask::IsGoToTask", expect = "56 8B 74 24 08")]
pub fn task_is_go_to_task(task: GPtr<u8>) -> u8 {
    if v_get_task_type(task) == 0x384 {
        return 1;
    }
    u8::from(v_get_task_type(task) == 0x39E)
}

#[hook]
impl TaskComplexEvasiveStep {
    /// `CTaskComplexEvasiveStep::CTaskComplexEvasiveStep(CEntity*, const CVector*)` (0x6532D0; the island at
    /// 0x4074EF only pushes the SEH handler, the body continues at 0x6532D7): `CTaskComplex` base, vtable
    /// 0x86F218, +0xC..+0x14 = the vector, +0x18 = entity (reference registered when non-null).
    #[hook(addr = 0x6532D0, conv = thiscall, name = "CTaskComplexEvasiveStep::CTaskComplexEvasiveStep", expect = "6A FF E9 18 42 DB FF")]
    pub fn constructor(self, ent: GPtr<u8>, pos: GPtr<u8>) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.vtable().write(0x86F218);
        self.pos().x().write(f32::from_bits(rd::<u32>(pos, 0)));
        self.pos().y().write(f32::from_bits(rd::<u32>(pos, 4)));
        self.pos().z().write(f32::from_bits(rd::<u32>(pos, 8)));
        self.entity().write(ent.into());
        if !ent.is_null() {
            entity_register_reference(ent.into(), self.ptr().byte_add(0x18));
        }
        self.into()
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::CTaskComplexBeInCouple(CPed* partner, bool a1, bool a2, bool a3, a4)` (0x6836F0;
    /// island 0x408055 pushes the SEH handler, body at 0x6836F7): `CTaskComplex` base, bytes +0x14/+0x15 = a1/a2,
    /// vtable 0x870724, +0x10 = partner, byte +0x16 = a3, +0x18 = a4, byte +0x1C = 0; registers the partner
    /// reference when non-null.
    #[hook(addr = 0x6836F0, conv = thiscall, name = "CTaskComplexBeInCouple::CTaskComplexBeInCouple", expect = "6A FF E9 5E 49 D8 FF")]
    pub fn constructor(self, partner: GPtr<u8>, a1: u8, a2: u8, a3: u8, a4: u32) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.is_leader().write_raw(a1);
        self.hold_hands().write_raw(a2);
        self.vtable().write(0x870724);
        self.partner().write(partner.into());
        self.look_at_each_other().write_raw(a3);
        self.give_up_dist().write(f32::from_bits(a4));
        self.prev_side().write(0);
        if !partner.is_null() {
            entity_register_reference(partner.into(), self.ptr().byte_add(0x10));
        }
        self.into()
    }
}

#[hook]
impl TaskComplexWanderStandard {
    /// `CTaskComplexWanderStandard::SetNextMinScanTime(CPed*)` (0x66AF60; island 0x401390, body at 0x66AF6B):
    /// when the ped's active task has this task's type and wander type, sets that active task's +0x34 to
    /// now + 100000 (the active task is fetched again for the write).
    #[hook(addr = 0x66AF60, conv = thiscall, name = "CTaskComplexWanderStandard::SetNextMinScanTime", expect = "53 8B 5C 24 08")]
    pub fn set_next_min_scan_time(self, ped: Ped) {
        let tm = ped.intelligence().read().byte_add(4);
        let t = task_manager_get_active_task(tm);
        if t.is_null() {
            return;
        }
        let a = v_get_task_type(t);
        if a != v_get_task_type(self.into()) {
            return;
        }
        let w = v_get_wander_type(t);
        if w != v_get_wander_type(self.into()) {
            return;
        }
        let t = task_manager_get_active_task(ped.intelligence().read().byte_add(4));
        wr::<u32>(t, 0x34, g::<u32>(0xB7CB84).read().wrapping_add(0x186A0));
    }
}

#[hook]
impl TaskSimpleStandStill {
    /// `CTaskSimpleStandStill::Clone` (0x635CF0): a 0x20-byte task with the inlined constructor: `CTaskSimple`
    /// base, +8 = duration, vtable 0x86DD2C, timer (+0xC, +0x10, bytes +0x14/+0x15) cleared, bytes +0x18/+0x19
    /// and +0x1C copied; null when the pool is full.
    #[hook(addr = 0x635CF0, conv = thiscall, name = "CTaskSimpleStandStill::Clone", expect = "6A FF 68 DB 0A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x20);
        if t.is_null() {
            return GPtr::NULL;
        }
        let b19 = self.use_anim_idle_stance().read_raw();
        let d1c = self.blend_data().read().to_bits();
        let b18 = self.looped().read_raw();
        let d8 = self.time().read() as u32;
        task_simple_ctor(t);
        wr::<u32>(t, 8, d8);
        wr::<u32>(t, 0, 0x86DD2C);
        wr::<u32>(t, 0xC, 0);
        wr::<u32>(t, 0x10, 0);
        wr::<u8>(t, 0x14, 0);
        wr::<u8>(t, 0x15, 0);
        wr::<u8>(t, 0x18, b18);
        wr::<u8>(t, 0x19, b19);
        wr::<u32>(t, 0x1C, d1c);
        t
    }
}

#[hook]
impl TaskSimpleRunNamedAnim {
    /// `CTaskSimpleRunNamedAnim::Clone` (0x61B770): a 0x64-byte task built by `Constructor-Anim(this + 0x10,
    /// this + 0x28, +0x5C, +0x38, +0x40, flag bits 1, 4, 5, 2 of byte +0xC)` (its return value is returned); null
    /// when the pool is full. The bit-1 argument's upper 24 bits are stale EDX in the original (callee reads a
    /// bool byte); passed zero-extended here.
    #[hook(addr = 0x61B770, conv = thiscall, name = "CTaskSimpleRunNamedAnim::Clone", expect = "6A FF 68 3B F2 83 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x64);
        if t.is_null() {
            return GPtr::NULL;
        }
        let f = self.flags().read().bits();
        let bit = |m: u8, s: u8| u32::from((f & m) >> s);
        run_named_anim_ctor(
            t,
            self.ptr().byte_add(0x10),
            self.ptr().byte_add(0x28),
            self.anim_flags().read(),
            self.blend_delta().read().to_bits(),
            self.time().read(),
            bit(2, 1),
            bit(0x10, 4),
            bit(0x20, 5),
            bit(4, 2),
        )
    }

    /// `CTaskSimpleRunNamedAnim::StartAnim(CPed*)` (0x61BB10): starts the timer when the duration (+0x40) is
    /// >= 0; sets anim flag 4 in +0x5C unless flag 8 is set; blends the hierarchy (+0x3C) with flags +0x5C and
    /// delta +0x38 into +8; finish callback `FinishRunAnimMovePedCB` when bit 5 of +0xC is set, else
    /// `FinishRunAnimCB` as finish callback (flag 8 or bit 4 of +0xC) or delete callback; +0x60 = anim id
    /// (+0x2C word).
    #[hook(addr = 0x61BB10, conv = thiscall, name = "CTaskSimpleRunNamedAnim::StartAnim", expect = "56 8B F1 8B 46 40")]
    pub fn start_anim(self, ped: Ped) {
        let d = self.time().read() as i32;
        if d >= 0 {
            self.timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.timer().interval().write(d);
            self.timer().started().write_raw(1);
        }
        let fl = self.anim_flags().read();
        if fl & 8 == 0 {
            self.anim_flags().write(fl | 4);
        }
        let a = anim_blend_animation_hier(
            ped.rw_object().read(),
            GPtr::<u8>::from(self.anim_hierarchy().read()),
            self.anim_flags().read(),
            self.blend_delta().read(),
        );
        let b = self.flags().read().bits();
        self.anim().write(a.into());
        if b & 0x20 != 0 {
            anim_set_finish_callback(a, 0x61AAA0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        } else if self.anim_flags().ptr().cast::<u8>().read() & 8 != 0 || b & 0x10 != 0 {
            anim_set_finish_callback(a, 0x61A8A0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        } else {
            anim_set_delete_callback(a, 0x61A8A0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        }
        self.anim_id().write((self.anim().get().anim_id().read() as u16) as i16);
    }
}

#[hook]
impl TaskComplexLeaveCar {
    /// `CTaskComplexLeaveCar::ControlSubTask(CPed*)` (0x6421B0): null without a vehicle (+0xC). When the ped is
    /// not in a vehicle (bit 8 of +0x46C) and the sub-task type is none of 0x330, 0x32E, 0xCE, 0xD4 (one virtual
    /// call per test): `CreateSubTask(0x330)`. Otherwise, when +0x18 is clear and the sub-task is 0x329, asks it
    /// to abort (`MakeAbortable(ped, 0, null)`); returns the sub-task.
    #[hook(addr = 0x6421B0, conv = thiscall, name = "CTaskComplexLeaveCar::ControlSubTask", expect = "56 8B F1 8B 46 0C")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        if !self.target_vehicle().is_some() {
            return GPtr::NULL;
        }
        let sub = || self.sub_task().get();
        if ped.ped_flags().read().bits() & 0x100 == 0
            && v_get_task_type(sub().into()) != 0x330
            && v_get_task_type(sub().into()) != 0x32E
            && v_get_task_type(sub().into()) != 0xCE
            && v_get_task_type(sub().into()) != 0xD4
        {
            return leave_car_create_sub_task(self.into(), 0x330, ped.into());
        }
        if self.sensible_leave_car().read_raw() == 0 && v_get_task_type(sub().into()) == 0x329 {
            v_make_abortable(sub().into(), ped, 0, GPtr::NULL);
        }
        sub().into()
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::SetPedPosition(CPed*)` (0x63C770): when flag 8 of +0x5C is set, takes over the
    /// line-up utility (+0x10) of another active car-drive task (`FindTaskByType(4, 0x2C5)`) and clears the flag.
    /// With a utility: finds the first playing association among the 12 anim ids at 0x8D2E9C, runs the
    /// utility's `ProcessPed(ped, vehicle, assoc)`, destroys and frees it (CRT heap), +0x10 = null. Without:
    /// `SetPedPositionInCar` when the ped is in this task's vehicle. Always true.
    #[hook(addr = 0x63C770, conv = thiscall, name = "CTaskSimpleCarDrive::SetPedPosition", expect = "53 8B 5C 24 08")]
    pub fn set_ped_position(self, ped: Ped) -> u8 {
        if self.flags_5c().read().bits() & 8 != 0 {
            let tm = ped.intelligence().read().byte_add(4);
            let t = task_manager_find_task_by_type(tm, 4, 0x2C5);
            if !t.is_null() && t != self.ptr() {
                let u = rd::<u32>(t, 0x10);
                if u != 0 {
                    self.task_utility_line_up_ped_with_car().bits().write(u);
                    wr::<u32>(t, 0x10, 0);
                }
            }
            self.flags_5c().write(TaskSimpleCarDriveFlags::from_bits_retain(self.flags_5c().read().bits() & 0xF7));
        }
        if !self.task_utility_line_up_ped_with_car().get().is_null() {
            let mut a = GPtr::<u8>::NULL;
            for i in 0..12usize {
                a = clump_get_association(ped.rw_object().read(), g::<u32>(0x8D2E9C + i * 4).read());
                if !a.is_null() {
                    break;
                }
            }
            let veh = self.vehicle().get();
            line_up_ped_with_car_process_ped(self.task_utility_line_up_ped_with_car().read().into(), ped.into(), veh.into(), a);
            let u = self.task_utility_line_up_ped_with_car().get();
            if !u.is_null() {
                line_up_ped_with_car_dtor(u.into());
                crt_free(u.into());
            }
            self.task_utility_line_up_ped_with_car().clear();
            return 1;
        }
        let v = self.vehicle().get();
        if !v.is_null() && ped.vehicle().get() == v && ped.ped_flags().read().bits() & 0x100 != 0 {
            ped_set_ped_position_in_car(ped.into());
        }
        1
    }
}

#[hook]
impl TaskSimpleFacial {
    /// `CTaskSimpleFacial::ProcessPed(CPed*)` (0x692E80). With anim 0xA0 (talking) playing on the clump: when
    /// this task's anim is 0xA0, `(rand() & 0xFFFF) * [0x858B14] * [0x858628]` < 40 (ftol) re-randomises that
    /// anim's speed (+0x24) = `rand() * [0x858C7C] * [0x858FA0] + [0x858B8C]` (rand returns to 0x692EC3 and
    /// 0x692EEB), false; otherwise the own anim (if any) is blended out (flag 4 at +0x2E, delta -4.0), true.
    /// Without 0xA0: first call blends the anim in (delta 4.0) and starts the timer (+8 = now, +0xC = +0x18,
    /// +0x10 = 1); later, done when the anim is gone, or blends it out once the timer ran out.
    #[hook(addr = 0x692E80, conv = thiscall, name = "CTaskSimpleFacial::ProcessPed", expect = "53 55 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let id = facial_get_anim_id((self.type_().read() as u32) as i32) as u32;
        let a = clump_get_association(ped.rw_object().read(), id);
        let talk = clump_get_association(ped.rw_object().read(), 0xA0);
        if !talk.is_null() {
            if id != 0xA0 {
                if !a.is_null() {
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 4);
                    wr::<u32>(a, 0x1C, 0xC080_0000);
                }
                return 1;
            }
            let r = sa_core::orig::at_site(0x692EC3, rand) & 0xFFFF;
            let v = xi(r)
                .fmul_m(rdata::ONE_OVER_32768.get())
                .fmul_m(rdata::HUNDRED.get());
            if ftol32(v) < 0x28 {
                let r = sa_core::orig::at_site(0x692EEB, rand);
                let s = xi(r)
                    .fmul_m(rdata::ONE_OVER_32767.get())
                    .fmul_m(rdata::TWO_AND_A_HALF.get())
                    .fadd_m(rdata::HALF.get());
                wr::<f32>(a, 0x24, f32_of(s));
            }
            return 0;
        }
        if self.timer().started().read_raw() == 0 {
            if !a.is_null() {
                return 1;
            }
            anim_blend_animation(ped.rw_object().read(), 0, id, f32::from_bits(0x4080_0000));
            self.timer().interval().write((self.duration().read() as u32) as i32);
            self.timer().start_time().write(g::<u32>(0xB7CB84).read());
            self.timer().started().write_raw(1);
            return 0;
        }
        if a.is_null() {
            return 1;
        }
        if task_timer_is_out_of_time(self.ptr().byte_add(8)) == 0 {
            return 0;
        }
        wr::<u32>(a, 0x1C, 0xC080_0000);
        1
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::TriggerIK(CPed*)` (0x63C500): with a vehicle (+8), by its mission byte +0x3BA:
    /// missions 2..=6: unless already looking, `(rand() & 0xFFFF) * [0x858B14] * [0x858628]` < 5 (ftol; rand
    /// returns to 0x63C5DC) makes the ped look at the player (bone 5); missions 0xF/0x10: unless already
    /// looking, `GetRandomNumberInRange(0, 100)` < 5 and a vehicle target (+0x41C, entity type 2) make it look at
    /// that vehicle's driver (bone 5) or, without a driver, at the vehicle (bone -1). Other missions draw nothing.
    /// LookAt: name 0x86E928, 3000 ms, no offset, speed 0.25, blend 500, priority 3.
    #[hook(addr = 0x63C500, conv = thiscall, name = "CTaskSimpleCarDrive::TriggerIK", expect = "57 8B F9 8B 47 08")]
    pub fn trigger_ik(self, ped: Ped) {
        let veh = self.vehicle().get();
        if veh.is_null() {
            return;
        }
        let ik = GPtr::<u8>::from_addr(0xC15448);
        let look = |target: GPtr<u8>, bone: i32| {
            ik_look_at(
                ik,
                GPtr::from_addr(0x86E928),
                ped.into(),
                target,
                0xBB8,
                (bone as u32) as i32,
                GPtr::NULL,
                0,
                f32::from_bits(0x3E80_0000),
                0x1F4,
                3,
                0,
            );
        };
        match rd::<u8>(veh.ptr(), 0x3BA) {
            2..=6 => {
                if ik_is_looking(ik, ped.into()) != 0 {
                    return;
                }
                let r = sa_core::orig::at_site(0x63C5DC, rand) & 0xFFFF;
                let v = xi(r)
                    .fmul_m(rdata::ONE_OVER_32768.get())
                    .fmul_m(rdata::HUNDRED.get());
                if ftol32(v) >= 5 {
                    return;
                }
                let p = find_player_ped(0);
                look(p, 5);
            }
            0xF | 0x10 => {
                if ik_is_looking(ik, ped.into()) != 0 {
                    return;
                }
                if general_random_int_in_range(0, 100) >= 5 {
                    return;
                }
                let t = GPtr::<u8>::from(self.vehicle().get().auto_pilot().target_entity().read());
                if t.is_null() || rd::<u8>(t, 0x36) & 7 != 2 {
                    return;
                }
                let d = rd::<GPtr<u8>>(t, 0x460);
                if d.is_null() {
                    look(t, -1);
                } else {
                    look(d, 5);
                }
            }
            _ => {}
        }
    }
}

#[hook]
impl TaskSimpleLand {
    /// `CTaskSimpleLand::ProcessPed(CPed*)` (0x67D380). Finished (bit 0 of +0x10): clears ped flag 0x400
    /// (+0x46C); unless bit 1, rewinds anims 0, 1, 2 of the clump (`SetCurrentTime(0)`, each stored in +8 on
    /// the way) and clears +8; true. Otherwise: blends in anim +0xC (group 0, delta 100.0, finish callback
    /// `FinishAnimCB` 0x678FA0) when there is none and bit 1 is clear; while bit 2 is set: unless the matrix
    /// up.z is exactly 1.0 (raw dword compare) and the move speed (+0x50..+0x58) equals [0x858B50], zeroes the
    /// move speed and re-aligns the heading (+0x558) through `SetRotateZOnly` (or +0x10 without a matrix); sets
    /// ped flag 0x400; for players: sprint (ped state +0x534 == 7 and `GetSprint`) sets the anim speed (+0x24)
    /// to 2.0, and unless the anim id is 10 the speed is scaled by `GetFatAndMuscleModifier(2)`; then bit 2 is
    /// cleared and bit 0 set when bit 1 is. False.
    #[hook(addr = 0x67D380, conv = thiscall, name = "CTaskSimpleLand::ProcessPed", expect = "83 EC 0C 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let f = self.flags().read().bits();
        if f & 1 != 0 {
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FBFF));
            if self.flags().read().bits() & 2 == 0 {
                for id in 0..3u32 {
                    let a = clump_get_association(ped.rw_object().read(), id);
                    self.anim().write(a.into());
                    if !a.is_null() {
                        anim_set_current_time(a, f32::from_bits(0));
                    }
                }
                self.anim().clear();
            }
            return 1;
        }
        if self.anim().get().is_null() && f & 2 == 0 {
            let a = anim_blend_animation(ped.rw_object().read(), 0, self.anim_id().read() as u32, f32::from_bits(0x42C8_0000));
            self.anim().write(a.into());
            anim_set_finish_callback(a, 0x678FA0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        }
        if self.flags().read().bits() & 4 == 0 {
            return 0;
        }
        let m = ped.matrix().get();
        let k = x(rdata::ZERO.get());
        let eq = |off: isize| x(rd::<f32>(ped.ptr(), off)).fcom(k) == sa_math::x87::Cmp::Equal;
        let still = m.up().z().read().to_bits() == 0x3F80_0000 && eq(0x50) && eq(0x54) && eq(0x58);
        if !still {
            ped.turn_speed().x().write(f32::from_bits(0));
            ped.turn_speed().y().write(f32::from_bits(0));
            ped.turn_speed().z().write(f32::from_bits(0));
            let h = ped.current_rotation().read().to_bits();
            if m.is_null() {
                ped.placement().heading().write(f32::from_bits(h));
            } else {
                matrix_set_rotate_z_only(m.into(), f32::from_bits(h));
            }
        }
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x400));
        if ped_is_player(ped.into()) != 0 {
            let pad = player_get_pad_from_player(ped.into());
            if ped.move_state().read() == 7 && pad_get_sprint(pad) != 0 {
                self.anim().get().speed().write(f32::from_bits(0x4000_0000));
            }
            if self.anim_id().read() != 0xA {
                let s = self.anim().get().speed().read();
                let v = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(2)).fmul_m(s);
                self.anim().get().speed().write(f32_of(v));
            }
        }
        let b = self.flags().read().bits() & 0xFB;
        self.flags().write(TaskSimpleLandFlags::from_bits_retain(b));
        if b & 2 != 0 {
            self.flags().write(TaskSimpleLandFlags::from_bits_retain(b | 1));
        }
        0
    }
}

#[hook]
impl TaskSimpleRunNamedAnim {
    /// `CTaskSimpleRunNamedAnim::ProcessPed(CPed*)` (0x61BF20). Offsets the ped first when bit 6 of +0xC is
    /// set. Finished (bit 0): unless bit 5, when blendDelta (+0x38) > [0x858628], the hierarchy's association
    /// exists and the ped (matrix position, else +4) is farther than [0x858624] from its bone 3 position
    /// (`sqrt((dz² + dy²) + dx²)`), blends that association out (flag 4 at +0x2E, delta = +0x38 * [0x858C1C]);
    /// true. Running: true without a hierarchy (+0x3C) or its +4; flag bit 1 of +0xC with anim flags (+0x5C)
    /// lacking 8 or having 2 purges the ped's event group; when the timer (+0x44, started +0x4C) ran out: with
    /// anim flag 8 asks itself to abort (`MakeAbortable(ped, 0, null)`), else resets the anim's finish
    /// callback, finishes (bit 0, +8 = null) and returns true. Without an anim (+8): true while the hierarchy's
    /// association exists with +0x38 set, else `StartAnim`. Returns bit 0 of +0xC.
    #[hook(addr = 0x61BF20, conv = thiscall, name = "CTaskSimpleRunNamedAnim::ProcessPed", expect = "83 EC 0C 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.flags().read().bits() & 0x40 != 0 {
            self.offset_ped_position(ped);
        }
        let cl = self.flags().read().bits();
        if cl & 1 != 0 {
            if cl & 0x20 != 0 {
                return 1;
            }
            let a = clump_get_association_hier(ped.rw_object().bits().read(), 1, self.anim_hierarchy().bits().read());
            let mut v = [0f32; 3];
            let vp: GPtr<u8> = GPtr::from_raw(&mut v as *mut [f32; 3]).cast();
            ped_get_bone_position(ped.into(), vp, 3, 0);
            if x(self.blend_delta().read())
                .fcom(x(rdata::HUNDRED.get()))
                .test_any(0x41)
                || a.is_null()
            {
                return 1;
            }
            let m = ped.matrix().get();
            let pos = if m.is_null() {
                ped.ptr().byte_add(4)
            } else {
                m.ptr().byte_add(0x30)
            };
            let dx = x(rd::<f32>(pos, 0)).fsub_m(rd::<f32>(vp, 0));
            let dy = x(rd::<f32>(pos, 4)).fsub_m(rd::<f32>(vp, 4));
            let dz = x(rd::<f32>(pos, 8)).fsub_m(rd::<f32>(vp, 8));
            let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
            if d.fcom(x(rdata::ONE.get())).test_any(0x41) {
                return 1;
            }
            wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 4);
            let s = x(self.blend_delta().read()).fmul_m(rdata::MINUS_ONE.get());
            wr::<f32>(a, 0x1C, f32_of(s));
            return 1;
        }
        let h = self.anim_hierarchy().get();
        if h.is_null() || rd::<u32>(h.ptr(), 4) == 0 {
            return 1;
        }
        if cl & 2 != 0 {
            let fl = self.anim_flags().read();
            if fl & 8 == 0 || fl & 2 != 0 {
                event_group_remove_invalid_events(ped.intelligence().read().byte_add(0x68), 1);
                event_group_reorganise(ped.intelligence().read().byte_add(0x68));
            }
        }
        if self.timer().started().read_raw() != 0 && task_timer_is_out_of_time(self.ptr().byte_add(0x44)) != 0 {
            if self.anim_flags().ptr().cast::<u8>().read() & 8 == 0 {
                let a = self.anim().get();
                if !a.is_null() {
                    anim_set_finish_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
                }
                self.flags().write(TaskSimpleAnimFlags::from_bits_retain(self.flags().read().bits() | 1));
                self.anim().clear();
                return 1;
            }
            v_make_abortable(self.into(), ped, 0, GPtr::NULL);
        }
        if !self.anim().is_some() {
            let a = clump_get_association_hier(ped.rw_object().bits().read(), 1, self.anim_hierarchy().bits().read());
            if !a.is_null() && rd::<u32>(a, 0x38) != 0 {
                return 1;
            }
            self.start_anim(ped);
        }
        self.flags().read().bits() & 1
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x63C670). Priority 2
    /// (immediate): when the ped is in its vehicle (bit 8 of +0x46C, +0x58C), a stack `CTaskSimpleCarSetPedOut(
    /// this->vehicle, ComputeTargetDoorToExit(veh, ped), false)` (0x18 bytes) is run once (`+0x12 = 1` for bikes,
    /// type +0x590 == 9, with an event) and destroyed; aborts the look-at IK (blend 250) if looking; true.
    /// Other priorities: anim flag 8 in +0x5C, returns bit 5 of +0x5C clear.
    #[hook(addr = 0x63C670, conv = thiscall, name = "CTaskSimpleCarDrive::MakeAbortable", expect = "64 A1 00 00 00 00")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if priority != 2 {
            self.flags_5c().write(TaskSimpleCarDriveFlags::from_bits_retain(self.flags_5c().read().bits() | 8));
            return u8::from(self.flags_5c().read().bits() & 0x20 == 0);
        }
        if ped.ped_flags().read().bits() & 0x100 != 0 {
            let v = ped.vehicle().get();
            if !v.is_null() {
                let door = car_enter_exit_compute_target_door_to_exit(v.into(), ped.into()) as u32;
                let mut so = [0u32; 6];
                let sp: GPtr<u8> = GPtr::from_raw(&mut so as *mut [u32; 6]).cast();
                car_set_ped_out_ctor(sp, self.vehicle().read().into(), door, 0);
                if ped.vehicle().get().kind().raw().read() == 9 && !event.is_null() {
                    wr::<u8>(sp, 0x12, 1);
                }
                car_set_ped_out_process_ped(sp, ped.into());
                car_set_ped_out_dtor(sp);
            }
        }
        let ik = GPtr::<u8>::from_addr(0xC15448);
        if ik_is_looking(ik, ped.into()) != 0 {
            ik_abort_look_at(ik, ped.into(), 0xFA);
        }
        1
    }
}

/// `CTaskSimpleCarGetOut::ComputeAnimID_ToHook(int32* group, int32* anim)` (0x647330). For automobiles
/// (+0x590 == 0) +0x10 = `IsCarUpsideDown(veh)` (on a stack `CUpsideDownCarCheck`). An upside-down exit
/// is cancelled when the vehicle matrix right.z (+8) is below [0x858F40] for doors 10/11, or above
/// [0x858B8C] for other doors. Upside down: doors 8/9 -> anim 0x6D, 10/11 -> 0x6C (other doors leave `*anim`),
/// `*group = 0`. Otherwise doors 8/9/10/11 -> 0x176/0x178/0x175/0x177 (others leave `*anim`) and
/// `*group = vehicle anim group.GetGroup(*anim)`.
#[hook(addr = 0x647330, conv = thiscall, name = "CTaskSimpleCarGetOut::ComputeAnimID_ToHook", expect = "83 EC 30 56 8B F1")]
pub fn car_get_out_compute_anim_id(this: GPtr<u8>, group: GPtr<u8>, anim: GPtr<u8>) {
    let ped_group = PedGroup::from(group);
    let task_simple_car_get_out = TaskSimpleCarGetOut::from(this);
    let veh = GPtr::<u8>::from(task_simple_car_get_out.veh().read());
    if Vehicle::from(veh).kind().raw().read() as u32 == 0 {
        let mut chk = [0u32; 0xC];
        let cp: GPtr<u8> = GPtr::from_raw(&mut chk as *mut [u32; 0xC]).cast();
        let r = upside_down_car_check_is_car_upside_down(cp, veh);
        task_simple_car_get_out.is_upside_down().write_raw(u8::from(r != 0));
    }
    if task_simple_car_get_out.is_upside_down().read_raw() != 0 {
        let door = task_simple_car_get_out.door().read() as i32;
        let rz = x(rd::<f32>(GPtr::<u8>::from(task_simple_car_get_out.veh().get().matrix().read()), 8));
        let cancel = if door == 0xA || door == 0xB {
            rz.fcom(x(rdata::MINUS_HALF.get())) == sa_math::x87::Cmp::Less
        } else {
            !rz.fcom(x(rdata::HALF.get())).test_any(0x41)
        };
        if cancel {
            task_simple_car_get_out.is_upside_down().write_raw(0);
        }
    }
    if task_simple_car_get_out.is_upside_down().read_raw() != 0 {
        match (task_simple_car_get_out.door().read() as i32).wrapping_sub(8) {
            0 | 1 => wr::<u32>(anim, 0, 0x6D),
            2 | 3 => wr::<u32>(anim, 0, 0x6C),
            _ => {}
        }
        ped_group.ped().clear();
        return;
    }
    match (task_simple_car_get_out.door().read() as i32).wrapping_sub(8) {
        0 => wr::<u32>(anim, 0, 0x176),
        1 => wr::<u32>(anim, 0, 0x178),
        2 => wr::<u32>(anim, 0, 0x175),
        3 => wr::<u32>(anim, 0, 0x177),
        _ => {}
    }
    let a = rd::<u32>(anim, 0);
    let v = task_simple_car_get_out.veh().get();
    let grp = u32::from(rd::<u8>(v.handling_data().read(), 0xDE));
    let r = vehicle_anim_group_get_group(GPtr::from_addr((grp * 0x94).wrapping_add(0xC1CDC0) as usize), a as i32) as u32;
    ped_group.ped().bits().write(r);
}

#[hook]
impl TaskUtilityLineUpPedWithCar {
    /// `CTaskUtilityLineUpPedWithCar::GetPositionToOpenCarDoor(CVector* out, CVehicle*, float, assoc)`
    /// (0x650A80): a local copy of the vehicle matrix (no null check), the local door position, rotated by
    /// `Multiply3x3`, plus the vehicle position (matrix +0x30, else +4), each component rounded to f32; the local
    /// matrix is destroyed; returns `out`. Locals live in a Rust buffer.
    #[hook(addr = 0x650A80, conv = thiscall, name = "CTaskUtilityLineUpPedWithCar::GetPositionToOpenCarDoor", expect = "6A FF 68 68 32 84 00")]
    pub fn get_position_to_open_car_door(self, out: GPtr<u8>, veh: GPtr<u8>, t: u32, a: u32) -> GPtr<u8> {
        let vehicle = Vehicle::from(veh);
        let mut mbuf = [0u32; 0x12];
        let mp: GPtr<u8> = GPtr::from_raw(&mut mbuf as *mut [u32; 0x12]).cast();
        let mut tmp = [0u32; 3];
        let tp: GPtr<u8> = GPtr::from_raw(&mut tmp as *mut [u32; 3]).cast();
        let mut l = [0u32; 3];
        let lp: GPtr<u8> = GPtr::from_raw(&mut l as *mut [u32; 3]).cast();
        let mut w = [0u32; 3];
        let wp: GPtr<u8> = GPtr::from_raw(&mut w as *mut [u32; 3]).cast();
        matrix_copy_ctor(mp, GPtr::<u8>::from(vehicle.matrix().read()));
        let r = self.get_local_position_to_open_car_door(tp, veh, t, a);
        for i in 0..3 {
            wr::<u32>(lp, i * 4, rd::<u32>(r, i * 4));
        }
        let r = multiply_3x3(wp, mp, lp);
        for i in 0..3 {
            wr::<u32>(lp, i * 4, rd::<u32>(r, i * 4));
        }
        let m = GPtr::<u8>::from(vehicle.matrix().read());
        let pos = if m.is_null() {
            veh.byte_add(4)
        } else {
            m.byte_add(0x30)
        };
        let p = [rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8)];
        for (i, pv) in (0isize..).zip(p) {
            let s = x(pv).fadd_m(rd::<f32>(lp, i * 4));
            wr::<f32>(out, i * 4, f32_of(s));
        }
        matrix_dtor(mp);
        out
    }
}

#[hook]
impl TaskComplexLeaveCar {
    /// `CTaskComplexLeaveCar::CreateFirstSubTask(CPed*)` (0x641FC0). A player being arrested (+0x530 == 0x3F) or
    /// with ped flag 0x40 (+0x474), or a ped not in a vehicle (bit 8 of +0x46C; the original prints the debug
    /// string 0x86EB9C first), gets `CTaskSimplePause(-1)` (0x18 bytes). Otherwise, when the ped drives the
    /// vehicle (+0xC, driver +0x460): a group leader tells its group (`CEventLeaderExitedCarAsDriver`, 0x14-byte
    /// event, wrapped in a stack `CEventGroupEvent` passed to `AddEvent`); non-players `SetRadioStation`, players
    /// notify the vehicle audio (+0x138 of +0x58C). Then boats (+0x590 == 5) get `CTaskComplexLeaveBoat(veh, 0)`
    /// (0x14 bytes), others `CTaskSimpleCarDriveTimed(veh, +0x14)` (0x70 bytes). Null when the pool is full.
    #[hook(addr = 0x641FC0, conv = thiscall, name = "CTaskComplexLeaveCar::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let pause = |t: GPtr<u8>| {
            if t.is_null() {
                GPtr::NULL
            } else {
                simple_pause_ctor(t, -1i32 as u32)
            }
        };
        if (ped.ped_state().read() == 0x3F || ped.ped_flags3().byte_intersects(PedFlags3::IS_BEING_ARRESTED)) && ped_is_player(ped.into()) != 0 {
            return pause(task_new(0x18));
        }
        if ped.ped_flags().read().bits() & 0x100 == 0 {
            crt_debug_printf(0x86EB9C);
            return pause(task_new(0x18));
        }
        if self.target_vehicle().get().driver().get() == ped {
            let grp = GPtr::from_addr(ped_groups_get_peds_group(ped.ptr().addr() as u32) as usize);
            if !grp.is_null() && group_membership_is_leader(grp.byte_add(8), ped.into()) != 0 {
                let e = event_new(0x14);
                let ev = if e.is_null() {
                    GPtr::NULL
                } else {
                    event_leader_exited_car_as_driver_ctor(e)
                };
                let mut ge = [0u32; 5];
                let gp: GPtr<u8> = GPtr::from_raw(&mut ge as *mut [u32; 5]).cast();
                event_group_event_ctor(gp, ped.into(), ev);
                group_intelligence_add_event(PedGroupIntelligence::from(grp.byte_add(0x30)), gp);
                event_group_event_dtor(gp);
            }
            if ped_is_player(ped.into()) == 0 {
                ped_set_radio_station(ped.into());
            } else {
                let v = ped.vehicle().get();
                if !v.is_null() {
                    vehicle_audio_player_about_to_exit_as_driver(v.ptr().byte_add(0x138));
                }
            }
        }
        if self.target_vehicle().get().kind().raw().read() == 5 {
            let t = task_new(0x14);
            if t.is_null() {
                return GPtr::NULL;
            }
            return leave_boat_ctor(t, self.target_vehicle().bits().read(), 0);
        }
        let t = task_new(0x70);
        if t.is_null() {
            return GPtr::NULL;
        }
        car_drive_timed_ctor_orig(t, GPtr::<u8>::from(self.target_vehicle().read()), self.delay_time().read() as u32)
    }
}

#[hook]
impl TaskComplexObserveTrafficLights {
    /// `CTaskComplexObserveTrafficLights::CreateNextSubTask(CPed*)` (0x6317E0): without a sub-task or after
    /// 0xCB: `CTaskSimpleRunAnim(ped anim group +0x4D4, 4, 4.0, false)` (0x20 bytes); after 0x190: a stand-still
    /// for `GetRandomNumberInRange(3000, 5000)` ms (drawn before the allocation; `(time, false, false, 8.0)`);
    /// otherwise null. Null when the pool is full.
    #[hook(addr = 0x6317E0, conv = thiscall, name = "CTaskComplexObserveTrafficLights::CreateNextSubTask", expect = "6A FF 68 46 05 84 00")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get();
        if sub.is_null() || v_get_task_type(sub.into()) == 0xCB {
            let t = task_new(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            return run_anim_ctor(t, ped.anim_group().read(), 4, f32::from_bits(0x4080_0000), 0);
        }
        if v_get_task_type(self.sub_task().read().into()) != 0x190 {
            return GPtr::NULL;
        }
        let n = general_random_int_in_range(0xBB8, 0x1388);
        let t = task_new(0x20);
        if t.is_null() {
            return GPtr::NULL;
        }
        stand_still_ctor(t, n, 0, 0, f32::from_bits(0x4100_0000))
    }
}

#[hook]
impl TaskGangHasslePed {
    /// `CTaskGangHasslePed::CreateNextSubTask(CPed*)` (0x6642C0): always draws `rand()` (returns to 0x6642E0)
    /// for `f = (r * [0x858C7C]) * 2 + [0x858B3C]` (doubled with `fadd st0, st0`, stored as f32); null after sub-task
    /// 0x3E8; else a 0x4C-byte `CTaskComplexSeekEntityStandard(+0xC, 999999, 1000, [0x86FC2C] * f, [0x86FC28],
    /// [0x86FC30], false, true)`; null when the pool is full.
    #[hook(addr = 0x6642C0, conv = thiscall, name = "CTaskGangHasslePed::CreateNextSubTask", expect = "6A FF 68 AB 4B 84 00")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        let r = sa_core::orig::at_site(0x6642E0, rand);
        let a = xi(r).fmul_m(rdata::ONE_OVER_32767.get());
        let f = f32_of(a.fadd(a).fadd_m(rdata::THREE.get()));
        if v_get_task_type(self.sub_task().read().into()) == 0x3E8 {
            return GPtr::NULL;
        }
        let t = task_new(0x4C);
        if t.is_null() {
            return GPtr::NULL;
        }
        let c30 = g::<u32>(0x86FC30).read();
        let radius = f32_of(x(ONE_AT_86FC2C.get()).fmul_m(f)).to_bits();
        let c28 = g::<u32>(0x86FC28).read();
        seek_entity_standard_ctor(t, GPtr::<u8>::from(self.ped().read()), 0xF423F, 0x3E8, f32::from_bits(radius), c28, c30, 0, 1)
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_WANDER_PROSTITUTE_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_DEAL_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_OBSERVE_TRAFFIC_LIGHTS_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_EVASIVE_STEP_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_ANIM_FINISH_RUN_ANIM_CB,
    HOOK_CAR_DRIVE_WANDER_CREATE_SUB_TASK_CANNOT_GET_IN_CAR,
    HOOK_TASK_CATEGORIES_IS_FOLLOW_PED_TASK,
    HOOK_TASK_COMPLEX_SEQUENCE_CREATE_NEXT_SUB_TASK_V,
    HOOK_OBSERVE_TRAFFIC_LIGHTS_AND_ACHIEVE_HEADING_CTOR,
    HOOK_EVASIVE_STEP_FINISH_ANIM_CB,
    HOOK_CAR_DRIVE_WANDER_CTOR,
    HOOK_WANDER_PROSTITUTE_CTOR,
    HOOK_TASK_CATEGORIES_IS_KILL_PED_TASK,
    HOOK_SIMPLE_CHAT_CTOR,
    HOOK_TASK_SIMPLE_ACHIEVE_HEADING_CONSTRUCTOR,
    HOOK_SIMPLE_FACIAL_CTOR,
    HOOK_SIMPLE_SAY_CTOR,
    HOOK_DEFAULT_TASK_ALLOCATORS_GET,
    HOOK_TASK_COMPLEX_SET_SUB_TASK,
    HOOK_TASK_SIMPLE_CAR_DRIVE_TIMED_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_OBSERVE_TRAFFIC_LIGHTS_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_ATTRACTOR_CREATE_NEXT_SUB_TASK,
    HOOK_WANDER_CRIMINAL_CTOR,
    HOOK_CAR_CLOSE_DOOR_FROM_OUTSIDE_COMPUTE_ANIM_ID,
    HOOK_TASK_COMPLEX_WANDER_COP_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_PLAY_HAND_SIGNAL_ANIM_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_SET_PED_IN_AS_PASSENGER_DESTRUCTOR,
    HOOK_TASK_COMPLEX_EVASIVE_STEP_DESTRUCTOR,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_DESTRUCTOR,
    HOOK_TASK_SIMPLE_LAND_DESTRUCTOR,
    HOOK_TASK_COMPLEX_PLAY_HAND_SIGNAL_ANIM_GET_ANIM_ID_FOR_PED,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_ABORT_ARM_IK,
    HOOK_TASK_COMPLEX_PARTNER_CHAT_DESTRUCTOR,
    HOOK_TASK_COMPLEX_EVASIVE_STEP_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_CHAT_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_CAR_DRIVE_TIMED_PROCESS_PED,
    HOOK_TASK_SIMPLE_EVASIVE_STEP_CONSTRUCTOR,
    HOOK_SCRATCH_HEAD_CLONE,
    HOOK_TASK_SIMPLE_EVASIVE_STEP_DESTRUCTOR,
    HOOK_TASK_SIMPLE_IN_AIR_DESTRUCTOR,
    HOOK_TASK_GO_TO_VEHICLE_AND_LEAN_CLONE_TASK,
    HOOK_TASK_COMPLEX_WANDER_GANG_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_EVASIVE_STEP_PROCESS_PED,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_DESTRUCTOR,
    HOOK_TASK_CATEGORIES_COMPUTE_TASK_CATEGORY,
    HOOK_CAR_DRIVE_WANDER_CLONE,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_MAKE_ABORTABLE,
    HOOK_TASK_GANG_HASSLE_PED_CLONE_TASK,
    HOOK_SIT_IDLE_START_ANIM,
    HOOK_TASK_COMPLEX_PARTNER_STREAM_REQUIRED_ANIMS,
    HOOK_TASK_COMPLEX_GO_TO_POINT_AND_STAND_STILL_SELECT_MOVE_STATE,
    HOOK_TASK_SIMPLE_PLAY_HAND_SIGNAL_ANIM_CLONE_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_ENTITY_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_DEAL_STREAM_REQUIRED_ANIMS,
    HOOK_TASK_SIMPLE_ANIM_DESTRUCTOR,
    HOOK_TASK_COMPLEX_LEAVE_CAR_DESTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_DESTRUCTOR,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_WILL_CHAT,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_MAKE_ABORTABLE,
    HOOK_TASK_COMPLEX_PLAY_HAND_SIGNAL_ANIM_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_DEAL_CLONE_TASK,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_CLONE_TASK,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_CLONE_TASK,
    HOOK_INIT_SIMPLE_GO_TO_LOOK_AT_THRESHOLD,
    HOOK_INIT_ALLOCATOR_FOLLOW_ANY_MEANS,
    HOOK_INIT_ALLOCATOR_FOLLOW_LIMITED,
    HOOK_INIT_ALLOCATOR_STAND_STILL,
    HOOK_INIT_ALLOCATOR_CHAT,
    HOOK_INIT_ALLOCATOR_RANDOM,
    HOOK_INIT_ALLOCATOR_SIT_IN_LEADER_CAR,
    HOOK_INIT_FOLLOW_LEADER_IN_FORMATION_OFFSETS,
    HOOK_INIT_PED_SCRIPTED_TASK_RECORD,
    HOOK_INIT_TASK_SEQUENCES,
    HOOK_INIT_SCRIPTED_BRAIN_TASK_STORE,
    HOOK_TASK_IS_GO_TO_TASK,
    HOOK_TASK_COMPLEX_EVASIVE_STEP_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_WANDER_STANDARD_SET_NEXT_MIN_SCAN_TIME,
    HOOK_TASK_SIMPLE_STAND_STILL_CLONE_TASK,
    HOOK_TASK_SIMPLE_RUN_NAMED_ANIM_CLONE_TASK,
    HOOK_TASK_SIMPLE_RUN_NAMED_ANIM_START_ANIM,
    HOOK_TASK_COMPLEX_LEAVE_CAR_CONTROL_SUB_TASK,
    HOOK_TASK_SIMPLE_CAR_DRIVE_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_FACIAL_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_DRIVE_TRIGGER_IK,
    HOOK_TASK_SIMPLE_LAND_PROCESS_PED,
    HOOK_TASK_SIMPLE_RUN_NAMED_ANIM_PROCESS_PED,
    HOOK_TASK_SIMPLE_CAR_DRIVE_MAKE_ABORTABLE,
    HOOK_CAR_GET_OUT_COMPUTE_ANIM_ID,
    HOOK_TASK_UTILITY_LINE_UP_PED_WITH_CAR_GET_POSITION_TO_OPEN_CAR_DOOR,
    HOOK_TASK_COMPLEX_LEAVE_CAR_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_OBSERVE_TRAFFIC_LIGHTS_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_GANG_HASSLE_PED_CREATE_NEXT_SUB_TASK,
];
