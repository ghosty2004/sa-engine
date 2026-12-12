//! WRITER-NATIVE (batch `native-2`): task `Clone` vslots reached on the native walk
//! (`CTaskSimpleGoToPoint::Clone`, `CTaskComplexChat::Clone`). Ported from the 1.0 US bytes; gta-reversed
//! as a reading aid.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::chat_ctor;
use crate::bindings::go_to_point_ctor as goto_point_ctor;
use crate::bindings::task_new as task_new_c;
use crate::views::{TaskComplexChat, TaskSimpleGoToPoint};
use sa_core::view::View;

#[hook]
impl TaskSimpleGoToPoint {
    /// `CTaskSimpleGoToPoint::Clone()` (0x66CC60, SEH frame): `operator new(0x30)`, then the constructor with
    /// +8 (move state), &+0xC (target), +0x18 (radius), +0x20 bit 0 (must overshoot) and bit 3 (stop exactly).
    /// Null when the pool is full.
    #[hook(addr = 0x66CC60, conv = thiscall, name = "CTaskSimpleGoToPoint::Clone", this = "CTaskSimpleGoToPoint",
           expect = "6A FF 68 2B 53 84 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new_c(0x30);
        if t.is_null() {
            return GPtr::NULL;
        }
        let b = self.go_to_point_flags().read().bits();
        goto_point_ctor(t, self.move_state().read() as u32, self.ptr().byte_add(0xC), self.radius().read().to_bits(), b & 1, (b >> 3) & 1)
    }
}

#[hook]
impl TaskComplexChat {
    /// `CTaskComplexChat::Clone()` (0x682DA0, SEH frame): `operator new(0x20)`, the constructor with +0xC (byte),
    /// +0x10, +0x14 and +0x18 (word), then the clone's +0x1A byte = this +0x1A. The original writes +0x1A also
    /// when the pool returned null (`[0x1A]`, kept).
    #[hook(addr = 0x682DA0, conv = thiscall, name = "CTaskComplexChat::Clone", this = "CTaskComplexChat",
           expect = "6A FF 68 AB 66 84 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "null-pool path writes address 0x1A (original bug)")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new_c(0x20);
        let r = if t.is_null() {
            GPtr::NULL
        } else {
            chat_ctor(t, self.is_chatter().read_raw(), self.chat_partner().read().into(), self.stage().read(), self.global_speech_context().read() as i16)
        };
        wr::<u8>(r, 0x1A, self.task_finished().read_raw());
        r
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_GO_TO_POINT_CLONE_TASK, HOOK_TASK_COMPLEX_CHAT_CLONE_TASK];
