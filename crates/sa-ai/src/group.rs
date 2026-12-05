//! `CEventGroup`: the sixteen events a ped has noticed and not handled yet. Adding an event lets an editable
//! response inform the ped's group, its respected friends and the occupants of its vehicle first; the handler
//! takes the event of the highest priority. Ported from the 1.0 US bytes (the exe wins over gta-reversed).

use sa_core::abi::HookReg;
use sa_core::view::View;
use sa_core::{hook, orig};
use sa_world::views::Ped;

use crate::bindings::editable_compute_response_task_of_type;
use crate::bindings::editable_compute_response_task_type;
use crate::views::{
    event_type, task_type, Event, EventDamage, EventDamageFlags, EventEditableResponse, EventGroup, EventScriptCommand,
    PedIntelligence,
};
use sa_world::bindings::event_will_respond;
use sa_world::bindings::intel_record_event_for_script;

const VTABLE_EVENT_GROUP: u32 = 0x85AAB0;
const MAX_EVENTS: i32 = 16;

orig! {
    impl EventEditableResponse {
        pub fn inform_group(self, ped: Ped) = thiscall 0x4B7DF0 => unported;
        pub fn inform_respected_friends(self, ped: Ped) = thiscall 0x4B2B00 => unported;
        pub fn trigger_look_at(self, ped: Ped) = thiscall 0x4AC5A0 => unported;
        pub fn inform_vehicle_occupants(self, ped: Ped) = thiscall 0x4AC4A0 => unported;
    }
}

#[hook]
impl EventGroup {
    #[hook(addr = 0x4AB340, conv = thiscall, name = "CEventGroup::Constructor", expect = "8B 44 24 04 8B D1")]
    pub fn constructor(self, ped: Option<Ped>) -> EventGroup {
        self.ped().write(ped);
        self.vtable().write(VTABLE_EVENT_GROUP);
        self.count().write(0);
        for slot in self.events().iter() {
            slot.write(None);
        }
        self
    }

    /// With `keep_script_task`, the first script command whose task keeps the ped in its group is kept (the
    /// scan reads every slot without a null test); every other event is deleted and the kept one becomes the
    /// only event.
    #[hook(addr = 0x4AB370, conv = thiscall, name = "CEventGroup::Flush", expect = "51 8A 44 24 08")]
    pub fn flush(self, keep_script_task: u8) {
        let mut saved = None;
        if keep_script_task != 0 {
            let mut i = 0;
            while i < self.count().read() {
                let event = self.events().at(i as usize).get();
                if event.event_type() == event_type::SCRIPT_COMMAND {
                    let task = event.downcast::<EventScriptCommand>().task().read();
                    if let Some(task) = task
                        && task.task_type() == task_type::COMPLEX_BE_IN_GROUP
                    {
                        saved = self.events().at(i as usize).read();
                        self.events().at(i as usize).write(None);
                        break;
                    }
                }
                i += 1;
            }
        }
        let mut i = 0;
        while i < self.count().read() {
            let slot = self.events().at(i as usize);
            if let Some(event) = slot.read() {
                event.delete(1);
                slot.write(None);
            }
            i += 1;
        }
        self.count().write(0);
        if saved.is_some() {
            self.events().at(0).write(saved);
            self.count().write(1);
        }
    }

    /// With a ped: an editable response works out its response first and is not stored when the ped will not
    /// respond (unless it is a damage event to be added to the group anyway); an event that does not affect the
    /// ped is dropped; otherwise the response informs the group, the respected friends (not for a stealth kill),
    /// triggers the look-at and informs the vehicle's occupants, and the script hears of the event. A stored
    /// event is a clone with `valid` set, reported as a crime when there is a ped.
    #[hook(addr = 0x4AB420, conv = thiscall, name = "CEventGroup::Add-", expect = "51 53 56 8B 74 24 10")]
    pub fn add(self, event: Event, valid: u8) -> Option<Event> {
        if self.ped().read().is_some() {
            let mut add = true;
            let (mut group, mut friends, mut look) = (0u8, 0u8, 0u8);
            if event.has_editable_response() != 0 {
                group = editable_compute_response_task_of_type(event.ptr(), self.ped().read().into(), task_type::SIMPLE_INFORM_GROUP);
                friends = editable_compute_response_task_of_type(
                    event.ptr(),
                    self.ped().read().into(),
                    task_type::SIMPLE_INFORM_RESPECTED_FRIENDS,
                );
                look = editable_compute_response_task_of_type(
                    event.ptr(),
                    self.ped().read().into(),
                    task_type::SIMPLE_LOOK_AT_ENTITY_OR_COORD,
                );
                editable_compute_response_task_type(event.ptr(), self.ped().read().into(), 0);
                if event_will_respond(event.ptr()) == 0
                    && !(event.event_type() == event_type::DAMAGE
                        && event.downcast::<EventEditableResponse>().add_to_event_group().read())
                {
                    add = false;
                }
            }
            if event.affects_ped(self.ped().read()) == 0 {
                return None;
            }
            if event.has_editable_response() != 0 {
                let response: EventEditableResponse = event.downcast();
                if group != 0 {
                    response.inform_group(self.ped().get());
                }
                if friends != 0
                    && !(event.event_type() == event_type::DAMAGE
                        && event.downcast::<EventDamage>().flags().read().contains(EventDamageFlags::STEALTH_MODE))
                {
                    response.inform_respected_friends(self.ped().get());
                }
                if look != 0 {
                    response.trigger_look_at(self.ped().get());
                }
                response.inform_vehicle_occupants(self.ped().get());
            }
            let intelligence = PedIntelligence::of(self.ped().get());
            let priority = event.event_priority();
            let ty = event.event_type();
            intel_record_event_for_script(intelligence.ptr(), ty, priority);
            if !add {
                return None;
            }
        }
        if self.count().read() >= MAX_EVENTS {
            return None;
        }
        let clone = event.clone_event();
        clone.valid().write_raw(valid);
        if let Some(ped) = self.ped().read() {
            clone.report_criminal_event(ped);
        }
        let n = self.count().read();
        self.events().at(n as usize).write(Some(clone));
        self.count().update(|c| c.wrapping_add(1));
        Some(clone)
    }

    /// A stored event is cleared from its slot and deleted (a tail jump into its scalar deleting destructor).
    #[hook(addr = 0x4AB5A0, conv = thiscall, name = "CEventGroup::Remove", expect = "57 8B F9 8B 4C 24 08")]
    pub fn remove(self, event: Option<Event>) {
        let Some(event) = event else {
            return;
        };
        for i in 0..self.count().read() {
            let slot = self.events().at(i as usize);
            if slot.read() == Some(event) {
                slot.write(None);
                event.delete(1);
                return;
            }
        }
    }

    /// True for null; else whether a stored event has the same type (the stored event's type is asked first,
    /// then the argument's, every round).
    #[hook(addr = 0x4AB5E0, conv = thiscall, name = "CEventGroup::HasEventOfType", expect = "51 53 55 8B 6C 24 10")]
    pub fn has_event_of_type(self, event: Option<Event>) -> u8 {
        let Some(event) = event else {
            return 1;
        };
        let mut i = 0;
        while i < self.count().read() {
            let stored = self.events().at(i as usize).get().event_type();
            if event.event_type() == stored {
                return 1;
            }
            i += 1;
        }
        0
    }

    #[hook(addr = 0x4AB650, conv = thiscall, name = "CEventGroup::GetEventOfType", expect = "53 55 56 57 8B F9")]
    pub fn get_event_of_type(self, ty: i32) -> Option<Event> {
        let mut i = 0;
        while i < self.count().read() {
            if self.events().at(i as usize).get().event_type() == ty {
                return self.events().at(i as usize).read();
            }
            i += 1;
        }
        None
    }

    #[hook(addr = 0x4AB6A0, conv = thiscall, name = "CEventGroup::HasEvent", expect = "8B 51 08 56 33 C0")]
    pub fn has_event(self, event: Option<Event>) -> u8 {
        (0..self.count().read()).any(|i| self.events().at(i as usize).read() == event) as u8
    }

    /// Every stored event grows one tick older (no null test).
    #[hook(addr = 0x4AB6D0, conv = thiscall, name = "CEventGroup::TickEvents", expect = "8B 41 08 33 D2")]
    pub fn tick_events(self) {
        let mut i = 0;
        while i < self.count().read() {
            let event = self.events().at(i as usize).get();
            event.time_active().update(|t| t.wrapping_add(1));
            i += 1;
        }
    }

    /// Moves the stored events to the front, in order, and counts them.
    #[hook(addr = 0x4AB700, conv = thiscall, name = "CEventGroup::Reorganise", expect = "8B 41 08 83 EC 40")]
    pub fn reorganise(self) {
        let mut kept: [Option<Event>; 16] = [None; 16];
        let mut n = 0usize;
        let mut i = 0;
        while i < self.count().read() {
            let slot = self.events().at(i as usize);
            if let Some(event) = slot.read() {
                kept[n] = Some(event);
                n += 1;
                slot.write(None);
            }
            i += 1;
        }
        self.count().write(n as i32);
        for (k, event) in kept.iter().take(n).enumerate() {
            self.events().at(k).write(*event);
        }
    }

    /// Deletes every stored event that is no longer valid for the ped, and with `all_but_script_commands` every
    /// valid one that is not a script command.
    #[hook(addr = 0x4AB760, conv = thiscall, name = "CEventGroup::RemoveInvalidEvents", expect = "53 55 8B E9 8B 45 08")]
    pub fn remove_invalid_events(self, all_but_script_commands: u8) {
        let mut i = 0;
        while i < self.count().read() {
            let slot = self.events().at(i as usize);
            if let Some(event) = slot.read() {
                let remove = event.is_valid(self.ped().read()) == 0
                    || (all_but_script_commands != 0 && event.event_type() != event_type::SCRIPT_COMMAND);
                if remove {
                    event.delete(1);
                    slot.write(None);
                }
            }
            i += 1;
        }
    }

    /// Over the slots (no null test), the priority then the type of each: a candidate needs a priority at least
    /// the best so far (above it for a script command; the best starts at -1) and must affect the ped (the slot
    /// re-read); the last such event wins.
    #[hook(addr = 0x4AB7C0, conv = thiscall, name = "CEventGroup::GetHighestPriorityEvent", expect = "83 EC 0C 55 8B E9")]
    pub fn get_highest_priority_event(self) -> Option<Event> {
        let mut best_priority = -1i32;
        let mut best = None;
        let mut i = 0;
        while i < self.count().read() {
            let event = self.events().at(i as usize).get();
            let priority = event.event_priority();
            let candidate = if event.event_type() == event_type::SCRIPT_COMMAND {
                priority > best_priority
            } else {
                priority >= best_priority
            };
            if candidate && self.events().at(i as usize).get().affects_ped(self.ped().read()) != 0 {
                best_priority = priority;
                best = Some(event);
            }
            i += 1;
        }
        best
    }

    #[hook(addr = 0x4AB840, conv = thiscall, name = "CEventGroup::HasScriptCommandOfTaskType", expect = "53 55 56 8B E9")]
    pub fn has_script_command_of_task_type(self, ty: i32) -> u8 {
        let mut i = 0;
        while i < self.count().read() {
            if let Some(event) = self.events().at(i as usize).read()
                && event.event_type() == event_type::SCRIPT_COMMAND
            {
                let task = self.events().at(i as usize).get().downcast::<EventScriptCommand>().task().read();
                if let Some(task) = task
                    && task.task_type() == ty
                {
                    return 1;
                }
            }
            i += 1;
        }
        0
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_EVENT_GROUP_CONSTRUCTOR,
    HOOK_EVENT_GROUP_FLUSH,
    HOOK_EVENT_GROUP_ADD,
    HOOK_EVENT_GROUP_REMOVE,
    HOOK_EVENT_GROUP_HAS_EVENT_OF_TYPE,
    HOOK_EVENT_GROUP_GET_EVENT_OF_TYPE,
    HOOK_EVENT_GROUP_HAS_EVENT,
    HOOK_EVENT_GROUP_TICK_EVENTS,
    HOOK_EVENT_GROUP_REORGANISE,
    HOOK_EVENT_GROUP_REMOVE_INVALID_EVENTS,
    HOOK_EVENT_GROUP_GET_HIGHEST_PRIORITY_EVENT,
    HOOK_EVENT_GROUP_HAS_SCRIPT_COMMAND_OF_TASK_TYPE,
];
