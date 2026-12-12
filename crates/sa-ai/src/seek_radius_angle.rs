//! `CTaskComplexSeekEntity<CEntitySeekPosCalculatorRadiusAngleOffset>`: the seek-entity task whose calculator
//! (+0x40) is the larger RadiusAngleOffset one, which moves the move state to +0x4C and the flags to +0x50. Its
//! members are the bytes of the `CTaskComplexSeekEntityStandard` ones with those offsets and their own
//! `CreateSubTask` / seek-position copies. Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_world::views::Ped;

use crate::seek::{seek_control_sub_task_at, seek_create_first_sub_task, seek_create_next_sub_task, seek_create_sub_task};

const FLAGS: isize = 0x50;
const MOVE_STATE: isize = 0x4C;

/// `CreateSubTask(int, CPed*)` (0x496270, `ret 8`): 0x46F1E0's bytes with the flags at +0x50.
#[hook(addr = 0x496270, conv = thiscall, name = "CTaskComplexSeekEntityRadiusAngleOffset::CreateSubTask", expect = "64 A1 00 00 00 00 6A FF 68 4E 8C 83 00",
       unverified = "frontier2-ai1", route = "L2", hazards = "heap-writes")]
pub fn create_sub_task(this: GPtr<u8>, ty: i32, ped: GPtr<u8>) -> GPtr<u8> {
    seek_create_sub_task(this, ty, Ped::from(ped), FLAGS)
}

/// `CreateNextSubTask(CPed*)` (0x496080, `ret 4`): 0x46EFF0's bytes with the flags at +0x50.
#[hook(addr = 0x496080, conv = thiscall, name = "CTaskComplexSeekEntityRadiusAngleOffset::CreateNextSubTask", expect = "64 A1 00 00 00 00 6A FF 68 C8 8B 83 00",
       unverified = "frontier2-ai1", route = "L2", hazards = "heap-writes")]
pub fn create_next_sub_task(this: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    seek_create_next_sub_task(this, Ped::from(ped), FLAGS, create_sub_task)
}

/// `CreateFirstSubTask(CPed*)` (0x496600, `ret 4`): 0x46F6A0's bytes with the flags at +0x50.
#[hook(addr = 0x496600, conv = thiscall, name = "CTaskComplexSeekEntityRadiusAngleOffset::CreateFirstSubTask", expect = "83 EC 0C 56 8B F1 8B 46 14",
       unverified = "frontier2-ai1", route = "L2", hazards = "heap-writes")]
pub fn create_first_sub_task(this: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    seek_create_first_sub_task(this, Ped::from(ped), FLAGS, create_sub_task)
}

/// The seek position (0x496DC0, `ret 8`): 0x46FEE0's bytes; gta-reversed names this address `CreateSubTask`.
#[hook(addr = 0x496DC0, conv = thiscall, name = "CTaskComplexSeekEntity<CEntitySeekPosCalculatorXYOffset>::CreateSubTask", expect = "83 EC 0C 56 8B C1 8B 50 40",
       unverified = "frontier2-ai1", route = "L2", hazards = "heap-writes")]
pub fn seek_pos(this: GPtr<u8>, out: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    crate::misc::seek_pos(this, out, Ped::from(ped))
}

/// `ControlSubTask(CPed*)` (0x496760, `ret 4`): 0x46F800's bytes with the flags at +0x50, the move state at +0x4C,
/// `CreateSubTask` 0x496270 and the seek position 0x496DC0.
#[hook(addr = 0x496760, conv = thiscall, name = "CTaskComplexSeekEntityRadiusAngleOffset::ControlSubTask", expect = "6A FF 68 92 8C 83 00",
       unverified = "frontier2-ai1", route = "L2", hazards = "heap-writes")]
pub fn control_sub_task(this: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    seek_control_sub_task_at(this, Ped::from(ped), false, FLAGS, MOVE_STATE, create_sub_task, seek_pos)
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CREATE_SUB_TASK,
    HOOK_CREATE_NEXT_SUB_TASK,
    HOOK_CREATE_FIRST_SUB_TASK,
    HOOK_SEEK_POS,
    HOOK_CONTROL_SUB_TASK,
];
