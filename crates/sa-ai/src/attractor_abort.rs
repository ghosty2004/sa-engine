//! `CPedAttractor::AbortPedTasks` and `CPedAttractorManager::RemoveEffect<CPedAttractor>`: an attractor's
//! ped/task pairs emptied when its effect is removed. Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::{hook, orig};

orig! {
    /// a task's scalar deleting destructor (vtable slot 0)
    fn task_delete(task: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
}

sa_core::view!(pub struct PedTaskPair, size 0x14);

impl PedTaskPair {
    #[inline(always)]
    fn ped(self) -> Field<GPtr<u8>> {
        self.field(0x0)
    }

    #[inline(always)]
    fn task(self) -> Field<GPtr<u8>> {
        self.field(0x4)
    }

    #[inline(always)]
    fn slot(self) -> Field<i32> {
        self.field(0x8)
    }
}

sa_core::view!(pub struct AttractorTasks, size 0x10);

impl AttractorTasks {
    #[inline(always)]
    fn effect(self) -> Field<GPtr<u8>> {
        self.field(0x4)
    }

    #[inline(always)]
    fn pairs_first(self) -> Field<GPtr<u8>> {
        self.field(0x30)
    }

    #[inline(always)]
    fn pairs_last(self) -> Field<GPtr<u8>> {
        self.field(0x34)
    }
}

sa_core::view!(pub struct AttractorPtrVector, size 0x10);

impl AttractorPtrVector {
    #[inline(always)]
    fn first(self) -> Field<GPtr<u8>> {
        self.field(0x4)
    }

    #[inline(always)]
    fn last(self) -> Field<GPtr<u8>> {
        self.field(0x8)
    }
}

/// `CPedAttractor::AbortPedTasks()` (0x5EAF60, thiscall): every ped/task pair (+0x30, 0x14 each; the count a
/// signed division) loses its ped, its task is deleted (slot 0, flag 1) and cleared, its slot becomes -1.
#[hook(addr = 0x5EAF60, conv = thiscall, name = "CPedAttractor::AbortPedTasks", expect = "55 8B E9 8B 45 30",
       unverified = "frontier-rest-7", route = "L2", hazards = "heap-writes")]
pub fn abort_ped_tasks(this: GPtr<u8>) {
    let a = AttractorTasks::from_ptr(this);
    let first = a.pairs_first().read();
    let n = if first.is_null() {
        0
    } else {
        (a.pairs_last().read().addr() as i32).wrapping_sub(first.addr() as i32) / 0x14
    };
    for i in 0..n.max(0) as isize {
        let pair = PedTaskPair::from_ptr(a.pairs_first().read()).offset(i);
        let task = pair.task().read();
        pair.ped().write(GPtr::NULL);
        if !task.is_null() {
            task_delete(task, 1);
        }
        pair.task().write(GPtr::NULL);
        pair.slot().write(-1);
    }
}

/// `CPedAttractorManager::RemoveEffect<CPedAttractor>(effect, attractors)` (0x5EB5F0, thiscall, `ret 8`): every
/// attractor of the vector whose effect (+4) is `effect` has its ped tasks aborted. Returns false.
#[hook(addr = 0x5EB5F0, conv = thiscall, name = "CPedAttractorManager::RemoveEffect<CPedAttractor>",
       expect = "53 8B 5C 24 0C 8B 43 04",
       unverified = "frontier-rest-7", route = "L2", hazards = "heap-writes,ax-al-return")]
pub fn remove_effect(_this: GPtr<u8>, effect: GPtr<u8>, attractors: GPtr<u8>) -> bool {
    let v = AttractorPtrVector::from_ptr(attractors);
    let first = v.first().read();
    let n = if first.is_null() { 0 } else { ((v.last().read().addr() as i32).wrapping_sub(first.addr() as i32)) >> 2 };
    for i in 0..n.max(0) as isize {
        let attractor = v.first().read().cast::<GPtr<u8>>().wrapping_index(i as i32).read();
        if AttractorTasks::from_ptr(attractor).effect().read() == effect {
            abort_ped_tasks(attractor);
        }
    }
    false
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_ABORT_PED_TASKS, HOOK_REMOVE_EFFECT];
