//! `CTaskComplexEvasiveDiveAndGetUp::CreateNextSubTask` (INTRO-2: CJ dives away from the Ballas drive-by after the
//! intro cutscene). Ported from the 1.0 US bytes; gta-reversed `TaskComplexEvasiveDiveAndGetUp.cpp` as a reading aid.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::general_limit_radian_angle;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::TaskComplexEvasiveDiveAndGetUp;
orig! {
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTaskComplexEvasiveDiveAndGetUp::CreateSubTask(int32 taskType)` (0x653820, `ret 4`)
    fn create_sub_task(t: GPtr<u8>, ty: i32) -> GPtr<u8> = thiscall 0x653820 => unported;
}

#[hook]
impl TaskComplexEvasiveDiveAndGetUp {
    /// `CTaskComplexEvasiveDiveAndGetUp::CreateNextSubTask(CPed*)` (0x656000, thiscall, `ret 4`).
    ///
    /// By the sub-task's (+8) type: 0x386 → `CreateSubTask(0x1F7)`; 0x1F7 → 0xCA; 0xCD → 0x516; 0xCA → the ped's
    /// current heading (+0x558) becomes `LimitRadianAngle(heading) - (double)f32(pi / 2)` (`fst` into +0x558, `fstp`
    /// into the aimed heading +0x55C), then 0xCD. Other types: null.
    #[hook(addr = 0x656000, conv = thiscall, name = "CTaskComplexEvasiveDiveAndGetUp::CreateNextSubTask",
           expect = "56 8B F1 8B 4E 08",
           route = "L2", hazards = "heap-writes", recs = "intro")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        match v_get_task_type(self.sub_task().get().ptr()) {
            0x386 => create_sub_task(self.ptr(), 0x1F7),
            0x1F7 => create_sub_task(self.ptr(), 0xCA),
            0xCD => create_sub_task(self.ptr(), 0x516),
            0xCA => {
                let a = X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(ped.current_rotation().bits().read())))
                    .fsub(X87::from_f64_exact(f64::from_bits(0x3FF9_21FB_6000_0000)))
                    .to_f32();
                ped.current_rotation().write(a);
                ped.aiming_rotation().write(a);
                create_sub_task(self.ptr(), 0xCD)
            }
            _ => GPtr::NULL,
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_EVASIVE_DIVE_AND_GET_UP_CREATE_NEXT_SUB_TASK];
