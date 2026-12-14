//! `CTaskComplexWander::SetDir` (0x669D30, batch `std13-ai-1`). Ported from the 1.0 US bytes. Unverified
//! (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;
use crate::views::TaskComplexWanderFlags;
use crate::views::TaskComplexWander;

/// `FUN_00669d30` (0x669D30, thiscall, `ret 4`; `CTaskComplexWander::SetDir(uint8)`): when the direction byte (+0x10,
/// zero-extended) differs from the whole argument dword, the byte becomes the argument's low byte and flag 2 is set
/// in +0x24.
#[hook(addr = 0x669D30, conv = thiscall, name = "FUN_00669d30", expect = "0F B6 51 10 8B 44 24 04",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn wander_set_dir(this: GPtr<u8>, dir: u32) {
    let task_complex_wander = TaskComplexWander::from(this);
    if u32::from(task_complex_wander.dir().read()) != dir {
        task_complex_wander.dir().write(dir as u8);
        task_complex_wander.flags().update(|f| f | TaskComplexWanderFlags::NEW_DIR);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_WANDER_SET_DIR];
