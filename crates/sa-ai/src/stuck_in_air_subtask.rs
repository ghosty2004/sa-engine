//! `CTaskComplexStuckInAir::CreateSubTask` (0x67BA80), `CTaskComplexStuckInAir::ControlSubTask` (0x67BE50) and the `CEventObjectCollision` destructor (0x4ACDD0), reached
//! when a ped is stuck in the air / bumps an object while walking (batch `std11-ai-1`). Ported from the 1.0 US bytes;
//! unverified (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::fall_and_get_up_ctor;
use sa_world::bindings::flee_point_ctor as go_to_point_ctor;
use crate::bindings::pad_jump_just_down;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::task_complex_ctor;
use sa_core::bindings::clump_get_association;
use sa_core::bindings::general_limit_radian_angle;
use sa_world::bindings::pad_get_ped_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down;
use crate::views::{PedIntelligence, TaskComplexFallAndGetUp, TaskComplexStuckInAir};
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;
use sa_core::rdata;
use sa_world::views::PedFlags3;
use sa_pop::globals::CAM_ORIENTATION;
use crate::views::EventObjectCollision;
orig! {
    /// `CTask::GetSubTask()` (vtable slot 8)
    fn task_get_sub_task(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x8 => unported;
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, eAbortPriority, const CEvent*)` (vtable slot 0x18)
    fn task_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
}

/// `CEventObjectCollision::~CEventObjectCollision` (0x4ACDD0, thiscall; entry `push -1` then the protection chunk
/// 0x406A96, which builds the SEH frame and returns to 0x4ACDD7): vtable 0x85ACA8; with the object (+0x14) set,
/// `object->CleanUpOldReference(&this->object)`; then the `CEvent` vtable 0x85AB38.
#[hook(addr = 0x4ACDD0, conv = thiscall, name = "FUN_004acdd0", expect = "6A FF E9 BF 9C F5 FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_object_collision_dtor(this: GPtr<u8>) {
    let event_object_collision = EventObjectCollision::from(this);
    event_object_collision.vtable().write(0x85ACA8);
    let o = GPtr::<u8>::from(event_object_collision.object().read());
    if !o.is_null() {
        entity_clean_up_old_reference(o.into(), this.byte_add(0x14));
    }
    event_object_collision.vtable().write(0x85AB38);
}

#[hook]
impl TaskComplexStuckInAir {
    /// `CTaskComplexStuckInAir::CreateSubTask(int32 type, CPed* ped)` (0x67BA80, thiscall, `ret 8`; `this` is not read).
    /// 0xD0: the intelligence's +0x270 / +0x272 words cleared, `new CTaskSimpleFallAndGetUp(0x1A, 0, 1000)` (0x18 bytes).
    /// 0xCB: standing flag set, `new CTaskSimpleStandStill(5000, false, false, 8.0)` (0x20). 0xD3: standing flag set, the
    /// words cleared, a 0x14-byte `CTaskComplex` with vtable 0x870570, byte +0x10 = 0 and +0xC = -1. 0x38C: standing flag
    /// set; T = position - forward * k (k = [0x858B8C]; x, y as f32, z with the unrounded product), then ± right * k by
    /// `rand() & 1` (+ when odd), `new` (0x3C) task 0x65B390 (&T, 0, 5.0, 10000). Other types, or a failed allocation: 0.
    ///
    /// Stack: the original keeps forward.y * k in its own `ped` argument slot (not reproduced: the slot is dead after it).
    #[hook(addr = 0x67BA80, conv = thiscall, name = "CTaskComplexStuckInAir::CreateSubTask", expect = "64 A1 00 00 00 00 8B 4C 24 04",
           route = "L2", hazards = "heap-writes,stack-residue", recs = "grove-walk")]
    pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> {
        let clear_words = || {
            let intel = PedIntelligence::from(ped.intelligence().read());
            intel.ped_stuck_checker().radius().write(0);
            intel.ped_stuck_checker().state().write(0);
        };
        let standing = || ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 1));
        match ty {
            0xD0 => {
                clear_words();
                let t = task_new(0x18);
                if t.is_null() { t } else { fall_and_get_up_ctor(t, 0x1A, 0, 1000) }
            }
            0xCB => {
                standing();
                let t = task_new(0x20);
                if t.is_null() { t } else { stand_still_ctor(t, 5000, 0, 0, f32::from_bits(0x4100_0000)) }
            }
            0xD3 => {
                standing();
                clear_words();
                let t = task_new(0x14);
                if t.is_null() {
                    return t;
                }
                task_complex_ctor(t.addr() as u32);
                wr::<u8>(t, 0x10, 0);
                wr::<u32>(t, 0, 0x870570);
                wr::<i32>(t, 0xC, -1);
                t
            }
            0x38C => {
                standing();
                let m = ped.matrix().get();
                let k = rdata::HALF.get();
                let az = x(m.forward().z().read()).fmul_m(k);
                let fy = f32_of(x(m.forward().y().read()).fmul_m(k));
                let fx = f32_of(x(m.forward().x().read()).fmul_m(k));
                let p = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
                let tz = az.fsubr_m(rd::<f32>(p, 8));
                let ty_ = x(rd::<f32>(p, 4)).fsub_m(fy);
                let mut t = [f32_of(x(rd::<f32>(p, 0)).fsub_m(fx)), f32_of(ty_), f32_of(tz)];
                let odd = at_site(0x67BC62, rand) & 1 != 0;
                let r = ped.matrix().get();
                let (rz, ry, rx) = (x(r.right().z().read()).fmul_m(k), x(r.right().y().read()).fmul_m(k), x(r.right().x().read()).fmul_m(k));
                for (i, v) in [(0, rx), (1, ry), (2, rz)] {
                    t[i] = f32_of(if odd { v.fadd_m(t[i]) } else { x(t[i]).fsub(v) });
                }
                let task = task_new(0x3C);
                if task.is_null() {
                    return task;
                }
                go_to_point_ctor(task, GPtr::from_raw(t.as_mut_ptr()).cast(), 0, 0x40A0_0000, 10000)
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexStuckInAir::ControlSubTask(CPed* ped)` (0x67BE50, thiscall, `ret 4`). By the sub-task's (+8) type:
    /// 0x38C with the intelligence's +0x272 word set → `CreateSubTask(0xCB)`. 0xD3 with the word set and a sub-sub-task
    /// of type 0xF1 (or one level deeper) → `CreateSubTask(0xCB)`. 0xCB: without the word → 0; else, for a player, the
    /// pad's walk left/right and up/down (as floats; either non-zero in absolute value) turn the aiming rotation (+0x55C) to
    /// `LimitRadianAngle(GetRadianAngleBetweenPoints(0, 0, -lr, ud) - TheCamera orientation [0xB6F178])`, and a jump
    /// press → `CreateSubTask(0xD3)`; then the in-the-air flag cleared, the standing flag set and the anims 0x74..0x79
    /// with a blend amount above 0 and a delta not below 0 get delta -8. 0xD0 with a sub-sub-task of type 0xCF whose byte
    /// +8 is set and the word set: standing flag set. A result other than the current sub-task aborts it
    /// (`MakeAbortable(ped, 1, null)`).
    ///
    /// Stack: the original keeps the up/down float and the angle in its own `ped` argument slot (dead afterwards).
    #[hook(addr = 0x67BE50, conv = thiscall, name = "CTaskComplexStuckInAir::ControlSubTask", expect = "51 55 56 57 8B F9 8B 6F 08",
           route = "L2", hazards = "heap-writes,stack-residue", recs = "grove-walk")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get();
        let word = || PedIntelligence::from(ped.intelligence().read()).ped_stuck_checker().state().read() != 0;
        let cur = || self.sub_task().get();
        let mut res = sub.ptr();
        match task_get_type(sub.into()) {
            0x38C => {
                if word() {
                    res = self.create_sub_task_port(0xCB, ped);
                }
            }
            0xD3 => {
                if word() && !task_get_sub_task(cur().into()).is_null() {
                    let deep = task_get_type(task_get_sub_task(cur().into())) == 0xF1 || {
                        let ss = task_get_sub_task(task_get_sub_task(cur().into()));
                        !ss.is_null() && task_get_type(task_get_sub_task(task_get_sub_task(cur().into()))) == 0xF1
                    };
                    if deep {
                        res = self.create_sub_task_port(0xCB, ped);
                    }
                }
            }
            0xCB => {
                if !word() {
                    res = GPtr::NULL;
                } else {
                    if ped.player_data().bits().read() != 0 {
                        let pad = get_pad_from_player(ped.into());
                        let lr = f32_of(X87::from_i32(i32::from((pad_get_ped_walk_left_right(pad) as u16) as i16)));
                        let ud = f32_of(X87::from_i32(i32::from((pad_get_ped_walk_up_down(pad) as u16) as i16)));
                        let z = x(rdata::ZERO.get());
                        let moved = !x(lr).fabs().fcom(z).test_any(0x41) || !x(ud).fabs().fcom(z).test_any(0x41);
                        if moved {
                            let neg_lr = f32_of(x(lr).fchs());
                            let a = general_get_radian_angle_between_points(f32::from_bits(0), f32::from_bits(0), f32::from_bits(neg_lr.to_bits()), f32::from_bits(ud.to_bits())).to_f64();
                            let a = f32_of(X87::from_f64_exact(a).fsub_m(CAM_ORIENTATION.get()));
                            let r = general_limit_radian_angle(a);
                            ped.aiming_rotation().write(f32_of(X87::from_f64_exact(r)));
                        }
                        if pad_jump_just_down(pad) != 0 {
                            res = self.create_sub_task_port(0xD3, ped);
                        }
                    }
                    ped.ped_flags().write(PedFlags::from_bits_retain((ped.ped_flags().read().bits() & 0xFFFF_FDFF) | 1));
                    for id in 0x74..=0x79 {
                        let a = clump_get_association(ped.rw_object().read(), id as u32);
                        if a.is_null() {
                            continue;
                        }
                        let z = x(rdata::ZERO.get());
                        if !x(rd::<f32>(a, 0x18)).fcom(z).test_any(0x41) && !x(rd::<f32>(a, 0x1C)).fcom(z).test_any(0x01) {
                            wr::<u32>(a, 0x1C, 0xC100_0000);
                        }
                    }
                }
            }
            0xD0 => {
                let ss = task_get_sub_task(cur().into());
                if !ss.is_null()
                    && task_get_type(task_get_sub_task(cur().into())) == 0xCF
                    && rd::<u8>(task_get_sub_task(cur().into()), 8) != 0
                    && word()
                {
                    ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 1));
                }
            }
            _ => {}
        }
        let cur = self.sub_task().get();
        if res != cur.ptr() {
            task_make_abortable(cur.into(), ped, 1, 0);
        }
        res
    }
}

#[hook]
impl TaskComplexFallAndGetUp {
    /// `CTaskComplexFallAndGetUp::MakeAbortable(CPed* ped, eAbortPriority prio, const CEvent* event)` (0x6787F0, thiscall,
    /// `ret 0xC`): an immediate abort (2) is the sub-task's (+8) `MakeAbortable(ped, 2, event)` (tail jump). Otherwise a
    /// dying ped (state 0x3F) or ped byte +0x474 bit 0x40 → 0; an urgent abort (1) is the sub-task's answer; a leisure
    /// abort: 0 when the sub-task is of type 0xCF, else +0x14 = 0, the sub-task asked (`MakeAbortable(ped, prio, event)`,
    /// answer ignored) and 0.
    #[hook(addr = 0x6787F0, conv = thiscall, name = "CTaskComplexFallAndGetUp::MakeAbortable", expect = "53 8B 5C 24 0C 83 FB 02",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
    pub fn make_abortable(self, ped: Ped, prio: i32, event: u32) -> u8 {
        let sub = || self.sub_task().get();
        if prio == 2 {
            return task_make_abortable(sub().into(), ped, 2, event);
        }
        if (ped.ped_state().read() as u32) == 0x3F || ped.ped_flags3().byte_intersects(PedFlags3::IS_BEING_ARRESTED) {
            return 0;
        }
        if prio == 1 {
            return task_make_abortable(sub().into(), ped, 1, event);
        }
        if task_get_type(sub().into()) == 0xCF {
            return 0;
        }
        self.fall_down_time().write(0);
        task_make_abortable(sub().into(), ped, prio, event);
        0
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_EVENT_OBJECT_COLLISION_DTOR,
    HOOK_TASK_COMPLEX_STUCK_IN_AIR_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_STUCK_IN_AIR_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_FALL_AND_GET_UP_MAKE_ABORTABLE,
];
