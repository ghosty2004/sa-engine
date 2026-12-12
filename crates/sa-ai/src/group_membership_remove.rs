//! `CPedGroupMembership::RemoveMember(CPed*)` (0x5FB210, batch `std12-ai-1`), reached when an ambient group member
//! leaves its group while CJ walks around Grove Street. Ported from the 1.0 US bytes. Unverified
//! (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::common::*;

use crate::bindings::membership_remove_member as remove_member_by_idx;
use crate::views::PedGroupMembership;
use sa_core::view::View;

#[hook]
impl PedGroupMembership {
    /// `CPedGroupMembership::RemoveMember(CPed* ped)` (0x5FB210, thiscall, `ret 4`): the index of `ped` among the
    /// eight member slots (+4); when found, a tail jump to `RemoveMember(index)` with the argument slot replaced by the
    /// index. Not found: nothing (EAX = 8, unread by the callers).
    #[hook(addr = 0x5FB210, conv = thiscall, name = "CPedGroupMembership::RemoveMember-ByPed", expect = "56 8B 74 24 08 33 C0",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn remove_member(self, ped: GPtr<u8>) {
        if let Some(i) = (0..8).find(|&i| rd::<GPtr<u8>>(self.ptr(), 4 + 4 * i) == ped) {
            remove_member_by_idx(self.ptr(), i as i32);
        }
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_PED_GROUP_MEMBERSHIP_REMOVE_MEMBER];
