//! Anim callbacks the tasks hand to `CAnimBlendAssociation::SetFinishCallback` / `SetDeleteCallback` by address
//! (cdecl, `(CAnimBlendAssociation*, void* task)`). Natively the association calls them through the registry.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

/// `CTaskSimpleChoking`'s finish callback (0x620480): the anim is gone and the choke is over.
#[hook(addr = 0x620480, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 44 24 08 C7 40 0C 00 00 00 00",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn choking_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 0x19, 1);
}

/// The be-kicked-on-ground task's finish callback (0x61FD10): the anim is gone and the task is done.
#[hook(addr = 0x61FD10, conv = cdecl, name = "(missed by ghidra: data-fnptr-table-unreferenced)",
       expect = "8B 44 24 08 C7 40 0C 00 00 00 00", unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn be_kicked_on_ground_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 8, 1);
}

/// `CTaskSimpleBeHitWhileMoving`'s finish callback (0x61FF30).
#[hook(addr = 0x61FF30, conv = cdecl, name = "(missed by ghidra: data-fnptr-table-unreferenced)",
       expect = "8B 44 24 08 C7 40 14 00 00 00 00", unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn be_hit_while_moving_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    wr::<u32>(task, 0x14, 0);
    wr::<u8>(task, 8, 1);
}

/// `CTaskSimpleTurn180`'s finish callback (0x631D60).
#[hook(addr = 0x631D60, conv = cdecl, name = "(missed by ghidra: data-fnptr-table-unreferenced)", expect = "8B 44 24 08 C6 40 08 01",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn turn_180_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    wr::<u8>(task, 8, 1);
    wr::<u32>(task, 0xC, 0);
}

/// The gang drive-by's delete callback (0x621BE0): forgets the anim only when it is still the task's.
#[hook(addr = 0x621BE0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 44 24 08 8B 48 2C",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn gang_drive_by_delete_anim_cb(assoc: GPtr<u8>, task: GPtr<u8>) {
    if rd::<GPtr<u8>>(task, 0x2C) == assoc {
        wr::<u32>(task, 0x2C, 0);
    }
}

/// vt_870314's (sit in chair) finish callback (0x675DD0): records the finished anim id; the sit-down and stand-up
/// anims (0x158, or 0x157 once standing up was asked for) blend out at -1000 and mark the task done.
#[hook(addr = 0x675DD0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 54 24 04 0F BF 4A 2C",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn sit_in_chair_finish_anim_cb(assoc: GPtr<u8>, task: GPtr<u8>) {
    const BLEND_OUT: u32 = 0xC47A_0000;
    let id = i32::from(rd::<i16>(assoc, 0x2C));
    wr::<i32>(task, 0x18, id);
    if id == 0x158 {
        wr::<u32>(assoc, 0x1C, BLEND_OUT);
        wr::<u8>(task, 0x29, 1);
    }
    if rd::<u8>(task, 0x2A) != 0 && rd::<i32>(task, 0x18) == 0x157 {
        wr::<u32>(assoc, 0x1C, BLEND_OUT);
        wr::<u8>(task, 0x29, 1);
    }
    wr::<u32>(task, 0x14, 0);
}

/// `CTaskSimpleGiveCPR::FinishGiveCPRAnimCB` (0x658990).
#[hook(addr = 0x658990, conv = cdecl, name = "CTaskSimpleGiveCPR::FinishGiveCPRAnimCB", expect = "8B 44 24 08 8A 48 08",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn give_cpr_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    let flags = rd::<u8>(task, 8) | 2;
    wr::<u32>(task, 0x10, 0);
    wr::<u8>(task, 8, flags);
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[
    HOOK_CHOKING_FINISH_ANIM_CB,
    HOOK_BE_KICKED_ON_GROUND_FINISH_ANIM_CB,
    HOOK_BE_HIT_WHILE_MOVING_FINISH_ANIM_CB,
    HOOK_TURN_180_FINISH_ANIM_CB,
    HOOK_GANG_DRIVE_BY_DELETE_ANIM_CB,
    HOOK_SIT_IN_CHAIR_FINISH_ANIM_CB,
    HOOK_GIVE_CPR_FINISH_ANIM_CB,
];
