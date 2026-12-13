//! IK tasks: `CTaskSimpleIKLookAt::CreateIKChain` (batch `mvpj-ai-4`). Ported from the 1.0 US bytes;
//! unverified (docs/verify/HOWTO.md).
//!
//! `CTaskSimpleIKChain` (base of `CTaskSimpleIKLookAt`): +0x10 the IK chain, +0x16 i16 chain part, +0x18 i16
//! bone tag, +0x1C offset (CVector), +0x28 target entity, +0x2C target bone tag, +0x30 target offset
//! (CVector), +0x3C speed, +0x59 i8 priority.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::shared_globals::G_IK_CHAIN_MAN;

/// `""` (0x858B54): the chain name
const STR_EMPTY: usize = 0x858B54;

orig! {
    /// `IKChainManager_c::AddIKChain(name, index, ped, bone, CVector offset, part, entity, bone, CVector offset,
    /// speed, priority)` (0x618750, `ret 0x3C`)
    fn ik_manager_add_ik_chain(m: GPtr<u8>, name: u32, idx: u32, ped: Ped, bone: i32, ox: u32, oy: u32, oz: u32, part: u32, ent: u32, tbone: u32, tx: u32, ty: u32, tz: u32, speed: u32, prio: i32) -> GPtr<u8> = thiscall 0x618750 => unported;
    /// `IKChain_c::ClampLimits(tag, x, y, z, current)` (0x618520, `ret 0x14`)
    fn ik_chain_clamp_limits(c: GPtr<u8>, tag: i32, lx: u32, ly: u32, lz: u32, current: u32) = thiscall 0x618520 => unported;
}

#[hook]
impl TaskSimpleIkLookAt {
    /// `CTaskSimpleIKLookAt::CreateIKChain(CPed*)` (0x633FC0, thiscall, `ret 4`). Part (+0x16) = 4; chain (+0x10) =
    /// `g_ikChainMan.AddIKChain("", 0, ped, bone +0x18, offset +0x1C, 4, entity +0x28, bone +0x2C, offset +0x30,
    /// speed +0x3C, priority +0x59)`; none → EAX = 0; else `ClampLimits(5, false, true, false, true)` on it and
    /// `mov al, 1`: the result is AL (a C++ `bool`; the virtual's callers test AL), the upper bytes are whatever
    /// `ClampLimits` left in EAX.
    #[hook(addr = 0x633fc0, conv = thiscall, name = "CTaskSimpleIKLookAt::CreateIKChain", expect = "56 8B F1 0F BE 46 59",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "grove-walk",
           note = "the IK chain pool is heap memory")]
    pub fn create_ik_chain(self, ped: Ped) -> u8 {
        self.pivot_bone().write(4);
        let c = ik_manager_add_ik_chain(
            G_IK_CHAIN_MAN.ptr().cast::<u8>(),
            g::<u8>(STR_EMPTY).addr() as u32,
            0,
            ped,
            i32::from(self.effector_bone().read() as i16),
            self.effector_offset().x().read().to_bits(),
            self.effector_offset().y().read().to_bits(),
            self.effector_offset().z().read().to_bits(),
            4,
            self.target_entity().bits().read(),
            rd::<u32>(self.ptr(), 0x2C),
            self.offset_pos().x().read().to_bits(),
            self.offset_pos().y().read().to_bits(),
            self.offset_pos().z().read().to_bits(),
            self.speed().read().to_bits(),
            i32::from(self.priority().read()),
        );
        self.ik_chain().write(c.into());
        if c.is_null() {
            return 0;
        }
        ik_chain_clamp_limits(c, 5, 0, 1, 0, 1);
        1
    }
}

#[hook]
impl TaskSimpleIkPointArm {
    /// `CTaskSimpleIKPointArm::CreateIKChain(CPed*)` (0x6342F0, thiscall, `ret 4`; FRONTIER-2 batch `frontier2-5`, user-hit
    /// in free roam). Part (+0x16) = 4; chain (+0x10) = `g_ikChainMan.AddIKChain("", (arm +0x58 != 0) + 1, ped, bone
    /// +0x18, offset +0x1C, 4, entity +0x28, bone +0x2C, offset +0x30, speed +0x3C, priority 3)`; AL = chain != null
    /// with the chain pointer's upper bytes in EAX (reproduced; null → 0).
    #[hook(addr = 0x6342F0, conv = thiscall, name = "CTaskSimpleIKPointArm::CreateIKChain", expect = "56 8B F1 8B 56 58",
           route = "L2", hazards = "ax-al-return,heap-writes",
           note = "the IK chain pool is heap memory")]
    pub fn create_ik_chain(self, ped: Ped) -> u32 {
        let idx = u32::from((self.arm().read() as u32) != 0) + 1;
        self.pivot_bone().write(4);
        let c = ik_manager_add_ik_chain(
            G_IK_CHAIN_MAN.ptr().cast::<u8>(),
            g::<u8>(STR_EMPTY).addr() as u32,
            idx,
            ped,
            i32::from(self.effector_bone().read() as i16),
            self.effector_offset().x().read().to_bits(),
            self.effector_offset().y().read().to_bits(),
            self.effector_offset().z().read().to_bits(),
            4,
            self.target_entity().bits().read(),
            rd::<u32>(self.ptr(), 0x2C),
            self.offset_pos().x().read().to_bits(),
            self.offset_pos().y().read().to_bits(),
            self.offset_pos().z().read().to_bits(),
            self.speed().read().to_bits(),
            3,
        );
        self.ik_chain().write(c.into());
        if c.is_null() {
            return 0;
        }
        (c.addr() as u32 & 0xFFFF_FF00) | 1
    }
}

#[hook]
impl TaskSimpleIkLookAt {
    /// `CTaskSimpleIKLookAt::Clone()` (0x633F00): a new task (0x5C) built from this one's purpose "", entity +0x28, time
    /// +0x8, bone +0x2C, offset +0x30, use-torso byte +0x58, speed +0x3C, blend time +0xC and priority (signed byte +0x59);
    /// when this task has a chain (+0x10) the clone takes its +0x44..+0x50 dwords and part (+0x16 word). A failed
    /// allocation with a chain writes through null, as the original does.
    #[hook(addr = 0x633F00, conv = thiscall, name = "CTaskSimpleIKLookAt::Clone", expect = "6A FF 68 FB 07 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x5C);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            look_at_task_ctor(t, STR_EMPTY as u32, self.target_entity().bits().read(), self.duration().read() as u32, rd::<u32>(self.ptr(), 0x2C),
                self.offset_pos().x().read().to_bits(), self.offset_pos().y().read().to_bits(), self.offset_pos().z().read().to_bits(), u32::from(self.use_torso().read_raw()),
                self.speed().read().to_bits(), self.blend_duration().read() as u32, self.priority().read() as i32 as u32)
        };
        if self.ik_chain().read().is_some() {
            for k in 0..4 {
                wr::<u32>(t, 0x44 + 4 * k, rd::<u32>(self.ptr(), 0x44 + 4 * k));
            }
            wr::<u16>(t, 0x16, self.pivot_bone().read());
        }
        t
    }
}

#[hook]
impl TaskSimpleIkPointArm {
    /// `CTaskSimpleIKPointArm::Clone()` (0x634250): a new task (0x5C) built from this one's purpose "", arm +0x58, entity
    /// +0x28, bone +0x2C, offset +0x30, speed +0x3C and blend time +0xC; with a chain (+0x10) the clone takes the
    /// +0x44..+0x50 dwords (not the part word, unlike the look-at clone).
    #[hook(addr = 0x634250, conv = thiscall, name = "CTaskSimpleIKPointArm::Clone", expect = "6A FF 68 3B 08 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn clone_task(self) -> GPtr<u8> {
        let t = task_new(0x5C);
        let t = if t.is_null() {
            GPtr::NULL
        } else {
            point_arm_task_ctor(t, STR_EMPTY as u32, self.arm().read() as u32, self.target_entity().bits().read(), rd::<u32>(self.ptr(), 0x2C),
                self.offset_pos().x().read().to_bits(), self.offset_pos().y().read().to_bits(), self.offset_pos().z().read().to_bits(), self.speed().read().to_bits(), self.blend_duration().read() as u32)
        };
        if self.ik_chain().read().is_some() {
            for k in 0..4 {
                wr::<u32>(t, 0x44 + 4 * k, rd::<u32>(self.ptr(), 0x44 + 4 * k));
            }
        }
        t
    }
}

use sa_anim::ik::{look_at_task_ctor, point_arm_task_ctor};
use crate::bindings::ik_chain_update_target;
use crate::bindings::ik_manager_remove_ik_chain;
use sa_core::bindings::ik_chain_task_blend_out;
use crate::views::{TaskSimpleIkChain, TaskSimpleIkLookAt, TaskSimpleIkPointArm};
use sa_world::views::Ped;
use sa_core::view::View;
orig! {
    /// `CTask::CreateIKChain(CPed*)`-style virtual of `CTaskSimpleIKChain` (vtable +0x24, `ret 4`)
    fn v_ik_create_chain(t: GPtr<u8>, ped: Ped) -> u8 = thiscall vslot 0x24 => unported;
    /// `IKChain_c::SetBlend(float)` (0x617C10, `ret 4`)
    fn ik_chain_set_blend(c: GPtr<u8>, b: u32) = thiscall 0x617C10 => unported;
}

/// `CTimer::ms_fTimeStep` (0xB7CB5C)
const TIMER_TIME_STEP: usize = 0xB7CB5C;
/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84)
const TIMER_TIME_MS: usize = 0xB7CB84;

#[hook]
impl TaskSimpleIkChain {
    /// `CTaskSimpleIKChain::ProcessPed(CPed*)` (0x633C80, thiscall, `ret 4`). x87. step = `_ftol(ms_fTimeStep * 0.02 *
    /// 1000)`, now = the time in ms. Fields: +8 duration (-1 endless), +0xC blend time, +0x10 chain, +0x28 target
    /// entity, +0x40 "has entity target" byte, +0x44 current blend, +0x48 end time, +0x4C target blend, +0x50 blend
    /// end time. No chain: a lost entity target (+0x40 set, +0x28 NULL) or a failing `CreateIKChain` (vtable +0x24)
    /// → done (AL = 1); else +0x48 = -1 or duration + now, +0x4C = 1.0, +0x50 = blend time + now, `SetBlend(+0x44)`,
    /// AL = 0. With a chain: past the end (duration set, now > +0x48) → `RemoveIKChain`, +0x10 = NULL, AL = 1. A lost
    /// entity target → +0x40 = 0, `UpdateTarget(false)`, `BlendOut(250)`. Duration set and now ≥ +0x48 - blend time →
    /// target blend 0, +0x50 = +0x48. now > +0x50 → +0x44 = +0x4C, `SetBlend`, AL = 0; else f = step / (+0x50 - step
    /// - now) (fild/fidiv) capped at 1.0, +0x44 = f32((+0x4C - +0x44) * f + +0x44), `SetBlend`, AL = 0.
    ///
    /// The original keeps the divisor in its own `ped` argument slot (popped by `ret 4`); not reproduced. EAX's
    /// upper bytes are `SetBlend`'s / the chain manager's leftovers in the original.
    #[hook(addr = 0x633c80, conv = thiscall, name = "CTaskSimpleIKChain::ProcessPed", expect = "51 D9 05 5C CB B7 00",
           route = "L2", hazards = "ax-al-return,stack-residue", recs = "grove-walk")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let step = x(g::<f32>(TIMER_TIME_STEP).read()).fmul_m(0.02).fmul_m(1000.0).ftol() as u32 as i32;
        let now = g::<i32>(TIMER_TIME_MS).read();
        let chain: GPtr<u8> = self.ik_chain().read().into();
        if chain.is_null() {
            if self.target_entity_existed().read_raw() != 0 && !self.target_entity().is_some() {
                return 1;
            }
            if v_ik_create_chain(self.into(), ped) == 0 {
                return 1;
            }
            let t = g::<i32>(TIMER_TIME_MS).read();
            let d = self.duration().read();
            self.end_time().write(if d == -1 { -1 } else { d.wrapping_add(t) });
            self.target_blend().write(f32::from_bits(0x3F80_0000));
            self.target_time().write(self.blend_duration().read().wrapping_add(t));
            ik_chain_set_blend(self.ik_chain().read().into(), self.blend().read().to_bits());
            return 0;
        }
        if self.duration().read() != -1 && now > self.end_time().read() {
            ik_manager_remove_ik_chain(G_IK_CHAIN_MAN.ptr().cast::<u8>(), chain);
            self.ik_chain().clear();
            return 1;
        }
        if self.target_entity_existed().read_raw() != 0 && !self.target_entity().is_some() {
            self.target_entity_existed().write_raw(0);
            ik_chain_update_target(chain, 0);
            ik_chain_task_blend_out(self.into(), 0xFA);
        }
        if self.duration().read() != -1 {
            let end = self.end_time().read();
            if now >= end.wrapping_sub(self.blend_duration().read()) {
                self.target_blend().write(f32::from_bits(0));
                self.target_time().write(end);
            }
        }
        let bend = self.target_time().read();
        if now > bend {
            let tb = self.target_blend().read().to_bits();
            self.blend().write(f32::from_bits(tb));
            ik_chain_set_blend(self.ik_chain().read().into(), tb);
            return 0;
        }
        let div = bend.wrapping_sub(step).wrapping_sub(now);
        let mut f = X87::from_i32(step).fdiv(X87::from_i32(div));
        if !f.fcom(X87::one()).test_any(0x41) {
            f = X87::one();
        }
        let cur = self.blend().read();
        let nb = x(self.target_blend().read()).fsub_m(cur).fmul(f).fadd_m(cur).to_f32();
        self.blend().write(nb);
        ik_chain_set_blend(self.ik_chain().read().into(), nb.to_bits());
        0
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_IK_LOOK_AT_CREATE_IK_CHAIN, HOOK_TASK_SIMPLE_IK_CHAIN_PROCESS_PED, HOOK_TASK_SIMPLE_IK_POINT_ARM_CREATE_IK_CHAIN, HOOK_TASK_SIMPLE_IK_LOOK_AT_CLONE_TASK, HOOK_TASK_SIMPLE_IK_POINT_ARM_CLONE_TASK, HOOK_TASK_SIMPLE_IK_CHAIN_CREATE_IK_CHAIN];

#[hook]
impl TaskSimpleIkChain {
    /// `CTaskSimpleIKChain::CreateIKChain(CPed*)` (0x633BD0, thiscall, `ret 4`; FRONTIER-2 turn 5 lane A). Chain (+0x10) =
    /// `g_ikChainMan.AddIKChain("", 3, ped, bone +0x18, offset +0x1C, part +0x16 (sign-extended), entity +0x28, bone
    /// +0x2C, offset +0x30, speed +0x3C, priority 3)`; AL = chain != null with the chain pointer's upper bytes in EAX
    /// (`setne al`; null → 0). Unlike the look-at / point-arm overrides it neither sets the part nor clamps limits.
    #[hook(addr = 0x633BD0, conv = thiscall, name = "CTaskSimpleIKChain::CreateIKChain", expect = "56 8B F1 8B 46 3C",
           route = "L2", hazards = "ax-al-return,heap-writes",
           note = "the IK chain pool is heap memory")]
    pub fn create_ik_chain(self, ped: Ped) -> u32 {
        let c = ik_manager_add_ik_chain(
            G_IK_CHAIN_MAN.ptr().cast::<u8>(),
            g::<u8>(STR_EMPTY).addr() as u32,
            3,
            ped,
            i32::from(self.effector_bone().read() as i16),
            self.effector_offset().x().read().to_bits(),
            self.effector_offset().y().read().to_bits(),
            self.effector_offset().z().read().to_bits(),
            i32::from(self.pivot_bone().read() as i16) as u32,
            self.target_entity().bits().read(),
            rd::<u32>(self.ptr(), 0x2C),
            self.offset_pos().x().read().to_bits(),
            self.offset_pos().y().read().to_bits(),
            self.offset_pos().z().read().to_bits(),
            self.speed().read().to_bits(),
            3,
        );
        self.ik_chain().write(c.into());
        (c.addr() as u32 & 0xFFFF_FF00) | u32::from(!c.is_null())
    }
}
