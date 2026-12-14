//! `CPedIntelligence` bodies not ported by PORT-AI-1/2 (PORT-AI-5): constructor, destructor, `operator new`, the
//! per-frame `Process`/`ProcessFirst`/`ProcessAfterProcCol`/`ProcessAfterPreRender`, `ClearTasks`,
//! `FlushImmediately`, `FlushIntelligence`, `ProcessStaticCounter`, `LookAtInterestingEntities`, the seeing-range
//! tests, and `CPlayerRelationshipRecorder::RecordRelationshipWithPlayer`. Ported from the 1.0 US bytes (the exe
//! wins over gta-reversed). Every call to another catalogued function goes through `orig!` at the original
//! address.
//!
//! `CPedIntelligence` (0x294 bytes): +0 the ped, +4 `CTaskManager` (primary tasks +4..+0x14), +0x34
//! `CEventHandler`, +0x68 `CEventGroup`, +0xBC hearing range, +0xC0 seeing range, +0xD4 / +0x124 the vehicle and
//! ped `CEntityScanner`s, +0x18C `CEventScanner`, +0x1A8 its attractor scanner, +0x260 / +0x264 the collision event
//! scanner and the stuck checker, +0x274 / +0x278 static counters, +0x27C the last static position,
//! +0x288..+0x290 the three interesting-entity slots.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::x87::Cmp;

use crate::common::*;
use sa_core::views::Vector;
use sa_core::views::Entity;
use sa_core::rdata::ZERO;
use sa_core::rdata::ZERO_DOUBLE;
use sa_core::rdata::ONE_SIXTEENTH_AT_86C940;
use sa_core::mvpb_app::LOAD_MONITOR;
use sa_core::pools::PED_INTELLIGENCE_POOL;

sa_core::globals! {
    list GLOBALS;
    /// `LIGHT_AI_LEVEL_MAX`
    pub(crate) static LIGHT_AI_LEVEL_MAX @ 0x8D2380: f32 = 0.3;
    /// `flt_8D2384`
    pub(crate) static FLT_8_D2384 @ 0x8D2384: f32 = 30.0;
    /// `flt_8D2388`
    pub(crate) static FLT_8_D2388 @ 0x8D2388: f32 = 50.0;
}

use crate::bindings::attractor_scanner_clear;
use crate::bindings::eh_handle_events;
use crate::bindings::entity_scanner_clear;
use crate::bindings::entity_scanner_scan;
use sa_world::bindings::ped_set_move_state;
use crate::bindings::task_is_go_to_task;
use crate::bindings::use_gun_clear_anim;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_get_is_on_screen;
use sa_world::bindings::entity_update_rw_frame;
use sa_core::bindings::general_random_int_in_range as random_in_range;
use sa_core::bindings::intel_get_task_use_gun;
use sa_core::bindings::load_monitor_end;
use sa_core::bindings::load_monitor_start;
use sa_core::bindings::matrix_update_rw_matrix;
use sa_core::bindings::ped_is_alive;
use sa_core::bindings::rw_matrix_update;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::eg_flush;
use sa_world::bindings::event_script_command_ctor as script_command_ctor;
use sa_world::bindings::event_script_command_dtor as script_command_dtor;
use sa_world::bindings::fx_system_set_matrix;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::intel_is_friendly_with;
use crate::bindings::ped_groups_get_peds_group;
use sa_world::bindings::ped_scripted_task_record_process as scripted_task_record_process;
use sa_world::bindings::physical_get_lighting_total;
use sa_world::bindings::player_on_foot_ctor;
use sa_world::bindings::simple_car_drive_ctor as car_drive_ctor;
use sa_world::bindings::simple_transform_update_rw_matrix;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::wander_get_wander_task_by_ped_type as wander_task_by_ped_type;
use crate::bindings::car_drive_timed_ctor;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump;
use sa_core::bindings::intel_pool_new;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as hanim_get_matrix_array;
use sa_core::bindings::rp_hanim_id_get_index as hanim_id_get_index;
use sa_core::bindings::rw_v3d_transform_point;
use sa_world::bindings::duck_ctor;
use sa_world::bindings::group_intel_get_task_script_command as pgi_get_task_script_command;
use sa_world::bindings::find_objects_in_range as world_find_objects_in_range;
use sa_world::bindings::ik_look_at;
orig! {
    /// `CTaskManager::CTaskManager(CPed*)` (0x6816A0, `ret 4`)
    fn tm_ctor(tm: GPtr<u8>, ped: Ped) = thiscall 0x6816A0 => unported;
    /// `CEventGroup::CEventGroup(CPed*)` (0x4AB340, `ret 4`)
    fn eg_ctor(eg: GPtr<u8>, ped: Ped) = thiscall 0x4AB340 => unported;
    /// `CEventGroup::~CEventGroup` (0x4AB980)
    fn eg_dtor(eg: GPtr<u8>) = thiscall 0x4AB980 => unported;
    /// `CCollisionEventScanner::ScanForCollisionEvents(CPed*, CEventGroup*)` (0x604500, `ret 8`)
    fn collision_scanner_scan(s: GPtr<u8>, ped: Ped, eg: GPtr<u8>) = thiscall 0x604500 => unported;
    /// `GetPlayerRelationshipRecorder()` (0x61A2E0, cdecl)
    fn get_player_relationship_recorder() -> GPtr<u8> = cdecl 0x61A2E0 => unported;
    /// `CTaskCategories::IsKillPedTask(const CTask*, bool*, bool*)` (0x6985E0, cdecl)
    fn task_is_kill_ped_task(t: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x6985E0 => unported;
    /// `CTaskCategories::IsFollowPedTask(const CTask*, bool*, bool*)` (0x698610, cdecl)
    fn task_is_follow_ped_task(t: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x698610 => unported;
    /// `CBike::FixHandsToBars(CPed*)` (0x6B7F90, `ret 4`)
    fn bike_fix_hands_to_bars(b: GPtr<u8>, p: GPtr<u8>) = thiscall 0x6B7F90 => unported;
    /// `CTask::Clone` (vtable +4)
    fn v_clone(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x4 => unported;
    /// `CTask::IsSimple` (vtable +0xC)
    fn v_is_simple(t: GPtr<u8>) -> u8 = thiscall vslot 0xC => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskSimple::ProcessPed(CPed*)` (vtable +0x1C)
    fn v_process_ped(t: GPtr<u8>, ped: Ped) -> u8 = thiscall vslot 0x1C => unported;
    /// `CTaskSimple::SetPedPosition(CPed*)` (vtable +0x20)
    fn v_set_ped_position(t: GPtr<u8>, ped: Ped) -> u8 = thiscall vslot 0x20 => unported;
    /// scalar deleting destructor (vtable +0)
    fn v_delete(t: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CScriptedBrainTaskStore::GetTask(const CPed*)` (0x6357C0, cdecl)
    fn brain_task_store_get_task(p: GPtr<u8>) -> u32 = cdecl 0x6357C0 => unported;
    impl TaskManager {
        /// `CTaskManager::GetLastTaskOf` (at index; 0x681A00, `ret 4`)
        pub fn get_last_task_of_at_index(self, i: i32) -> GPtr<u8> = thiscall 0x681A00 => unported;
    }
    impl EventScanner {
        /// `CEventScanner::CEventScanner` (0x605300)
        pub fn constructor(self) = thiscall 0x605300 => unported;
    }
    impl VehicleScanner {
        /// `CVehicleScanner::ScanForVehiclesInRange(const CPed&)` (0x5FFE60, `ret 4`)
        pub fn scan_for_vehicles_in_range(self, ped: Ped) = thiscall 0x5FFE60 => unported;
    }
    impl PedStuckChecker {
        /// `CPedStuckChecker::TestPedStuck(CPed*, CEventGroup*)` (0x602C00, `ret 8`)
        pub fn test_ped_stuck(self, ped: Ped, eg: GPtr<u8>) -> u8 = thiscall 0x602C00 => unported;
    }
    impl PlayerRelationshipRecorder {
        /// `CPlayerRelationshipRecorder::ClearRelationshipWithPlayer(const CPed*)` (0x61A150, `ret 4`)
        pub fn clear_relationship_with_player(self, ped: Ped) = thiscall 0x61A150 => unported;
    }
    impl PedIntelligence {
        /// `CPedIntelligence::IsInterestingEntity(CEntity*)` (0x6020A0, `ret 4`)
        pub fn is_interesting_entity(self, e: GPtr<u8>) -> u8 = thiscall 0x6020A0 => unported;
    }
    impl PedGroupIntelligence {
        /// `CPedGroupIntelligence::ComputeDefaultTasks(CPed*)` (0x5F88D0, `ret 4`)
        pub fn compute_default_tasks(self, p: GPtr<u8>) = thiscall 0x5F88D0 => unported;
    }
    impl EventHandlerHistory {
        /// `CEventHandlerHistory::IsRespondingToEvent(int32)` (0x4B8B90, `ret 4`)
        pub fn is_responding_to_event(self, ty: i32) -> u8 = thiscall 0x4B8B90 => unported;
    }
    impl PedScriptedTaskRecordData {
        /// `CPedScriptedTaskRecordData::Flush` (0x608350)
        pub fn flush(self) = thiscall 0x608350 => unported;
    }
}

fn ped(this: GPtr<u8>) -> GPtr<u8> {
    rd::<GPtr<u8>>(this, 0)
}

impl PedIntelligence {
    fn tm(self) -> GPtr<u8> {
        self.ptr().byte_add(4)
    }
}

fn lm() -> GPtr<u8> {
    LOAD_MONITOR.ptr().cast()
}

use sa_world::world::common::entity_pos;
use crate::views::{EventGroup, TaskManager};
use crate::views::{EventHandler, EventHandlerHistory, EventScanner, PedGroupIntelligence, PedIntelligence, PedScriptedTaskRecordData, PedStuckChecker, PlayerRelationshipRecorder, VehicleScanner};
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata;

/// `CPedIntelligence::operator new(uint32)` (0x6074A0): `CPedIntelligencePool::New` on `CPools::ms_pPedIntelligencePool`
/// (0xB744C0; tail jump, the size is not used).
// Hooked by sa-ped (ped_life.rs, PED-2); kept here as a plain function for callers in this crate.
pub fn intel_operator_new(_size: u32) -> GPtr<u8> {
    intel_pool_new(GPtr::from_addr((PED_INTELLIGENCE_POOL.ptr().cast::<u32>().read()) as usize))
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::CPedIntelligence(CPed*)` (0x607140, `ret 4`): the task manager, event handler and event
    /// group, the ranges from the pedstats defaults (0x86C928 / 0x86C934; 0x86C930 for ped types 7..16, read twice),
    /// the two entity scanners (vtables 0x86CD84 / 0x86CD88, 16 zeroed slots each), the event scanner. Returns this.
    #[hook(addr = 0x607140, conv = thiscall, name = "CPedIntelligence::Constructor", expect = "6A FF 68 76 EA 83 00")]
    pub fn constructor(self, p: GPtr<u8>) -> GPtr<u8> {
        let ped = Ped::from(p);
        wr(self.into(), 0, p);
        tm_ctor(self.tm(), Ped::from(p));
        EventHandler::from(self.ptr().byte_add(0x34)).constructor(Ped::from(p));
        eg_ctor(self.ptr().byte_add(0x68), Ped::from(p));
        self.decision_maker_type().write(-1);
        self.decision_maker_type_in_group().write(-1);
        self.hearing_range().write(f32::from_bits(g::<u32>(0x86C928).read()));
        self.seeing_range().write(f32::from_bits(g::<u32>(0x86C928).read()));
        self.dm_num_peds_to_scan().write(3);
        self.dm_radius().write(f32::from_bits(0x41700000));
        self.follow_node_threshold_distance().write(f32::from_bits(g::<u32>(0x86C934).read()));
        self.next_event_response_sequence().write(-1);
        self.event_id().write(0);
        self.event_priority().write(0);
        wr::<u32>(self.ptr(), 0xD8, 0);
        wr::<u32>(self.ptr(), 0xDC, 0);
        for i in 0..16 {
            self.vehicle_scanner().entities().at(i as usize).clear();
        }
        self.vehicle_scanner().closest_entity_in_range().clear();
        wr::<u32>(self.ptr(), 0xDC, 0x10);
        self.vehicle_scanner().vtable().write(0x86CD84);
        wr::<u32>(self.ptr(), 0x128, 0);
        wr::<u32>(self.ptr(), 0x12C, 0);
        for i in 0..16 {
            self.ped_scanner().entities().at(i as usize).clear();
        }
        self.ped_scanner().closest_entity_in_range().clear();
        wr::<u32>(self.ptr(), 0x12C, 0x10);
        self.ped_scanner().vtable().write(0x86CD88);
        self.mental_state().anger_at_player().write(0);
        self.mental_state().anger_timer().start_time().write(0);
        self.mental_state().anger_timer().interval().write(0);
        self.mental_state().anger_timer().started().write_raw(0);
        self.mental_state().anger_timer().stopped().write_raw(0);
        self.field_188().write(0);
        self.mental_state().anger_timer().start_time().write(g::<u32>(0xB7CB84).read());
        self.mental_state().anger_timer().interval().write(0);
        self.mental_state().anger_timer().started().write_raw(1);
        EventScanner::from(self.ptr().byte_add(0x18C)).constructor();
        self.collision_scanner().already_hit_by_car().write_raw(0);
        self.ped_stuck_checker().radius().write(0);
        self.ped_stuck_checker().state().write(0);
        self.another_static_counter().write(0);
        self.static_counter().write(0);
        let ty = ped.ped_type().read();
        if (7..=0x10).contains(&ty) {
            self.seeing_range().write(f32::from_bits(g::<u32>(0x86C930).read()));
            self.hearing_range().write(f32::from_bits(g::<u32>(0x86C930).read()));
        }
        self.interesting_entities().at(0).clear();
        self.interesting_entities().at(1).clear();
        self.interesting_entities().at(2).clear();
        self.into()
    }

    /// `CPedIntelligence::~CPedIntelligence` (0x607300): clears the ped from the player relationship recorder, resets
    /// both entity scanners (base vtable 0x86CD40, `Clear`), destroys the event group, event handler and task manager.
    /// The original leaves the task manager destructor's EAX; no caller reads it.
    #[hook(addr = 0x607300, conv = thiscall, name = "CPedIntelligence::Destructor", expect = "6A FF 68 BD EA 83 00")]
    pub fn destructor(self) {
        let p = ped(self.into());
        let r = get_player_relationship_recorder();
        PlayerRelationshipRecorder::from(r).clear_relationship_with_player(Ped::from(p));
        self.ped_scanner().vtable().write(0x86CD40);
        entity_scanner_clear(self.ptr().byte_add(0x124));
        self.vehicle_scanner().vtable().write(0x86CD40);
        entity_scanner_clear(self.ptr().byte_add(0xD4));
        eg_dtor(self.ptr().byte_add(0x68));
        EventHandler::from(self.ptr().byte_add(0x34)).destructor();
        TaskManager::from(self.tm()).destructor();
    }

    /// `CPedIntelligence::Process` (0x608260): the scanners (entity scan only for a live ped), event scanning, event
    /// handling, task management, the player relationship record, then `LookAtInterestingEntities`.
    #[hook(addr = 0x608260, conv = thiscall, name = "CPedIntelligence::Process", expect = "56 57 8B F1 6A 00")]
    pub fn process(self) {
        load_monitor_start(lm(), 0);
        VehicleScanner::from(self.ptr().byte_add(0xD4)).scan_for_vehicles_in_range(Ped::from(ped(self.into())));
        let p = ped(self.into());
        if ped_is_alive(p) as u8 != 0 {
            entity_scanner_scan(self.ptr().byte_add(0x124), 1, p);
        }
        EventScanner::from(self.ptr().byte_add(0x18C)).scan_for_events(Ped::from(ped(self.into())));
        eh_handle_events(self.ptr().byte_add(0x34));
        TaskManager::from(self.tm()).manage_tasks();
        let p = ped(self.into());
        let r = get_player_relationship_recorder();
        PlayerRelationshipRecorder::from(r).record_relationship_with_player(p);
        self.look_at_interesting_entities();
        load_monitor_end(lm(), 0);
    }

    /// `CPedIntelligence::ProcessFirst` (0x6073A0): the static counter, the stuck checker (+0x264), the collision
    /// event scanner (+0x260) when not stuck; sets ped flag 0x4000 (+0x478) when the ped is standing on a moving
    /// non-object entity (+0xD8 > 0.0, +0xDC set, its type != 3) and the contact normal (+0xE0) dotted with the ped's
    /// forward vector is below [0x858F40]; clears a bike's +0x7B4 / +0x7B5 for a ped in a vehicle of type 9; clears
    /// ped flag 0x10000 (+0x478).
    #[hook(addr = 0x6073A0, conv = thiscall, name = "CPedIntelligence::ProcessFirst", expect = "56 57 8B F1 6A 00")]
    pub fn process_first(self) {
        load_monitor_start(lm(), 0);
        self.process_static_counter();
        let eg = self.ptr().byte_add(0x68);
        if PedStuckChecker::from(self.ptr().byte_add(0x264)).test_ped_stuck(Ped::from(ped(self.into())), eg) == 0 {
            collision_scanner_scan(self.ptr().byte_add(0x260), Ped::from(ped(self.into())), eg);
        }
        let p = ped(self.into());
        if x(rd::<f32>(p, 0xD8)).fcom(x(ZERO.get())) == Cmp::Greater {
            let e = rd::<GPtr<u8>>(p, 0xDC);
            if !e.is_null() && rd::<u8>(e, 0x36) & 7 != 3 {
                let m = rd::<GPtr<u8>>(p, 0x14);
                let d = x(rd::<f32>(p, 0xE8))
                    .fmul_m(rd::<f32>(m, 0x18))
                    .fadd(x(rd::<f32>(p, 0xE4)).fmul_m(rd::<f32>(m, 0x14)))
                    .fadd(x(rd::<f32>(p, 0xE0)).fmul_m(rd::<f32>(m, 0x10)));
                if !d.fcom(x(rdata::MINUS_HALF.get())).test_parity(5) {
                    wr::<u32>(p, 0x478, rd::<u32>(p, 0x478) | 0x4000);
                }
            }
        }
        let p = ped(self.into());
        if rd::<u32>(p, 0x46C) & 0x100 != 0 {
            let v = rd::<GPtr<u8>>(p, 0x58C);
            if !v.is_null() && rd::<u32>(v, 0x590) == 9 {
                wr::<u8>(v, 0x7B4, 0);
                let v = rd::<GPtr<u8>>(ped(self.into()), 0x58C);
                wr::<u8>(v, 0x7B5, 0);
            }
        }
        let p = ped(self.into());
        wr::<u32>(p, 0x478, rd::<u32>(p, 0x478) & 0xFFFE_FFFF);
        load_monitor_end(lm(), 0);
    }

    /// Adds a `CEventScriptCommand(3, task, false)` built on the stack (0x18 bytes) to the ped's event group, then
    /// destroys the stack event.
    fn add_script_command(self, task: GPtr<u8>) {
        let mut ev = [0u32; 6];
        let e: GPtr<u8> = GPtr::from_raw(&mut ev as *mut [u32; 6]).cast();
        script_command_ctor(e, 3, task, 0);
        EventGroup::from(self.ptr().byte_add(0x68)).add(e.into(), 0);
        script_command_dtor(e.cast::<u32>());
    }

    /// `CPedIntelligence::ClearTasks(bool primary, bool secondary)` (0x601420, `ret 8`). Primary: a ped in a vehicle
    /// gets a script-command event with a `CTaskSimpleCarDriveTimed(vehicle, 0)` when its default task (+0x14, type
    /// read without a null check) is a 0x2C5, else a `CTaskSimpleCarDrive(vehicle, 0, 0)`, unless a 0x2C5 script
    /// command is already queued; a ped on foot gets a `CTaskSimpleStandStill(0, 0, 0, 8.0)` unless a 0xCB one is
    /// queued; then the events are handled, the tasks managed and `CPedScriptedTaskRecord::Process` runs (also when a
    /// command was queued already). Secondary: every secondary slot but 3 is asked to abort urgently and cleared when
    /// it agrees, else asked non-urgently.
    #[hook(addr = 0x601420, conv = thiscall, name = "CPedIntelligence::ClearTasks", expect = "64 A1 00 00 00 00")]
    pub fn clear_tasks(self, primary: u8, secondary: u8) {
        if primary != 0 {
            let p = ped(self.into());
            let eg = self.ptr().byte_add(0x68);
            let queued;
            if rd::<u32>(p, 0x46C) & 0x100 != 0 && !rd::<GPtr<u8>>(p, 0x58C).is_null() {
                queued = EventGroup::from(eg).has_script_command_of_task_type(0x2C5) != 0;
                if !queued {
                    let task = if v_task_type(self.task_manager().primary_tasks().at(4).read().into()) == 0x2C5 {
                        let t = task_new(0x70);
                        if t.is_null() {
                            GPtr::NULL
                        } else {
                            car_drive_timed_ctor(t, rd::<GPtr<u8>>(ped(self.into()), 0x58C), 0)
                        }
                    } else {
                        let t = task_new(0x60);
                        if t.is_null() {
                            GPtr::NULL
                        } else {
                            car_drive_ctor(t, rd::<GPtr<u8>>(ped(self.into()), 0x58C), GPtr::NULL, 0)
                        }
                    };
                    self.add_script_command(task);
                }
            } else {
                queued = EventGroup::from(eg).has_script_command_of_task_type(0xCB) != 0;
                if !queued {
                    let t = task_new(0x20);
                    let task = if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 0, 0, 0, f32::from_bits(0x41000000)) };
                    self.add_script_command(task);
                }
            }
            eh_handle_events(self.ptr().byte_add(0x34));
            TaskManager::from(self.tm()).manage_tasks();
            scripted_task_record_process();
        }
        if secondary != 0 {
            for i in 0..6 {
                if i == 3 {
                    continue;
                }
                let t = GPtr::<u8>::from(TaskManager::from(self.tm()).get_task_secondary((i as u32) as i32));
                if t.is_null() {
                    continue;
                }
                if v_make_abortable(t, Ped::from(ped(self.into())), 1, 0) != 0 {
                    TaskManager::from(self.tm()).set_task_secondary(None, (i as u32) as i32);
                } else {
                    v_make_abortable(t, Ped::from(ped(self.into())), 0, 0);
                }
            }
        }
    }

    /// `CPedIntelligence::FlushImmediately(bool setDefaultTask)` (0x601640, `ret 4`). Keeps clones of the primary
    /// slot-3 task when it is a 0xF3, of the secondary slot-4 task when it is a 0x133 (holding an object: its +0x13C
    /// byte and flag bit 7 of +0x1C are saved and restored on the clone's object) and of the secondary slot-3 task
    /// when it is a 0x131; flushes the event group (`Flush(true)`), the event handler and the task manager, runs
    /// `CPedScriptedTaskRecord::Process`, then gives the clones back (the 0xF3 one through the ped's group default
    /// tasks when the ped is a non-player group member, else it is deleted; the 0x133 one is set and run with
    /// `ProcessPed`). With the argument set the ped gets its default task: player on foot, stand still for a ped with
    /// +0x484 == 2, else the wander task of its ped type.
    #[hook(addr = 0x601640, conv = thiscall, name = "CPedIntelligence::FlushImmediately", expect = "6A FF 68 26 E8 83 00")]
    pub fn flush_immediately(self, set_default: u8) {
        let mut d = GPtr::<u8>::NULL;
        let t = self.task_manager().primary_tasks().at(3).get();
        if !t.is_null() && v_task_type(t.into()) == 0xF3 {
            d = v_clone(t.into());
        }
        let tmp = self.tm();
        let hold = if TaskManager::from(tmp).get_task_secondary(4).is_some() && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(4))) == 0x133 {
            GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(4))
        } else {
            GPtr::NULL
        };
        let mut saved_byte: u32 = 0xFFFF_FFFF;
        let mut saved_bit: u8 = set_default;
        let mut hold_clone = GPtr::<u8>::NULL;
        if !hold.is_null() && v_task_type(hold) == 0x133 {
            let e = rd::<GPtr<u8>>(hold, 8);
            if !e.is_null() {
                if rd::<u8>(e, 0x36) & 7 == 4 {
                    saved_byte = rd::<u8>(e, 0x13C) as u32;
                    saved_bit = ((rd::<u32>(e, 0x1C) >> 7) as u8) & 1;
                }
                hold_clone = v_clone(hold);
            }
        }
        let mut sec3 = GPtr::<u8>::NULL;
        let t = GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(3));
        if !t.is_null() && v_task_type(t) == 0x131 {
            sec3 = v_clone(t);
        }
        eg_flush(self.ptr().byte_add(0x68), 1);
        EventHandler::from(self.ptr().byte_add(0x34)).flush_immediately();
        TaskManager::from(tmp).flush_immediately();
        scripted_task_record_process();
        if !d.is_null() {
            let grp: GPtr<u8> = GPtr::from_addr(ped_groups_get_peds_group(GPtr::<u8>::addr(ped(self.into())) as u32) as usize);
            if !grp.is_null() && ped_is_player(ped(self.into())) == 0 {
                PedGroupIntelligence::from(grp.byte_add(0x30)).compute_default_tasks(ped(self.into()));
                TaskManager::from(tmp).set_task(d.into(), 3, 0);
            } else {
                v_delete(d, 1);
            }
        }
        if !hold_clone.is_null() {
            if saved_byte != 0xFFFF_FFFF {
                wr::<u8>(rd::<GPtr<u8>>(hold_clone, 8), 0x13C, saved_byte as u8);
                let o = rd::<GPtr<u8>>(hold_clone, 8);
                let f = rd::<u32>(o, 0x1C);
                wr::<u32>(o, 0x1C, f ^ (((saved_bit as u32) << 7 ^ f) & 0x80));
            }
            TaskManager::from(tmp).set_task_secondary(hold_clone.into(), 4);
            v_process_ped(hold_clone, Ped::from(ped(self.into())));
        }
        if !sec3.is_null() {
            TaskManager::from(tmp).set_task_secondary(sec3.into(), 3);
        }
        if set_default != 0 {
            let p = ped(self.into());
            let task = if ped_is_player(p) != 0 {
                let t = task_new(0x1C);
                if t.is_null() { GPtr::NULL } else { player_on_foot_ctor(t) }
            } else if rd::<u8>(ped(self.into()), 0x484) == 2 {
                let t = task_new(0x20);
                if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 0, 1, 0, f32::from_bits(0x41000000)) }
            } else {
                wander_task_by_ped_type(ped(self.into()))
            };
            TaskManager::from(tmp).set_task(task.into(), 4, 0);
        }
    }

    /// `CPedIntelligence::ProcessAfterProcCol` (0x6018F0): `SetPedPosition` of the simplest active task when it is
    /// simple, else (when that returns false) of the simplest task of primary slot 4; when one returned true the
    /// ped's RW matrix and frame are updated. Clears ped flag 0x400 (+0x474).
    #[hook(addr = 0x6018F0, conv = thiscall, name = "CPedIntelligence::ProcessAfterProcCol", expect = "55 56 57 8B F9")]
    pub fn process_after_proc_col(self) {
        load_monitor_start(lm(), 0);
        let t = tm_get_simplest_active_task(self.tm());
        if !t.is_null() && v_is_simple(t) != 0 {
            let mut set = v_set_ped_position(t, Ped::from(ped(self.into())));
            if set == 0 {
                let t2 = TaskManager::from(self.tm()).get_last_task_of_at_index(4);
                if !t2.is_null() && v_is_simple(t2) != 0 {
                    set = v_set_ped_position(t2, Ped::from(ped(self.into())));
                }
            }
            if set != 0 {
                let p = ped(self.into());
                let rw = rd::<GPtr<u8>>(p, 0x18);
                if !rw.is_null() {
                    let frame_m = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
                    let m = rd::<GPtr<u8>>(p, 0x14);
                    if !m.is_null() {
                        matrix_update_rw_matrix(m, frame_m);
                    } else {
                        simple_transform_update_rw_matrix(p.byte_add(4), frame_m);
                    }
                }
                entity_update_rw_frame(ped(self.into()).into());
            }
        }
        let p = ped(self.into());
        wr::<u32>(p, 0x474, rd::<u32>(p, 0x474) & 0xFFFF_FBFF);
        load_monitor_end(lm(), 0);
    }

    /// `CPedIntelligence::ProcessAfterPreRender` (0x6019B0): `SetPedPosition` of the simple secondary slot-4 task, and
    /// when it returns true of a 0x133 secondary slot-0 task; of a 0x3F9 secondary slot-0 task (every test re-reads
    /// the slot, as the original does); a molotov (weapon type 0x12) with a particle system gets its matrix from bone
    /// 0x18 offset by (0.05, 0.05, 0.14); a ped in a bike (vehicle type 9) gets `FixHandsToBars`. The original's
    /// RwMatrix / vectors live in its 0x58-byte frame (a Rust local here).
    #[hook(addr = 0x6019B0, conv = thiscall, name = "CPedIntelligence::ProcessAfterPreRender", expect = "83 EC 58 53 56")]
    pub fn process_after_pre_render(self) {
        load_monitor_start(lm(), 0);
        let tmp = self.tm();
        if TaskManager::from(tmp).get_task_secondary(4).is_some()
            && v_is_simple(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(4))) != 0
            && v_set_ped_position(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(4)), Ped::from(ped(self.into()))) != 0
            && TaskManager::from(tmp).get_task_secondary(0).is_some()
            && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))) == 0x133
        {
            v_set_ped_position(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0)), Ped::from(ped(self.into())));
        }
        if TaskManager::from(tmp).get_task_secondary(0).is_some()
            && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))) == 0x3F9
            && TaskManager::from(tmp).get_task_secondary(0).is_some()
        {
            let t = if TaskManager::from(tmp).get_task_secondary(0).is_some() && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))) == 0x3F9 {
                GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))
            } else {
                GPtr::NULL
            };
            v_set_ped_position(t, Ped::from(ped(self.into())));
        }
        let p = ped(self.into());
        let slot = rd::<i8>(p, 0x718) as isize;
        let weapon = p.byte_add(slot * 0x1C + 0x5A0);
        if rd::<u32>(weapon, 0) == 0x12 && !rd::<GPtr<u8>>(weapon, 0x18).is_null() {
            // The frame from esp+0x10 (F = esp after the four saved registers): in vector at +0x10, out vector at
            // +0x1C, RwMatrix at +0x28 (position at +0x58).
            let mut f = [0u32; 22];
            let fp: GPtr<u8> = GPtr::from_raw(&mut f as *mut [u32; 22]).cast();
            let at_f = |off: isize| fp.byte_add(off - 0x10);
            let h = GPtr::<u8>::addr(get_anim_hierarchy_from_skin_clump(GPtr::from_addr(rd::<u32>(p, 0x18) as usize))) as u32;
            let idx = hanim_id_get_index(GPtr::from_addr(h as usize), 0x18);
            let mats = GPtr::<u8>::addr(hanim_get_matrix_array(GPtr::from_addr(h as usize))) as u32;
            wr::<u32>(at_f(0x10), 0, 0x3D4CCCCD);
            wr::<u32>(at_f(0x14), 0, 0x3D4CCCCD);
            wr::<u32>(at_f(0x18), 0, 0x3E0F5C29);
            rw_v3d_transform_point(at_f(0x1C), at_f(0x10), GPtr::from_addr(mats.wrapping_add((idx as u32) << 6) as usize));
            let rw = rd::<GPtr<u8>>(ped(self.into()), 0x18);
            let src = if rw.is_null() { GPtr::<u8>::NULL } else { rd::<GPtr<u8>>(rw, 4).byte_add(0x10) };
            for i in 0..16 {
                wr::<u32>(at_f(0x28), 4 * i, rd::<u32>(src, 4 * i));
            }
            let (ox, oy, oz) = (rd::<u32>(at_f(0x1C), 0), rd::<u32>(at_f(0x20), 0), rd::<u32>(at_f(0x24), 0));
            wr::<u32>(at_f(0x58), 0, ox);
            wr::<u32>(at_f(0x5C), 0, oy);
            wr::<u32>(at_f(0x60), 0, oz);
            rw_matrix_update(at_f(0x28));
            fx_system_set_matrix(rd::<GPtr<u8>>(weapon, 0x18), at_f(0x28));
        }
        let p = ped(self.into());
        if rd::<u32>(p, 0x46C) & 0x100 != 0 {
            let v = rd::<GPtr<u8>>(p, 0x58C);
            if !v.is_null() && rd::<u32>(v, 0x590) == 9 {
                bike_fix_hands_to_bars(v, p);
            }
        }
        load_monitor_end(lm(), 0);
    }

    /// `CPedIntelligence::FlushIntelligence` (0x601DA0): flushes the task manager, zeroes +0x54..+0x64, clears the
    /// event history, flushes the event group (`Flush(false)`), clears both entity scanners and (tail call) the
    /// attractor scanner.
    #[hook(addr = 0x601DA0, conv = thiscall, name = "CPedIntelligence::FlushIntelligence", expect = "56 8B F1 57 8D 4E 04")]
    pub fn flush_intelligence(self) {
        TaskManager::from(self.tm()).flush();
        for off in [0x54, 0x58, 0x5C, 0x60, 0x64] {
            wr::<u32>(self.ptr(), off, 0);
        }
        EventHandlerHistory::from(self.ptr().byte_add(0x38)).clear_all_events();
        eg_flush(self.ptr().byte_add(0x68), 0);
        entity_scanner_clear(self.ptr().byte_add(0xD4));
        entity_scanner_clear(self.ptr().byte_add(0x124));
        attractor_scanner_clear(self.ptr().byte_add(0x1A8));
    }

    /// `CPedIntelligence::RecordEventForScript(int32 eventId, int32 priority)` (0x602050, `ret 8`): ignores event 0x20;
    /// records id/priority bytes (+0xD1/+0xD2) when the id is 0 or the priority is above the recorded one (signed).
    #[hook(addr = 0x602050, conv = thiscall, name = "CPedIntelligence::RecordEventForScript", expect = "8B 44 24 04 83 F8 20")]
    pub fn record_event_for_script(self, id: i32, prio: i32) {
        if id == 0x20 {
            return;
        }
        if id == 0 || prio > self.event_priority().read() as i32 {
            self.event_id().write(id as u8);
            self.event_priority().write(prio as u8);
        }
    }

    /// `CPedIntelligence::LookAtInterestingEntities` (0x6020D0). Only when ped flag 0x400000 (+0x474) is clear, one of
    /// the three interesting-entity slots (+0x288) is set, the IK chain manager (0xC15448) is not making the ped look
    /// already and the ped is on screen: `GetRandomNumberInRange(0, 100) == 50` collects the objects within 15.0 of the
    /// ped (`CWorld::FindObjectsInRange`, up to 0x400, into the original's 0x101C-byte frame: a Rust local here),
    /// keeps the interesting ones (compacted into the same frame three slots lower, as the original does), picks one
    /// with `GetRandomNumberInRange(0, n)` and looks at it for `GetRandomNumberInRange(3000, 5000)` ms.
    #[hook(addr = 0x6020D0, conv = thiscall, name = "CPedIntelligence::LookAtInterestingEntities", expect = "B8 1C 10 00 00")]
    pub fn look_at_interesting_entities(self) {
        let p = ped(self.into());
        if rd::<u32>(p, 0x474) & 0x400000 != 0 {
            return;
        }
        if (0..3).all(|i| self.interesting_entities().at(i as usize).bits().read() == 0) {
            return;
        }
        let ik: GPtr<u8> = GPtr::from_addr(0xC15448);
        if ik_is_looking(ik, p) != 0 || entity_get_is_on_screen(ped(self.into()).into()) == 0 || random_in_range(0, 100) != 0x32 {
            return;
        }
        // F = esp after the three saved registers; the frame spans F+0x0..F+0x1028 (word index = offset / 4).
        let mut f = [0u32; 0x1028 / 4];
        let fp: GPtr<u8> = GPtr::from_raw(&mut f as *mut [u32; 0x1028 / 4]).cast();
        wr::<u32>(fp, 0xC, 0xFFFF_FFFF);
        let p = ped(self.into());
        let pos = entity_pos(p);
        world_find_objects_in_range(pos, f32::from_bits(0x41700000), 0, fp.byte_add(0xC), 0x400, fp.byte_add(0x28), 0, 1, 1, 1, 0);
        let mut n: i32 = 0;
        let mut i: i32 = 0;
        while i < rd::<i16>(fp, 0xC) as i32 {
            let e = rd::<GPtr<u8>>(fp, 0x28 + 4 * i as isize);
            if self.is_interesting_entity(e) != 0 {
                wr(fp, 0x1C + 4 * n as isize, e);
                n += 1;
            }
            i += 1;
        }
        if n == 0 {
            return;
        }
        let k = random_in_range(0, n);
        let time = random_in_range(3000, 5000);
        let target = rd::<u32>(fp, (0x1C + 4 * k) as isize);
        wr::<u32>(fp, 0x10, 0);
        wr::<u32>(fp, 0x14, 0);
        wr::<u32>(fp, 0x18, 0);
        ik_look_at(ik, GPtr::from_addr(0x86CD60), ped(self.into()), GPtr::from_addr(target as usize), time, -1, fp.byte_add(0x10), 0, f32::from_bits(0x3E800000), 500, 3, 0);
    }

    /// `CPedIntelligence::ProcessStaticCounter` (0x605650): counts frames (+0x274) in which a ped doing a go-to task
    /// (while the player's own simplest task is a go-to with move state 4, 6 or 7) stays within sqrt([0x86C940]) of the
    /// position saved at +0x27C; +0x278 counts frames since the last save (saturating at 4 on wrap), the position is
    /// re-saved every 5th frame of a ped on an entity (+0xDC) and whenever the ped moved.
    #[hook(addr = 0x605650, conv = thiscall, name = "CPedIntelligence::ProcessStaticCounter", expect = "53 55 56 8B F1")]
    pub fn process_static_counter(self) {
        let bump = |task: PedIntelligence| {
            let c = rd::<u32>(task.into(), 0x278).wrapping_add(1);
            wr::<u32>(task.into(), 0x278, c);
            if c == 0xFFFF_FFFF {
                wr::<u32>(task.into(), 0x278, 4);
            }
        };
        let t = tm_get_simplest_active_task(self.tm());
        if t.is_null() || task_is_go_to_task(t) == 0 {
            bump(self);
            self.another_static_counter().write(0);
            return;
        }
        let pt = tm_get_simplest_active_task(rd::<GPtr<u8>>(ped(self.into()), 0x47C).byte_add(4));
        let moving = !pt.is_null() && task_is_go_to_task(pt) != 0 && matches!(rd::<u32>(pt, 8), 4 | 6 | 7);
        if !moving {
            bump(self);
            self.another_static_counter().write(0);
            return;
        }
        let p = ped(self.into());
        if rd::<u32>(p, 0xDC) != 0 {
            if (self.static_counter().read() as u32) > 4 {
                let pos = entity_pos(p);
                for i in 0..3 {
                    wr::<u32>(self.ptr(), 0x27C + 4 * i, rd::<u32>(pos, 4 * i));
                }
            }
            self.static_counter().write(0);
        } else {
            bump(self);
        }
        if (self.static_counter().read() as u32) > 4 {
            self.another_static_counter().write(0);
            return;
        }
        let pos = entity_pos(p);
        let dx = x(rd::<f32>(pos, 0)).fsub_m(self.last_ped_pos_during_damage_entity().x().read());
        let dy = x(rd::<f32>(pos, 4)).fsub_m(self.last_ped_pos_during_damage_entity().y().read());
        let dz = x(rd::<f32>(pos, 8)).fsub_m(self.last_ped_pos_during_damage_entity().z().read());
        let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        if !d2.fcom(x(ONE_SIXTEENTH_AT_86C940.get())).test_parity(5) {
            self.another_static_counter().write(((self.another_static_counter().read() as u32).wrapping_add(1)) as i32);
            return;
        }
        self.another_static_counter().write(0);
        let pos = entity_pos(p);
        for i in 0..3 {
            wr::<u32>(self.ptr(), 0x27C + 4 * i, rd::<u32>(pos, 4 * i));
        }
    }

    /// `CPedIntelligence::GetPedFOVRange` (0x4ABEA0): the larger of the hearing (+0xBC) and seeing (+0xC0) ranges
    /// (hearing only when strictly greater and ordered), in ST0.
    #[hook(addr = 0x4ABEA0, conv = thiscall, name = "CPedIntelligence::GetPedFOVRange", expect = "D9 81 BC 00 00 00")]
    pub fn get_ped_fov_range(self) -> X87 {
        if x(self.hearing_range().read()).fcom(x(self.seeing_range().read())).test_any(0x41) {
            x(self.seeing_range().read())
        } else {
            x(self.hearing_range().read())
        }
    }

    /// `CPedIntelligence::IsInSeeingRange(const CVector&)` (0x600C60, `ret 4`): 1 when the point is strictly within the
    /// seeing range (+0xC0, squared) and strictly in front of the ped (dot with the forward vector > 0.0, the matrix
    /// read without a null check), else 0 (EAX).
    #[hook(addr = 0x600C60, conv = thiscall, name = "CPedIntelligence::IsInSeeingRange", expect = "8B 11 8B 42 14")]
    pub fn is_in_seeing_range(self, v: GPtr<u8>) -> u32 {
        let vector = Vector::from(v);
        let p = ped(self.into());
        let pos = entity_pos(p);
        let dx = x(vector.x().read()).fsub_m(rd::<f32>(pos, 0));
        let dy = x(vector.y().read()).fsub_m(rd::<f32>(pos, 4));
        let dz = x(vector.z().read()).fsub_m(rd::<f32>(pos, 8));
        let r = x(self.seeing_range().read());
        let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        if r.fmul(r).fcom(d2).test_any(0x41) {
            return 0;
        }
        let m = rd::<GPtr<u8>>(p, 0x14);
        let dot = dz.fmul_m(rd::<f32>(m, 0x18)).fadd(dy.fmul_m(rd::<f32>(m, 0x14))).fadd(dx.fmul_m(rd::<f32>(m, 0x10)));
        if dot.fcom(x(ZERO.get())).test_any(0x41) {
            0
        } else {
            1
        }
    }
}

#[hook]
impl PlayerRelationshipRecorder {
    /// `CPlayerRelationshipRecorder::RecordRelationshipWithPlayer(const CPed*)` (0x61A1D0, `ret 4`): clears the ped's
    /// slot (first match of the 16), then for the ped's active task calls `IsKillPedTask`, `IsFollowPedTask` and
    /// `IsKillPedTask` again; the original tests the out-flag each call has just cleared (the second `bool*`), so it
    /// never records anything (bug kept). The flags live in the original's frame and in its own argument slot (whose
    /// low byte it overwrites); Rust locals here.
    #[hook(addr = 0x61A1D0, conv = thiscall, name = "CPlayerRelationshipRecorder::RecordRelationshipWithPlayer", expect = "83 EC 08 53 55")]
    pub fn record_relationship_with_player(self, p: GPtr<u8>) {
        for i in 0..16 {
            if rd::<GPtr<u8>>(self.ptr(), 8 * i) == p {
                wr::<u32>(self.ptr(), 8 * i, 0);
                wr::<u8>(self.ptr(), 8 * i + 4, 0);
                break;
            }
        }
        let t = tm_get_active_task(rd::<GPtr<u8>>(p, 0x47C).byte_add(4));
        if t.is_null() {
            return;
        }
        let mut fl = [0u8; 8];
        let f: GPtr<u8> = GPtr::from_raw(&mut fl as *mut [u8; 8]).cast();
        task_is_kill_ped_task(t, f.byte_add(0), f.byte_add(1));
        if rd::<u8>(f, 1) == 0 {
            task_is_follow_ped_task(t, f.byte_add(2), f.byte_add(3));
            if rd::<u8>(f, 3) != 0 {
                self.record(p, 3);
                return;
            }
            task_is_kill_ped_task(t, f.byte_add(4), f.byte_add(5));
            if rd::<u8>(f, 5) != 0 && rd::<u32>(self.ptr(), 0) != 0 {
                wr::<u8>(self.ptr(), 4, 7);
                wr(self.into(), 0, p);
            }
            return;
        }
        self.record(p, 3);
    }

    /// The 0x61A253 tail: slot 0 gets (ped, kind) when slot 0 is in use.
    fn record(self, p: GPtr<u8>, kind: u8) {
        if rd::<u32>(self.ptr(), 0) != 0 {
            wr::<u8>(self.ptr(), 4, kind);
            wr(self.into(), 0, p);
        }
    }
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::RestorePedDecisionMakerType` (0x600BC0): +0xB4 = +0xB8 when +0xB4 is 0; returns +0xB4 (EAX).
    #[hook(addr = 0x600BC0, conv = thiscall, name = "CPedIntelligence::RestorePedDecisionMakerType", expect = "8B 81 B4 00 00 00")]
    pub fn restore_ped_decision_maker_type(self) -> u32 {
        let v = self.decision_maker_type().read() as u32;
        if v != 0 {
            return v;
        }
        let v = self.decision_maker_type_in_group().read() as u32;
        self.decision_maker_type().write(v as i32);
        v
    }

    /// `CPedIntelligence::IsRespondingToEvent(int32)` (0x600DB0, `ret 4`): tail jump to the event history's
    /// `IsRespondingToEvent` (+0x38).
    #[hook(addr = 0x600DB0, conv = thiscall, name = "CPedIntelligence::IsRespondingToEvent", expect = "83 C1 38 E9 D8 7D EB FF")]
    pub fn is_responding_to_event(self, ty: i32) -> u8 {
        EventHandlerHistory::from(self.ptr().byte_add(0x38)).is_responding_to_event(ty)
    }
}

/// `CPedIntelligence::AreFriends(const CPed&, const CPed&)` (0x601D10, cdecl): 1 when either ped's intelligence is
/// friendly with the other (first ped's first), else 0 (EAX).
#[hook(addr = 0x601D10, conv = cdecl, name = "CPedIntelligence::AreFriends", expect = "56 8B 74 24 08")]
pub fn intel_are_friends(a: GPtr<u8>, b: GPtr<u8>) -> u32 {
    let a_ped = Ped::from(a);
    let b_ped = Ped::from(b);
    if intel_is_friendly_with(a_ped.intelligence().read(), b) != 0 {
        return 1;
    }
    (intel_is_friendly_with(b_ped.intelligence().read(), a) != 0) as u32
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::IsPedGoingForCarDoor` (0x602350): the simplest active task, its parent or grandparent (+4) is
    /// a 0x320 (AL).
    #[hook(addr = 0x602350, conv = thiscall, name = "CPedIntelligence::IsPedGoingForCarDoor", expect = "56 83 C1 04 E8 77 F6 07 00")]
    pub fn is_ped_going_for_car_door(self) -> u8 {
        let mut t = tm_get_simplest_active_task(self.tm());
        for k in 0..3 {
            if t.is_null() {
                return 0;
            }
            if v_task_type(t) == 0x320 {
                return 1;
            }
            if k < 2 {
                t = rd::<GPtr<u8>>(t, 4);
            }
        }
        0
    }

    /// `CPedIntelligence::CanSeeEntityWithLights(const CEntity*, bool)` (0x605550, `ret 8`; the second argument is
    /// unused): [0x8D2380] unless the entity is a player ped whose lighting total is at most that; then a light value
    /// fading with the distance minus [0x858CB0] (two stages, [0x8D2384] and [0x8D2388], each compared with the double
    /// [0x859EF8]); 0.0 when the second stage is not above it. The original stores the distance term as an f32 into its
    /// own argument slot. Result in ST0.
    #[hook(addr = 0x605550, conv = thiscall, name = "CPedIntelligence::CanSeeEntityWithLights", expect = "56 57 8B 7C 24 0C")]
    pub fn can_see_entity_with_lights(self, e: GPtr<u8>, _b: u32) -> X87 {
        let entity = Entity::from(e);
        let c = || x(LIGHT_AI_LEVEL_MAX.get());
        if entity.info().kind().get() != 3 || ped_is_player(e) == 0 {
            return c();
        }
        let v = X87::from_f64_exact(physical_get_lighting_total(e));
        if !v.fcom(c()).test_any(0x41) {
            return c();
        }
        let pp = entity_pos(ped(self.into()));
        let ep = entity_pos(e);
        let dx = x(rd::<f32>(ep, 0)).fsub_m(rd::<f32>(pp, 0));
        let dy = x(rd::<f32>(ep, 4)).fsub_m(rd::<f32>(pp, 4));
        let dz = x(rd::<f32>(ep, 8)).fsub_m(rd::<f32>(pp, 8));
        let dist = dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy)).fsqrt();
        let m = f32_of(dist.fsub_m(rdata::SEVEN_TENTHS.get()));
        let k = X87::from_f64_exact(ZERO_DOUBLE.get());
        let cm = LIGHT_AI_LEVEL_MAX.get();
        let r1 = v.fmul(v).fsub(x(m).fdiv_m(FLT_8_D2384.get()).fmul_m(cm).fmul_m(cm));
        if !r1.fcom(k).test_any(0x41) {
            return r1;
        }
        let r2 = r1.fmul(r1).fsub(x(m).fdiv_m(FLT_8_D2388.get()).fmul_m(cm).fmul_m(cm));
        if r2.fcom(k).test_any(0x41) {
            return x(ZERO.get());
        }
        r2.fmul_m(rdata::MINUS_ONE.get())
    }
}

/// The inlined "secondary task `slot` if it has type `ty`" selection with every `GetTaskSecondary` call of the
/// original (null test, type, result).
fn secondary_if(tmp: GPtr<u8>, slot: i32, ty: i32) -> GPtr<u8> {
    if TaskManager::from(tmp).get_task_secondary((slot as u32) as i32).is_some() && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary((slot as u32) as i32))) == ty {
        GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary((slot as u32) as i32))
    } else {
        GPtr::NULL
    }
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::SetTaskDuckSecondary(uint16 length)` (0x601230, `ret 4`): unless secondary slot 1 holds a
    /// duck task (0x19F) whose control type (+0x24) is 4, a new `CTaskSimpleDuck(2, length, -1)` (0x28 bytes) goes to
    /// secondary slot 1, a 0x3F9 secondary slot-0 task gets `ClearAnim(ped)`, and the duck task runs `ProcessPed` (no
    /// null check).
    #[hook(addr = 0x601230, conv = thiscall, name = "CPedIntelligence::SetTaskDuckSecondary", expect = "6A FF 68 AB E7 83 00")]
    pub fn set_task_duck_secondary(self, len: u32) {
        let tmp = self.tm();
        if TaskManager::from(tmp).get_task_secondary(1).is_some()
            && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(1))) == 0x19F
            && TaskManager::from(tmp).get_task_secondary(1).is_some()
        {
            let t = secondary_if(tmp, 1, 0x19F);
            if rd::<u8>(t, 0x24) == 4 {
                return;
            }
        }
        let t = task_new(0x28);
        let task = if t.is_null() { GPtr::NULL } else { duck_ctor(t, 2, len, 0xFFFF_FFFF) };
        TaskManager::from(tmp).set_task_secondary(task.into(), 1);
        if TaskManager::from(tmp).get_task_secondary(0).is_some()
            && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))) == 0x3F9
            && TaskManager::from(tmp).get_task_secondary(0).is_some()
        {
            let gun = secondary_if(tmp, 0, 0x3F9);
            use_gun_clear_anim(gun, ped(self.into()));
        }
        let d = GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(1));
        v_process_ped(d, Ped::from(ped(self.into())));
    }

    /// `CPedIntelligence::ClearTaskDuckSecondary` (0x601390): asks the secondary duck task to abort (priority 0); a
    /// player's pad duck flag (+0x480 -> +0x14) is cleared, any other ped gets move state 1; a 0x3F9 secondary slot-0
    /// task gets `ClearAnim(ped)` through `GetTaskUseGun` (the ped argument pushed before `GetTaskUseGun` is consumed by
    /// `ClearAnim`).
    #[hook(addr = 0x601390, conv = thiscall, name = "CPedIntelligence::ClearTaskDuckSecondary", expect = "56 57 8B F9 8D 77 04")]
    pub fn clear_task_duck_secondary(self) {
        let tmp = self.tm();
        if TaskManager::from(tmp).get_task_secondary(1).is_none() {
            return;
        }
        let t = GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(1));
        v_make_abortable(t, Ped::from(ped(self.into())), 0, 0);
        let p = ped(self.into());
        let pd = rd::<GPtr<u8>>(p, 0x480);
        if !pd.is_null() {
            wr::<u32>(pd, 0x14, 0);
        } else {
            ped_set_move_state(p, 1);
        }
        if TaskManager::from(tmp).get_task_secondary(0).is_some()
            && v_task_type(GPtr::<u8>::from(TaskManager::from(tmp).get_task_secondary(0))) == 0x3F9
            && TaskManager::from(tmp).get_task_secondary(0).is_some()
        {
            let p = ped(self.into());
            let gun = intel_get_task_use_gun(self.into());
            use_gun_clear_anim(gun, p);
        }
    }
}

/// `CPedScriptedTaskRecord::Process` (0x6085E0, static): every one of the 128 records (0xC0B1E8, 0x14 bytes: +0
/// opcode, +4 event, +8 task, +0xC ped, +0x10 status) with an event, task or ped: a record without ped is cleared
/// (status 3, opcode -1); with an event, status 0 while the ped's event group still has it, else the ped reference is
/// released and the record cleared; with a task, status 5 / 4 records keep their task while the brain-task store /
/// the ped's group still hold it, others get status 1 (active task), 2 (a primary task) or 6 (a secondary task),
/// otherwise the record is flushed.
#[hook(addr = 0x6085E0, conv = cdecl, name = "CPedScriptedTaskRecord::Process", expect = "53 55 56 57 BE F4 B1 C0 00")]
pub fn scripted_task_record_process_port() {
    let clear = |r: GPtr<u8>| {
        wr::<u32>(r, 0xC, 0);
        wr::<u32>(r, 4, 0);
        wr::<u32>(r, 8, 0);
        wr::<u32>(r, 0x10, 3);
        wr::<u32>(r, 0, 0xFFFF_FFFF);
    };
    for i in 0..128usize {
        let r: GPtr<u8> = GPtr::from_addr(0xC0B1E8 + 0x14 * i);
        let ev = rd::<GPtr<u8>>(r, 4);
        if ev.is_null() && rd::<u32>(r, 8) == 0 && rd::<u32>(r, 0xC) == 0 {
            continue;
        }
        let p = rd::<GPtr<u8>>(r, 0xC);
        if p.is_null() {
            clear(r);
            continue;
        }
        if !ev.is_null() {
            wr::<u32>(r, 0x10, 0);
            if EventGroup::from(rd::<GPtr<u8>>(p, 0x47C).byte_add(0x68)).has_event(ev.into()) != 0 {
                continue;
            }
            let q = rd::<GPtr<u8>>(r, 0xC);
            if !q.is_null() {
                entity_clean_up_old_reference(q.into(), r.byte_add(0xC));
            }
            clear(r);
            continue;
        }
        if rd::<u32>(r, 8) == 0 {
            continue;
        }
        let status = rd::<u32>(r, 0x10);
        if status == 5 || status == 4 {
            let cur = if status == 5 {
                Some(brain_task_store_get_task(p))
            } else {
                let grp = GPtr::from_addr(ped_groups_get_peds_group(p.addr() as u32) as usize);
                if grp.is_null() {
                    None
                } else {
                    Some(GPtr::<u8>::addr(pgi_get_task_script_command(grp.byte_add(0x30), rd::<GPtr<u8>>(r, 0xC))) as u32)
                }
            };
            if cur != Some(rd::<u32>(r, 8)) {
                PedScriptedTaskRecordData::from(r).flush();
            }
            continue;
        }
        let intel = rd::<GPtr<u8>>(p, 0x47C);
        let task = rd::<u32>(r, 8);
        if tm_get_active_task(intel.byte_add(4)).addr() as u32 == task {
            wr::<u32>(r, 0x10, 1);
            continue;
        }
        let mut a = PedIntelligence::from(intel).task_manager().primary_tasks().at(0).bits().read();
        if a == 0 {
            a = PedIntelligence::from(intel).task_manager().primary_tasks().at(1).bits().read();
            if a == 0 {
                a = PedIntelligence::from(intel).task_manager().primary_tasks().at(2).bits().read();
            }
        }
        if a == task || PedIntelligence::from(intel).task_manager().primary_tasks().at(3).bits().read() == task || PedIntelligence::from(intel).task_manager().primary_tasks().at(4).bits().read() == task {
            wr::<u32>(r, 0x10, 2);
            continue;
        }
        if crate::taskmgr::has_task_secondary(intel.byte_add(4).into(), GPtr::<u8>::from_addr(task as usize).into()) != 0 {
            wr::<u32>(r, 0x10, 6);
        } else {
            PedScriptedTaskRecordData::from(r).flush();
        }
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_PED_INTELLIGENCE_CONSTRUCTOR,
    HOOK_PED_INTELLIGENCE_DESTRUCTOR,
    HOOK_PED_INTELLIGENCE_PROCESS,
    HOOK_PED_INTELLIGENCE_PROCESS_FIRST,
    HOOK_PED_INTELLIGENCE_CLEAR_TASKS,
    HOOK_PED_INTELLIGENCE_FLUSH_IMMEDIATELY,
    HOOK_PED_INTELLIGENCE_PROCESS_AFTER_PROC_COL,
    HOOK_PED_INTELLIGENCE_PROCESS_AFTER_PRE_RENDER,
    HOOK_PED_INTELLIGENCE_FLUSH_INTELLIGENCE,
    HOOK_PED_INTELLIGENCE_RECORD_EVENT_FOR_SCRIPT,
    HOOK_PED_INTELLIGENCE_LOOK_AT_INTERESTING_ENTITIES,
    HOOK_PED_INTELLIGENCE_PROCESS_STATIC_COUNTER,
    HOOK_PED_INTELLIGENCE_GET_PED_FOV_RANGE,
    HOOK_PED_INTELLIGENCE_IS_IN_SEEING_RANGE,
    HOOK_PLAYER_RELATIONSHIP_RECORDER_RECORD_RELATIONSHIP_WITH_PLAYER,
    HOOK_PED_INTELLIGENCE_RESTORE_PED_DECISION_MAKER_TYPE,
    HOOK_PED_INTELLIGENCE_IS_RESPONDING_TO_EVENT,
    HOOK_INTEL_ARE_FRIENDS,
    HOOK_PED_INTELLIGENCE_IS_PED_GOING_FOR_CAR_DOOR,
    HOOK_PED_INTELLIGENCE_CAN_SEE_ENTITY_WITH_LIGHTS,
    HOOK_PED_INTELLIGENCE_SET_TASK_DUCK_SECONDARY,
    HOOK_PED_INTELLIGENCE_CLEAR_TASK_DUCK_SECONDARY,
    HOOK_SCRIPTED_TASK_RECORD_PROCESS_PORT,
];
