//! MVP-C AI ports, batch `mvpc-ai-1`: the event handler's dispatch (`CEventHandler::ComputeEventResponseTask`,
//! `SetEventResponseTask`, the passive vehicle-collision and script-command responses), `CInformGroupEventQueue::Add`
//! the pedestrian-acquaintance scanner's entry points (0x607D80, 0x603A30) and
//! the decision-maker response probe 0x6042B0, the conversation setters, the anim-blend association destructors, and
//! the boot-time model-info store / vehicle-structure helpers reached from the CRT initialisers. Ported from the 1.0
//! US bytes (protection fragments inlined; the exe wins over gta-reversed). Every call to another catalogued
//! function goes through `orig!` at the original address.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::bbox_corners_uncached;
use crate::bindings::intel_add_task_phys_response;
use sa_core::bindings::crt_free_8214bd as crt_free;
use sa_core::bindings::eh_vector_ctor;
use sa_core::bindings::eh_vector_dtor;
use sa_core::bindings::ped_is_alive;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::tm_get_simplest_active_task;
use crate::bindings::compute_knock_off_bike_response as r_knock_off_bike;
use crate::bindings::editable_compute_response_task_of_type;
use crate::bindings::handler_is_temporary_event as is_temporary_event;
use crate::bindings::history_get_current_event;
use crate::bindings::in_air_and_land_ctor;
use crate::bindings::intel_is_ped_going_for_car_door;
use crate::bindings::run_anim_ctor2;
use crate::bindings::simple_anim_dtor;
use crate::bindings::task_is_go_to_task;
use crate::bindings::walk_round_car_ctor;
use sa_core::bindings::base_model_info_ctor;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_rwcore::bindings::rp_atomic_destroy;
use sa_core::bindings::rw_frame_destroy;
use crate::bindings::task_new as task_new_o;
use sa_stream::bindings::anim_remove_block_ref as remove_anim_block_ref;
use crate::bindings::compute_response_task_type_group as editable_compute_response_task_type_group;
use crate::bindings::facial_set_request;
use crate::bindings::membership_is_member;
use crate::bindings::ped_groups_get_peds_group as get_peds_group;
use sa_core::bindings::mem_free_align as free_align;
use crate::views::EventScriptCommand;
use crate::views::EventPotentialWalkIntoVehicle;
use crate::views::EventEditableResponse;
use crate::views::Event;
use crate::views::Task;
use crate::globals::NUM_TEMP_NODES;
use crate::globals::SETUP_PED;
use sa_core::gameinit::SETTING_UP_CONVERSATION;
orig! {
    /// `CEventHandler::ComputeDamageResponse(CEvent*, CTask* active, CTask* simplest, CTask*)` (0x4C0170, `ret 0x10`)
    fn r_damage(h: GPtr<u8>, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>, extra: GPtr<u8>) = thiscall 0x4C0170 => crate::views::EventHandler::compute_damage_response_port;
    /// `CEventHandler::ComputeSexyPedResponse(CEvent*, CTask* active, CTask* simplest)` (0x4B99F0, `ret 0xC`)
    fn r_sexy_ped(h: GPtr<u8>, ev: GPtr<u8>, active: u32, simplest: u32) = thiscall 0x4B99F0 => crate::events::event_handler_compute_sexy_ped_response_4b99f0;
    /// `CTaskManager::ClearTaskEventResponse` (0x681BD0)
    fn tm_clear_task_event_response(tm: GPtr<u8>) = thiscall 0x681BD0 => crate::views::TaskManager::clear_task_event_response_port;
    /// `CEvent::GetEventType` (vtable +4)
    fn v_get_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEvent` vtable +0x24 (`HasEditableResponse`, AL)
    fn v_has_editable_response(e: GPtr<u8>) -> u8 = thiscall vslot 0x24 => unported;
    /// `CEventScriptCommand` vtable +0x40 (`CloneScriptTask`)
    fn v_clone_script_task(e: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x40 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18, `ret 0xC`, AL)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplexStuckInAir::CTaskComplexStuckInAir` (0x67BA40)
    fn stuck_in_air_ctor(t: u32) -> u32 = thiscall 0x67BA40 => crate::gen_ctors::g_ctask_complex_stuck_in_air_67ba40;
    /// `CPedIntelligence::AddTaskEventResponseTemp(CTask*, bool)` (0x600DE0, `ret 8`)
    fn intel_add_task_event_response_temp(i: GPtr<u8>, t: GPtr<u8>, b: u32) = thiscall 0x600DE0 => crate::views::PedIntelligence::add_task_event_response_temp_port;
    /// `CPedIntelligence::AddTaskEventResponseNonTemp(CTask*, bool)` (0x600E00, `ret 8`)
    fn intel_add_task_event_response_non_temp(i: GPtr<u8>, t: GPtr<u8>, b: u32) = thiscall 0x600E00 => crate::views::PedIntelligence::add_task_event_response_non_temp_port;
    /// `CPedScriptedTaskRecord::GetRecordAssociatedWithEvent(CEvent*)` (0x608580, cdecl)
    fn record_associated_with_event(e: u32) -> GPtr<u8> = cdecl 0x608580 => crate::small::scripted_task_record_get_record_associated_with_event;
    /// `CPedScriptedTaskRecordData::AssociateWithEvent(CEvent*)` (0x608500, `ret 4`)
    fn record_associate_with_event(r: u32, e: u32) -> u32 = thiscall 0x608500 => crate::gen_leaves::g_cped_scripted_task_record_data_associate_with_event_608500;
    /// `CPedScriptedTaskRecordData::AssociateWithTask(CTask*)` (0x608520, `ret 4`)
    fn record_associate_with_task(r: GPtr<u8>, t: u32) = thiscall 0x608520 => crate::views::PedScriptedTaskRecordData::associate_with_task_port;
    /// `CAnimBlendAssociation::~CAnimBlendAssociation` (0x4CECF0)
    fn anim_assoc_dtor(a: GPtr<u8>) = thiscall 0x4CECF0 => crate::mvpc_ai1::anim_blend_association_dtor;
    /// `CPedScriptedTaskRecord::GetStatus(const CPed*)` (0x608750, cdecl)
    fn scripted_task_get_status(p: GPtr<u8>) -> i32 = cdecl 0x608750 => unported;
    /// `FUN_00603a30` (0x603A30, `ret 4`, AL): may the acquaintance scanner scan this ped
    fn acq_scanner_can_scan_o(s: GPtr<u8>, ped: Ped) -> u8 = thiscall 0x603A30 => crate::mvpc_ai1::acq_scanner_can_scan;
    /// `FUN_00607a90` (0x607A90, `ret 0x18`): the acquaintance scan over the nearby entities
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn acq_scanner_scan_entities(s: GPtr<u8>, ped: Ped, ty: i32, ents: GPtr<u8>, n: i32, out_a: GPtr<u8>, out_b: GPtr<u8>) = thiscall 0x607A90 => unported;
    impl EventHandler {
        /// `CEventHandler::ComputePedCollisionWithPedResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BDB80, `ret 0xC`)
        pub fn compute_ped_collision_with_ped_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BDB80 => unported;
        /// `CEventHandler::ComputePedCollisionWithPlayerResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BE7D0, `ret 0xC`)
        pub fn compute_ped_collision_with_player_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BE7D0 => unported;
        /// `CEventHandler::ComputePlayerCollisionWithPedResponse(CEvent*, CTask* active, CTask* simplest)` (0x4B8CE0, `ret 0xC`)
        pub fn compute_player_collision_with_ped_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4B8CE0 => unported;
        /// `CEventHandler::ComputeDraggedOutCarResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BCC30, `ret 0xC`)
        pub fn compute_dragged_out_car_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BCC30 => unported;
        /// `CEventHandler::ComputeVehiclePotentialCollisionResponse(CEvent*, CTask* active, CTask* simplest)` (0x4C0BD0, `ret 0xC`)
        pub fn compute_vehicle_potential_collision_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4C0BD0 => unported;
        /// `CEventHandler::ComputeShotFiredResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BC710, `ret 0xC`)
        pub fn compute_shot_fired_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BC710 => unported;
        /// `CEventHandler::ComputeChatPartnerResponse(CEvent*, CTask* active, CTask* simplest)` (0x4B98E0, `ret 0xC`)
        pub fn compute_chat_partner_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4B98E0 => unported;
        /// `CEventHandler::ComputePotentialPedCollideResponse(CEvent*, CTask* active, CTask* simplest)` (0x4C2610, `ret 0xC`)
        pub fn compute_potential_ped_collide_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4C2610 => unported;
        /// `CEventHandler::ComputePedThreatResponse(CEvent*, CTask* active, CTask* simplest)` (0x4C19A0, `ret 0xC`)
        pub fn compute_ped_threat_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4C19A0 => unported;
        /// `CEventHandler::ComputeSignalAtPedResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BB050, `ret 0xC`)
        pub fn compute_signal_at_ped_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BB050 => unported;
        /// `CEventHandler::ComputeCreatePartnerTaskResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BB130, `ret 0xC`)
        pub fn compute_create_partner_task_response(self, ev: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) = thiscall 0x4BB130 => unported;
    }
    impl PedIntelligence {
        /// `CPedIntelligence::FindRespectedFriendInInformRange` (0x600CF0, AL)
        pub fn find_respected_friend_in_inform_range(self) -> u8 = thiscall 0x600CF0 => unported;
    }
}

/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;

use sa_core::field::ptr_of as local;
use crate::views::{EventGroup, TaskManager};
use crate::views::{EventHandler, PedIntelligence};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::PedGroupMembership;

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeEventResponseTask(CEvent*, CTask*)` (0x4C3870, `ret 8`; the entry is `nop` + a protection
    /// fragment that loads the SEH head): the five response slots +0x20..+0x30 are cleared; `active` = the task manager's
    /// (ped +0x47C, +4) active task and `simplest` = its simplest active task (null when there is no active task). The
    /// event type is fetched twice (the first result is dropped) and dispatched through the byte-indexed table at
    /// 0x4C3DC8: most types call `Compute*Response(event, active, simplest)`; 9 (damage) also passes the second
    /// argument; 33 creates `CTaskComplexInAirAndLand(false, false)` into +0x24 unless ped flag 1 at +0x46C is set; 93
    /// creates `CTaskComplexStuckInAir` into +0x24 (null when the pool is full). Unlisted types do nothing.
    #[hook(addr = 0x4C3870, conv = thiscall, name = "CEventHandler::ComputeEventResponseTask-0", expect = "90 E9 00 E1 F3 FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn compute_event_response_task_0(self, ev: GPtr<u8>, extra: GPtr<u8>) {
        for off in [0x20isize, 0x24, 0x28, 0x2C, 0x30] {
            wr::<u32>(self.ptr(), off, 0);
        }
        let ped = self.ped().get();
        let active = tm_get_active_task(ped.intelligence().read().byte_add(4));
        let simplest = if active.is_null() {
            GPtr::NULL
        } else {
            tm_get_simplest_active_task(self.ped().get().intelligence().read().byte_add(4))
        };
        v_get_event_type(ev);
        match v_get_event_type(ev) {
            1 => self.compute_vehicle_collision_response(ev, active, simplest),
            2 => self.compute_ped_collision_with_ped_response(ev, active, simplest),
            3 => self.compute_ped_collision_with_player_response(ev, active, simplest),
            4 => self.compute_player_collision_with_ped_response(ev, active, simplest),
            5 => self.compute_object_collision_response(ev, active, simplest),
            6 => self.compute_building_collision_response(ev, active, simplest),
            7 => self.compute_dragged_out_car_response(ev, active, simplest),
            9 => r_damage(self.into(), ev, active, simplest, extra),
            10 => self.compute_death_response(ev, active, simplest),
            11 => self.compute_dead_ped_response(ev, active, simplest),
            12 => self.compute_vehicle_potential_collision_response(ev, active, simplest),
            56 => self.compute_vehicle_potential_passive_collision_response(ev, active, simplest),
            15 => self.compute_shot_fired_response(ev, active, simplest),
            18 => self.compute_revive_response(ev, active, simplest),
            19 => self.compute_chat_partner_response(ev, active, simplest),
            20 => r_sexy_ped(self.into(), ev, active.addr() as u32, simplest.addr() as u32),
            21 => self.compute_sexy_vehicle_response(ev, active, simplest),
            25 => self.compute_ped_to_chase_response(ev, active, simplest),
            26 => self.compute_ped_to_flee_response(ev, active, simplest),
            27 | 48 => self.compute_attractor_response(ev, active, simplest),
            13 => self.compute_potential_ped_collide_response(ev, active, simplest),
            17 => self.compute_ped_entered_vehicle_response(ev, active, simplest),
            28 => self.compute_vehicle_to_steal_response(ev, active, simplest),
            8 => r_knock_off_bike(self.into(), ev, active, simplest),
            31 => {
                if sa_core::options::enabled(sa_core::options::Feature::GunAimedAtResponse) {
                    self.compute_gun_aimed_at_response(ev, active, simplest)
                }
            }
            32 => self.compute_script_command_response(ev, active, simplest),
            35 => self.compute_vehicle_died_response(ev, active, simplest),
            38 | 39 => self.compute_ped_friend_response(ev, active, simplest),
            36 | 37 => self.compute_ped_threat_response(ev, active, simplest),
            72 => self.compute_seen_cop_response(ev, active, simplest),
            63 => self.compute_ped_threat_badly_lit_response(ev, active, simplest),
            62 => self.compute_ped_sound_quiet_response(ev, active, simplest),
            53 => self.compute_low_health_response(ev, active, simplest),
            52 => self.compute_really_low_health_response(ev, active, simplest),
            50 => self.compute_low_anger_at_player_response(ev, active, simplest),
            51 => self.compute_high_anger_at_player_response(ev, active, simplest),
            58 => self.compute_on_fire_response(ev, active, simplest),
            64 => self.compute_water_cannon_response(ev, active, simplest),
            66 => self.compute_in_water_response(ev, active, simplest),
            81 => self.compute_interior_use_info_response(ev, active, simplest),
            88 => self.compute_signal_at_ped_response(ev, active, simplest),
            89 => self.compute_pass_object_response(ev, active, simplest),
            70 => self.compute_create_partner_task_response(ev, active, simplest),
            69 => self.compute_player_wanted_level_response(ev, active, simplest),
            79 => self.compute_vehicle_on_fire_response(ev, active, simplest),
            16 => self.compute_cop_car_being_stolen_response(ev, active, simplest),
            41 | 73 => self.compute_vehicle_damage_response(ev, active, simplest),
            42 => self.compute_special_response(ev, active, simplest),
            43 => self.compute_got_knocked_over_by_car_response(ev, active, simplest),
            44 => self.compute_object_collision_passive_response(ev, active, simplest),
            45 => self.compute_car_upside_down_response(ev, active, simplest),
            46 => self.compute_potential_walk_into_fire_response(ev, active, simplest),
            49 => self.compute_shot_fired_whizzed_by_response(ev, active, simplest),
            59 => self.compute_fire_nearby_response(ev, active, simplest),
            65 => self.compute_seen_panicked_ped_response(ev, active, simplest),
            67 => self.compute_area_codes_response(ev, active, simplest),
            74 => self.compute_on_escalator_response(ev, active, simplest),
            75 => self.compute_danger_response(ev, active, simplest),
            94 => self.compute_dont_join_group_response(ev, active, simplest),
            33 => {
                if self.ped().get().ped_flags().read().bits() & 1 == 0 {
                    let t = task_new_o(0x10);
                    let r = if t.is_null() { GPtr::NULL } else { in_air_and_land_ctor(t, 0, 0) };
                    self.event_response_task().write(r.into());
                }
            }
            93 => {
                let t = task_new_o(0xC);
                let r = if t.is_null() { 0 } else { stuck_in_air_ctor(t.addr() as u32) };
                self.event_response_task().bits().write(r);
            }
            _ => {}
        }
    }
}

/// `CEventHandler::SetEventResponseTask(const CEvent&)` (0x4BC600, `ret 4`): with `intel` = ped +0x47C: a physical
/// response (+0x20) goes to `AddTaskPhysResponse(t, true)`. An event response (+0x24) goes to
/// `AddTaskEventResponseTemp(t, false)` for a temporary event, else `AddTaskEventResponseTemp(null, false)` then
/// `AddTaskEventResponseNonTemp(t, false)`. A secondary attack response (+0x28) first makes the current secondary
/// slot-0 task abortable (`MakeAbortable(ped, 1, null)`, looked up twice) and then replaces it; +0x2C goes to
/// secondary slot 2 and +0x30 to slot 4. Last, for an event with an editable response, a facial task in secondary
/// slot 3 and a facial expression (i16 +0x10) other than -1: `SetRequest(expr, 10000, -1, 0)`.
#[hook(addr = 0x4BC600, conv = thiscall, name = "CEventHandler::SetEventResponseTask", expect = "53 55 56 8B F1 8B 06",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_handler_set_event_response_task(this: GPtr<u8>, ev: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    let intel = event_handler.ped().get().intelligence().read();
    let phys = GPtr::<u8>::from(event_handler.physical_response_task().read());
    if !phys.is_null() {
        intel_add_task_phys_response(intel, phys, 1);
    }
    if !GPtr::<u8>::from(event_handler.event_response_task().read()).is_null() {
        if is_temporary_event(ev) as u8 != 0 {
            intel_add_task_event_response_temp(intel, GPtr::<u8>::from(event_handler.event_response_task().read()), 0);
        } else {
            intel_add_task_event_response_temp(intel, GPtr::NULL, 0);
            intel_add_task_event_response_non_temp(intel, GPtr::<u8>::from(event_handler.event_response_task().read()), 0);
        }
    }
    if !GPtr::<u8>::from(event_handler.attack_task().read()).is_null() {
        let tm = intel.byte_add(4);
        if TaskManager::from(tm).get_task_secondary(0).is_some() {
            let t = GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0));
            v_make_abortable(t, Ped::from(GPtr::<u8>::from(event_handler.ped().read())), 1, GPtr::NULL);
        }
        TaskManager::from(tm).set_task_secondary(GPtr::<u8>::from(event_handler.attack_task().read()).into(), 0);
    }
    let t = GPtr::<u8>::from(event_handler.say_task().read());
    if !t.is_null() {
        TaskManager::from(intel.byte_add(4)).set_task_secondary(t.into(), 2);
    }
    let t = GPtr::<u8>::from(event_handler.partial_anim_task().read());
    if !t.is_null() {
        TaskManager::from(intel.byte_add(4)).set_task_secondary(t.into(), 4);
    }
    if v_has_editable_response(ev) != 0 {
        let tm = event_handler.ped().get().intelligence().read().byte_add(4);
        if TaskManager::from(tm).get_task_secondary(3).is_some() {
            let expr = rd::<i16>(ev, 0x10) as i32;
            if expr != -1 {
                let tm = event_handler.ped().get().intelligence().read().byte_add(4);
                let facial = GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(3));
                facial_set_request(GPtr::<u8>::addr(GPtr::from_addr((facial.addr() as u32) as usize)) as u32, expr as u32, 10000, 0xFFFF_FFFF, 0);
            }
        }
    }
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeVehiclePotentialPassiveCollisionResponse(CEvent*, CTask*, CTask* simplest)` (0x4B96D0,
    /// `ret 0xC`): nothing without the event's vehicle (+0x14), for a ped with flag 0x100 at +0x46C, or unless the
    /// simplest task is a go-to task. Move state = event +0x18; nothing when it is 1 (still); 6 (sprint) when the ped
    /// has a group. Then +0x24 = `new CTaskComplexWalkRoundCar(moveState, simplest +0xC (target), vehicle, door, false)`
    /// (null when the pool is full). The original stores `IsPedGoingForCarDoor`'s AL into the low byte of its first
    /// argument slot and passes that whole dword as the `bool`; the pool slot pointer goes to its second argument slot.
    #[hook(addr = 0x4B96D0, conv = thiscall, name = "CEventHandler::ComputeVehiclePotentialPassiveCollisionResponse", expect = "6A FF 68 9B A9 83 00",
           route = "L2", hazards = "heap-writes,stack-residue", recs = "grove-walk",
           note = "writes into its own argument slots 1 (AL of IsPedGoingForCarDoor) and 2 (the new task)")]
    pub fn compute_vehicle_potential_passive_collision_response(self, ev: GPtr<u8>, _active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_potential_walk_into_vehicle = EventPotentialWalkIntoVehicle::from(ev);
        let veh = GPtr::<u8>::from(event_potential_walk_into_vehicle.vehicle().read());
        if veh.is_null() || self.ped().get().ped_flags().read().bits() & 0x100 != 0 {
            return;
        }
        if simplest.is_null() || task_is_go_to_task(simplest) == 0 {
            return;
        }
        let target = simplest.byte_add(0xC);
        let mut ms = event_potential_walk_into_vehicle.move_state().read();
        if ms == 1 {
            return;
        }
        if GPtr::<u8>::addr(GPtr::from_addr(get_peds_group(GPtr::<u8>::addr(GPtr::<u8>::from(self.ped().read())) as u32) as usize)) as u32 != 0 {
            ms = 6;
        }
        let door = intel_is_ped_going_for_car_door(self.ped().get().intelligence().read());
        let flag = (ev.addr() as u32 & !0xFF) | door as u32;
        let t = task_new_o(0x58);
        let r = if t.is_null() { GPtr::NULL } else { walk_round_car_ctor(t, ms, target, veh, flag, 0) };
        self.event_response_task().write(r.into());
    }

    /// `CEventHandler::ComputeScriptCommandResponse(CEvent*, CTask*, CTask*)` (0x4BA7C0, `ret 0xC`): the event's primary
    /// slot (+0xC) selects task manager slot 3 (value 3; current task at intel +0x10) or 4 (intel +0x14). When that slot
    /// is empty or its task agrees to `MakeAbortable(ped, 1, event)`: the cloned script task (event vtable +0x40) is set
    /// there after `ClearTaskEventResponse` (`SetTask(t, slot, true)`) and associated with the event's scripted-task
    /// record, if any. Otherwise the task gets `MakeAbortable(ped, 0, event)`, the event is re-added to the ped's event
    /// group (`Add(event, false)`) and the record, if any, is associated with the added copy.
    #[hook(addr = 0x4BA7C0, conv = thiscall, name = "CEventHandler::ComputeScriptCommandResponse", expect = "53 56 8B 74 24 0C",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn compute_script_command_response(self, ev: GPtr<u8>, _a: GPtr<u8>, _b: GPtr<u8>) {
        let event_script_command = EventScriptCommand::from(ev);
        let ped = self.ped().get();
        let intel = PedIntelligence::from(ped.intelligence().read());
        let slot = if event_script_command.primary_task_index().read() == 3 { 3 } else { 4 };
        let cur = rd::<GPtr<u8>>(intel.ptr(), if slot == 3 { 0x10 } else { 0x14 });
        if !cur.is_null() && v_make_abortable(cur, ped, 1, ev) == 0 {
            v_make_abortable(cur, self.ped().get(), 0, ev);
            let intel = PedIntelligence::from(self.ped().get().intelligence().read());
            let added = GPtr::<u8>::from(EventGroup::from(intel.ptr().byte_add(0x68)).add(ev.into(), 0));
            let rec = record_associated_with_event(ev.addr() as u32);
            if !rec.is_null() {
                record_associate_with_event(rec.addr() as u32, added.addr() as u32);
            }
            return;
        }
        let task = v_clone_script_task(ev);
        tm_clear_task_event_response(self.ped().get().intelligence().read().byte_add(4));
        TaskManager::from(self.ped().get().intelligence().read().byte_add(4)).set_task(task.into(), (slot as u32) as i32, 1);
        let rec = record_associated_with_event(ev.addr() as u32);
        if !rec.is_null() {
            record_associate_with_task(rec, task.addr() as u32);
        }
    }
}

/// `CInformGroupEventQueue::Add(CEntity*, CPedGroup*, CEventEditableResponse*)` (0x4B7CD0, cdecl, AL): over the 8
/// entries (0xA9B018, 0x10 each: entity, group, event, time): an entry for the same entity whose event has the same
/// type rejects the add (false; an entry for the same entity with another type is skipped without being considered
/// free); the first entry with a null event and another entity is the free slot. No free slot: false. For event
/// types 0x24/0x25 the event computes its group response type, and the delay is 5000 ms when the entity is not a
/// member of the player's group, not a mission ped (+0x484 != 2), the event's source ped (+0x14) has flag 0x100 at
/// +0x46C and the event's response (u16 +0xE) is not 200; else 0. The slot gets the entity (with a reference
/// registered when non-null), the event, the group and `now + delay`. True.
#[hook(addr = 0x4B7CD0, conv = cdecl, name = "CInformGroupEventQueue::Add", expect = "51 53 55 56 57 8B 7C 24",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn inform_group_event_queue_add(ent: GPtr<u8>, group: GPtr<u8>, ev: GPtr<u8>) -> u8 {
    let ped = Ped::from(ent);
    let event_editable_response = EventEditableResponse::from(ev);
    let mut free = -1i32;
    for i in 0..8i32 {
        let e = g::<u8>(0xA9B018 + 0x10 * i as usize);
        if rd::<GPtr<u8>>(e, 0) == ent {
            let ty = v_get_event_type(rd::<GPtr<u8>>(e, 8));
            if v_get_event_type(ev) == ty {
                return 0;
            }
        } else if free == -1 && rd::<u32>(e, 8) == 0 {
            free = i;
        }
    }
    if free == -1 {
        return 0;
    }
    let mut delay = 0u32;
    if v_get_event_type(ev) == 0x24 || v_get_event_type(ev) == 0x25 {
        editable_compute_response_task_type_group(ev.into(), group);
        let gid = rd::<i32>(rd::<GPtr<u8>>(find_player_ped(-1), 0x480), 0x38);
        let m = g::<u8>((0xC09928 + gid * 0x2D4) as u32 as usize);
        delay = if ((membership_is_member(PedGroupMembership::from(m), Ped::from(ent)) as u8) as u32) as u8 == 0
            && ped.created_by().read() != 2
            && rd::<u32>(rd::<GPtr<u8>>(ev, 0x14), 0x46C) & 0x100 != 0
            && event_editable_response.task_id().read() != 0xC8
        {
            5000
        } else {
            0
        };
    }
    let s = g::<u8>(0xA9B018 + 0x10 * free as usize);
    wr::<GPtr<u8>>(s, 0, ent);
    if !ent.is_null() {
        entity_register_reference(ent.into(), s);
    }
    wr::<GPtr<u8>>(s, 8, ev);
    wr::<GPtr<u8>>(s, 4, group);
    wr::<u32>(s, 0xC, g::<u32>(TIME_MS).read().wrapping_add(delay));
    1
}

/// `CConversations::StartSettingUpConversation(CPed*)` (0x43A840, a `.HOODLUM` stub; body 0x1565550, cdecl):
/// `m_pSettingUpConversationPed` (0x9691CC) = ped with a reference registered (no null test),
/// `m_SettingUpConversationNumNodes` (0x9691C8) = 0, `m_bSettingUpConversation` (0x9691D0) = 1.
#[hook(addr = 0x43A840, conv = cdecl, name = "CConversations::StartSettingUpConversation", expect = "E9 0B AD 12 01",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn conversations_start_setting_up_conversation(ped: Ped) {
    SETUP_PED.set(ped.into());
    entity_register_reference(ped.into(), SETUP_PED.ptr().cast::<u8>());
    NUM_TEMP_NODES.ptr().cast::<u32>().write(0);
    SETTING_UP_CONVERSATION.set(1);
}

/// `CConversations::EnableConversation(CPed*, bool)` (0x43AA40, cdecl): the first of the 14 conversations (0x9691D8,
/// 0x1C each) whose ped (+8) is the argument gets enabled byte +0x18 = the flag. Original bug kept: with no match
/// the byte is written to address 0x18.
#[hook(addr = 0x43AA40, conv = cdecl, name = "CConversations::EnableConversation", expect = "8B 54 24 04 33 C9",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn conversations_enable_conversation(ped: Ped, enable: u8) {
    for i in 0..14usize {
        let c = g::<u8>(0x9691D8 + 0x1C * i);
        if rd::<GPtr<u8>>(c, 8) == ped.ptr() {
            wr::<u8>(c, 0x18, enable);
            return;
        }
    }
    wr::<u8>(GPtr::NULL, 0x18, enable);
}

/// `CPedGeometryAnalyser::ComputeEntityBoundingBoxCorners(float z, CEntity&, CVector*)` (0x5F3650, cdecl): a tail
/// jump to the uncached version.
#[hook(addr = 0x5F3650, conv = cdecl, name = "CPedGeometryAnalyser::ComputeEntityBoundingBoxCorners", expect = "E9 4B E9 FF FF 90 90 90",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn compute_entity_bounding_box_corners(z: u32, e: GPtr<u8>, corners: GPtr<u8>) {
    bbox_corners_uncached(f32::from_bits(z), e, corners);
}

/// `CAnimBlendAssociation::~CAnimBlendAssociation` (0x4CECF0): vtable 0x85C6D0; frees the aligned node array (+0x10)
/// when set; unlinks the association from its list (`prev` +8 / `next` +4: `*prev = next`, `next->prev = prev`) and
/// clears both links; when flag 0x4000 of u16 +0x2E is set, releases the anim block of the hierarchy (+0x14, block
/// index +0xC).
#[hook(addr = 0x4CECF0, conv = thiscall, name = "CAnimBlendAssociation", expect = "56 8B F1 8B 46 10 85 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn anim_blend_association_dtor(this: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    let nodes = GPtr::<u8>::from(event_handler.history().stored_event_active().read());
    event_handler.ped().bits().write(0x85C6D0);
    if !nodes.is_null() {
        free_align(nodes);
    }
    let prev = GPtr::<u8>::from(event_handler.history().current_non_temp_event().read());
    if !prev.is_null() {
        Event::from(prev).vtable().write(event_handler.history().aborted_task().bits().read());
    }
    let next = GPtr::<u8>::from(event_handler.history().aborted_task().read());
    if !next.is_null() {
        Task::from(next).parent().bits().write(event_handler.history().current_non_temp_event().bits().read());
    }
    event_handler.history().aborted_task().clear();
    event_handler.history().current_non_temp_event().clear();
    if (rd::<u16>(this, 0x2E) >> 14) & 1 != 0 {
        remove_anim_block_ref(rd::<u32>(rd::<GPtr<u8>>(this, 0x14), 0xC));
    }
}

/// `CAnimBlendAssociation` scalar deleting destructor (0x4CEFA0, `ret 4`): destructor, then CRT `free` when bit 0
/// of the flags is set; returns `this`.
#[hook(addr = 0x4CEFA0, conv = thiscall, name = "CAnimBlendAssociation", expect = "56 8B F1 E8 48 FD FF FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn anim_blend_association_deleting_dtor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    anim_assoc_dtor(this);
    if flags & 1 != 0 {
        crt_free(this);
    }
    this
}

/// 0x48DF30 (, a `.HOODLUM` stub; body 0x1562470): the `CTaskSimpleScratchHead` constructor:
/// `CTaskSimpleRunAnim(group 0, anim 0x87, 4.0, type 0x1A5, "ScratchHead" (0x85A128), false)`, vtable 0x85A100.
#[hook(addr = 0x48DF30, conv = thiscall, name = "thunk_FUN_01562470", expect = "E9 3B 45 0D 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn task_simple_scratch_head_ctor(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    run_anim_ctor2(this, 0, 0x87, 0x4080_0000, 0x1A5, 0x85A128, 0);
    event_handler.ped().bits().write(0x85A100);
    this
}

/// 0x48E930: the `CTaskSimpleScratchHead` destructor, a tail jump to `~CTaskSimpleAnim`.
#[hook(addr = 0x48E930, conv = thiscall, name = "thunk_FUN_0061a6f0", expect = "E9 BB BD 18 00 90 90 90",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn task_simple_scratch_head_dtor(this: GPtr<u8>) {
    simple_anim_dtor(this);
}

/// `FUN_004c75e0` (0x4C75E0): the `CVehicleModelInfo` constructor: `CBaseModelInfo`, then +0x5C = 0, bytes +0x2D0
/// and +0x4E = 0, vtable 0x85C5C8, +0x304 = -1, the nine (unaligned) dwords +0x2D6..+0x2F6 = -1, +0x2FA and
/// +0x2FE = -1. Returns `this`.
#[hook(addr = 0x4C75E0, conv = thiscall, name = "FUN_004c75e0", expect = "56 57 8B F1 E8 77 D4 FF FF",
       route = "split", hazards = "heap-writes", recs = "grove-walk",
       note = "boot-time element constructor run by the CRT initialiser of the vehicle model-info store")]
pub fn vehicle_model_info_ctor(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    base_model_info_ctor(this);
    wr::<u32>(this, 0x5C, 0);
    wr::<u8>(this, 0x2D0, 0);
    wr::<u8>(this, 0x4E, 0);
    event_handler.ped().bits().write(0x85C5C8);
    wr::<u32>(this, 0x304, 0xFFFF_FFFF);
    for k in 0..9isize {
        wr::<u32>(this, 0x2D6 + 4 * k, 0xFFFF_FFFF);
    }
    wr::<u32>(this, 0x2FA, 0xFFFF_FFFF);
    wr::<u32>(this, 0x2FE, 0xFFFF_FFFF);
    this
}

/// `FUN_004c94c0` (0x4C94C0): `CPool<CVehicleStructure>::New` (0x314-byte slots), the same probe as
/// `CTaskPool::New`: advance the cursor (+0xC) to the next free slot (flag bit 0x80), wrapping once to 0 (a second
/// wrap returns null); the slot's flag byte is then marked used and its 7-bit ID incremented. Returns the slot.
#[hook(addr = 0x4C94C0, conv = thiscall, name = "FUN_004c94c0", expect = "8B 51 08 56 32 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn vehicle_structure_pool_new(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    let size = rd::<i32>(this, 8);
    let mut wrapped = false;
    loop {
        let i = rd::<i32>(this, 0xC).wrapping_add(1);
        wr::<i32>(this, 0xC, i);
        if i == size {
            wr::<i32>(this, 0xC, 0);
            if wrapped {
                return GPtr::NULL;
            }
            wrapped = true;
        }
        let flags = GPtr::<u8>::from(event_handler.history().aborted_task().read());
        let i = rd::<i32>(this, 0xC) as isize;
        if rd::<u8>(flags, i) & 0x80 != 0 {
            break;
        }
    }
    let i = rd::<i32>(this, 0xC) as isize;
    let flags = GPtr::<u8>::from(event_handler.history().aborted_task().read());
    wr::<u8>(flags, i, rd::<u8>(flags, i) & 0x7F);
    let i = rd::<i32>(this, 0xC) as isize;
    let flags = GPtr::<u8>::from(event_handler.history().aborted_task().read());
    let b = rd::<u8>(flags, i);
    wr::<u8>(flags, i, (b & 0x80) | (b.wrapping_add(1) & 0x7F));
    let i = rd::<i32>(this, 0xC);
    GPtr::<u8>::from(event_handler.ped().read()).byte_add(i.wrapping_mul(0x314) as isize)
}

/// `FUN_004c7410` (0x4C7410): the `CVehicleStructure` destructor: for each of the i8 count (+0x30C, re-read every
/// pass) extra atomics (+0x2F4): `RpAtomicDestroy(atomic)` then `RwFrameDestroy` of its frame (read first); then the
/// 0x12 sub-objects at +0xB4 (0x20 each) through the CRT vector destructor with the empty 0x4C7400.
#[hook(addr = 0x4C7410, conv = thiscall, name = "FUN_004c7410", expect = "55 8B E9 8A 85 0C 03 00 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn vehicle_structure_dtor(this: GPtr<u8>) {
    let mut i = 0isize;
    while (i as i32) < rd::<i8>(this, 0x30C) as i32 {
        let a = rd::<GPtr<u8>>(this, 0x2F4 + 4 * i);
        let f = rd::<GPtr<u8>>(a, 4);
        rp_atomic_destroy(a);
        rw_frame_destroy(f);
        i += 1;
    }
    eh_vector_dtor(this.byte_add(0xB4), 0x20, 0x12, 0x4C7400);
}

/// The CRT-initialiser store constructors (`CStore<T, N>::CStore`): the CRT vector constructor over the N elements at
/// +4, then the count (+0) = 0. Returns `this`.
fn store_ctor(this: GPtr<u8>, size: u32, n: u32, ctor: u32, dtor: u32) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    eh_vector_ctor(this.byte_add(4), size, n, ctor, dtor);
    event_handler.ped().clear();
    this
}

/// `FUN_004c5cb0` (0x4C5CB0): `CStore<CAtomicModelInfo, 14000>` (0x20 each; ctor 0x4C5540, dtor 0x4C5590).
#[hook(addr = 0x4C5CB0, conv = thiscall, name = "FUN_004c5cb0", expect = "56 68 90 55 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_atomic_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x20, 0x36B0, 0x4C5540, 0x4C5590)
}

/// `FUN_004c5d10` (0x4C5D10): `CStore<CDamageAtomicModelInfo, 70>` (0x24 each; ctor 0x4C55A0, dtor 0x4C55D0).
#[hook(addr = 0x4C5D10, conv = thiscall, name = "FUN_004c5d10", expect = "56 68 D0 55 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_damage_atomic_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x24, 0x46, 0x4C55A0, 0x4C55D0)
}

/// `FUN_004c5d70` (0x4C5D70): `CStore<CLodAtomicModelInfo, 1>` (0x24; ctor 0x4C55E0, dtor 0x4C5620).
#[hook(addr = 0x4C5D70, conv = thiscall, name = "FUN_004c5d70", expect = "56 68 20 56 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_lod_atomic_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x24, 1, 0x4C55E0, 0x4C5620)
}

/// `FUN_004c5dd0` (0x4C5DD0): `CStore<CTimeModelInfo, 169>` (0x24 each; ctor 0x4C5640, dtor 0x4C5680).
#[hook(addr = 0x4C5DD0, conv = thiscall, name = "FUN_004c5dd0", expect = "56 68 80 56 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_time_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x24, 0xA9, 0x4C5640, 0x4C5680)
}

/// `FUN_004c5e30` (0x4C5E30): `CStore<CLodTimeModelInfo, 1>` (0x28; ctor 0x4C5690, dtor 0x4C56E0).
#[hook(addr = 0x4C5E30, conv = thiscall, name = "FUN_004c5e30", expect = "56 68 E0 56 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_lod_time_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x28, 1, 0x4C5690, 0x4C56E0)
}

/// `FUN_004c5e90` (0x4C5E90): `CStore<CWeaponModelInfo, 51>` (0x28 each; ctor 0x4C5760, dtor 0x4C5790).
#[hook(addr = 0x4C5E90, conv = thiscall, name = "FUN_004c5e90", expect = "56 68 90 57 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_weapon_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x28, 0x33, 0x4C5760, 0x4C5790)
}

/// `FUN_004c5ef0` (0x4C5EF0): `CStore<CClumpModelInfo, 92>` (0x24 each; ctor 0x4C56F0, dtor 0x4C5750).
#[hook(addr = 0x4C5EF0, conv = thiscall, name = "FUN_004c5ef0", expect = "56 68 50 57 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_clump_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x24, 0x5C, 0x4C56F0, 0x4C5750)
}

/// `FUN_004c5f50` (0x4C5F50): `CStore<CVehicleModelInfo, 212>` (0x308 each; ctor 0x4C75E0, dtor 0x4C5920).
#[hook(addr = 0x4C5F50, conv = thiscall, name = "FUN_004c5f50", expect = "56 68 20 59 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_vehicle_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x308, 0xD4, 0x4C75E0, 0x4C5920)
}

/// `FUN_004c67d0` (0x4C67D0): `CStore<CPedModelInfo, 278>` (0x44 each; ctor 0x4C57A0, dtor 0x4C62F0).
#[hook(addr = 0x4C67D0, conv = thiscall, name = "FUN_004c67d0", expect = "56 68 F0 62 4C 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn store_ped_ctor(this: GPtr<u8>) -> GPtr<u8> {
    store_ctor(this, 0x44, 0x116, 0x4C57A0, 0x4C62F0)
}

/// `FUN_0066d440` (0x66D440): the constructor run by `__init_g_c18db8`: +0 = 0, the CRT vector constructor over 8
/// elements of 0x28 at +4 (ctor 0x46AE30, dtor 0x46A380), then the bytes +4, +0x1C, +0x2C, +0x44, +0x54, +0x6C,
/// +0x7C, +0x94, +0xA4, +0xBC, +0xCC, +0xE4, +0xF4, +0x10C, +0x11C and +0x134 = 0. Returns `this`.
#[hook(addr = 0x66D440, conv = thiscall, name = "FUN_0066d440", expect = "53 56 57 68 80 A3 46 00",
       route = "split", hazards = "none", recs = "grove-walk", note = "one-time CRT initialiser")]
pub fn init_c18db8_ctor(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    event_handler.ped().clear();
    eh_vector_ctor(this.byte_add(4), 0x28, 8, 0x46AE30, 0x46A380);
    for off in [4isize, 0x1C, 0x2C, 0x44, 0x54, 0x6C, 0x7C, 0x94, 0xA4, 0xBC, 0xCC, 0xE4, 0xF4, 0x10C, 0x11C, 0x134] {
        wr::<u8>(this, off, 0);
    }
    this
}

/// `FUN_00607d80` (0x607D80, `ret 0xC`): the pedestrian-acquaintance scanner (`CEventScanner` +0xAC) over the ped's
/// nearby peds (`CPedIntelligence` +0x130, 16 entries). Its `CTaskTimer` (+0 start, +4 interval, +8 started, +9
/// reset): not started -> started now with interval [0x8D2358]; a pending reset restarts it now. Unless `now >=
/// start + interval` (unsigned): nothing. Then restart (start = now, interval = [0x8D2358]) and, when
/// `FUN_00603a30(ped)` allows, scan with `FUN_00607a90(ped, -1, entities, count, &0, &-1)`. The two out
/// parameters are the original's scratch slot (0) and its own first argument slot (overwritten with -1).
#[hook(addr = 0x607D80, conv = thiscall, name = "FUN_00607d80", expect = "51 56 8B F1 8A 46 08",
       route = "L2", hazards = "heap-writes,stack-residue", recs = "grove-walk",
       note = "overwrites its own first argument slot with -1 and passes its address on")]
pub fn acq_scanner_scan(this: GPtr<u8>, ped: Ped, ents: GPtr<u8>, n: i32) {
    let event_handler = EventHandler::from(this);
    if rd::<u8>(this, 8) == 0 {
        event_handler.history().aborted_task().bits().write(g::<u32>(0x8D2358).read());
        event_handler.ped().bits().write(g::<u32>(TIME_MS).read());
        wr::<u8>(this, 8, 1);
    }
    if rd::<u8>(this, 9) != 0 {
        event_handler.ped().bits().write(g::<u32>(TIME_MS).read());
        wr::<u8>(this, 9, 0);
    }
    let end = event_handler.history().aborted_task().bits().read().wrapping_add(event_handler.ped().bits().read());
    let now = g::<u32>(TIME_MS).read();
    if now < end {
        return;
    }
    event_handler.ped().bits().write(now);
    event_handler.history().aborted_task().bits().write(g::<u32>(0x8D2358).read());
    wr::<u8>(this, 8, 1);
    if acq_scanner_can_scan_o(this, ped) != 0 {
        let mut outs = [0u32, 0xFFFF_FFFF];
        let o = local(&mut outs);
        acq_scanner_scan_entities(this, ped, -1, ents, n, o, o.byte_add(4));
    }
}

/// `FUN_00603a30` (0x603A30, `ret 4`, AL): may the acquaintance scanner (flags +0xC script peds, +0xD in vehicle, +0xE
/// scripted task) scan `ped`. A dead ped: false (`IsAlive`'s EAX). A non-mission ped (+0x484 != 2) or flag +0xC:
/// allowed = true; else allowed = (ped flag 0x100 at +0x46C and +0xD), forced true by a scripted-task status
/// (`CPedScriptedTaskRecord::GetStatus` != 0) with +0xE; not allowed: false. An allowed ped whose current event
/// (history at intel +0x38) is type 0x24 is refused when intel +0xC4 is 0, when the event has no response of type
/// 0x6A4, or when no respected friend is in inform range.
#[hook(addr = 0x603A30, conv = thiscall, name = "FUN_00603a30", expect = "56 8B 74 24 08 57 8B F9",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn acq_scanner_can_scan(this: GPtr<u8>, ped: Ped) -> u8 {
    let alive = ped_is_alive(ped.into()) as u8;
    if alive == 0 {
        return alive;
    }
    let allowed = if ped.created_by().read() != 2 || rd::<u8>(this, 0xC) != 0 {
        1u8
    } else {
        let mut b = (ped.ped_flags().read().bits() & 0x100 != 0 && rd::<u8>(this, 0xD) != 0) as u8;
        if scripted_task_get_status(ped.into()) != 0 && rd::<u8>(this, 0xE) != 0 {
            b = 1;
        }
        if b == 0 {
            return 0;
        }
        b
    };
    let ev = history_get_current_event(ped.intelligence().read().byte_add(0x38));
    if ev.is_null() || v_get_event_type(ev) != 0x24 {
        return allowed;
    }
    let intel = PedIntelligence::from(ped.intelligence().read());
    if intel.dm_num_peds_to_scan().read() == 0 || editable_compute_response_task_of_type(ev, ped.into(), 0x6A4) == 0 {
        return 0;
    }
    if PedIntelligence::from(ped.intelligence().read()).find_respected_friend_in_inform_range() != 0 {
        return allowed;
    }
    0
}

/// `FUN_006042b0` (0x6042B0, `ret 0xC`, AL): on the decision-maker store (`CDecisionMakerTypes`), does `ped`'s
/// decision maker (intel +0xB4) give any of the `count` event types in `events` a response: per event, the
/// decision index is `this[0xC034 + 4*event]`; the 0x3C-byte decision is the group default (+0xD4EC) for -2, the
/// mission-ped (+0x484 == 2, +0xCB50) or random-ped (+0xC1B4) default for -1, else `this + 4 + 0x3C*(0x29*dm +
/// index)`; it responds when one of its six task types is not 200. Stops at the first event that responds.
#[hook(addr = 0x6042B0, conv = thiscall, name = "FUN_006042b0", expect = "8B 44 24 04 55 56 8B F1",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn decision_maker_types_has_response(this: GPtr<u8>, ped: Ped, events: GPtr<u8>, count: i32) -> u8 {
    let dm = PedIntelligence::from(ped.intelligence().read()).decision_maker_type().read();
    let mut found = 0u8;
    let mut k = 0i32;
    while k < count && found == 0 {
        let ev = rd::<i32>(events, 4 * k as isize);
        let idx = rd::<i32>(this, 0xC034 + 4 * ev as isize);
        k += 1;
        let base = match dm {
            -2 => 0xD4EC + idx * 0x3C,
            -1 if ped.created_by().read() == 2 => 0xCB50 + idx * 0x3C,
            -1 => 0xC1B4 + idx * 0x3C,
            _ => 4 + (dm * 0x29 + idx) * 0x3C,
        };
        let d = this.byte_add(base as isize);
        found = (0..6isize).any(|j| rd::<i32>(d, 4 * j) != 0xC8) as u8;
    }
    found
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_EVENT_HANDLER_COMPUTE_EVENT_RESPONSE_TASK_0,
    HOOK_EVENT_HANDLER_SET_EVENT_RESPONSE_TASK,
    HOOK_EVENT_HANDLER_COMPUTE_VEHICLE_POTENTIAL_PASSIVE_COLLISION_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_SCRIPT_COMMAND_RESPONSE,
    HOOK_INFORM_GROUP_EVENT_QUEUE_ADD,
    HOOK_CONVERSATIONS_START_SETTING_UP_CONVERSATION,
    HOOK_CONVERSATIONS_ENABLE_CONVERSATION,
    HOOK_COMPUTE_ENTITY_BOUNDING_BOX_CORNERS,
    HOOK_ANIM_BLEND_ASSOCIATION_DTOR,
    HOOK_ANIM_BLEND_ASSOCIATION_DELETING_DTOR,
    HOOK_TASK_SIMPLE_SCRATCH_HEAD_CTOR,
    HOOK_TASK_SIMPLE_SCRATCH_HEAD_DTOR,
    HOOK_VEHICLE_MODEL_INFO_CTOR,
    HOOK_VEHICLE_STRUCTURE_POOL_NEW,
    HOOK_VEHICLE_STRUCTURE_DTOR,
    HOOK_STORE_ATOMIC_CTOR,
    HOOK_STORE_DAMAGE_ATOMIC_CTOR,
    HOOK_STORE_LOD_ATOMIC_CTOR,
    HOOK_STORE_TIME_CTOR,
    HOOK_STORE_LOD_TIME_CTOR,
    HOOK_STORE_WEAPON_CTOR,
    HOOK_STORE_CLUMP_CTOR,
    HOOK_STORE_VEHICLE_CTOR,
    HOOK_STORE_PED_CTOR,
    HOOK_INIT_C18DB8_CTOR,
    HOOK_ACQ_SCANNER_SCAN,
    HOOK_ACQ_SCANNER_CAN_SCAN,
    HOOK_DECISION_MAKER_TYPES_HAS_RESPONSE,
];
