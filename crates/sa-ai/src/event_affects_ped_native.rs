//! WRITER-NATIVE (batch `native-6`): `CEventPotentialWalkIntoObject::AffectsPed`, reached on the native walk
//! (`CEventVehicleDamage::AffectsPed` is WRITER-ATTR's, attr-4). Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid.

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::ped_is_alive;
use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
use sa_stream::bindings::ped_is_player;
use crate::views::EventPotentialWalkIntoObject;
use sa_core::view::View;
use sa_world::views::Ped;
use sa_core::views::PhysicalFlags;
use sa_world::views::Object;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8)
const MODEL_INFO_PTRS: usize = 0xA9_B0C8;

#[hook]
impl EventPotentialWalkIntoObject {
    /// `CEventPotentialWalkIntoObject::AffectsPed(CPed*)` (0x4B4950, `ret 4`, bool in AL).
    ///
    /// False for the player, a dead ped, no object (+0x14), move state +0x18 = 1, a ped standing on something
    /// (+0xFC) or on this object, an object flagged +0x40 bit 5, or a collision box thinner than 0.01 on any axis
    /// (`max - min < 0.01`, ordered). False also when the ped's active task is `0x3AB` with this object at +0xC or
    /// `0x1FE` with it at +0x1C; else true.
    #[hook(addr = 0x4B4950, conv = thiscall, name = "CEventPotentialWalkIntoObject::AffectsPed",
           expect = "56 8B 74 24 08 57 8B F9",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk",
           note = "the false paths leave EAX's upper bytes from the last call or load")]
    pub fn affects_ped(self, ped: Ped) -> u8 {
        if ped_is_player(ped.ptr()) != 0 || ped_is_alive(ped.ptr()) as u8 == 0 {
            return 0;
        }
        let obj = self.object().get().ptr();
        if obj.is_null() || self.move_state().read() as u32 == 1 {
            return 0;
        }
        if !ped.attached_to().get().ptr().is_null() || GPtr::<u8>::from(Object::from(obj).attached_to().read()) == ped.ptr() || Object::from(obj).physical_flags().byte_intersects(PhysicalFlags::DISABLE_MOVE_FORCE) {
            return 0;
        }
        let mi = i32::from(Object::from(obj).model_index().read() as i16);
        let info = g::<GPtr<u8>>(MODEL_INFO_PTRS).wrapping_index(mi).read();
        let col = rd::<GPtr<u8>>(info, 0x14);
        let thin = f32::from_bits(0x3C23_D70A);
        for i in 0..3 {
            let d = x(rd::<f32>(col, 0xC + 4 * i)).fsub_m(rd::<f32>(col, 4 * i));
            if !d.fcom(x(thin)).test_parity(0x05) {
                return 0;
            }
        }
        let task = task_manager_get_active_task(ped.intelligence().read().byte_add(4));
        if !task.is_null() {
            if task_get_type(task) == 0x3AB && rd::<GPtr<u8>>(task, 0xC) == self.object().get().ptr() {
                return 0;
            }
            if task_get_type(task) == 0x1FE && rd::<GPtr<u8>>(task, 0x1C) == self.object().get().ptr() {
                return 0;
            }
        }
        1
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_POTENTIAL_WALK_INTO_OBJECT_AFFECTS_PED];
