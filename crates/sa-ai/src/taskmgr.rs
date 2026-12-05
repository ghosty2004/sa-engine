//! `CTaskManager`: a ped's five primary task slots (physical response, event response temp / non-temp,
//! primary, default) and six secondary ones (attack, duck, say, facial complex, partial anim, IK), how tasks
//! are set, replaced and aborted, and the per-frame walk that lets parents control their sub-tasks and runs the
//! simplest task of each chain. Ported from the 1.0 US bytes (the exe wins over gta-reversed and the specs).
//! Calls between these methods go through their dispatchers (the original address in phase A), as the
//! original's calls do.

use sa_core::abi::HookReg;
use sa_core::view::{Field, OrNull, View};
use sa_core::{hook, orig};
use sa_world::views::Ped;

use crate::views::{Event, Task, TaskComplex, TaskManager, TaskSimple};

const ABORT_PRIORITY_URGENT: i32 = 1;
const ABORT_PRIORITY_IMMEDIATE: i32 = 2;
const PRIMARY_SLOTS: usize = 5;
const SECONDARY_SLOTS: usize = 6;

orig! {
    impl TaskManager {
        pub fn get_active_task(self) -> Option<Task> = thiscall 0x681720 => unported;
        pub fn get_simplest_active_task(self) -> Option<Task> = thiscall 0x6819D0 => unported;
    }
}

impl TaskManager {
    /// Slot `i` of the eleven task slots, the six secondary ones following the five primary ones.
    fn slot(self, i: usize) -> Field<Option<Task>> {
        self.primary_tasks().at(i)
    }

    /// Deletes the task in `slot` (re-read and null-tested) and clears the slot.
    fn delete_and_clear(self, slot: Field<Option<Task>>) {
        if let Some(t) = slot.read() {
            t.delete(1);
        }
        slot.write(None);
    }

    fn flush_all(self) {
        for slot in self.primary_tasks().iter() {
            self.delete_and_clear(slot);
        }
        for slot in self.secondary_tasks().iter() {
            self.delete_and_clear(slot);
        }
    }

    /// Whether the chain from `task` ends in a simple task.
    fn ends_simple(task: Option<Task>) -> bool {
        Task::last_of(task).or_null().is_simple() != 0
    }
}

#[hook]
impl TaskManager {
    #[hook(addr = 0x6816A0, conv = thiscall, name = "CTaskManager::Constructor", expect = "8B 44 24 04 8B D1")]
    pub fn constructor(self, ped: Ped) -> TaskManager {
        self.ped().set(ped);
        for i in 0..PRIMARY_SLOTS + SECONDARY_SLOTS {
            self.slot(i).write(None);
        }
        self
    }

    /// The primary loop continues through the island 0x403AAB (`mov [edi+esi*4], 0; jmp 0x6816EA`); the same as
    /// `Flush`.
    #[hook(addr = 0x6816D0, conv = thiscall, name = "CTaskManager::Destructor", expect = "56 57 8B F9 33 F6")]
    pub fn destructor(self) {
        self.flush_all();
    }

    #[hook(addr = 0x681850, conv = thiscall, name = "CTaskManager::Flush", expect = "56 57 8B F9 33 F6")]
    pub fn flush(self) {
        self.flush_all();
    }

    /// Walks the chain of primary slot `slot`; while nothing matched, compares `GetTaskType()` with `ty` and then
    /// calls `GetSubTask` (also on the task that matched).
    #[hook(addr = 0x6817D0, conv = thiscall, name = "CTaskManager::FindTaskByType", expect = "8B 44 24 04 56")]
    pub fn find_task_by_type(self, slot: i32, ty: i32) -> Option<Task> {
        let mut t = self.primary_tasks().at(slot as usize).read();
        let mut found = None;
        while let Some(task) = t
            && found.is_none()
        {
            if task.task_type() == ty {
                found = Some(task);
            }
            t = task.get_sub_task();
        }
        found
    }

    #[hook(addr = 0x681810, conv = thiscall, name = "CTaskManager::GetTaskSecondary", expect = "8B 44 24 04 8B 44 81 14")]
    pub fn get_task_secondary(self, slot: i32) -> Option<Task> {
        self.secondary_tasks().at(slot as usize).read()
    }

    /// Walks the chain of the first non-null primary task only, then, if nothing matched, the chains of the six
    /// secondary tasks. After a match the original still calls `GetSubTask` once on the matched task before
    /// leaving the chain.
    #[hook(addr = 0x681740, conv = thiscall, name = "CTaskManager::FindActiveTaskByType", expect = "53 56 57 33 DB")]
    pub fn find_active_task_by_type(self, ty: i32) -> Option<Task> {
        let mut found = None;
        let walk = |mut t: Option<Task>, found: &mut Option<Task>| {
            while let Some(task) = t
                && found.is_none()
            {
                if task.task_type() == ty {
                    *found = Some(task);
                }
                t = task.get_sub_task();
            }
        };
        if let Some(slot) = self.primary_tasks().iter().find(|s| s.read().is_some()) {
            walk(slot.read(), &mut found);
            if found.is_some() {
                return found;
            }
        }
        for slot in self.secondary_tasks().iter() {
            walk(slot.read(), &mut found);
        }
        found
    }

    /// Every task, primary then secondary, is asked to abort immediately; when it agrees, the slot's task
    /// (re-read) is deleted and the slot cleared.
    #[hook(addr = 0x6818A0, conv = thiscall, name = "CTaskManager::FlushImmediately", expect = "53 56 57 8B F9")]
    pub fn flush_immediately(self) {
        for i in 0..PRIMARY_SLOTS + SECONDARY_SLOTS {
            let slot = self.slot(i);
            if let Some(t) = slot.read()
                && t.make_abortable(self.ped().get(), ABORT_PRIORITY_IMMEDIATE, None) != 0
            {
                self.delete_and_clear(slot);
            }
        }
    }

    /// From `task` up its parents: the first whose `CreateNextSubTask` returns a task gets it and `AddSubTasks`
    /// runs on it; every task before it gets `SetSubTask(null)`.
    #[hook(addr = 0x681920, conv = thiscall, name = "CTaskManager::SetNextSubTask", expect = "53 56 8B 74 24 0C")]
    pub fn set_next_sub_task(self, task: Option<TaskComplex>) {
        let mut t = task;
        while let Some(task) = t {
            let next = task.create_next_sub_task(self.ped().get());
            if next.is_some() {
                task.set_sub_task(next);
                self.add_sub_tasks(next);
                return;
            }
            task.set_sub_task(None);
            t = task.parent().read();
        }
    }

    #[hook(addr = 0x681970, conv = cdecl, name = "CTaskManager::GetLastTaskOf-of-task", expect = "8B 4C 24 04 33 C0")]
    pub fn get_last_task_of(task: Option<Task>) -> Option<Task> {
        Task::last_of(task)
    }

    /// The primary tasks only.
    #[hook(addr = 0x6819A0, conv = thiscall, name = "CTaskManager::StopTimers", expect = "53 8B 5C 24 08")]
    pub fn stop_timers(self, event: Option<Event>) {
        for slot in self.primary_tasks().iter() {
            if let Some(t) = slot.read() {
                t.stop_timer(event);
            }
        }
    }

    #[hook(addr = 0x681A00, conv = thiscall, name = "CTaskManager::GetLastTaskOf-at-index", expect = "8B 44 24 04 8B 0C 81")]
    pub fn get_last_task_of_slot(self, slot: i32) -> Option<Task> {
        Task::last_of(self.primary_tasks().at(slot as usize).read())
    }

    /// Down from `task` while the task is complex: its first sub-task becomes its sub-task and the walk goes on
    /// with it; none calls `SetNextSubTask` on the task's parent and stops.
    #[hook(addr = 0x681A30, conv = thiscall, name = "CTaskManager::AddSubTasks", expect = "53 56 8B 74 24 0C")]
    pub fn add_sub_tasks(self, task: Option<Task>) {
        let mut t = task;
        while let Some(task) = t {
            if task.is_simple() != 0 {
                return;
            }
            let complex: TaskComplex = task.downcast();
            let sub = complex.create_first_sub_task(self.ped().get());
            if sub.is_some() {
                complex.set_sub_task(sub);
            } else {
                self.set_next_sub_task(task.parent().read());
            }
            t = sub;
        }
    }

    /// Down from `task` while the task is complex: when `ControlSubTask` answers another task than the current
    /// sub-task, the old one is asked to abort (the answer ignored), the new one is set and expanded, and the
    /// walk stops; else it goes on with `GetSubTask()` (called again).
    #[hook(addr = 0x681A80, conv = thiscall, name = "CTaskManager::ParentsControlChildren", expect = "55 56 8B 74 24 0C")]
    pub fn parents_control_children(self, task: Option<Task>) {
        let mut t = task;
        while let Some(task) = t {
            if task.is_simple() != 0 {
                return;
            }
            let complex: TaskComplex = task.downcast();
            let sub = task.get_sub_task();
            let control = complex.control_sub_task(self.ped().get());
            if sub != control {
                sub.or_null().make_abortable(self.ped().get(), ABORT_PRIORITY_URGENT, None);
                complex.set_sub_task(control);
                self.add_sub_tasks(control);
                return;
            }
            t = task.get_sub_task();
        }
    }

    /// The bool is unused. A null task deletes and clears a non-null slot. Otherwise, unless the slot already
    /// holds `task`, the old task is deleted, `task` stored and expanded; a chain that then does not end in a
    /// simple task is deleted and the slot cleared.
    #[hook(addr = 0x681AF0, conv = thiscall, name = "CTaskManager::SetTask", expect = "53 8B 5C 24 08")]
    pub fn set_task(self, task: Option<Task>, slot: i32, _unused: u8) {
        let slot = self.primary_tasks().at(slot as usize);
        if task.is_none() && slot.read().is_some() {
            // the slot's task (non-null here) is deleted without a second test
            slot.get().delete(1);
            slot.write(None);
            return;
        }
        let current = slot.read();
        if current == task {
            return;
        }
        if let Some(current) = current {
            current.delete(1);
        }
        slot.write(task);
        self.add_sub_tasks(task);
        let Some(t) = slot.read() else {
            return;
        };
        if Self::get_last_task_of(Some(t)).or_null().is_simple() != 0 {
            return;
        }
        self.delete_and_clear(slot);
    }

    /// As `SetTask` on a secondary slot, without the null-task shortcut and with the chain walk inlined.
    #[hook(addr = 0x681B60, conv = thiscall, name = "CTaskManager::SetTaskSecondary", expect = "53 8B 5C 24 08")]
    pub fn set_task_secondary(self, task: Option<Task>, slot: i32) {
        let slot = self.secondary_tasks().at(slot as usize);
        let current = slot.read();
        if current == task {
            return;
        }
        if let Some(current) = current {
            current.delete(1);
        }
        slot.write(task);
        self.add_sub_tasks(task);
        let Some(t) = slot.read() else {
            return;
        };
        if Self::ends_simple(Some(t)) {
            return;
        }
        self.delete_and_clear(slot);
    }

    /// Deletes and clears the temporary event response if there is one, else the non-temporary one.
    #[hook(addr = 0x681BD0, conv = thiscall, name = "CTaskManager::ClearTaskEventResponse", expect = "56 8B F1 8B 46 04")]
    pub fn clear_task_event_response(self) {
        let temp = self.primary_tasks().at(1);
        if let Some(t) = temp.read() {
            t.delete(1);
            temp.write(None);
            return;
        }
        let non_temp = self.primary_tasks().at(2);
        if let Some(t) = non_temp.read() {
            t.delete(1);
            non_temp.write(None);
        }
    }

    /// Once per ped per frame.
    ///
    /// Primary: the first non-null slot. If its chain does not end in a simple task, the slot is deleted and
    /// cleared and the function returns (the secondaries are not processed on this path). Otherwise up to 11
    /// rounds (the 11th sets the stop flag first): parents control their children; a chain whose end is not
    /// simple moves on to the end's parent's next sub-task, and if the new end is still not simple the slot is
    /// deleted and cleared. Then the end processes the ped; false ends the primary part; true moves on to the
    /// next sub-task, and a slot task left without a sub-task is deleted and cleared; otherwise another round
    /// unless the stop flag is set.
    ///
    /// Secondary slots (the task held in a register, not re-read): the same without the round limit, the slot
    /// cleared after its task is deleted.
    #[hook(addr = 0x681C10, conv = thiscall, name = "CTaskManager::ManageTasks", expect = "51 53 55 56 57")]
    pub fn manage_tasks(self) {
        if let Some(slot) = self.primary_tasks().iter().find(|s| s.read().is_some()) {
            if !Self::ends_simple(slot.read()) {
                self.delete_and_clear(slot);
                return;
            }
            let mut count = 0u32;
            let mut stop = false;
            loop {
                count += 1;
                if count > 10 {
                    stop = true;
                }
                self.parents_control_children(slot.read());
                let end = Task::last_of(slot.read()).or_null();
                if end.is_simple() == 0 {
                    self.set_next_sub_task(end.parent().read());
                    if !Self::ends_simple(slot.read()) {
                        self.delete_and_clear(slot);
                        break;
                    }
                }
                let end = Task::last_of(slot.read()).or_null();
                if end.downcast::<TaskSimple>().process_ped(self.ped().get()) == 0 {
                    break;
                }
                self.set_next_sub_task(end.parent().read());
                if slot.read().or_null().get_sub_task().is_none() {
                    self.delete_and_clear(slot);
                    break;
                }
                if stop {
                    break;
                }
            }
        }
        for slot in self.secondary_tasks().iter() {
            let Some(t) = slot.read() else {
                continue;
            };
            loop {
                self.parents_control_children(Some(t));
                if !Self::ends_simple(Some(t)) {
                    t.delete(1);
                    slot.write(None);
                    break;
                }
                let end = Task::last_of(Some(t)).or_null();
                if end.downcast::<TaskSimple>().process_ped(self.ped().get()) == 0 {
                    break;
                }
                self.set_next_sub_task(end.parent().read());
                if t.get_sub_task().is_none() {
                    t.delete(1);
                    slot.write(None);
                    break;
                }
            }
        }
    }
}

/// `CTaskManager::GetActiveTask` (0x681720): the first non-null primary task, else null. Not hookable: the loop
/// branches back to 0x681722, inside the 5-byte patch, so it is a native port (a free function: `#[native]` does
/// not go on methods); callers use [`TaskManager::get_active_task`].
#[sa_core::native(addr = 0x681720, conv = thiscall, name = "CTaskManager::GetActiveTask")]
pub fn task_manager_get_active_task(this: TaskManager) -> Option<Task> {
    this.primary_tasks().iter().map(|s| s.read()).find(Option::is_some).flatten()
}

/// `CTaskManager::GetSimplestActiveTask` (0x6819D0): the last task of the first non-null primary chain, null
/// when every primary slot is empty. Not hookable for the same reason as `GetActiveTask`.
#[sa_core::native(addr = 0x6819D0, conv = thiscall, name = "CTaskManager::GetSimplestActiveTask")]
pub fn task_manager_get_simplest_active_task(this: TaskManager) -> Option<Task> {
    Task::last_of(task_manager_get_active_task(this))
}

/// `CTaskManager::HasTaskSecondary(const CTask*)` (0x681820): whether one of the six secondary slots holds
/// `task`. Not registered: the protection code at 0xE1BC65 stores the immediate 0x681824, inside the patched
/// entry bytes.
pub fn has_task_secondary(this: TaskManager, task: Option<Task>) -> u8 {
    for slot in this.secondary_tasks().iter() {
        if slot.read() == task {
            return 1;
        }
    }
    0
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_MANAGER_CONSTRUCTOR,
    HOOK_TASK_MANAGER_DESTRUCTOR,
    HOOK_TASK_MANAGER_FLUSH,
    HOOK_TASK_MANAGER_FIND_TASK_BY_TYPE,
    HOOK_TASK_MANAGER_GET_TASK_SECONDARY,
    HOOK_TASK_MANAGER_FIND_ACTIVE_TASK_BY_TYPE,
    HOOK_TASK_MANAGER_FLUSH_IMMEDIATELY,
    HOOK_TASK_MANAGER_SET_NEXT_SUB_TASK,
    HOOK_TASK_MANAGER_GET_LAST_TASK_OF,
    HOOK_TASK_MANAGER_STOP_TIMERS,
    HOOK_TASK_MANAGER_GET_LAST_TASK_OF_SLOT,
    HOOK_TASK_MANAGER_ADD_SUB_TASKS,
    HOOK_TASK_MANAGER_PARENTS_CONTROL_CHILDREN,
    HOOK_TASK_MANAGER_SET_TASK,
    HOOK_TASK_MANAGER_SET_TASK_SECONDARY,
    HOOK_TASK_MANAGER_CLEAR_TASK_EVENT_RESPONSE,
    HOOK_TASK_MANAGER_MANAGE_TASKS,
];
