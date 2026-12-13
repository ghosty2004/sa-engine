//! WRITER-MVP-B (helperB) AI ports, part 4: `CPedGroupIntelligence::ProcessIgnorePlayerGroup`. Ported from the
//! 1.0 US bytes (the exe wins over gta-reversed).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::find_player_ped;
use sa_stream::bindings::find_player_wanted;
use crate::bindings::ped_groups_get_peds_group as get_peds_group;
use crate::views::PedGroupIntelligence;
use sa_core::view::View;
orig! {
    /// `CEvent::GetEventType` (vtable +0x4)
    fn v_get_event_type(e: GPtr<u8>) -> u32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetSourceEntity` (vtable +0x28)
    fn v_get_source_entity(e: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x28 => unported;
    /// scalar deleting destructor (vtable +0)
    fn v_delete(t: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
}

impl PedGroupIntelligence {
    fn delete_slot(self, off: isize) {
        let t = rd::<GPtr<u8>>(self.ptr(), off);
        if !t.is_null() {
            v_delete(t, 1);
        }
        wr::<u32>(self.ptr(), off, 0);
    }
}

#[hook]
impl PedGroupIntelligence {
    /// `CPedGroupIntelligence::ProcessIgnorePlayerGroup` (0x5F87A0): only while the player's wanted flags (+0x1E bit 4)
    /// say "ignored by the player's group": unless the current event (+4) wraps an event of type 0x4D or 0x36, when the
    /// group's leader is the player, or the event's source is a ped whose group is led (+0x28) by the player, the event
    /// is deleted (+4 = 0), the secondary event (+0x294) deleted and cleared, and the 8 main (+0x10) and 8 secondary
    /// (+0xB0) task slots (0x14 stride) deleted and cleared.
    #[hook(addr = 0x5F87A0, conv = thiscall, name = "CPedGroupIntelligence::ProcessIgnorePlayerGroup", this = "CPedGroupIntelligence",
           expect = "56 6A FF 8B F1", route = "L2", hazards = "heap-writes")]
    pub fn process_ignore_player_group(self) {
        if rd::<u8>(find_player_wanted(-1), 0x1E) & 4 == 0 {
            return;
        }
        let membership = self.ped_group().get().ptr().byte_add(8);
        for ty in [0x4D, 0x36] {
            let ev = self.current_event().get();
            if !ev.is_null() && v_get_event_type(ev.event().read().into()) == ty {
                return;
            }
        }
        let leader = rd::<u32>(membership, 0x20);
        if find_player_ped(-1).addr() as u32 != leader {
            let ev = self.current_event().get();
            if ev.is_null() {
                return;
            }
            let src = v_get_source_entity(ev.event().read().into());
            if src.is_null() || rd::<u8>(src, 0x36) & 7 != 3 {
                return;
            }
            let g = GPtr::from_addr(get_peds_group(src.addr() as u32) as usize);
            if g.is_null() {
                return;
            }
            let l = rd::<u32>(g, 0x28);
            if l != find_player_ped(-1).addr() as u32 {
                return;
            }
        }
        let ev = self.current_event().get();
        if ev.is_null() {
            return;
        }
        v_delete(ev.into(), 1);
        let e2 = self.event_response_task_allocator().get();
        self.current_event().clear();
        if !e2.is_null() {
            v_delete(e2.into(), 1);
        }
        self.event_response_task_allocator().clear();
        for i in 0..8isize {
            self.delete_slot(0x10 + 0x14 * i);
        }
        for i in 0..8isize {
            self.delete_slot(0xB0 + 0x14 * i);
        }
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_PED_GROUP_INTELLIGENCE_PROCESS_IGNORE_PLAYER_GROUP];
