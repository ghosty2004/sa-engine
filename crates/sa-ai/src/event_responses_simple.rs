//! The short `CEventHandler::Compute*Response` functions (batch `intro-ai-2`) and the static helpers they share
//! (`RegisterKill`, `IsKillTaskAppropriate`). Ported from the 1.0 US bytes (gta-reversed `EventHandler.cpp` as a
//! reading aid; the bytes win: several responses leave +0x24 untouched where gta-reversed writes NULL, and a few
//! constructors are inlined). Unverified (docs/verify/HOWTO.md).
//!
//! `CEventHandler`: +0 the ped, +0x24 the event response task, +0x2C a "say" task, +0x30 the physical response
//! task. Every response is `thiscall (event, active, simplest)`, `ret 0xC`. Event +0xE is the response task type
//! (i16). A failed task allocation writes NULL where the original writes the response.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::investigate_disturbance_ctor;
use crate::bindings::simple_dead_ctor;
use crate::bindings::car_drive_mission_flee_scene_ctor;
use crate::bindings::compute_knock_off_bike_response;
use sa_world::bindings::duck_ctor;
use sa_world::bindings::fall_and_get_up_ctor2;
use sa_world::bindings::flee_point_ctor;
use crate::bindings::get_up_and_stand_still_ctor;
use crate::bindings::police_pursuit_ctor;
use sa_world::bindings::smart_flee_point_ctor;
use crate::bindings::steal_car_ctor;
use crate::bindings::task_is_go_to_task;
use crate::bindings::use_attractor_ctor;
use sa_pop::bindings::vehicle_is_driver;
use crate::bindings::walk_round_object_ctor;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::general_random_int_in_range;
use sa_world::bindings::stats_increment_stat;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::attractor_manager_has_empty_slot;
use sa_world::bindings::darkel_register_kill_by_player;
use sa_world::bindings::die_ctor;
use sa_world::bindings::dive_from_attached_ctor;
use sa_world::bindings::get_ped_attractor_manager;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::intel_find_task_by_type;
use sa_world::bindings::intel_get_task_duck;
use crate::bindings::interesting_events_add;
use sa_world::bindings::kill_ped_on_foot_ctor;
use sa_world::bindings::ped_restart_non_partial_anims;
use sa_world::bindings::ped_say;
use sa_world::bindings::seek_entity_standard_ctor;
use sa_world::bindings::smart_flee_entity_ctor;
use crate::bindings::task_simple_ctor;
use sa_world::bindings::wander_get_wander_task_by_ped_type;
use sa_world::bindings::weapon_is_type_melee;
use crate::bindings::gang_join_respond_ctor;
use crate::bindings::pass_object_ctor;
use crate::bindings::wait_area_ctor as wait_until_area_codes_match_ctor;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::task_use_effect_ctor as use_effect_ctor;
use sa_world::bindings::wanted_set_wanted_level_no_drop;
use sa_world::views::Ped;
use crate::views::EventVehicleDied;
use crate::views::EventSexyVehicle;
use crate::views::EventSeenCop;
use crate::views::EventPotentialWalkIntoObject;
use crate::views::EventPotentialWalkIntoFire;
use crate::views::EventPedToFlee;
use crate::views::EventPassObject;
use crate::views::EventObjectCollision;
use crate::views::EventInteriorUseInfo;
use crate::views::EventDeath;
use crate::views::EventDanger;
use crate::views::EventCopCarBeingStolen;
use crate::views::EventAttractor;
use crate::views::EventAreaCodes;
use crate::views::EventAcquaintancePedHateBadlyLit;
use crate::views::EventAcquaintancePed;
use sa_core::views::Entity;
use sa_core::mvpb_app::INTERESTING_EVENTS;
use crate::globals::SEEK_B;
use crate::globals::SEEK_C;
use crate::globals::SEEK_A;
use crate::globals::FLEE_POINT_A;
use crate::globals::FLEE_TIME;
use sa_pop::globals::FLEE_PERIOD;
use sa_world::views::Vehicle;
orig! {
    /// `CEvent::GetEventType` (vtable +4)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetSourceEntity` (vtable +0x28)
    fn v_event_source(e: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x28 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CDarkel::RegisterKillNotByPlayer(const CPed*, eWeaponType)` (0x43D210, cdecl)
    fn darkel_register_kill_not_by_player(ped: GPtr<u8>, w: u32) = cdecl 0x43D210 => unported;
    /// `CPedGroups::RegisterKillByPlayer(CPed*, CPlayerPed*)` (0x5F7E30, cdecl; reached by a tail jump with the
    /// caller's own arguments)
    fn ped_groups_register_kill_by_player(ped: GPtr<u8>, killer: GPtr<u8>, w: u32, head: u32) = cdecl 0x5F7E30 => unported;
    /// `CTaskSimpleDuck::RestartTask(CPed*)` (0x692390, `ret 4`)
    fn duck_restart_task(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x692390 => unported;
    /// `FUN_004ace80(CPed*)` (thiscall on the event, `ret 4`; result unused here)
    fn object_collision_4ace80(e: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x4ACE80 => unported;
    fn prostitute_solicit_ctor(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x661A60 => unported;
    fn player_on_fire_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x633560 => unported;
    fn complex_on_fire_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x633390 => unported;
    fn in_water_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x6350D0 => unported;
    fn interior_use_info_ctor(t: GPtr<u8>, a: u32, b: u32, c: u32, d: u32) -> GPtr<u8> = thiscall 0x675A50 => unported;
    fn walk_round_fire_ctor(t: GPtr<u8>, ms: i32, pos: GPtr<u8>, radius: u32, target: GPtr<u8>) -> GPtr<u8> = thiscall 0x655720 => unported;
    fn extinguish_fires_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x6975C0 => unported;
}

sa_core::globals! {
    list GLOBALS;
    pub(crate) static FLEE_POINT_B @ 0x86F64C: u32 = 0xF4240;
    pub(crate) static SMART_FLEE_POINT_B @ 0x86F66C: u32 = 0xF4240;
}

const PLAYERS: usize = 0xB7CD98;
/// The flee tasks' default arguments (data / static-initialised globals, passed as the original reads them).
const FLEE_SAFE_DIST: usize = 0xC18CEC;
const FLEE_SHIFT: usize = 0xC18CF0;
const SMART_FLEE_POINT_A: usize = 0xC18CE8;
/// Vtables of the constructors the original inlines
const VT_SAY_LIKE: u32 = 0x85A1DC;
const VT_ATTRACTOR_RUN: u32 = 0x85B904;
const VT_ATTRACTOR_SPRINT: u32 = 0x85B930;
const VT_STAND_STILL_ESCALATOR: u32 = 0x85B8DC;
/// "CompSexyVehResp"-style look-at names
const S_SEXY_VEHICLE: u32 = 0x85BA14;

use sa_core::field::gr32 as gu;

fn ped(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    GPtr::<u8>::from(event_handler.ped().read())
}

fn intel(p: GPtr<u8>) -> GPtr<u8> {
    rd::<GPtr<u8>>(p, 0x47C)
}

fn task_type(e: GPtr<u8>) -> i32 {
    i32::from(rd::<i16>(e, 0xE))
}

use sa_world::world::cworld::in_vehicle;
use crate::views::TaskManager;
use crate::views::EventHandler;
use sa_core::view::View;
use sa_anim::ik::G_IK_CHAIN_MAN;
use sa_core::rdata;
fn new_task(size: u32, ctor: impl FnOnce(GPtr<u8>) -> GPtr<u8>) -> GPtr<u8> {
    let t = task_new(size);
    if t.is_null() { t } else { ctor(t) }
}

fn set(this: GPtr<u8>, t: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    event_handler.event_response_task().set_raw(t);
}

fn smart_flee_default(other: GPtr<u8>) -> GPtr<u8> {
    new_task(0x40, |t| smart_flee_entity_ctor(t, other, 0, f32::from_bits(gu(FLEE_SAFE_DIST)), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT)))
}

fn kill_on_foot(other: GPtr<u8>) -> GPtr<u8> {
    new_task(0x38, |t| kill_ped_on_foot_ctor(t, other, -1, 0, 0, 0, 1))
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeObjectCollisionResponse` (0x4B92B0). With a go-to `simplest` and a move state (+0xE) other
    /// than 1: `FUN_004ace80(event, ped)` (result unused), then with the object (+0x14) `CTaskComplexWalkRoundObject(ms,
    /// simplest +0xC, object)`. Else no write.
    #[hook(addr = 0x4b92b0, conv = thiscall, name = "CEventHandler::ComputeObjectCollisionResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_object_collision_response(self, e: GPtr<u8>, _active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_object_collision = EventObjectCollision::from(e);
        if simplest.is_null() || task_is_go_to_task(simplest) == 0 {
            return;
        }
        let ms = i32::from(event_object_collision.move_state().read());
        if ms == 1 {
            return;
        }
        let obj = GPtr::<u8>::from(event_object_collision.object().read());
        object_collision_4ace80(e, ped(self.ptr()));
        if obj.is_null() {
            return;
        }
        set(self.ptr(), new_task(0x54, |t| walk_round_object_ctor(t, ms, simplest.byte_add(0xC), obj)));
    }
}

/// `CEventHandler::RegisterKill(const CPed*, const CEntity*, eWeaponType, bool)` (0x4B9340, static cdecl). Nothing
/// without the ped. A player ped killer other than the ped: the focused player's +0x140 (money) += 10 and +0x148
/// += 5.0 (x87), `CDarkel::RegisterKillByPlayer(ped, weapon, headShot, killer +0x598)`, then (tail jump with the
/// same arguments) `CPedGroups::RegisterKillByPlayer`. A vehicle killer that is the player's vehicle:
/// `CStats::IncrementStat(0x79, 1.0)`. Otherwise (and without a killer) `CDarkel::RegisterKillNotByPlayer(ped,
/// weapon)`.
#[hook(addr = 0x4b9340, conv = cdecl, name = "CEventHandler::RegisterKill", expect = "57 8B 7C 24 08",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn handler_register_kill(p: GPtr<u8>, killer: GPtr<u8>, weapon: u32, head_shot: u32) {
    let entity = Entity::from(killer);
    if p.is_null() {
        return;
    }
    if !killer.is_null() {
        if entity.info().kind().get() == 3 && ped_is_player(killer) != 0 && killer != p {
            let pl = GPtr::<u8>::from_addr(PLAYERS + 0x190 * usize::from(sa_world::world::cworld::PLAYER_IN_FOCUS.get()));
            wr::<u32>(pl, 0x140, rd::<u32>(pl, 0x140).wrapping_add(10));
            wr::<f32>(pl, 0x148, f32_of(x(rd::<f32>(pl, 0x148)).fadd_m(rdata::FIVE.get())));
            darkel_register_kill_by_player(p, weapon, head_shot, rd::<u32>(killer, 0x598));
            ped_groups_register_kill_by_player(p, killer, weapon, head_shot);
            return;
        }
        if entity.info().kind().get() == 2 && killer == find_player_vehicle(-1, 0) {
            stats_increment_stat(0x79, 1.0);
            return;
        }
    }
    darkel_register_kill_not_by_player(p, weapon);
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeDeathResponse` (0x4B9400): +0x24 = `CTaskSimpleDead(event +0x10, event +0xC)`. The bool
    /// is the event's byte stored over the low byte of the event argument slot and pushed as that whole dword (its upper
    /// bytes are the event pointer's), as the original.
    #[hook(addr = 0x4b9400, conv = thiscall, name = "CEventHandler::ComputeDeathResponse", expect = "6A FF 68 4B A9 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_death_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_death = EventDeath::from(e);
        let time = event_death.death_time_in_ms().read();
        let b = (e.addr() as u32 & 0xFFFF_FF00) | u32::from(event_death.drowning().read_raw());
        set(self.ptr(), new_task(0x10, |t| simple_dead_ctor(t, time, b)));
    }

    /// `CEventHandler::ComputeReviveResponse` (0x4B97B0): the ped: health (+0x540) = 100.0, +0x1C |= 1, +0x470 &=
    /// ~0x10 and ~0x80000000, +0x474 &= ~0x100, state (+0x530) = 1, +0x40 &= ~0x20000000, `RestartNonPartialAnims`.
    /// +0x24 = `CTaskComplexGetUpAndStandStill`; +0x2C = an inlined 0x1C-byte simple task (`CTaskSimple` constructor,
    /// vtable 0x85A1DC, +8 = 0xB3, +0xC = -1, +0x10 / +0x14 = 0, bytes +0x18 / +0x19 = 0). With no primary tasks in
    /// slots 3 and 4 (intelligence +0x10 / +0x14): `SetTask(GetWanderTaskByPedType(ped), 4, false)`.
    #[hook(addr = 0x4b97b0, conv = thiscall, name = "CEventHandler::ComputeReviveResponse", expect = "6A FF 68 C6 A9 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_revive_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        wr::<u32>(ped(self.ptr()), 0x540, 0x42C8_0000);
        let p = ped(self.ptr());
        wr::<u32>(p, 0x1C, rd::<u32>(p, 0x1C) | 1);
        wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) & !0x10);
        wr::<u32>(p, 0x470, rd::<u32>(p, 0x470) & 0x7FFF_FFFF);
        wr::<u32>(p, 0x474, rd::<u32>(p, 0x474) & !0x100);
        wr::<u32>(p, 0x530, 1);
        wr::<u32>(p, 0x40, rd::<u32>(p, 0x40) & !0x2000_0000);
        ped_restart_non_partial_anims(ped(self.ptr()));
        set(self.ptr(), new_task(0xC, get_up_and_stand_still_ctor));
        let t = task_new(0x1C);
        if !t.is_null() {
            task_simple_ctor(t);
            wr::<u32>(t, 0, VT_SAY_LIKE);
            wr::<u32>(t, 8, 0xB3);
            wr::<i32>(t, 0xC, -1);
            wr::<u32>(t, 0x10, 0);
            wr::<u32>(t, 0x14, 0);
            wr::<u8>(t, 0x18, 0);
            wr::<u8>(t, 0x19, 0);
        }
        self.say_task().write(t.into());
        let p = ped(self.ptr());
        let i = intel(p);
        if rd::<u32>(i, 0x10) == 0 && rd::<u32>(i, 0x14) == 0 {
            let w = wander_get_wander_task_by_ped_type(p);
            TaskManager::from(i.byte_add(4)).set_task(w.into(), 4, 0);
        }
    }

    /// `CEventHandler::ComputeSexyVehicleResponse` (0x4B9AA0): with the vehicle (+0xC): `g_InterestingEvents.Add(8,
    /// vehicle)`, +0x24 = `CTaskSimpleStandStill(5000, false, false, 8.0)`, `LookAt(0x85BA14, ped, vehicle, 5000, -1,
    /// NULL, true, 0.25, 500, 3, false)`.
    #[hook(addr = 0x4b9aa0, conv = thiscall, name = "CEventHandler::ComputeSexyVehicleResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_sexy_vehicle_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_sexy_vehicle = EventSexyVehicle::from(e);
        let veh = GPtr::<u8>::from(event_sexy_vehicle.vehicle().read());
        if veh.is_null() {
            return;
        }
        interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 8, veh);
        set(self.ptr(), new_task(0x20, |t| stand_still_ctor(t, 5000, 0, 0, f32::from_bits(0x4100_0000))));
        ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(S_SEXY_VEHICLE as usize), ped(self.ptr()), veh, 5000, (-1i32 as u32) as i32, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 500, 3, 0);
    }

    /// `CEventHandler::ComputePedToFleeResponse` (0x4B9B50): with the ped (+0xC): `CPed::Say(0x45, 0, 1.0, 0, 0, 0)`,
    /// +0x24 = `CTaskComplexSmartFleeEntity(ped, true, 100.0, -1, <period>, <shift>)`.
    #[hook(addr = 0x4b9b50, conv = thiscall, name = "CEventHandler::ComputePedToFleeResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_ped_to_flee_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_ped_to_flee = EventPedToFlee::from(e);
        let other = GPtr::<u8>::from(event_ped_to_flee.ped().read());
        if other.is_null() {
            return;
        }
        ped_say(ped(self.ptr()), 0x45, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        set(self.ptr(), new_task(0x40, |t| smart_flee_entity_ctor(t, other, 1, f32::from_bits(0x42C8_0000), u32::MAX, FLEE_PERIOD.get(), gu(FLEE_SHIFT))));
    }

    /// `CEventHandler::ComputeAttractorResponse` (0x4B9BE0): event +0x14 the effect, +0x18 the entity. An event of type
    /// 0x1B without an entity: nothing. Task 200: NULL. Task 0xE9: `HasEmptySlot(effect, entity)` on the attractor
    /// manager → `CTaskComplexUseEffect(effect, entity)`, else NULL. Others: nothing.
    #[hook(addr = 0x4b9be0, conv = thiscall, name = "CEventHandler::ComputeAttractorResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_attractor_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_attractor = EventAttractor::from(e);
        let effect = event_attractor.f2d_effect().read();
        let entity = GPtr::<u8>::from(event_attractor.entity().read());
        if v_event_type(e) == 0x1B && entity.is_null() {
            return;
        }
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0xE9 => {
                let m = get_ped_attractor_manager();
                if attractor_manager_has_empty_slot(m, effect, entity) == 0 {
                    set(self.ptr(), GPtr::NULL);
                } else {
                    set(self.ptr(), new_task(0x24, |t| use_effect_ctor(t, effect, entity)));
                }
            }
            _ => {}
        }
    }

    /// `CEventHandler::ComputePedThreatBadlyLitResponse` (0x4B9C90): with the ped (+0x14): task 200 → NULL; 0x3A7 →
    /// `CTaskComplexInvestigateDisturbance(&event +0x1C, ped)`; others: nothing.
    #[hook(addr = 0x4b9c90, conv = thiscall, name = "CEventHandler::ComputePedThreatBadlyLitResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_ped_threat_badly_lit_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_acquaintance_ped_hate_badly_lit = EventAcquaintancePedHateBadlyLit::from(e);
        let other = GPtr::<u8>::from(event_acquaintance_ped_hate_badly_lit.acquaintance_ped().read());
        if other.is_null() {
            return;
        }
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x3A7 => set(self.ptr(), new_task(0x1C, |t| investigate_disturbance_ctor(t, e.byte_add(0x1C), other))),
            _ => {}
        }
    }

    /// `CEventHandler::ComputePedSoundQuietResponse` (0x4B9D40): with a source entity (vtable +0x28): task 200 → NULL;
    /// 0x3A7 → `CTaskComplexInvestigateDisturbance(&event +0x20, source)` (the source read again); others: nothing.
    #[hook(addr = 0x4b9d40, conv = thiscall, name = "CEventHandler::ComputePedSoundQuietResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_ped_sound_quiet_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        if v_event_source(e).is_null() {
            return;
        }
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x3A7 => set(self.ptr(), new_task(0x1C, |t| investigate_disturbance_ctor(t, e.byte_add(0x20), v_event_source(e)))),
            _ => {}
        }
    }
}

/// The closest-free-scripted-attractor tasks: the base constructor (`false`), then for the run / sprint variants the
/// inlined derived constructor (vtable and +0xC move state).
fn use_attractor(vt: Option<(u32, u32)>) -> GPtr<u8> {
    let t = task_new(0x10);
    if t.is_null() {
        return t;
    }
    use_attractor_ctor(t, 0);
    if let Some((vt, ms)) = vt {
        wr::<u32>(t, 0, vt);
        wr::<u32>(t, 0xC, ms);
    }
    t
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputePedFriendResponse` (0x4B9DD0): task 200 → NULL; 0x102 / 0x105 / 0x106 → the
    /// closest-free-scripted-attractor task (walk / run (move state 6) / sprint (7)); 0x51D → unless the ped has a task
    /// 0x51D or is in a vehicle, `CTaskComplexProstituteSolicit(event +0x14)`; others: nothing.
    #[hook(addr = 0x4b9dd0, conv = thiscall, name = "CEventHandler::ComputePedFriendResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_ped_friend_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_acquaintance_ped = EventAcquaintancePed::from(e);
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x102 => set(self.ptr(), use_attractor(None)),
            0x105 => set(self.ptr(), use_attractor(Some((VT_ATTRACTOR_RUN, 6)))),
            0x106 => set(self.ptr(), use_attractor(Some((VT_ATTRACTOR_SPRINT, 7)))),
            0x51D => {
                if !intel_find_task_by_type(intel(ped(self.ptr())), 0x51D).is_null() || in_vehicle(ped(self.ptr())) {
                    return;
                }
                let other = GPtr::<u8>::from(event_acquaintance_ped.acquaintance_ped().read());
                set(self.ptr(), new_task(0x30, |t| prostitute_solicit_ctor(t, other)));
            }
            _ => {}
        }
    }

    /// `CEventHandler::ComputeVehicleToStealResponse` (0x4B9F80): on foot with the vehicle (+0xC):
    /// `CTaskComplexStealCar(vehicle)`.
    #[hook(addr = 0x4b9f80, conv = thiscall, name = "CEventHandler::ComputeVehicleToStealResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_vehicle_to_steal_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        if in_vehicle(ped(self.ptr())) {
            return;
        }
        let veh = rd::<GPtr<u8>>(e, 0xC);
        if veh.is_null() {
            return;
        }
        set(self.ptr(), new_task(0x20, |t| steal_car_ctor(t, veh)));
    }

    /// `CEventHandler::ComputeVehicleDiedResponse` (0x4BA8B0): with the vehicle (+0xC): the ped's +0x40 |= 0x20000000,
    /// health (+0x540) = 0. In a bike-like vehicle (+0x590 == 9 or +0x594 == 2) → `ComputeKnockOffBikeResponse(event,
    /// active, simplest)`; else +0x24 = `CTaskComplexDie(0x33, 0, 0xF, 4.0, 0, 0, 0, 0, 0)`.
    #[hook(addr = 0x4ba8b0, conv = thiscall, name = "CEventHandler::ComputeVehicleDiedResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_vehicle_died_response(self, e: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_vehicle_died = EventVehicleDied::from(e);
        if GPtr::<u8>::from(event_vehicle_died.vehicle().read()).is_null() {
            return;
        }
        wr::<u32>(ped(self.ptr()), 0x40, rd::<u32>(ped(self.ptr()), 0x40) | 0x2000_0000);
        wr::<u32>(ped(self.ptr()), 0x540, 0);
        let p = ped(self.ptr());
        if in_vehicle(p) {
            let veh = rd::<GPtr<u8>>(p, 0x58C);
            if !veh.is_null() && (Vehicle::from(veh).kind().raw().read() == 9 || Vehicle::from(veh).sub_kind().raw().read() == 2) {
                compute_knock_off_bike_response(self.ptr(), e, active, simplest);
                return;
            }
        }
        set(self.ptr(), new_task(0x28, |t| die_ctor(t, 0x33, 0, 0xF, f32::from_bits(0x4080_0000), f32::from_bits(0), 0, 0, 0, 0)));
    }
}

impl EventHandler {
    fn health_response(self, e: GPtr<u8>) {
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x201 => set(self.ptr(), new_task(0x24, |t| dive_from_attached_ctor(t, 0))),
            _ => {}
        }
    }
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeLowHealthResponse` (0x4BA990): task 200 → NULL; 0x201 →
    /// `CTaskComplexDiveFromAttachedEntityAndGetUp(0)`; others: nothing.
    #[hook(addr = 0x4ba990, conv = thiscall, name = "CEventHandler::ComputeLowHealthResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_low_health_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        self.health_response(e);
    }

    /// `CEventHandler::ComputeReallyLowHealthResponse` (0x4BAA30): the same code as `ComputeLowHealthResponse`.
    #[hook(addr = 0x4baa30, conv = thiscall, name = "CEventHandler::ComputeReallyLowHealthResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_really_low_health_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        self.health_response(e);
    }
}

impl EventHandler {
    fn anger_response(self, e: GPtr<u8>) {
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x1AB => set(self.ptr(), new_task(0x28, |t| duck_ctor(t, 0, 0xE0FF, -1i32 as u32))),
            0x38F => set(self.ptr(), new_task(0x40, |t| {
                let player = find_player_ped(-1);
                smart_flee_entity_ctor(t, player, 0, f32::from_bits(gu(FLEE_SAFE_DIST)), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT))
            })),
            0x3E8 => set(self.ptr(), new_task(0x38, |t| {
                let player = find_player_ped(-1);
                kill_ped_on_foot_ctor(t, player, -1, 0, 0, 0, 1)
            })),
            _ => {}
        }
    }
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeLowAngerAtPlayerResponse` (0x4BAAD0): task 200 → NULL; 0x1AB → `CTaskSimpleDuck(0, 0xE0FF,
    /// -1)`; 0x38F → smart flee from `FindPlayerPed(-1)` (defaults); 0x3E8 → `CTaskComplexKillPedOnFoot(player, -1, 0, 0,
    /// 0, true)` (the player looked up after the allocation); others: nothing.
    #[hook(addr = 0x4baad0, conv = thiscall, name = "CEventHandler::ComputeLowAngerAtPlayerResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_low_anger_at_player_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        self.anger_response(e);
    }

    /// `CEventHandler::ComputeHighAngerAtPlayerResponse` (0x4BAC10): the same code as the low-anger response.
    #[hook(addr = 0x4bac10, conv = thiscall, name = "CEventHandler::ComputeHighAngerAtPlayerResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_high_anger_at_player_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        self.anger_response(e);
    }

    /// `CEventHandler::ComputeOnFireResponse` (0x4BAD50): a player without a secondary task in slot 4 → +0x30 (the
    /// physical response) = `CTaskSimplePlayerOnFire`; a player with one: nothing; another ped → +0x24 =
    /// `CTaskComplexOnFire`.
    #[hook(addr = 0x4bad50, conv = thiscall, name = "CEventHandler::ComputeOnFireResponse", expect = "6A FF 68 96 AC 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_on_fire_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        if ped_is_player(ped(self.ptr())) != 0 {
            if TaskManager::from(intel(ped(self.ptr())).byte_add(4)).get_task_secondary(4).is_some() {
                return;
            }
            self.partial_anim_task().write(new_task(0x18, player_on_fire_ctor).into());
            return;
        }
        set(self.ptr(), new_task(0xC, complex_on_fire_ctor));
    }

    /// `CEventHandler::ComputeWaterCannonResponse` (0x4BAE30): `Say(0x158, 0, 1.0, 0, 0, 0)`; +0x24 =
    /// `CTaskComplexFallAndGetUp(ComputePedHitSide(ped, &event +0x18), 0)`; `ApplyMoveForce((0, 0, 2 * timeStep))`; move
    /// speed x / y = `(event +0x18 / +0x1C * k + speed) * 0.5` (x87, stored f32); the 2D speed (`fsqrt`) above the cap
    /// scales both by `cap / length`.
    #[hook(addr = 0x4bae30, conv = thiscall, name = "CEventHandler::ComputeWaterCannonResponse", expect = "6A FF 68 AB AC 83 00",
           this = "CEventHandler", route = "L2", hazards = "x87-transcendental", recs = "grove-walk")]
    pub fn compute_water_cannon_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let dir = e.byte_add(0x18);
        ped_say(ped(self.ptr()), 0x158, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        let side = crate::bindings::compute_ped_hit_side_pos(ped(self.ptr()), dir);
        set(self.ptr(), new_task(0x18, |t| fall_and_get_up_ctor2(t, side as u32, 0)));
        let ts = x(sa_core::timer::TIME_STEP.get());
        physical_apply_move_force(ped(self.ptr()), sa_math::vector::CVector::new(0.0, 0.0, f32_of(ts.fadd(ts))));
        let k = rdata::THREE_FIFTHS.get();
        let half = rdata::HALF.get();
        for (o, d) in [(0x44isize, 0isize), (0x48, 4)] {
            let p = ped(self.ptr());
            wr::<f32>(p, o, f32_of(x(rd::<f32>(dir, d)).fmul_m(k).fadd_m(rd::<f32>(p, o)).fmul_m(half)));
        }
        let p = ped(self.ptr());
        let vx = x(rd::<f32>(p, 0x44));
        let vy = x(rd::<f32>(p, 0x48));
        let len = vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt();
        let cap = rdata::ONE_FIFTH.get();
        if len.fcom(x(cap)).test_any(0x41) {
            return;
        }
        let s = len.fdivr(x(cap));
        wr::<f32>(p, 0x44, f32_of(s.fmul_m(rd::<f32>(p, 0x44))));
        let p = ped(self.ptr());
        wr::<f32>(p, 0x48, f32_of(s.fmul_m(rd::<f32>(p, 0x48))));
    }

    /// `CEventHandler::ComputeInWaterResponse` (0x4BAF80): +0x24 = `CTaskComplexInWater`.
    #[hook(addr = 0x4baf80, conv = thiscall, name = "CEventHandler::ComputeInWaterResponse", expect = "6A FF 68 CB AC 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_in_water_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        set(self.ptr(), new_task(0xC, in_water_ctor));
    }

    /// `CEventHandler::ComputeInteriorUseInfoResponse` (0x4BAFE0): +0x24 = `CTaskInteriorUseInfo(event +0xC, +0x10,
    /// +0x14, byte +0x18)`.
    #[hook(addr = 0x4bafe0, conv = thiscall, name = "CEventHandler::ComputeInteriorUseInfoResponse", expect = "6A FF 68 EB AC 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_interior_use_info_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_interior_use_info = EventInteriorUseInfo::from(e);
        set(self.ptr(), new_task(0x1C, |t| {
            interior_use_info_ctor(t, event_interior_use_info.interior_info().bits().read(), event_interior_use_info.interior().bits().read(), event_interior_use_info.action_anim_time().read(), u32::from(event_interior_use_info.loop_action().read() as u8))
        }));
    }

    /// `CEventHandler::ComputePassObjectResponse` (0x4BB0C0): +0x24 = `CTaskComplexPassObject(event +0xC, byte +0x10)`.
    #[hook(addr = 0x4bb0c0, conv = thiscall, name = "CEventHandler::ComputePassObjectResponse", expect = "6A FF 68 2B AD 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_pass_object_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_pass_object = EventPassObject::from(e);
        set(self.ptr(), new_task(0x30, |t| pass_object_ctor(t, GPtr::<u8>::from(event_pass_object.giver().read()), u32::from(event_pass_object.dont_pass_object().read_raw()))));
    }

    /// `CEventHandler::ComputePlayerWantedLevelResponse` (0x4BB280): +0x24 = `CTaskComplexPolicePursuit`.
    #[hook(addr = 0x4bb280, conv = thiscall, name = "CEventHandler::ComputePlayerWantedLevelResponse", expect = "6A FF 68 6B AD 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_player_wanted_level_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        set(self.ptr(), new_task(0x18, police_pursuit_ctor));
    }

    /// `CEventHandler::ComputeCopCarBeingStolenResponse` (0x4BB740): event +0xC the thief, +0x10 the vehicle; both set,
    /// the ped in that vehicle: +0x24 = `CTaskComplexLeaveCar(vehicle, 0, 0, true, false)`; a player thief gets
    /// `SetWantedLevelNoDrop(1)` on its wanted record (player data +0x480, `+0`; NULL without player data).
    #[hook(addr = 0x4bb740, conv = thiscall, name = "CEventHandler::ComputeCopCarBeingStolenResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_cop_car_being_stolen_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_cop_car_being_stolen = EventCopCarBeingStolen::from(e);
        let veh = GPtr::<u8>::from(event_cop_car_being_stolen.vehicle().read());
        let thief = GPtr::<u8>::from(event_cop_car_being_stolen.hijacker().read());
        if thief.is_null() || veh.is_null() {
            return;
        }
        let p = ped(self.ptr());
        if rd::<GPtr<u8>>(p, 0x58C) != veh || !in_vehicle(p) {
            return;
        }
        set(self.ptr(), new_task(0x34, |t| leave_car_ctor(t, veh, 0, 0, 1, 0)));
        if ped_is_player(thief) != 0 {
            let pd = Ped::from(thief).player_data().read();
            let wanted = if pd.is_null() { GPtr::NULL } else { rd::<GPtr<u8>>(pd, 0) };
            wanted_set_wanted_level_no_drop(wanted, 1);
        }
    }

    /// `CEventHandler::ComputeObjectCollisionPassiveResponse` (0x4BBB90): with the object (+0x14), on foot, move state
    /// (+0x18) not 1 and a go-to `simplest`: `CTaskComplexWalkRoundObject(ms, simplest +0xC, object)`.
    #[hook(addr = 0x4bbb90, conv = thiscall, name = "CEventHandler::ComputeObjectCollisionPassiveResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_object_collision_passive_response(self, e: GPtr<u8>, _active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_potential_walk_into_object = EventPotentialWalkIntoObject::from(e);
        let obj = GPtr::<u8>::from(event_potential_walk_into_object.object().read());
        if obj.is_null() || in_vehicle(ped(self.ptr())) {
            return;
        }
        let ms = event_potential_walk_into_object.move_state().read();
        if ms == 1 || simplest.is_null() || task_is_go_to_task(simplest) == 0 {
            return;
        }
        set(self.ptr(), new_task(0x54, |t| walk_round_object_ctor(t, ms, simplest.byte_add(0xC), obj)));
    }

    /// `CEventHandler::ComputeCarUpsideDownResponse` (0x4BBC30): in the event's vehicle (+0xC): +0x24 =
    /// `CTaskComplexLeaveCar(vehicle, 0, GetRandomNumberInRange(100, 400), true, false)` (the delay drawn after the
    /// allocation).
    #[hook(addr = 0x4bbc30, conv = thiscall, name = "CEventHandler::ComputeCarUpsideDownResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_car_upside_down_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let ev_veh = rd::<GPtr<u8>>(e, 0xC);
        let p = ped(self.ptr());
        if !in_vehicle(p) {
            return;
        }
        let veh = rd::<GPtr<u8>>(p, 0x58C);
        if veh.is_null() || veh != ev_veh {
            return;
        }
        set(self.ptr(), new_task(0x34, |t| {
            let delay = general_random_int_in_range(100, 400);
            leave_car_ctor(t, rd::<GPtr<u8>>(ped(self.ptr()), 0x58C), 0, delay, 1, 0)
        }));
    }

    /// `CEventHandler::ComputePotentialWalkIntoFireResponse` (0x4BBCD0): with a go-to `simplest` (target +0xC); event
    /// +0x14 the fire position, +0x24 its radius, +0x28 the move state. Task 200 → NULL; 0x202 →
    /// `CTaskComplexWalkRoundFire(ms, &pos, radius, &target)`; 0x38C → `CTaskComplexFleePoint(&pos, false, <defaults>)`;
    /// 0x38E → `CTaskComplexSmartFleePoint(&pos, false, <defaults>)`; others: nothing.
    #[hook(addr = 0x4bbcd0, conv = thiscall, name = "CEventHandler::ComputePotentialWalkIntoFireResponse", expect = "6A FF 68 21 AF 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_potential_walk_into_fire_response(self, e: GPtr<u8>, _active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_potential_walk_into_fire = EventPotentialWalkIntoFire::from(e);
        let radius = event_potential_walk_into_fire.radius().bits().read();
        let pos = e.byte_add(0x14);
        if simplest.is_null() || task_is_go_to_task(simplest) == 0 {
            return;
        }
        let target = simplest.byte_add(0xC);
        let ms = event_potential_walk_into_fire.move_state().read();
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x202 => set(self.ptr(), new_task(0x38, |t| walk_round_fire_ctor(t, ms, pos, radius, target))),
            0x38C => set(self.ptr(), new_task(0x3C, |t| flee_point_ctor(t, pos, 0, FLEE_POINT_A.get(), FLEE_POINT_B.get()))),
            0x38E => set(self.ptr(), new_task(0x44, |t| smart_flee_point_ctor(t, pos, 0, gu(SMART_FLEE_POINT_A), SMART_FLEE_POINT_B.get()))),
            _ => {}
        }
    }

    /// `CEventHandler::ComputeShotFiredWhizzedByResponse` (0x4BBE30): with a source entity (vtable +0x28): task 200 →
    /// NULL; task 0x137: an active duck task (`active`, type 0x19F, +0xE above -1) or else the intelligence's duck task
    /// (`GetTaskDuck(true)`, read up to three times, +0xE above -1) is restarted (`RestartTask(ped)`) and +0x24 = NULL;
    /// otherwise +0x24 = `CTaskSimpleDuck(1, GetRandomNumberInRange(3000, 5000), 1000)`. Others: nothing.
    #[hook(addr = 0x4bbe30, conv = thiscall, name = "CEventHandler::ComputeShotFiredWhizzedByResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_shot_fired_whizzed_by_response(self, e: GPtr<u8>, active: GPtr<u8>, _simplest: GPtr<u8>) {
        let ty = task_type(e);
        if v_event_source(e).is_null() {
            return;
        }
        match ty {
            200 => set(self.ptr(), GPtr::NULL),
            0x137 => {
                if !active.is_null() && v_task_type(active) == 0x19F && rd::<i16>(active, 0xE) > -1 {
                    duck_restart_task(active, ped(self.ptr()));
                    set(self.ptr(), GPtr::NULL);
                    return;
                }
                if !intel_get_task_duck(intel(ped(self.ptr())), 1).is_null()
                    && rd::<i16>(intel_get_task_duck(intel(ped(self.ptr())), 1), 0xE) > -1
                {
                    let p = ped(self.ptr());
                    let duck = intel_get_task_duck(intel(p), 1);
                    duck_restart_task(duck, p);
                    set(self.ptr(), GPtr::NULL);
                    return;
                }
                set(self.ptr(), new_task(0x28, |t| {
                    let time = general_random_int_in_range(3000, 5000);
                    duck_ctor(t, 1, time as u32, 1000)
                }));
            }
            _ => {}
        }
    }

    /// `CEventHandler::ComputeAreaCodesResponse` (0x4BBF50): with the ped (+0xC): +0x24 =
    /// `CTaskSimpleWaitUntilAreaCodesMatch(ped)`.
    #[hook(addr = 0x4bbf50, conv = thiscall, name = "CEventHandler::ComputeAreaCodesResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_area_codes_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_area_codes = EventAreaCodes::from(e);
        let other = GPtr::<u8>::from(event_area_codes.ped().read());
        if other.is_null() {
            return;
        }
        set(self.ptr(), new_task(0x24, |t| wait_until_area_codes_match_ctor(t, other)));
    }

    /// `CEventHandler::ComputeFireNearbyResponse` (0x4BBFB0): task 200 → NULL; 0x25C → `CTaskComplexExtinguishFires`;
    /// others: nothing.
    #[hook(addr = 0x4bbfb0, conv = thiscall, name = "CEventHandler::ComputeFireNearbyResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_fire_nearby_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x25C => set(self.ptr(), new_task(0x10, extinguish_fires_ctor)),
            _ => {}
        }
    }

    /// `CEventHandler::ComputeSeenCopResponse` (0x4BC050): with the cop (+0x14): task 200 → NULL; 0x38F → smart flee
    /// (defaults); 0x3E8 → `CTaskComplexKillPedOnFoot(cop, -1, 0, 0, 0, true)`; others: nothing.
    #[hook(addr = 0x4bc050, conv = thiscall, name = "CEventHandler::ComputeSeenCopResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_seen_cop_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_seen_cop = EventSeenCop::from(e);
        let cop = GPtr::<u8>::from(event_seen_cop.acquaintance_ped().read());
        if cop.is_null() {
            return;
        }
        match task_type(e) {
            200 => set(self.ptr(), GPtr::NULL),
            0x38F => set(self.ptr(), smart_flee_default(cop)),
            0x3E8 => set(self.ptr(), kill_on_foot(cop)),
            _ => {}
        }
    }

    /// `CEventHandler::ComputeOnEscalatorResponse` (0x4BC150): +0x24 = an inlined stand-still task
    /// (`CTaskSimpleStandStill(0, true, false, 8.0)`, then vtable 0x85B8DC).
    #[hook(addr = 0x4bc150, conv = thiscall, name = "CEventHandler::ComputeOnEscalatorResponse", expect = "6A FF 68 BB AF 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_on_escalator_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let t = task_new(0x20);
        if !t.is_null() {
            stand_still_ctor(t, 0, 1, 0, f32::from_bits(0x4100_0000));
            wr::<u32>(t, 0, VT_STAND_STILL_ESCALATOR);
        }
        set(self.ptr(), t);
    }

    /// `CEventHandler::ComputeDontJoinGroupResponse` (0x4BC1D0): +0x24 = `CTaskComplexGangJoinRespond(false)`.
    #[hook(addr = 0x4bc1d0, conv = thiscall, name = "CEventHandler::ComputeDontJoinGroupResponse", expect = "6A FF 68 DB AF 83 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_dont_join_group_response(self, _e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        set(self.ptr(), new_task(0x14, |t| gang_join_respond_ctor(t, 0)));
    }

    /// `CEventHandler::ComputeDangerResponse` (0x4BC230): with the source (+0x14): task 0x2D6 in a vehicle → as its
    /// driver `CTaskComplexCarDriveMissionFleeScene(vehicle)`, else NULL; on foot (and task 0x38F) → smart flee `(source,
    /// true, 100000.0, <time>, <period>, <shift>)`; others: nothing.
    #[hook(addr = 0x4bc230, conv = thiscall, name = "CEventHandler::ComputeDangerResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_danger_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_danger = EventDanger::from(e);
        let src = GPtr::<u8>::from(event_danger.danger_from().read());
        if src.is_null() {
            return;
        }
        let flee = || new_task(0x40, |t| smart_flee_entity_ctor(t, src, 1, f32::from_bits(0x47C3_5000), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT)));
        match task_type(e) {
            0x2D6 => {
                let p = ped(self.ptr());
                if !in_vehicle(p) {
                    set(self.ptr(), flee());
                    return;
                }
                if vehicle_is_driver(rd::<GPtr<u8>>(p, 0x58C), p) == 0 {
                    set(self.ptr(), GPtr::NULL);
                    return;
                }
                set(self.ptr(), new_task(0x2C, |t| car_drive_mission_flee_scene_ctor(t, rd::<GPtr<u8>>(ped(self.ptr()), 0x58C))));
            }
            0x38F => set(self.ptr(), flee()),
            _ => {}
        }
    }
}

/// `CEventHandler::IsKillTaskAppropriate(CPed* ped, CPed* other, const CEvent&)` (0x4BC3E0, static cdecl): 1 for a
/// mission ped (+0x484 == 2); else the current weapons (`+0x5A0 + 0x1C * slot(+0x718)`) decide: 0 when the ped's is
/// melee and the other's is not, else 1 (the NULL checks on the two weapon addresses are kept).
#[hook(addr = 0x4bc3e0, conv = cdecl, name = "CEventHandler::IsKillTaskAppropriate", expect = "8B 44 24 04 90 90",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn handler_is_kill_task_appropriate(p: GPtr<u8>, other: GPtr<u8>, _e: GPtr<u8>) -> u8 {
    let p_ped = Ped::from(p);
    if p_ped.created_by().read() == 2 {
        return 1;
    }
    let weapon = |q: GPtr<u8>| q.byte_add(0x5A0 + 0x1C * isize::from(rd::<i8>(q, 0x718)));
    let mine = weapon(p);
    let theirs = weapon(other);
    if theirs.is_null() {
        return 1;
    }
    if mine.is_null() {
        return 0;
    }
    if weapon_is_type_melee(mine) != 0 && weapon_is_type_melee(theirs) == 0 {
        return 0;
    }
    1
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputePedToChaseResponse` (0x4C1910): with the ped (+0xC): +0x24 =
    /// `CTaskComplexSeekEntity<CEntitySeekPosCalculatorStandard>(ped, 30000, 1000, <defaults>, true, true)`.
    #[hook(addr = 0x4c1910, conv = thiscall, name = "CEventHandler::ComputePedToChaseResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_ped_to_chase_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let other = rd::<GPtr<u8>>(e, 0xC);
        if other.is_null() {
            return;
        }
        set(self.ptr(), new_task(0x4C, |t| seek_entity_standard_ctor(t, other, 30000, 1000, f32::from_bits(SEEK_A.get()), SEEK_B.get(), SEEK_C.get(), 1, 1)));
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_EVENT_HANDLER_COMPUTE_OBJECT_COLLISION_RESPONSE,
    HOOK_HANDLER_REGISTER_KILL,
    HOOK_EVENT_HANDLER_COMPUTE_DEATH_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_REVIVE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_SEXY_VEHICLE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PED_TO_FLEE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_ATTRACTOR_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PED_THREAT_BADLY_LIT_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PED_SOUND_QUIET_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PED_FRIEND_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_VEHICLE_TO_STEAL_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_VEHICLE_DIED_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_LOW_HEALTH_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_REALLY_LOW_HEALTH_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_LOW_ANGER_AT_PLAYER_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_HIGH_ANGER_AT_PLAYER_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_ON_FIRE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_WATER_CANNON_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_IN_WATER_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_INTERIOR_USE_INFO_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PASS_OBJECT_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_PLAYER_WANTED_LEVEL_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_COP_CAR_BEING_STOLEN_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_OBJECT_COLLISION_PASSIVE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_CAR_UPSIDE_DOWN_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_POTENTIAL_WALK_INTO_FIRE_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_SHOT_FIRED_WHIZZED_BY_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_AREA_CODES_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_FIRE_NEARBY_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_SEEN_COP_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_ON_ESCALATOR_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_DONT_JOIN_GROUP_RESPONSE,
    HOOK_EVENT_HANDLER_COMPUTE_DANGER_RESPONSE,
    HOOK_HANDLER_IS_KILL_TASK_APPROPRIATE,
    HOOK_EVENT_HANDLER_COMPUTE_PED_TO_CHASE_RESPONSE,
];
