//! Ambient peds at attractors (batch `std11-ai-1`): `CPedIntelligence::ProcessEventHandler` (0x601BB0), the
//! `CEventAttractor` destructor (0x4AF400), `CTaskComplexUseEffect::CreateFirstSubTask` (0x632460) and the
//! `CTaskComplexUseEffect` destructor (0x632270), `CTaskComplexUseEffect::ControlSubTask` (0x632570) and
//! `CTaskComplexUseEffect::CreateNextSubTask` (0x632420). Ported from the
//! 1.0 US bytes; unverified (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::attractor_manager_deregister_ped as deregister_ped;
use crate::bindings::eh_handle_events;
use crate::bindings::scripted_2d_effects_get_index;
use sa_world::bindings::wanted_can_cop_join_pursuit;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_stream::bindings::find_player_wanted;
use sa_world::bindings::get_ped_attractor_manager;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_complex_dtor;
use crate::views::PedIntelligence;
use sa_core::view::View;
use sa_world::views::Ped;
use crate::views::TaskComplexUseEffect;
use crate::views::EventAttractor;
orig! {
    /// `CPedAttractorManager::RegisterPedWithAttractor(CPed*, C2dEffectPedAttractor*, CEntity*, int32)` (0x5EFCA0)
    fn register_ped_with_attractor(m: GPtr<u8>, ped: GPtr<u8>, fx: GPtr<u8>, entity: GPtr<u8>, move_state: u32) -> GPtr<u8> = thiscall 0x5EFCA0 => unported;
    /// `CPedAttractor::GetTaskForPed(CPed*)` (0x5EC500)
    fn attractor_get_task_for_ped(a: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall 0x5EC500 => unported;
    /// `CTask::MakeAbortable(CPed*, eAbortPriority, const CEvent*)` (vtable slot 0x18)
    fn task_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable slot 0x24)
    fn task_create_first_sub_task(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CPedAttractorManager::IsPedRegisteredWithEffect`-style lookup (0x5EBF50): the attractor `ped` is registered
    /// with for (fx, entity)
    fn find_attractor_for_ped(m: GPtr<u8>, ped: GPtr<u8>, fx: GPtr<u8>, entity: GPtr<u8>) -> GPtr<u8> = thiscall 0x5EBF50 => unported;
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::ProcessEventHandler()` (0x601BB0, thiscall): `m_eventHandler.HandleEvents()` (this + 0x34, tail
    /// jump).
    #[hook(addr = 0x601BB0, conv = thiscall, name = "CPedIntelligence::ProcessEventHandler", expect = "83 C1 34 E9 58 23 EC FF",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn process_event_handler(self) {
        eh_handle_events(self.event_handler().ptr());
    }
}

/// `CEventAttractor::~CEventAttractor` (0x4AF400, thiscall): vtable 0x85B1B8; with the entity (+0x18) set,
/// `entity->CleanUpOldReference(&this->entity)`; then the `CEvent` vtable 0x85AB38.
#[hook(addr = 0x4AF400, conv = thiscall, name = "FUN_004af400", expect = "6A FF 68 68 9E 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_attractor_dtor(this: GPtr<u8>) {
    let event_attractor = EventAttractor::from(this);
    event_attractor.vtable().write(0x85B1B8);
    let e = GPtr::<u8>::from(event_attractor.entity().read());
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), this.byte_add(0x18));
    }
    event_attractor.vtable().write(0x85AB38);
}

#[hook]
impl TaskComplexUseEffect {
    /// `CTaskComplexUseEffect::CreateFirstSubTask(CPed* ped)` (0x632460, thiscall, `ret 4`): the ped reference (+0x18)
    /// changed to `ped`; the ped attractor (+0x14) = 0 when aborting (byte +0x20) or without an entity (+0x10) when the
    /// effect (+0xC) is not a scripted one (`GetIndex < 0`), else `GetPedAttractorManager()->RegisterPedWithAttractor(ped,
    /// fx, entity, move state +0x1C)`. With an attractor: its `GetTaskForPed(ped)`; else a new 8-byte `CTaskSimpleNone`
    /// (vtable 0x859CFC), or 0 when the allocation fails.
    #[hook(addr = 0x632460, conv = thiscall, name = "CTaskComplexUseEffect::CreateFirstSubTask", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn create_first_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let slot = self.ped().ptr();
        let old = self.ped().get().ptr();
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
        }
        self.ped().write(ped.into());
        if !ped.is_null() {
            entity_register_reference(ped.into(), slot);
        }
        let a = if self.abort().read()
            || (!self.entity().is_some() && scripted_2d_effects_get_index(self.f2d_fx().read()) < 0)
        {
            GPtr::NULL
        } else {
            let (fx, entity, ms) = (self.f2d_fx().read(), self.entity().get().ptr(), self.move_state().read() as u32);
            register_ped_with_attractor(get_ped_attractor_manager(), ped, fx, entity, ms)
        };
        self.ped_attractor().write(a.into());
        if !a.is_null() {
            return attractor_get_task_for_ped(a, ped);
        }
        let t = task_new(8);
        if t.is_null() {
            return t;
        }
        task_simple_ctor(t);
        wr::<u32>(t, 0, 0x859CFC);
        t
    }

    /// `CTaskComplexUseEffect::~CTaskComplexUseEffect` (0x632270, thiscall): vtable 0x86E0D8; with the ped (+0x18) and
    /// the ped attractor (+0x14) set, `GetPedAttractorManager()->DeRegisterPed(ped, attractor)`; the entity reference
    /// (+0x10) cleaned up; then the `CTaskComplex` base destructor (0x61A3D0).
    #[hook(addr = 0x632270, conv = thiscall, name = "CTaskComplexUseEffect::Destructor", expect = "6A FF 68 58 06 84 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn destructor(self) {
        self.vtable().write(0x86E0D8);
        let ped = self.ped().get().ptr();
        if !ped.is_null() {
            let a = self.ped_attractor().get().ptr();
            if !a.is_null() {
                deregister_ped(get_ped_attractor_manager(), ped, a);
            }
        }
        let e = self.entity().get().ptr();
        if !e.is_null() {
            entity_clean_up_old_reference(e.into(), self.entity().ptr());
        }
        task_complex_dtor(self.ptr());
    }

    /// `CTaskComplexUseEffect::ControlSubTask(CPed* ped)` (0x632570, thiscall, `ret 4`): a cop (ped type 6) while the
    /// player is wanted (+0x2C) and `CanCopJoinPursuit(ped)`, when the sub-task (+8) aborts (`MakeAbortable(ped, 1,
    /// null)`): the ped deregistered from its attractor (+0x14), 0. Otherwise the attractor's `GetTaskForPed(ped)`, or
    /// without one the virtual `CreateFirstSubTask(ped)`.
    #[hook(addr = 0x632570, conv = thiscall, name = "CTaskComplexUseEffect::ControlSubTask", expect = "56 57 8B 7C 24 0C 83 BF 98 05 00 00 06",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped.ped_type().read() as u32 == 6
            && rd::<u32>(find_player_wanted(-1), 0x2C) != 0
            && wanted_can_cop_join_pursuit(find_player_wanted(-1), ped.ptr()) != 0
            && task_make_abortable(self.sub_task().get().ptr(), ped.ptr(), 1, 0) != 0
        {
            deregister_ped(get_ped_attractor_manager(), ped.ptr(), self.ped_attractor().get().ptr());
            return GPtr::NULL;
        }
        let a = self.ped_attractor().get().ptr();
        if a.is_null() { task_create_first_sub_task(self.ptr(), ped.ptr()) } else { attractor_get_task_for_ped(a, ped.ptr()) }
    }

    /// `CTaskComplexUseEffect::CreateNextSubTask(CPed* ped)` (0x632420, thiscall, `ret 4`): with a ped attractor (+0x14)
    /// that the manager still finds for (ped, fx +0xC, entity +0x10) (0x5EBF50), its `GetTaskForPed(ped)`; else 0.
    #[hook(addr = 0x632420, conv = thiscall, name = "CTaskComplexUseEffect::CreateNextSubTask", expect = "8B 41 14 85 C0 56 57",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn create_next_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let a = self.ped_attractor().get().ptr();
        if a.is_null() {
            return GPtr::NULL;
        }
        let (fx, entity) = (self.f2d_fx().read(), self.entity().get().ptr());
        if find_attractor_for_ped(get_ped_attractor_manager(), ped, fx, entity) == a {
            attractor_get_task_for_ped(a, ped)
        } else {
            GPtr::NULL
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_PED_INTELLIGENCE_PROCESS_EVENT_HANDLER,
    HOOK_EVENT_ATTRACTOR_DTOR,
    HOOK_TASK_COMPLEX_USE_EFFECT_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_USE_EFFECT_DESTRUCTOR,
    HOOK_TASK_COMPLEX_USE_EFFECT_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_USE_EFFECT_CREATE_NEXT_SUB_TASK,
];
