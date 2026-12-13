//! `CTaskComplexGoToAttractor::CreateFirstSubTask(CPed*)` (0x670420, batch `std13-ai-1`; unreversed in gta-reversed).
//! Ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
//!
//! The task (0x2C bytes): +0xC the attractor, +0x10 the target position, +0x1C the heading, +0x20 the time, +0x24 the
//! queue slot, +0x28 the move state.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::ped_placement_find_z_coor_for_ped as find_z_coor_for_ped;
use sa_world::bindings::go_to_point_and_stand_still_ctor;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use sa_world::bindings::heading_task_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::views::TaskComplexGoToAttractor;
use sa_core::view::View;
use sa_world::views::Ped;
orig! {
    /// `CPedAttractor::GetType()` (vtable slot 0)
    fn attractor_get_type(a: GPtr<u8>) -> u32 = thiscall vslot 0x0 => unported;
}

/// `0.5f` and `2.0f` (0x86FC84 / 0x86FC88)
const RADIUS: usize = 0x86FC84;
const MS_RADIUS: usize = 0x86FC88;

#[hook]
impl TaskComplexGoToAttractor {
    /// `CTaskComplexGoToAttractor::CreateFirstSubTask(CPed*)` (0x670420, thiscall, `ret 4`, SEH frame). Move state = +0x28,
    /// or 6 (sprint) when the attractor's type is 4. A ped with flag 0x200000 at +0x474 is placed at once: target position
    /// through `FindZCoorForPed`, written to the matrix (+0x30..) or the placeable position, +0x55C / +0x558 = the heading,
    /// and the sub-task is `CTaskSimpleStandStill(0, 0, 0, 8.0)` (0x20 bytes). Otherwise a `CTaskComplexSequence` (0x40)
    /// of `CTaskComplexGoToPointAndStandStill(moveState, target, [0x86FC84], [0x86FC88], 0, 0)` (0x28) and the 0x66C3E0
    /// task (0x80; target, heading, 0.5); `AddTask` runs on a null sequence too, as in the original.
    #[hook(addr = 0x670420, conv = thiscall, name = "CTaskComplexGoToAttractor::CreateFirstSubTask",
           expect = "64 A1 00 00 00 00 6A FF", route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "FindZCoorForPed writes the task's own target z")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let mut ms = self.move_state().read() as u32;
        if attractor_get_type(self.attractor().get().ptr()) == 4 {
            ms = 6;
        }
        if ped.ped_flags3().read().bits() & 0x20_0000 != 0 {
            let pos = self.attr_posn().ptr();
            find_z_coor_for_ped(pos.cast::<f32>());
            let v = [rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8)];
            let m = ped.matrix().get().ptr();
            if m.is_null() {
                for (i, f) in v.iter().enumerate() {
                    wr::<f32>(ped.ptr(), 4 + 4 * i as isize, x(*f).to_f32());
                }
            } else {
                for (i, f) in v.iter().enumerate() {
                    wr::<f32>(ped.matrix().get().ptr(), 0x30 + 4 * i as isize, x(*f).to_f32());
                }
            }
            ped.aiming_rotation().bits().write(self.attr_heading().bits().read());
            ped.current_rotation().bits().write(self.attr_heading().bits().read());
            let t = task_new(0x20);
            return if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 0, 0, 0, f32::from_bits(0x4100_0000)) };
        }
        let t = task_new(0x40);
        let seq = if t.is_null() { GPtr::NULL } else { sequence_ctor(t) };
        let t = task_new(0x28);
        let go = if t.is_null() {
            GPtr::NULL
        } else {
            go_to_point_and_stand_still_ctor(
                t,
                ms,
                GPtr::<u8>::cast::<u32>(self.attr_posn().ptr()),
                f32::from_bits(g::<u32>(RADIUS).read()),
                f32::from_bits(g::<u32>(MS_RADIUS).read()),
                0,
                0,
            )
        };
        sequence_add_task(seq, go);
        let t = task_new(0x80);
        let turn = if t.is_null() {
            GPtr::NULL
        } else {
            heading_task_ctor(t, self.attr_posn().ptr(), self.attr_heading().bits().read(), 0x3F00_0000)
        };
        sequence_add_task(seq, turn);
        seq
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_GO_TO_ATTRACTOR_CREATE_FIRST_SUB_TASK];
