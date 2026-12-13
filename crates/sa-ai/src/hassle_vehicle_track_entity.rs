//! `CTaskGangHassleVehicle`'s destructor and `CTaskComplexTrackEntity::CreateFirstSubTask` (INTRO-2: the gang
//! peds that hassle the intro's police car). Ported from the 1.0 US bytes; gta-reversed as a reading aid.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, native, orig};

use crate::common::*;

use crate::bindings::task_complex_dtor;
use crate::bindings::vehicle_set_hassle_pos_id;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_stream::bindings::anim_remove_block_ref;
use sa_core::bindings::get_animation_block_index as anim_get_block_index;
use crate::views::TaskComplexTrackEntity;
use sa_world::views::Ped;
use crate::views::TaskGangHassleVehicle;
orig! {
    /// `CTaskComplex::CreateNextSubTask`-slot +0x20 of the task's vtable (the tail jump of 0x65F700)
    fn v_slot_20(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x20 => unported;
}

/// `CTaskGangHassleVehicle::~CTaskGangHassleVehicle()` (0x65FB60, thiscall; entry `push -1; jmp 0x4039EE`, the
/// protection chunk that pushes the SEH handler).
///
/// Vtable 0x86F9D4. With a vehicle (+0x10): `SetHasslePosId(+0x14, false)` when +0x14 > -1, then (re-read) its
/// `CleanUpOldReference(&+0x10)`. With an entity at +0x34: `CleanUpOldReference(&+0x34)`. With the anim-block flag
/// (+0x30): `RemoveAnimBlockRef(GetAnimationBlockIndex(0x86F92C))`, flag 0. Then `CTaskComplex::~CTaskComplex`.
///
/// Registered for phase B only (`#[native]`): protection code reads the entry's jmp as a key (`adc ecx, [0x65FB62]`
/// at 0x401A26). The SEH frame is not reproduced.
#[native(addr = 0x65FB60, conv = thiscall, name = "CTaskGangHassleVehicle::Destructor")]
pub fn gang_hassle_vehicle_dtor(this: GPtr<u8>) {
    let task_gang_hassle_vehicle = TaskGangHassleVehicle::from(this);
    task_gang_hassle_vehicle.vtable().write(0x0086_F9D4);
    let veh = GPtr::<u8>::from(task_gang_hassle_vehicle.vehicle().read());
    if !veh.is_null() {
        let id = task_gang_hassle_vehicle.hassle_pos_id().read();
        if id > -1 {
            vehicle_set_hassle_pos_id(veh, id, 0);
        }
        let veh = GPtr::<u8>::from(task_gang_hassle_vehicle.vehicle().read());
        if !veh.is_null() {
            entity_clean_up_old_reference(veh.into(), this.byte_add(0x10));
        }
    }
    let e = GPtr::<u8>::from(task_gang_hassle_vehicle.entity().read());
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), this.byte_add(0x34));
    }
    if task_gang_hassle_vehicle.remove_anim().read_raw() != 0 {
        anim_remove_block_ref(anim_get_block_index(GPtr::from_addr(0x86F92C)) as u32);
        task_gang_hassle_vehicle.remove_anim().write_raw(0);
    }
    task_complex_dtor(this);
}

#[hook]
impl TaskComplexTrackEntity {
    /// `CTaskComplexTrackEntity::CreateFirstSubTask(CPed*)` (0x65F700, thiscall, `ret 4`).
    ///
    /// When the stored move state factor (+0x3C) is not below 0.0 (`test ah, 5; jp` taken; NaN too) nothing changes;
    /// below 0.0 it becomes 0 / 1 / 2 / 3 for the ped's move state (+0x534) 1 / 4 / 6 / other. Then the tail call of
    /// vtable slot +0x20 (`CreateNextSubTask`) with the ped.
    #[hook(addr = 0x65F700, conv = thiscall, name = "CTaskComplexTrackEntity::CreateFirstSubTask", expect = "D9 41 3C 8B 54 24 04",
           route = "L2", hazards = "heap-writes", recs = "intro")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if !x(self.move_ratio().read()).fcom(x(0.0)).test_parity(0x05) {
            let v: u32 = match ped.move_state().read() {
                1 => 0,
                4 => 0x3F80_0000,
                6 => 0x4000_0000,
                _ => 0x4040_0000,
            };
            self.move_ratio().write(f32::from_bits(v));
        }
        v_slot_20(self.into(), ped)
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_TRACK_ENTITY_CREATE_FIRST_SUB_TASK];

/// This module's `#[native]` registrations.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_GANG_HASSLE_VEHICLE_DTOR];
