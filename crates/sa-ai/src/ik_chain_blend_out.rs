//! `CTaskSimpleIKChain::BlendOut(int32)` (0x633C40, batch `std12-ai-1`): reached when a ped's look-at / point IK
//! chain ends (ambient peds looking at CJ). Ported from the 1.0 US bytes (gta-reversed as a reading aid). Unverified
//! (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;
use crate::views::TaskSimpleIkChain;

#[hook]
impl TaskSimpleIkChain {
    /// `CTaskSimpleIKChain::BlendOut(int32 time)` (0x633C40, thiscall, `ret 4`): unless already blending out (+0x54): a
    /// time of -1 (+8) becomes 0, the end time (+0x48) = now + `time`, and +0x54 = 1.
    #[hook(addr = 0x633C40, conv = thiscall, name = "CTaskSimpleIKChain::BlendOut", expect = "8B 41 54 85 C0 75 23",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn blend_out(self, time: i32) {
        if (self.is_blending_out().read() as u32) != 0 {
            return;
        }
        if self.duration().read() == -1 {
            self.duration().write(0);
        }
        self.end_time().write(g::<i32>(0xB7CB84).read().wrapping_add(time));
        self.is_blending_out().write(1);
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_IK_CHAIN_BLEND_OUT];
