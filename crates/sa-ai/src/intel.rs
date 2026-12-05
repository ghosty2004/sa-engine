//! `CPedIntelligence`'s task getters and small helpers: which task of a type the ped is running, whom it is
//! friendly with or threatened by, how far it hears and sees. Ported from the 1.0 US bytes (the exe wins over
//! gta-reversed).

use sa_anim::manager::anim_blocks;
use sa_core::abi::HookReg;
use sa_core::view::{OrNull, View};
use sa_core::views::PhysicalFlags;
use sa_core::hook;
use sa_world::views::{Ped, PedFlags};

use crate::bindings::acquaintance_get;
use crate::bindings::task_is_go_to_task;
use crate::views::{task_type, PedIntelligence, Task, TaskSimpleGoTo};
use sa_anim::views::AnimBlendAssociation;
use sa_core::bindings::stricmp;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::anim_get_next_association;
use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association_with_flags;
use sa_world::bindings::get_ped_flag as ped_type_get_ped_flag;

const WEAPON_PARACHUTE: i32 = 0x2E;
const PEDMOVE_STILL: i32 = 1;
const ANIM_FLAG_PARTIAL: u32 = 0x10;
const TASK_PRIMARY_EVENT_RESPONSE_TEMP: i32 = 1;
const TASK_PRIMARY_EVENT_RESPONSE_NONTEMP: i32 = 2;
const TASK_SECONDARY_ATTACK: i32 = 0;
const TASK_SECONDARY_DUCK: i32 = 1;
const TASK_SECONDARY_PARTIAL_ANIM: i32 = 4;

sa_core::globals! {
    list GLOBALS;
    /// The anim block `GetUsingParachute` looks for.
    pub static PARACHUTE_ANIM_BLOCK @ 0x86CD54: [u8; 10] = *b"parachute\0";
}

impl PedIntelligence {
    /// The intelligence of `ped`, read through the ped's pointer without a null test as the original does
    /// (`CPed` lives below this crate, where the class of the pointer has no view).
    #[inline(always)]
    pub fn of(ped: Ped) -> PedIntelligence {
        ped.intelligence().read().into()
    }

    /// The secondary task in `slot` if it has type `ty`, the inlined pattern that asks `GetTaskSecondary` three
    /// times: for the null test, for the type and for the result.
    fn secondary_of_type(self, slot: i32, ty: i32) -> Option<Task> {
        let tm = self.task_manager();
        if tm.get_task_secondary(slot).is_none() {
            return None;
        }
        if tm.get_task_secondary(slot).or_null().task_type() != ty {
            return None;
        }
        tm.get_task_secondary(slot)
    }

    /// The simplest active task if its type is `ty` (one `GetTaskType` call).
    fn simplest_of_type(self, ty: i32) -> Option<Task> {
        self.task_manager().get_simplest_active_task().filter(|t| t.task_type() == ty)
    }
}

#[hook]
impl PedIntelligence {
    #[hook(addr = 0x600DE0, conv = thiscall, name = "CPedIntelligence::AddTaskEventResponseTemp", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn add_task_event_response_temp(self, task: Option<Task>, unused: u32) {
        self.task_manager().set_task(task, TASK_PRIMARY_EVENT_RESPONSE_TEMP, unused as u8);
    }

    #[hook(addr = 0x600E00, conv = thiscall, name = "CPedIntelligence::AddTaskEventResponseNonTemp", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn add_task_event_response_non_temp(self, task: Option<Task>, unused: u32) {
        self.task_manager().set_task(task, TASK_PRIMARY_EVENT_RESPONSE_NONTEMP, unused as u8);
    }

    /// The primary slots 4, 3, 1 and 2 in that order (slot 0, the physical response, is not searched).
    #[hook(addr = 0x600EE0, conv = thiscall, name = "CPedIntelligence::FindTaskByType", expect = "56 57 8B 7C 24 0C")]
    pub fn find_task_by_type(self, ty: i32) -> Option<Task> {
        for slot in [4, 3, 1] {
            let t = self.task_manager().find_task_by_type(slot, ty);
            if t.is_some() {
                return t;
            }
        }
        self.task_manager().find_task_by_type(2, ty)
    }

    /// The compare continues through the island 0x406471.
    #[hook(addr = 0x600F30, conv = thiscall, name = "CPedIntelligence::GetTaskFighting", expect = "56 8D 71 04 6A 00")]
    pub fn get_task_fighting(self) -> Option<Task> {
        self.secondary_of_type(TASK_SECONDARY_ATTACK, task_type::SIMPLE_FIGHT)
    }

    #[hook(addr = 0x600FB0, conv = thiscall, name = "CPedIntelligence::GetTaskThrow", expect = "56 8D 71 04 6A 00")]
    pub fn get_task_throw(self) -> Option<Task> {
        self.secondary_of_type(TASK_SECONDARY_ATTACK, task_type::SIMPLE_THROW_PROJECTILE)
    }

    /// The held entity's task in the partial-anim slot; else, unless `ignore_simplest`, the simplest active task
    /// when it picks an entity up or puts one down (its type asked twice).
    #[hook(addr = 0x600FF0, conv = thiscall, name = "CPedIntelligence::GetTaskHold", expect = "56 8D 71 04 6A 04")]
    pub fn get_task_hold(self, ignore_simplest: u8) -> Option<Task> {
        let t = self.secondary_of_type(TASK_SECONDARY_PARTIAL_ANIM, task_type::SIMPLE_HOLD_ENTITY);
        if t.is_some() {
            return t;
        }
        if ignore_simplest != 0 {
            return None;
        }
        let t = self.task_manager().get_simplest_active_task();
        if let Some(task) = t
            && (task.task_type() == task_type::SIMPLE_PICKUP_ENTITY || task.task_type() == task_type::SIMPLE_PUTDOWN_ENTITY)
        {
            return t;
        }
        None
    }

    #[hook(addr = 0x601070, conv = thiscall, name = "CPedIntelligence::GetTaskSwim", expect = "56 83 C1 04 E8 57 09 08 00")]
    pub fn get_task_swim(self) -> Option<Task> {
        self.simplest_of_type(task_type::SIMPLE_SWIM)
    }

    #[hook(addr = 0x6010A0, conv = thiscall, name = "CPedIntelligence::GetTaskDuck", expect = "56 8D 71 04 6A 01")]
    pub fn get_task_duck(self, ignore_simplest: u8) -> Option<Task> {
        let t = self.secondary_of_type(TASK_SECONDARY_DUCK, task_type::SIMPLE_DUCK);
        if t.is_some() {
            return t;
        }
        if ignore_simplest != 0 {
            return None;
        }
        self.simplest_of_type(task_type::SIMPLE_DUCK)
    }

    /// Only a player flies a jetpack.
    #[hook(addr = 0x601110, conv = thiscall, name = "CPedIntelligence::GetTaskJetPack", expect = "56 8B F1 8B 0E")]
    pub fn get_task_jet_pack(self) -> Option<Task> {
        if ped_is_player(self.ped().read().into()) == 0 {
            return None;
        }
        self.simplest_of_type(task_type::SIMPLE_JETPACK)
    }

    #[hook(addr = 0x601150, conv = thiscall, name = "CPedIntelligence::GetTaskInAir", expect = "56 83 C1 04 E8 77 08 08 00")]
    pub fn get_task_in_air(self) -> Option<Task> {
        self.simplest_of_type(task_type::SIMPLE_IN_AIR)
    }

    #[hook(addr = 0x601180, conv = thiscall, name = "CPedIntelligence::GetTaskClimb", expect = "56 83 C1 04 E8 47 08 08 00")]
    pub fn get_task_climb(self) -> Option<Task> {
        self.simplest_of_type(task_type::SIMPLE_CLIMB)
    }

    /// The ped holds the parachute, is not standing, is not submerged, and one of its partial anims comes from
    /// the parachute anim block.
    #[hook(addr = 0x6011B0, conv = thiscall, name = "CPedIntelligence::GetUsingParachute", expect = "8B 01 0F BE 88 18 07 00 00")]
    pub fn get_using_parachute(self) -> u8 {
        let ped = self.ped().get();
        let slot = ped.active_weapon_slot().read() as i32;
        if ped.weapons().at(slot as usize).weapon_type().read() != WEAPON_PARACHUTE {
            return 0;
        }
        if ped.flags().byte_intersects(PedFlags::IS_STANDING)
            || ped.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER)
        {
            return 0;
        }
        let mut anim: Option<AnimBlendAssociation> =
            clump_get_first_association_with_flags(ped.rw_object().read(), ANIM_FLAG_PARTIAL).into();
        while let Some(a) = anim {
            let block = anim_blocks().at(a.hierarchy().get().anim_block().read() as usize);
            if stricmp(block.name().ptr(), PARACHUTE_ANIM_BLOCK.ptr().cast()) == 0 {
                return 1;
            }
            anim = anim_get_next_association(a.ptr()).into();
        }
        0
    }

    /// The same ped type, or the other's ped type among this ped's respected or liked ones. The result is EAX;
    /// the original continues through the island 0x40A1AC.
    #[hook(addr = 0x601BC0, conv = thiscall, name = "CPedIntelligence::IsFriendlyWith", expect = "53 55 56 8B F1")]
    pub fn is_friendly_with(self, other: Ped) -> u32 {
        let respect = acquaintance_get(self.ped().get().acquaintance().ptr().addr() as u32, 0);
        let like = acquaintance_get(self.ped().get().acquaintance().ptr().addr() as u32, 1);
        let flag = ped_type_get_ped_flag(other.ped_type().read());
        if self.ped().get().ped_type().read() == other.ped_type().read() || respect & flag != 0 || like & flag != 0 {
            1
        } else {
            0
        }
    }

    /// The other's ped type among this ped's disliked or hated ones (EAX).
    #[hook(addr = 0x601C30, conv = thiscall, name = "CPedIntelligence::IsThreatenedBy", expect = "56 8B F1 8B 0E")]
    pub fn is_threatened_by(self, other: Ped) -> u32 {
        let dislike = acquaintance_get(self.ped().get().acquaintance().ptr().addr() as u32, 3);
        let hate = acquaintance_get(self.ped().get().acquaintance().ptr().addr() as u32, 4);
        let flag = ped_type_get_ped_flag(other.ped_type().read());
        (dislike & flag != 0 || hate & flag != 0) as u32
    }

    /// The move state of the simplest active task when it is a go-to task, else standing still.
    #[hook(addr = 0x601D70, conv = thiscall, name = "CPedIntelligence::GetMoveStateFromGoToTask", expect = "56 83 C1 04 E8 57 FC 07 00")]
    pub fn get_move_state_from_go_to_task(self) -> i32 {
        let t = self.task_manager().get_simplest_active_task();
        if let Some(task) = t
            && task_is_go_to_task(task.ptr()) != 0
        {
            return task.downcast::<TaskSimpleGoTo>().move_state().read();
        }
        PEDMOVE_STILL
    }

    #[hook(addr = 0x600BE0, conv = thiscall, name = "CPedIntelligence::SetHearingRange", expect = "8B 44 24 04 89 81 BC 00 00 00")]
    pub fn set_hearing_range(self, range: f32) {
        self.hearing_range().write(range);
    }

    #[hook(addr = 0x600BF0, conv = thiscall, name = "CPedIntelligence::SetSeeingRange", expect = "8B 44 24 04 89 81 C0 00 00 00")]
    pub fn set_seeing_range(self, range: f32) {
        self.seeing_range().write(range);
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_PED_INTELLIGENCE_ADD_TASK_EVENT_RESPONSE_TEMP,
    HOOK_PED_INTELLIGENCE_ADD_TASK_EVENT_RESPONSE_NON_TEMP,
    HOOK_PED_INTELLIGENCE_FIND_TASK_BY_TYPE,
    HOOK_PED_INTELLIGENCE_GET_TASK_FIGHTING,
    HOOK_PED_INTELLIGENCE_GET_TASK_THROW,
    HOOK_PED_INTELLIGENCE_GET_TASK_HOLD,
    HOOK_PED_INTELLIGENCE_GET_TASK_SWIM,
    HOOK_PED_INTELLIGENCE_GET_TASK_DUCK,
    HOOK_PED_INTELLIGENCE_GET_TASK_JET_PACK,
    HOOK_PED_INTELLIGENCE_GET_TASK_IN_AIR,
    HOOK_PED_INTELLIGENCE_GET_TASK_CLIMB,
    HOOK_PED_INTELLIGENCE_GET_USING_PARACHUTE,
    HOOK_PED_INTELLIGENCE_IS_FRIENDLY_WITH,
    HOOK_PED_INTELLIGENCE_IS_THREATENED_BY,
    HOOK_PED_INTELLIGENCE_GET_MOVE_STATE_FROM_GO_TO_TASK,
    HOOK_PED_INTELLIGENCE_SET_HEARING_RANGE,
    HOOK_PED_INTELLIGENCE_SET_SEEING_RANGE,
];
