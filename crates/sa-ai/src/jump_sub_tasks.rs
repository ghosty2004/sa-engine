//! WRITER-NATIVE (batch `native-23`): `CTaskComplexJump::CreateSubTask` (0x67D980), the `CTaskSimpleClimb`
//! constructor (0x67A110) and the destructor body 0x67A060 (vtable 0x870570), reached when the player jumps
//! (LShift) on the native build. Ported from the 1.0 US bytes; gta-reversed (`TaskComplexJump.cpp`) as a reading
//! aid.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::hit_head_ctor;
use crate::bindings::in_air_and_land_ctor;
use crate::bindings::task_complex_dtor;
use sa_world::bindings::entity_register_reference;
use sa_world::bindings::groups_is_in_players_group;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_new as task_new_c;
use crate::bindings::task_simple_ctor;
use crate::bindings::climb_ctor as simple_climb_ctor_c;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    impl TaskSimpleJump {
        /// `CTaskSimpleJump(bool canClimb)` (0x679AA0)
        pub fn constructor(self, can_climb: u32) -> GPtr<u8> = thiscall 0x679AA0 => unported;
    }
}

use sa_world::world::common::entity_pos as pos;
use crate::views::{TaskComplexJump, TaskSimpleClimb, TaskSimpleJump};
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;
use crate::globals::CLIMB_MIN_FOR_STRETCH_GRAB;
use crate::views::TaskComplex;

#[hook]
impl TaskComplexJump {
    /// `CTaskComplexJump::CreateSubTask(int32 taskType, CPed* ped)` (0x67D980, `ret 8`, SEH frame).
    ///
    /// 0xD2 (jump): `CTaskSimpleJump(+0xC == 1)`, its +0x25 set when +0x10 is set or the ped is in the player's group.
    /// 0xF0: `CTaskComplexInAirAndLand(true, false)`, its +0xE set when the current sub-task is 0xFE with +0xC set (the
    /// original writes +0xE also when the pool returned null). 0xFE: after a jump sub-task (0xD2) a
    /// `CTaskSimpleClimb(sub +0x1C, &sub +8, sub +0x14, sub +0x18, stage, +0xC == 1)` with stage 2 when `sub +0x10 -
    /// ped z < [0x8D2F34]` (ordered), else 1; otherwise an inline `CTaskComplexInAirAndLand` (vtable 0x8704AC, +0xC =
    /// 1). 0x1F4: `CTaskSimpleHitHead`. 0x516: clears ped +0x46C bit 9, null. Others null. The original passes the
    /// climb's stage and force flag through its argument slots (the force byte over the ped pointer's upper bytes).
    #[hook(addr = 0x67D980, conv = thiscall, name = "CTaskComplexJump::CreateSubTask",
           expect = "6A FF 68 37 64 84 00",
           route = "L2", hazards = "heap-writes,stack-residue", recs = "grove-walk",
           note = "the climb constructor's stage / force arguments are the type / ped argument slots with a byte replaced")]
    pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> {
        match ty {
            0xF0 => {
                let t = task_new_c(0x10);
                let t = if t.is_null() { t } else { in_air_and_land_ctor(t, 1, 0) };
                let sub = self.sub_task().get();
                if !sub.is_null() && task_get_type(sub.into()) == 0xFE && rd::<u8>(self.sub_task().get().ptr(), 0xC) != 0 {
                    wr::<u8>(t, 0xE, 1);
                }
                t
            }
            0xD2 => {
                let t = task_new_c(0x2C);
                let t = if t.is_null() { t } else { TaskSimpleJump::from(t).constructor(u32::from((self.force_climb().read() as u32) == 1)) };
                if self.use_player_launch_force().read_raw() != 0 || groups_is_in_players_group(ped.into()) != 0 {
                    wr::<u8>(t, 0x25, 1);
                }
                t
            }
            0xFE => {
                let sub = self.sub_task().get();
                if !sub.is_null() && task_get_type(sub.into()) == 0xD2 {
                    let sub = self.sub_task().get();
                    let mut stage: u32 = 1;
                    if !x(rd::<f32>(sub.ptr(), 0x10))
                        .fsub_m(rd::<f32>(pos(ped.into()), 8))
                        .fcom(x(CLIMB_MIN_FOR_STRETCH_GRAB.get()))
                        .test_parity(0x05)
                    {
                        stage = 2;
                    }
                    let force = (ped.ptr().addr() as u32 & 0xFFFF_FF00) | u32::from((self.force_climb().read() as u32) == 1);
                    let t = task_new_c(0x30);
                    if t.is_null() {
                        return t;
                    }
                    return simple_climb_ctor_c(
                        t,
                        rd::<GPtr<u8>>(sub.ptr(), 0x1C),
                        sub.ptr().byte_add(8),
                        rd::<u32>(sub.ptr(), 0x14),
                        u32::from(rd::<u8>(sub.ptr(), 0x18)),
                        stage,
                        force,
                    );
                }
                let t = task_new_c(0x10);
                if t.is_null() {
                    return t;
                }
                task_complex_ctor(t.addr() as u32);
                wr::<u32>(t, 0, 0x87_04AC);
                wr::<u8>(t, 0xC, 1);
                wr::<u8>(t, 0xD, 0);
                wr::<u8>(t, 0xE, 0);
                t
            }
            0x1F4 => {
                let t = task_new_c(0x10);
                if t.is_null() { t } else { hit_head_ctor(t) }
            }
            0x516 => {
                ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FDFF));
                GPtr::NULL
            }
            _ => GPtr::NULL,
        }
    }
}

#[hook]
impl TaskSimpleClimb {
    /// `CTaskSimpleClimb::CTaskSimpleClimb(CEntity* climbEntity, const CVector& pos, float heading, uint8 surface,
    /// int8 stage, bool forceClimb)` (0x67A110, `ret 0x18`; the entry `push -1; jmp 0x4039B2` pushes the SEH handler
    /// from a protection chunk): `CTaskSimple` base, vtable 0x87059C, +8 / +9 / +0xA / +0xC / +0xE = 0, +0x24 = entity
    /// (registered reference), +0x2C = 0, +0x18 = pos, +0x14 = heading, +0xF = surface, +0xD = stage, word +0x28 = 0,
    /// +0xB = force, +0x10 = 0xFF. Returns `this`.
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x67A110, conv = thiscall, name = "CTaskSimpleClimb::Constructor",
           expect = "6A FF E9 9B 98 D8 FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "entry jmp to the protection chunk 0x4039B2 (SEH handler push)")]
    pub fn constructor(self, e: GPtr<u8>, p: GPtr<u8>, heading: u32, surface: u32, stage: u32, force: u32) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.vtable().write(0x87_059C);
        for o in [8, 9, 0xA, 0xC] {
            wr::<u8>(self.ptr(), o, 0);
        }
        self.climb_entity().write(e.into());
        self.anim().clear();
        if !e.is_null() {
            entity_register_reference(e.into(), self.ptr().byte_add(0x24));
        }
        for o in [0, 4, 8] {
            wr::<u32>(self.ptr(), 0x18 + o, rd::<u32>(p, o));
        }
        self.handhold_heading().write(f32::from_bits(heading));
        self.surface_type().write(surface as u8);
        self.height_for_anim().write((stage as u8) as i8);
        self.height_for_pos().write(0);
        self.get_to_pos_counter().write(0);
        self.has_to_force_climb().write_raw(force as u8);
        self.fall_after_vault().write(-1);
        self.into()
    }
}

/// The destructor body 0x67A060 (vtable 0x870570): sets its vtable and tail-jumps to the `CTaskComplex`
/// destructor body 0x61A3D0.
#[hook(addr = 0x67A060, conv = thiscall, name = "FUN_0067a060",
       expect = "C7 01 70 05 87 00 E9",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn jump_task_dtor(this: GPtr<u8>) {
    let task_complex = TaskComplex::from(this);
    task_complex.vtable().write(0x87_0570);
    task_complex_dtor(this);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_JUMP_CREATE_SUB_TASK, HOOK_TASK_SIMPLE_CLIMB_CONSTRUCTOR, HOOK_JUMP_TASK_DTOR];
