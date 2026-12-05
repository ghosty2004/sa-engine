//! How much a sprint button counter is worth, for the player's sprint, swim and bike pedalling. Unreversed in
//! gta-reversed; ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;
use crate::player_ped::{SPRINT_THRESHOLD, sprint_set};
use crate::views::PlayerPed;

#[hook]
impl PlayerPed {
    /// Above the sprint threshold (ordered): `max(speed / threshold - 1, 0) * the sprint type's factor + 1`;
    /// otherwise 1 for a positive speed, else 0. EDX stays as it came: the caller at 0x60B44C keeps a value in it.
    #[hook(addr = 0x60A820, conv = thiscall, name = "CPlayerPed::GetButtonSprintResults", this = "CPlayerPed",
           expect = "8B 89 80 04 00 00 D9 41 1C",
           route = "L2", hazards = "preserved-regs", preserve = "edx", recs = "grove-walk",
           note = "ST0 result; the caller at 0x60B44C keeps EDX across the call")]
    pub fn get_button_sprint_results(self, sprint_type: i32) -> X87 {
        let speed = x(self.player_data().get().move_speed().read());
        let threshold = SPRINT_THRESHOLD.get();
        if !speed.fcom(x(threshold)).test_any(0x41) {
            let mut r = speed.fdiv_m(threshold).fsub_m(1.0);
            if !x(0.0).fcom(r).test_any(0x41) {
                r = x(0.0);
            }
            let factor = sprint_set(sprint_type).results_factor().read();
            return r.fmul_m(factor).fadd_m(1.0);
        }
        if speed.fcom(x(0.0)).test_any(0x41) { x(0.0) } else { x(1.0) }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PLAYER_PED_GET_BUTTON_SPRINT_RESULTS];
