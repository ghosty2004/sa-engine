//! `FUN_00606060` (INTRO-2: the decision of the default decision makers, reached from
//! `CDecisionMakerTypes::MakeDecision` when the ped's decision maker index is -1). Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::bindings::decision_make_decision;
use crate::views::DecisionMaker;
use sa_core::view::View;

#[hook]
impl DecisionMaker {
    /// `FUN_00606060(int32 index, 8 dwords)` (0x606060, thiscall on a `CDecisionMaker`, `ret 0x24`): the decision
    /// `this + index * 0x3C` makes the decision with the other eight arguments (`CDecision::MakeDecision`, tail of the
    /// argument copy).
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x606060, conv = thiscall, name = "FUN_00606060", this = "CDecisionMaker", expect = "8B 54 24 20 8B C1",
           route = "L2", hazards = "none", recs = "intro")]
    pub fn make_decision_at(self, index: i32, a1: u32, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32, a7: u32, a8: u32) {
        decision_make_decision(self.ptr().byte_add(index.wrapping_mul(0x3C) as isize), a1, a2, a3, a4, a5, a6, a7, a8);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_DECISION_MAKER_MAKE_DECISION_AT];
