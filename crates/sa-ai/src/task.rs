//! The virtual methods every task has (`CTask`), and those of simple and complex tasks, called through the
//! object's vtable as the original does.

use sa_core::mem::GPtr;
use sa_core::orig;
use sa_world::views::Ped;

use crate::views::{Event, Task, TaskComplex, TaskSimple};

orig! {
    impl Task {
        /// The scalar deleting destructor (`delete task` passes 1).
        pub fn delete(self, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
        pub fn clone_task(self) -> GPtr<u8> = thiscall vslot 0x4 => unported;
        pub fn get_sub_task(self) -> Option<Task> = thiscall vslot 0x8 => unported;
        pub fn is_simple(self) -> u8 = thiscall vslot 0xC => unported;
        pub fn task_type(self) -> i32 = thiscall vslot 0x10 => unported;
        pub fn stop_timer(self, event: Option<Event>) = thiscall vslot 0x14 => unported;
        pub fn make_abortable(self, ped: Ped, priority: i32, event: Option<Event>) -> u8 = thiscall vslot 0x18 => unported;
    }
    impl TaskSimple {
        pub fn process_ped(self, ped: Ped) -> u8 = thiscall vslot 0x1C => unported;
        pub fn set_ped_position(self, ped: Ped) -> u8 = thiscall vslot 0x20 => unported;
    }
    impl TaskComplex {
        pub fn set_sub_task(self, sub: Option<Task>) = thiscall vslot 0x1C => unported;
        pub fn create_next_sub_task(self, ped: Ped) -> Option<Task> = thiscall vslot 0x20 => unported;
        pub fn create_first_sub_task(self, ped: Ped) -> Option<Task> = thiscall vslot 0x24 => unported;
        pub fn control_sub_task(self, ped: Ped) -> Option<Task> = thiscall vslot 0x28 => unported;
    }
}

impl Task {
    /// The end of the task's sub-task chain, null for null (one `GetSubTask` call per task of the chain): the walk
    /// the original inlines wherever it needs the simplest task.
    pub fn last_of(task: Option<Task>) -> Option<Task> {
        let mut last = None;
        let mut cur = task;
        while let Some(t) = cur {
            last = Some(t);
            cur = t.get_sub_task();
        }
        last
    }
}
