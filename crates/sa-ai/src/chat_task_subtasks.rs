//! `CTaskComplexChat`'s sub-task functions (batch `attr-6`): `CreateFirstSubTask` 0x682E20 and `ControlSubTask`
//! 0x683060, reached by peds chatting at attractors. Layout (0x20 bytes): +0xC chatter flag, +0x10 the partner (a
//! registered reference), +0x14 stage, +0x18 global speech context (i16), +0x1A finished, +0x1C no-chat counter.
//! Ported from the 1.0 US bytes (gta-reversed as a reading aid; where it differs, the bytes are followed). Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::simple_chat_ctor;
use sa_core::bindings::general_random_int_in_range as random_int;
use sa_world::bindings::intel_find_task_by_type;
use crate::bindings::interesting_events_add;
use sa_world::bindings::ped_get_ped_talking as ped_get_talking;
use sa_world::bindings::ped_say;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::views::TaskComplexChat;
use sa_core::view::View;
orig! {
    /// `CTask::MakeAbortable(CPed*, int priority, const CEvent*)` (vtable slot 0x18, `ret 0xC`)
    fn task_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
}

/// `g_InterestingEvents`
const INTERESTING_EVENTS: usize = 0xC0B058;

#[hook]
impl TaskComplexChat {
    /// `CTaskComplexChat::CreateFirstSubTask(CPed*)` (0x682E20, thiscall, `ret 4`, SEH frame). Null without a partner.
    /// Not the chatter: `CTaskSimpleStandStill(999999, 0, 0, 8.0)`. The chatter says the context when it is above -1
    /// (signed 16-bit; the pushed dword's upper half is the partner pointer's, as the original leaves EAX), then
    /// `g_InterestingEvents.Add(1, ped)`; contexts 0xA4, 0xA7 and 0xA8 end the chat with `GetRandomNumberInRange(0, 3)`:
    /// 0..2 a `CTaskSimpleRunAnim(0, 0xA6 + n, 4.0, 0)`, else (unreachable) `CTaskSimpleChat(4000)`; any other context
    /// `CTaskSimpleChat(999999)`.
    #[hook(addr = 0x682E20, conv = thiscall, name = "CTaskComplexChat::CreateFirstSubTask", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn create_first_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let partner = rd::<u32>(self.ptr(), 0x10);
        if partner == 0 {
            return GPtr::NULL;
        }
        if !self.is_chatter().read() {
            let t = task_new(0x20);
            return if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 999_999, 0, 0, f32::from_bits(0x4100_0000)) };
        }
        let ctx = self.global_speech_context().read();
        if ctx as i16 > -1 {
            ped_say(ped, (partner & 0xFFFF_0000) | ctx as u32, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        }
        interesting_events_add(GPtr::from_addr(INTERESTING_EVENTS), 1, ped);
        let c = (self.global_speech_context().read() as i16) as i32;
        if c == 0xA4 || (c > 0xA6 && c <= 0xA8) {
            let n = random_int(0, 3);
            if (0..3).contains(&n) {
                let t = task_new(0x20);
                return if t.is_null() { GPtr::NULL } else { run_anim_ctor(t, 0, 0xA6 + n as u32, f32::from_bits(0x4080_0000), 0) };
            }
            let t = task_new(0x34);
            return if t.is_null() { GPtr::NULL } else { simple_chat_ctor(t, 4000) };
        }
        let t = task_new(0x34);
        if t.is_null() { GPtr::NULL } else { simple_chat_ctor(t, 999_999) }
    }

    /// `CTaskComplexChat::ControlSubTask(CPed*)` (0x683060, thiscall, `ret 4`). Null without a partner, or when finished
    /// (+0x1A) and the sub-task's `MakeAbortable(ped, 1, null)` succeeds. The partner's chat task (its intelligence's
    /// `FindTaskByType(0x4C2)`): a lower stage, or not finished with the same chatter flag, finishes this one. A chatter
    /// not talking: a non-chatter partner task that is not finished finishes both; the no-chat counter (+0x1C) counts
    /// up and above 50 finishes this one and the partner's. Returns the sub-task.
    #[hook(addr = 0x683060, conv = thiscall, name = "CTaskComplexChat::ControlSubTask", expect = "56 8B F1 8B 46 10 85 C0",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn control_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        if !self.chat_partner().is_some() {
            return GPtr::NULL;
        }
        if self.task_finished().read() && task_make_abortable(self.sub_task().get().ptr(), ped, 1, 0) != 0 {
            return GPtr::NULL;
        }
        let partner = self.chat_partner().get().ptr();
        let other = intel_find_task_by_type(rd::<GPtr<u8>>(partner, 0x47C), 0x4C2);
        if !other.is_null() {
            if rd::<i32>(other, 0x14) < self.stage().read() {
                self.task_finished().write(true);
            }
            if rd::<u8>(other, 0x1A) == 0 && self.is_chatter().read_raw() == rd::<u8>(other, 0xC) {
                self.task_finished().write(true);
            }
        }
        if self.is_chatter().read() && ped_get_talking(ped) == 0 {
            if !other.is_null() && rd::<u8>(other, 0x1A) == 0 && rd::<u8>(other, 0xC) == 0 {
                self.task_finished().write(true);
                wr::<u8>(other, 0x1A, 1);
            }
            let n = self.no_chat_timeout().read().wrapping_add(1);
            self.no_chat_timeout().write(n);
            if n > 0x32 {
                self.task_finished().write(true);
                if !other.is_null() {
                    wr::<u8>(other, 0x1A, 1);
                }
            }
        }
        self.sub_task().get().ptr()
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_CHAT_CREATE_FIRST_SUB_TASK, HOOK_TASK_COMPLEX_CHAT_CONTROL_SUB_TASK];
