//! PORT-AI-4: fleeing — `CTaskComplexSmartFleePoint`, `CTaskComplexSmartFleeEntity`.
//! Ported from the 1.0 US bytes (gta-reversed and `docs/re/specs/AI` as reading aids only).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;


use sa_world::bindings::smart_flee_point_ctor as flee_point_ctor;
use crate::bindings::task_timer_is_out_of_time;
use sa_core::bindings::general_random_int_in_range as general_get_random_number_in_range;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::ik_is_looking;
use crate::bindings::interesting_events_add;
use sa_world::bindings::ped_say;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::tired_ctor;
use sa_world::bindings::wander_ctor;
use crate::bindings::flee_entity_create_sub_task;
use sa_core::bindings::general_get_node_heading_from_vector;
use sa_anim::bindings::ik_abort_look_at;
use sa_world::bindings::ik_look_at;
use crate::bindings::{go_to_point_shooting_ctor, steal_car_ctor};
use crate::bindings::{car_enter_exit_is_vehicle_stealable, event_vehicle_damage_dtor, scanner_closest_vehicle};
use crate::bindings::{use_gun_control_gun, use_gun_ctor};
use sa_core::bindings::get_weapon_info;
use sa_world::bindings::ped_get_weapon_skill;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::{entity_clean_up_old_reference, entity_register_reference, event_vehicle_damage_weapon_ctor};
use sa_world::bindings::car_drive_mission_ctor;
orig! {
    /// `CTaskComplexFleeShooting::CTaskComplexFleeShooting(CEntity*, bool, float, int32, int32, int32, int32, float)`
    /// (0x65C900, `ret 0x20`)
    fn flee_shooting_ctor(t: GPtr<u8>, e: u32, scream: u32, safe: u32, time: u32, shoot: u32, recover: u32, period: u32,
        tolerance: u32) -> GPtr<u8> = thiscall 0x65C900 => unported;
    /// `CTaskComplexFleeAnyMeans::CreateSubTask(eTaskType, CPed*)` (0x65D2E0, `ret 8`)
    fn flee_any_create_sub_task_o(t: GPtr<u8>, ty: u32, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x65D2E0 => flee_any_means_create_sub_task;
    /// `CVehicle` vtable +0xE4 (`CanPedStepOutCar(bool)`)
    fn v_vehicle_e4(v: GPtr<u8>, b: u32) -> u8 = thiscall vslot 0xE4 => unported;
    /// `CTaskComplexSmartFleeEntity::ControlSubTask(CPed*)` (0x65C780, `ret 4`)
    fn flee_entity_control_sub_task_o(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x65C780 => flee_entity_control_sub_task;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: u32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplexSmartFleePoint::SetDefaultTaskWanderDir(CPed*)` (0x65BE00, `ret 4`)
    fn flee_point_set_default_task_wander_dir(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x65BE00 => unported;
    /// `CTaskComplexSmartFleePoint::CreateSubTask(int32, CPed*)` (0x65BE80, `ret 8`)
    fn flee_point_create_sub_task(t: GPtr<u8>, ty: u32, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x65BE80 => unported;
    /// `CTaskComplexSmartFleePoint::ComputeFleeDir(CPed*)` (0x65BE40, `ret 4`, AL)
    fn flee_point_compute_flee_dir(t: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x65BE40 => unported;
    /// `FUN_00669d30`: the wander task's direction setter (thiscall, `ret 4`)
    fn wander_set_dir(t: GPtr<u8>, dir: u32) = thiscall 0x669D30 => unported;
    /// `CTaskComplexSmartFleePoint::SetFleePosition(const CVector&, float, bool)` (0x65C3C0, `ret 0xC`)
    fn flee_point_set_flee_position(t: GPtr<u8>, pos: GPtr<u8>, radius: u32, scream: u32) = thiscall 0x65C3C0 => unported;
    /// `CEventSeenPanickedPed::CEventSeenPanickedPed(CPed*)` (0x4B2080, `ret 4`)
    fn seen_panicked_ped_ctor(e: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x4B2080 => unported;
    /// `FUN_004b2130`: the `CEventSeenPanickedPed` destructor the original calls on its stack event
    fn seen_panicked_ped_dtor(e: GPtr<u8>) = thiscall 0x4B2130 => unported;
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as ent_pos;

use sa_anim::ik::ik_chain_man as ik;

use sa_world::world::garage_update::now as time_ms;
use crate::views::{EventGroup, TaskManager};
use crate::views::TaskComplexSmartFleeEntity;
use sa_core::view::View;
use sa_core::rdata;
use sa_core::timer::TIME_MS;
use sa_world::views::Ped;
use crate::views::{TaskComplexFleeAnyMeans, TaskComplexFleeShooting, TaskComplexSmartFleePoint};
use sa_world::views::Vehicle;
use sa_core::views::Entity;
use sa_pop::globals::WANDER_ARG;
/// `(dz·dz + dy·dy) + dx·dx` of `a - p` as the original's x87 sequence computes it (unrounded differences).
pub(crate) fn dist2(a: GPtr<u8>, p: GPtr<u8>) -> X87 {
    let dx = x(rd::<f32>(a, 0)).fsub_m(rd::<f32>(p, 0));
    let dy = x(rd::<f32>(a, 4)).fsub_m(rd::<f32>(p, 4));
    let dz = x(rd::<f32>(a, 8)).fsub_m(rd::<f32>(p, 8));
    dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx))
}

// ---- CTaskComplexSmartFleePoint -------------------------------------------------------------------------

#[hook]
impl TaskComplexSmartFleePoint {
    /// `CTaskComplexSmartFleePoint::CreateSubTask(int32 type, CPed*)` (0x65BE80, `ret 8`): 0xCB → `SetDefaultTaskWander
    /// Dir`, `CTaskSimpleStandStill(0, false, false, 8)`; 0xF4 → for move state 6 (+0x30) a sequence of
    /// `CTaskSimpleRunAnim(0, 0xA5, 4, false)` and `CTaskSimpleTired(2000)` (a failed allocation adds null, as the
    /// original), else null; 0x2CA → the inlined 0x14-byte task with vtable 0x858EB0 (+0xC = 0, +0x10 = 0, +0x11 = 1);
    /// 0x390 → `CTaskComplexWander(move state, dir +0x40, false, [0x86FCB0])` with vtable 0x86F690 (`WanderFlee`);
    /// anything else (0x516 included) null.
    #[hook(addr = 0x65BE80, conv = thiscall, name = "CTaskComplexSmartFleePoint::CreateSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_sub_task(self, ty: i32, ped: GPtr<u8>) -> GPtr<u8> {
        match ty {
            0xCB => {
                flee_point_set_default_task_wander_dir(self.ptr(), ped);
                let t = task_new(0x20);
                if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 0, 0, 0, f32::from_bits(0x4100_0000)) }
            }
            0xF4 => {
                if self.move_state().read() as u32 != 6 {
                    return GPtr::NULL;
                }
                let s = task_new(0x40);
                let s = if s.is_null() { GPtr::NULL } else { sequence_ctor(s) };
                let a = task_new(0x20);
                let a = if a.is_null() { GPtr::NULL } else { run_anim_ctor(a, 0, 0xA5, f32::from_bits(0x4080_0000), 0) };
                sequence_add_task(s, a);
                let t = task_new(0x1C);
                let t = if t.is_null() { GPtr::NULL } else { tired_ctor(t, 0x7D0) };
                sequence_add_task(s, t);
                s
            }
            0x2CA => {
                let t = task_new(0x14);
                if t.is_null() {
                    return GPtr::NULL;
                }
                task_complex_ctor(t.addr() as u32);
                wr::<u32>(t, 0, 0x858EB0);
                wr::<u32>(t, 0xC, 0);
                wr::<u8>(t, 0x10, 0);
                wr::<u8>(t, 0x11, 1);
                t
            }
            0x390 => {
                let t = task_new(0x28);
                if t.is_null() {
                    return GPtr::NULL;
                }
                let k = WANDER_ARG.get();
                let ms = self.move_state().read() as u32;
                let dir = self.flee_dir().read() as u32;
                wander_ctor(t, ms, dir, 0, k);
                wr::<u32>(t, 0, 0x86F690);
                t
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexSmartFleePoint::CreateFirstSubTask(CPed*)` (0x65C140, `ret 4`): the start position +0xC = the ped's
    /// position; a ped in a vehicle (+0x46C bit 0x100 and +0x58C) leaves it first (0x2CA); otherwise the wander
    /// direction +0x40 = `GetNodeHeadingFromVector(f32(x - flee x), f32(y - flee y))` and a flee wander (0x390).
    #[hook(addr = 0x65C140, conv = thiscall, name = "CTaskComplexSmartFleePoint::CreateFirstSubTask", expect = "56 8B 74 24 08")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let p = ent_pos(ped.ptr());
        self.inital_pos().x().bits().write(rd::<u32>(p, 0));
        self.inital_pos().y().bits().write(rd::<u32>(p, 4));
        self.inital_pos().z().bits().write(rd::<u32>(p, 8));
        if ped.ped_flags().read().bits() & 0x100 != 0 && ped.vehicle().is_some() {
            return flee_point_create_sub_task(self.ptr(), 0x2CA, ped.ptr());
        }
        let p = ent_pos(ped.ptr());
        let dy = f32_of(x(rd::<f32>(p, 4)).fsub_m(self.flee_point().y().read()));
        let dx = f32_of(x(rd::<f32>(p, 0)).fsub_m(self.flee_point().x().read()));
        let d = general_get_node_heading_from_vector(dx, dy);
        self.flee_dir().write(d);
        flee_point_create_sub_task(self.ptr(), 0x390, ped.ptr())
    }

    /// `CTaskComplexSmartFleePoint::ControlSubTask(CPed*)` (0x65C1E0, `ret 4`). Not a flee wander (0x390): quit any
    /// look-at, keep the sub-task. Otherwise: scream (`Say(0x15B, 0, 0.1)`) while +0x24; the wander's move state = +0x30;
    /// a new flee position (+0x41) restarts a running timer (+0x34 = now, +0x38 = +0x28) and re-aims the wander when
    /// `ComputeFleeDir` changed (+0x40); else a timed-out timer (`CTaskTimer::IsOutOfTime`) or being farther than the
    /// radius (+0x2C, squared as f32) from both the flee point (+0x18) and the start (+0xC) switches to stand still
    /// (0xCB). Sprinting (state 6) peds not looking at anything look back at the flee point with a 6% chance
    /// (`GetRandomNumberInRange(0, 100) <= 5`).
    #[hook(addr = 0x65C1E0, conv = thiscall, name = "CTaskComplexSmartFleePoint::ControlSubTask", expect = "56 8B F1 57 8B 7E 08")]
    pub fn control_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let mut res = self.sub_task().get().ptr();
        if v_get_task_type(res) != 0x390 {
            if ik_is_looking(ik(), ped) != 0 {
                ik_abort_look_at(ik(), ped, 0xFA);
            }
            return self.sub_task().get().ptr();
        }
        if self.do_scream().read() {
            ped_say(ped, 0x15B, 0, f32::from_bits(0x3DCC_CCCD), 0, 0, 0);
        }
        let sub = self.sub_task().get().ptr();
        wr::<u32>(sub, 0xC, self.move_state().read() as u32);
        if self.has_flee_point_changed().read() {
            let started = self.timer().started().read();
            self.has_flee_point_changed().write(false);
            if started {
                let t = self.flee_time_ms().read() as u32;
                self.timer().start_time().write(time_ms());
                self.timer().interval().write(t as i32);
                self.timer().started().write(true);
            }
            let d = flee_point_compute_flee_dir(self.ptr(), ped);
            if self.flee_dir().read() != d {
                self.flee_dir().write(d);
                wander_set_dir(sub, d as u32);
            }
            res = self.sub_task().get().ptr();
        } else if self.timer().started().read() && task_timer_is_out_of_time(self.timer().ptr()) != 0 {
            res = flee_point_create_sub_task(self.ptr(), 0xCB, ped);
        } else {
            let p = ent_pos(ped);
            let r = x(self.safe_dist().read());
            let r2 = f32_of(r.fmul(r));
            if dist2(self.flee_point().ptr(), p).fcom(x(r2)).test_any(0x41) {
                res = self.sub_task().get().ptr();
            } else if !dist2(self.inital_pos().ptr(), p).fcom(x(r2)).test_any(0x41) {
                res = flee_point_create_sub_task(self.ptr(), 0xCB, ped);
            }
        }
        if self.move_state().read() as u32 == 6 && ik_is_looking(ik(), ped) == 0 && general_get_random_number_in_range(0, 0x64) <= 5 {
            ik_look_at(ik(), GPtr::from_addr(0x86F770), ped, GPtr::NULL, 0x7D0, -1, self.flee_point().ptr(), 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
        }
        res
    }
}

// ---- CTaskComplexSmartFleeEntity ------------------------------------------------------------------------

#[hook]
impl TaskComplexSmartFleeEntity {
    /// `CTaskComplexSmartFleeEntity::CreateSubTask(int32 type)` (0x65C530, `ret 4`; the SEH handler push continues
    /// through the island 0x401D31): 0xCB → `CTaskSimpleStandStill(_ftol((rand() & 0xFFFF)·[0x858B14]·[0x858B40]),
    /// false, false, 8)` (rand at 0x65C637, only when the pool slot was allocated); 0x38E → timer (+0x34 = now, +0x38
    /// = +0x28, started), the flee position +0x10 = the entity's position, `CTaskComplexSmartFleePoint(&+0x10, +0x24,
    /// +0x20, +0x1C)`; anything else null.
    #[hook(addr = 0x65C530, conv = thiscall, name = "CTaskComplexSmartFleeEntity::CreateSubTask", expect = "6A FF E9 FA 57 DA FF")]
    pub fn create_sub_task(self, ty: u32) -> GPtr<u8> {
        match ty {
            0xCB => {
                let t = task_new(0x20);
                if t.is_null() {
                    return GPtr::NULL;
                }
                let r = sa_core::orig::at_site(0x65C637, rand) & 0xFFFF;
                let ms = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(rdata::FIFTY.get()));
                stand_still_ctor(t, (ms as u32) as i32, 0, 0, f32::from_bits(0x4100_0000))
            }
            0x38E => {
                let t = self.pos_check_period().read() as u32;
                self.pos_check_timer().start_time().write(time_ms());
                self.pos_check_timer().interval().write(t as i32);
                self.pos_check_timer().started().write(true);
                let p = ent_pos(self.flee_from().get().ptr());
                self.pos().x().bits().write(rd::<u32>(p, 0));
                self.pos().y().bits().write(rd::<u32>(p, 4));
                self.pos().z().bits().write(rd::<u32>(p, 8));
                let n = task_new(0x44);
                if n.is_null() {
                    return GPtr::NULL;
                }
                let (a, b) = (self.time().read() as u32, self.safe_distance().bits().read());
                flee_point_ctor(n, self.pos().ptr(), self.ped_scream().read_raw() as u32, b, a)
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexSmartFleeEntity::CreateFirstSubTask(CPed*)` (0x65C6F0, `ret 4`): null without an entity (+0xC);
    /// else an interesting event 0xD for the ped, a 3 s look at the entity (bone 5 for a ped entity, type bits of
    /// +0x36 == 3, else -1) unless in a vehicle or already looking, and the flee-point sub-task (0x38E).
    #[hook(addr = 0x65C6F0, conv = thiscall, name = "CTaskComplexSmartFleeEntity::CreateFirstSubTask", expect = "57 8B F9 8B 47 0C")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if !self.flee_from().is_some() {
            return GPtr::NULL;
        }
        interesting_events_add(GPtr::from_addr(0xC0B058), 0xD, ped.ptr());
        if ped.ped_flags().read().bits() & 0x100 == 0 && ik_is_looking(ik(), ped.ptr()) == 0 {
            let e = self.flee_from().get().ptr();
            let bone = if Entity::from(e).info().kind().get() == 3 { 5 } else { -1 };
            ik_look_at(ik(), GPtr::from_addr(0x86F7B0), ped.ptr(), GPtr::from_addr((e.addr() as u32) as usize), 0xBB8, bone, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
        }
        flee_entity_create_sub_task(self.ptr(), 0x38E)
    }
}

/// `CTaskComplexSmartFleeEntity::ControlSubTask(CPed*)` (0x65C780, `ret 4`): without an entity the sub-task is asked
/// to abort (`MakeAbortable(ped, 0, null)`); a flee-point sub-task (0x38E) gets the move state (+0x30 → sub +0x30)
/// and, once the started timer (+0x34/+0x38, restart flag +0x3D) expired and the entity moved farther than +0x2C
/// from the stored position ((dz² + dy²) + dx² > r², unrounded), the timer restarts, the position is refreshed and
/// passed on (`SetFleePosition(&+0x10, +0x20, +0x24)`), and a running ped (state > 4) raises a stack
/// `CEventSeenPanickedPed` in the global event group. Always the current sub-task.
#[hook(addr = 0x65C780, conv = thiscall, name = "CTaskComplexSmartFleeEntity::ControlSubTask", expect = "64 A1 00 00 00 00")]
pub fn flee_entity_control_sub_task(this: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    let task_complex_smart_flee_entity = TaskComplexSmartFleeEntity::from(this);
    let sub = GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    if !task_complex_smart_flee_entity.flee_from().is_some() {
        v_make_abortable(sub, ped, 0, 0);
        return GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    }
    if v_get_task_type(sub) != 0x38E {
        return GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    }
    wr::<u32>(GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read()), 0x30, task_complex_smart_flee_entity.move_state().read() as u32);
    if task_complex_smart_flee_entity.pos_check_timer().started().read_raw() == 0 {
        return GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    }
    if task_complex_smart_flee_entity.pos_check_timer().stopped().read_raw() != 0 {
        task_complex_smart_flee_entity.pos_check_timer().start_time().write(time_ms());
        task_complex_smart_flee_entity.pos_check_timer().stopped().write_raw(0);
    }
    let end = (task_complex_smart_flee_entity.pos_check_timer().interval().read() as u32).wrapping_add(task_complex_smart_flee_entity.pos_check_timer().start_time().read());
    let now = time_ms();
    if now < end {
        return GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    }
    let ep = ent_pos(GPtr::<u8>::from(task_complex_smart_flee_entity.flee_from().read()));
    let r = x(task_complex_smart_flee_entity.pos_change_tolerance().read());
    if r.fmul(r).fcom(dist2(this.byte_add(0x10), ep)).test_parity(5) {
        return GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read());
    }
    let t = task_complex_smart_flee_entity.pos_check_period().read() as u32;
    task_complex_smart_flee_entity.pos_check_timer().start_time().write(now);
    task_complex_smart_flee_entity.pos_check_timer().interval().write(t as i32);
    task_complex_smart_flee_entity.pos_check_timer().started().write_raw(1);
    let p = ent_pos(GPtr::<u8>::from(task_complex_smart_flee_entity.flee_from().read()));
    task_complex_smart_flee_entity.pos().x().bits().write(rd::<u32>(p, 0));
    task_complex_smart_flee_entity.pos().y().bits().write(rd::<u32>(p, 4));
    task_complex_smart_flee_entity.pos().z().bits().write(rd::<u32>(p, 8));
    let scream = task_complex_smart_flee_entity.ped_scream().read_raw() as u32;
    flee_point_set_flee_position(sub, this.byte_add(0x10), task_complex_smart_flee_entity.safe_distance().bits().read(), scream);
    if task_complex_smart_flee_entity.move_state().read() > 4 {
        broadcast_seen_panicked_ped(ped);
    }
    GPtr::<u8>::from(task_complex_smart_flee_entity.sub_task().read())
}

/// A stack `CEventSeenPanickedPed(ped)` added to the global event group (`Add(ev, false)`), then destroyed.
pub(crate) fn broadcast_seen_panicked_ped(ped: GPtr<u8>) {
    let mut ev = [0u32; 0x11];
    let ep = buf(&mut ev);
    seen_panicked_ped_ctor(ep, ped);
    EventGroup::from(get_event_global_group()).add(ep.into(), 0);
    seen_panicked_ped_dtor(ep);
}

/// `CTaskComplexFleeAnyMeans::CreateSubTask(eTaskType, CPed*)` (0x65D2E0, `ret 8`; the entry `nop; jmp` runs its
/// first instruction in the no-CD chunk 0x402333; FRONTIER-2 part 4, crossing 4000):
/// - 0x3A0 `CTaskComplexFleeShooting(+0xC, byte +0x24, +0x20, +0x1C, +0x44, +0x48, +0x28, +0x2C)`;
/// - 0x390 a `CTaskComplexWander(7, dir, 0, [0x86FCB0])` turned into the wander-flee (vtable 0x86F690), `dir` = the
///   task-type argument's word with its low byte replaced by `GetRandomNumberInRange(0, 8)` (the original writes the
///   byte over that argument slot);
/// - 0x2BE `CTaskComplexStealCar(+0x50)`; 0x2D4 `CTaskComplexCarDriveMission(ped's vehicle, null, 1, 3, 40.0)`;
/// - 0x385 `CTaskComplexGoToPointShooting(6, &vehicle pos, vehicle (+0x50), (0, 0, 0), bound radius + 0.35,
///   [0x86FC94])`;
/// - 0x516 and anything else: null (also when the pool is full).
#[hook(addr = 0x65D2E0, conv = thiscall, name = "CTaskComplexFleeAnyMeans::CreateSubTask", expect = "90 E9 4D 50 DA FF",
       route = "L2", hazards = "heap-writes")]
pub fn flee_any_means_create_sub_task(this: GPtr<u8>, ty: u32, ped: Ped) -> GPtr<u8> {
    let task_complex_flee_any_means = TaskComplexFleeAnyMeans::from(this);
    let new_task = |size: u32| task_new(size);
    match ty {
        0x3A0 => {
            let t = new_task(0x54);
            if t.is_null() {
                return GPtr::NULL;
            }
            flee_shooting_ctor(t, task_complex_flee_any_means.flee_from().bits().read(), u32::from(task_complex_flee_any_means.ped_scream().read_raw()), task_complex_flee_any_means.safe_distance().bits().read(),
                task_complex_flee_any_means.time().read() as u32, task_complex_flee_any_means.shoot_time().read() as u32, task_complex_flee_any_means.shoot_recover_time().read() as u32, task_complex_flee_any_means.pos_check_period().read() as u32, task_complex_flee_any_means.pos_change_tolerance().bits().read())
        }
        0x390 => {
            let t = new_task(0x28);
            if t.is_null() {
                return GPtr::NULL;
            }
            let r = general_get_random_number_in_range(0, 8) as u32;
            let dir = (ty & 0xFFFF_FF00) | (r & 0xFF);
            wander_ctor(t, 7, dir, 0, WANDER_ARG.get());
            wr::<u32>(t, 0, 0x86_F690);
            t
        }
        0x2BE => {
            let t = new_task(0x20);
            if t.is_null() { GPtr::NULL } else { steal_car_ctor(t, GPtr::<u8>::from(task_complex_flee_any_means.steal_veh().read())) }
        }
        0x2D4 => {
            let t = new_task(0x2C);
            if t.is_null() { GPtr::NULL } else { car_drive_mission_ctor(t, ped.vehicle().get().ptr(), GPtr::NULL, 1, 3, 0x4220_0000) }
        }
        0x385 => {
            let t = new_task(0x38);
            if t.is_null() {
                return GPtr::NULL;
            }
            let veh = GPtr::<u8>::from(task_complex_flee_any_means.steal_veh().read());
            let mi = g::<GPtr<u8>>(0xA9_B0C8usize.wrapping_add((4 * i32::from(Vehicle::from(veh).model_index().read() as i16)) as isize as usize)).read();
            let col = rd::<GPtr<u8>>(mi, 0x14);
            let radius = x(rd::<f32>(col, 0x24)).fadd_m(sa_core::field::gf(0x85_8F9C)).to_f32();
            go_to_point_shooting_ctor(t, 6, ent_pos(veh).cast(), veh, 0, 0, 0, radius.to_bits(), g::<u32>(0x86_FC94).read())
        }
        _ => GPtr::NULL,
    }
}


/// A stack `CEventVehicleDamageWeapon(veh, ped, 0x16)` with its +0xE word = 0x2C2, added to `to`'s event group, then
/// destroyed as the original does (vtable 0x86D640 stored, `CEventVehicleDamage`'s destructor 0x4B1990).
fn flee_vehicle_damage_event(to: GPtr<u8>, veh: GPtr<u8>, ped: GPtr<u8>) {
    let mut ev = [0u32; 0x10];
    let ep: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
    event_vehicle_damage_weapon_ctor(ep, veh, ped, 0x16);
    wr::<u16>(ep, 0xE, 0x2C2);
    EventGroup::from(rd::<GPtr<u8>>(to, 0x47C).byte_add(0x68)).add(ep.into(), 0);
    wr::<u32>(ep, 0, 0x86_D640);
    event_vehicle_damage_dtor(ep);
}

#[hook]
impl TaskComplexFleeAnyMeans {
    /// `CTaskComplexFleeAnyMeans::ControlSubTask(CPed*)` (0x65D780, `ret 4`; FRONTIER-2 part 4, crossing 4000). Without
    /// a flee target (+0xC): null when the sub-task aborts (`MakeAbortable(ped, 0, null)`), else the sub-task. With one, a
    /// running flee-shooting (0x3A0) or wander (0x390) sub-task (the type read twice when the first is not 0x3A0), the
    /// vehicle scanner's closest vehicle, `(dz² + dy²) + dx²` of ped - target (floats) above `+0x4C²`, the normalised
    /// direction to the vehicle (floats) in front of the ped (dot with the matrix forward, summed z, y, x, > 0) and
    /// `CCarEnterExit::IsVehicleStealable(vehicle, ped)`: the vehicle becomes +0x50 (`CleanUpOldReference` of the old one,
    /// `RegisterReference`). Shooting while fleeing (+0x40): the driver and each passenger (count +0x488 re-read) that is
    /// not the player get a `CEventVehicleDamageWeapon(vehicle, ped, 0x16)` (its word +0xE = 0x2C2) and the next task is
    /// go-to-point-shooting (0x385); otherwise the vehicle must pass its vtable +0xE4 (false) test and the task is steal
    /// car (0x2BE). The new sub-task when the current one aborts, else the current one.
    #[hook(addr = 0x65D780, conv = thiscall, name = "CTaskComplexFleeAnyMeans::ControlSubTask", expect = "6A FF 68 80 42 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = || self.sub_task().get().ptr();
        if !self.flee_from().is_some() {
            return if v_make_abortable(sub(), ped.ptr(), 0, 0) != 0 { GPtr::NULL } else { sub() };
        }
        let veh = scanner_closest_vehicle(ped.intelligence().read().byte_add(0xD4));
        if veh.is_null() {
            return sub();
        }
        if v_get_task_type(sub()) != 0x3A0 && v_get_task_type(sub()) != 0x390 {
            return sub();
        }
        let (pp, tp) = (ent_pos(ped.ptr()), ent_pos(self.flee_from().get().ptr()));
        let d: [f32; 3] = core::array::from_fn(|k| x(rd::<f32>(pp, 4 * k as isize)).fsub_m(rd::<f32>(tp, 4 * k as isize)).to_f32());
        let dsq = x(d[2]).fmul_m(d[2]).fadd(x(d[1]).fmul_m(d[1])).fadd(x(d[0]).fmul_m(d[0]));
        let r = self.min_dist_from_flee_entity_to_steal_car().read();
        if !sa_math::fpu::lt(x(r).fmul_m(r), dsq) {
            return sub();
        }
        let (vp, pp) = (ent_pos(veh), ent_pos(ped.ptr()));
        let mut v: [f32; 3] = core::array::from_fn(|k| x(rd::<f32>(vp, 4 * k as isize)).fsub_m(rd::<f32>(pp, 4 * k as isize)).to_f32());
        vector_normalise(GPtr::from_raw(v.as_mut_ptr()).cast());
        let m = ped.matrix().get();
        let dot = x(v[2]).fmul_m(m.forward().z().read()).fadd(x(v[1]).fmul_m(m.forward().y().read())).fadd(x(v[0]).fmul_m(m.forward().x().read()));
        if !sa_math::fpu::gt(dot, x(0.0)) || car_enter_exit_is_vehicle_stealable(veh, ped.ptr()) == 0 {
            return sub();
        }
        let slot = self.steal_veh().ptr();
        let old = rd::<GPtr<u8>>(slot, 0);
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot);
        }
        wr::<GPtr<u8>>(slot, 0, veh);
        entity_register_reference(veh.into(), slot);
        let ty = if self.shoot_while_fleeing().read() {
            let v = self.steal_veh().get().ptr();
            let drv = rd::<GPtr<u8>>(v, 0x460);
            if !drv.is_null() && ped_is_player(drv) == 0 {
                flee_vehicle_damage_event(GPtr::<u8>::from(self.steal_veh().get().driver().read()), self.steal_veh().get().ptr(), ped.ptr());
            }
            let mut i = 0isize;
            while i < isize::from(self.steal_veh().get().max_passengers().read()) {
                let p = GPtr::<u8>::from(self.steal_veh().get().passengers().at(i as usize).read());
                if !p.is_null() && ped_is_player(p) == 0 {
                    flee_vehicle_damage_event(GPtr::<u8>::from(self.steal_veh().get().passengers().at(i as usize).read()), self.steal_veh().get().ptr(), ped.ptr());
                }
                i += 1;
            }
            0x385
        } else {
            if v_vehicle_e4(veh, 0) == 0 {
                return sub();
            }
            0x2BE
        };
        if v_make_abortable(sub(), ped.ptr(), 0, 0) != 0 {
            flee_any_create_sub_task_o(self.ptr(), ty, ped.ptr())
        } else {
            sub()
        }
    }

    /// `CTaskComplexFleeAnyMeans::CreateNextSubTask(CPed*)` (0x65D540, `ret 4`; FRONTIER-2 part 4, crossing 4000). By the
    /// finished sub-task (jump table 0x65D634 / 0x65D648 over 0x2BE..0x3A0):
    /// - 0x2BE steal car: in a vehicle (+0x46C bit 8 and +0x58C) `CreateSubTask(0x2D4)`, else `CreateFirstSubTask`; the
    ///   stolen-vehicle slot +0x50 is cleared after the call (gta-reversed clears it first);
    /// - 0x2D4 car drive mission: in a vehicle `CreateSubTask(0x2D4)`, else `CreateFirstSubTask`;
    /// - 0x385 go to point shooting: with a vehicle to steal (+0x50) `CreateSubTask(0x2BE)`, else +0x50 = 0 and
    ///   `CreateFirstSubTask`;
    /// - 0x390 wander, 0x3A0 flee shooting: `CreateSubTask(0x516)` (finished); anything else null.
    #[hook(addr = 0x65D540, conv = thiscall, name = "CTaskComplexFleeAnyMeans::CreateNextSubTask", expect = "56 8B F1 8B 4E 08",
           route = "L2", hazards = "heap-writes")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let in_vehicle = || ped.ped_flags().read().bits() & 0x100 != 0 && ped.vehicle().is_some();
        match v_get_task_type(self.sub_task().get().ptr()) {
            0x2BE => {
                let r = if in_vehicle() { flee_any_create_sub_task_o(self.ptr(), 0x2D4, ped.ptr()) } else { v_create_first_sub_task(self.ptr(), ped.ptr()) };
                self.steal_veh().write(None);
                r
            }
            0x2D4 => {
                if in_vehicle() { flee_any_create_sub_task_o(self.ptr(), 0x2D4, ped.ptr()) } else { v_create_first_sub_task(self.ptr(), ped.ptr()) }
            }
            0x385 => {
                if self.steal_veh().is_some() {
                    return flee_any_create_sub_task_o(self.ptr(), 0x2BE, ped.ptr());
                }
                self.steal_veh().write(None);
                v_create_first_sub_task(self.ptr(), ped.ptr())
            }
            0x390 | 0x3A0 => flee_any_create_sub_task_o(self.ptr(), 0x516, ped.ptr()),
            _ => GPtr::NULL,
        }
    }
}


impl TaskComplexFleeShooting {
    /// The inlined `CTaskTimer::IsOutOfTime` of the flee-shooting gun timer (+0x48 start, +0x4C length, +0x50 started,
    /// +0x51 reset requested): false while not started; a pending reset restarts it at now; then `now >= start + length`.
    fn gun_timer_out(self) -> bool {
        if !self.gun_timer().started().read() {
            return false;
        }
        if self.gun_timer().stopped().read() {
            self.gun_timer().start_time().write(TIME_MS.get());
            self.gun_timer().stopped().write(false);
        }
        TIME_MS.get() >= (self.gun_timer().interval().read() as u32).wrapping_add(self.gun_timer().start_time().read())
    }
}

#[hook]
impl TaskComplexFleeShooting {
    /// `CTaskComplexFleeShooting::ControlSubTask(CPed*)` (0x65CA90, `ret 4`; FRONTIER-2 part 4, crossing 4000). Without a
    /// secondary attack task: move state (+0x30) sprint (7); once the gun timer is out and the ped's weapon aims with the
    /// arm (info +0x18 bit 1) the timer restarts with the shoot time (+0x40) and a `CTaskSimpleUseGun(target, (0, 0, 0),
    /// fire burst 3, burst 3, false)` becomes the secondary attack task. With one: move state run (6); a use-gun task
    /// (0x3F9) fires a burst at the target (`ControlGun(ped, target, 3)`) until the timer is out, then, when its last command
    /// (+0x10) was a burst, restarts the timer with the recover time (+0x44) and ends the burst (command 6). Then
    /// `CTaskComplexSmartFleeEntity::ControlSubTask`.
    #[hook(addr = 0x65CA90, conv = thiscall, name = "CTaskComplexFleeShooting::ControlSubTask", expect = "64 A1 00 00 00 00 6A FF 68 EB 40 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let tm = ped.intelligence().read().byte_add(4);
        let attack = GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0));
        if attack.is_null() {
            self.move_state().write(7);
            if self.gun_timer_out() {
                let slot = isize::from(ped.active_weapon_slot().read());
                let wt = ped.weapons().at(slot as usize).weapon_type().read();
                let wi = get_weapon_info(wt, ped_get_weapon_skill(ped.ptr()));
                if (rd::<u32>(wi, 0x18) >> 1) & 1 != 0 {
                    self.gun_timer().start_time().write(TIME_MS.get());
                    self.gun_timer().interval().write((self.shoot_time().read() as u32) as i32);
                    self.gun_timer().started().write(true);
                    let t = task_new(0x3C);
                    let t = if t.is_null() { GPtr::NULL } else { use_gun_ctor(t, self.flee_from().get().ptr(), 0, 0, 0, 3, 3, 0) };
                    TaskManager::from(ped.intelligence().read().byte_add(4)).set_task_secondary(t.into(), 0);
                }
            }
        } else {
            self.move_state().write(6);
            if v_get_task_type(attack) == 0x3F9 {
                if !self.gun_timer_out() {
                    use_gun_control_gun(attack, ped.ptr(), self.flee_from().get().ptr(), 3);
                } else if rd::<u8>(attack, 0x10) == 3 {
                    self.gun_timer().start_time().write(TIME_MS.get());
                    self.gun_timer().interval().write((self.shoot_recover_time().read() as u32) as i32);
                    self.gun_timer().started().write(true);
                    use_gun_control_gun(attack, ped.ptr(), self.flee_from().get().ptr(), 6);
                }
            }
        }
        flee_entity_control_sub_task_o(self.ptr(), ped.ptr())
    }
}


/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_FLEE_ANY_MEANS_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_FLEE_ANY_MEANS_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_FLEE_SHOOTING_CONTROL_SUB_TASK,
    HOOK_FLEE_ANY_MEANS_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_POINT_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_POINT_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_POINT_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_ENTITY_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_SMART_FLEE_ENTITY_CREATE_FIRST_SUB_TASK,
    HOOK_FLEE_ENTITY_CONTROL_SUB_TASK,
];
