//! `CTaskComplexWalkAlongsidePed::ControlSubTask` (batch `mvpn-ai-1`): keeps a ped walking beside its target ped,
//! matching the two walk animation speeds. Ported from the 1.0 US bytes (gta-reversed
//! `TaskComplexWalkAlongsidePed.cpp` as a reading aid; the bytes win, see the doc comment). Unverified
//! (docs/verify/HOWTO.md).
//!
//! Layout: +8 sub-task, +0xC target ped, +0x10 give-up distance, +0x14 offset (CVector). Seek sub-task (type 0x38B):
//! +0x20 minimum 2D entity distance, +0x44 the position calculator's offset.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::clump_get_association;
use sa_world::bindings::ped_set_move_anim_speed;
use crate::bindings::walk_alongside_create_sub_task;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::vector_dot_product;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::vector_mul_scalar as vector_scale;
use sa_world::bindings::vector_sub;
use crate::bindings::approx_equal;
use crate::bindings::go_to_point_update_point;
use crate::bindings::intel_get_move_state_from_go_to_task;
use sa_world::bindings::vector_add_assign;
use sa_world::views::PedFlags4;
use sa_core::rdata::ZERO;
use sa_core::rdata::ONE_SIXTEENTH;
use sa_core::rdata::FOUR;
use sa_core::rdata::ONE_EIGHTIETH;
use sa_core::rdata::HALF_AT_86FC78;
use crate::views::TaskComplexWalkAlongsidePed;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_task_make_abortable(t: GPtr<u8>, p: GPtr<u8>, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
}

const K_TWO: usize = 0x858CA0;
/// Walk animation speed bounds and the approxEqual tolerance (immediates)
const SPEED_MAX: f32 = 1.25;
const SPEED_MIN: f32 = f32::from_bits(0x3F59999A);
const SPEED_EPS: f32 = f32::from_bits(0x3C54FDF4);
/// `bMoveAnimSpeedHasBeenSetByTask` (CPed +0x478 bit 16)
const MOVE_ANIM_SPEED_SET: u32 = 0x10000;

use sa_core::field::gf as kf;
use sa_world::world::common::entity_pos;
use crate::views::TaskManager;
use crate::views::PedIntelligence;
use sa_world::views::Ped;
fn set_move_anim_speed_flag(ped: Ped, on: bool) {
    let f = ped.ped_flags4().read().bits();
    ped.ped_flags4().write(PedFlags4::from_bits_retain((f & !MOVE_ANIM_SPEED_SET) | if on { MOVE_ANIM_SPEED_SET } else { 0 }));
}

/// `speed - 0.0125` / `speed + 0.0125` rounded to the f32 argument slot.
fn step(speed: f32, up: bool) -> f32 {
    let s = X87::from_f32(speed);
    if up { s.fadd_m(ONE_EIGHTIETH.get()) } else { s.fsub_m(ONE_EIGHTIETH.get()) }.to_f32()
}

/// The equal-distance branch for one walk animation: the old speed is kept, `SetMoveAnimSpeed(anim)` computes the
/// new one; within 0.013 of it the old speed is written back, else the old speed steps 0.0125 towards it.
fn settle_speed(ped: Ped, anim: GPtr<u8>) {
    let old = rd::<f32>(anim, 0x24);
    ped_set_move_anim_speed(ped.into(), anim);
    let new = rd::<f32>(anim, 0x24);
    let v = if (approx_equal(old, new, SPEED_EPS) as u32) as u8 != 0 {
        old
    } else if !X87::from_f32(old).fcom(X87::from_f32(new)).test_any(0x41) {
        step(old, false)
    } else {
        step(old, true)
    };
    wr::<f32>(anim, 0x24, v);
}

/// `CTaskComplexWalkAlongsidePed::ControlSubTask(CPed*)` (0x685170, thiscall, `ret 4`).
///
/// Without a target: `MakeAbortable(ped, 1, 0)` ? 0 : the sub-task. Otherwise the two walk associations (anim 0) and
/// whether the target's go-to move state is 4, 6 or 7 are taken; `d = (target - ped)` in 2D (f32 components, z 0) and
/// 0 is returned when `dx² + dy²` (extended) is strictly greater than `giveUp²` (the bytes; gta-reversed says `>=`).
/// A sub-task other than the seek-entity task (0x38B) clears both peds' move-anim-speed-set bits and is returned.
/// Else the seek task gets the offset and a 3.0 minimum distance, the ped's "static counter > 8" (intelligence +0x274)
/// is sampled, and with an active go-to-point task (0x384) and no follow-node-route task (0x38A) the point
/// `targetMatrix * offset` is updated (`UpdatePoint(point, [0x86FC78], false)`) after, when the target moves, the
/// ped is behind it (`ped·fwd - point·fwd < 0`) and the ped has a walk association: within 2.0 (squared 2D distance
/// to the point) the point moves `2 * forward` ahead; at a squared distance below 0.0625 the ped's walk speed drops
/// 0.0125 (min 0.85) and the target's rises (max 1.25); above 0.0625 the reverse; exactly 0.0625 (or NaN) runs the
/// `SetMoveAnimSpeed` settle step for each. With the counter > 8, the stored `dx² + dy²` (f32) below 4.0 and the
/// sub-task abortable, the offset becomes `(dx, dy, 0)` and a stand-still sub-task (0xCB) is returned. Otherwise the
/// ped's bit is set when its speed was changed, the target's when the target's was, and the sub-task is returned.
///
/// Original bugs kept: the `2 * forward` temporary overlaps the point's z (the original's stack slots), so the moved
/// point's z becomes `2 fwd.x + 2 fwd.z`; the dot test uses the ped's (not the target's) position; the original keeps
/// the ped's flag in its own argument slot (not observable).
#[hook(addr = 0x685170, conv = thiscall, name = "CTaskComplexWalkAlongsidePed::ControlSubTask",
       expect = "83 EC 3C 53 56 8B F1", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn walk_alongside_control_sub_task(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_walk_alongside_ped = TaskComplexWalkAlongsidePed::from(this);
    let target = GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().read());
    if target.is_null() {
        let sub = GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read());
        return if v_task_make_abortable(sub, ped.into(), 1, 0) != 0 { GPtr::NULL } else { GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read()) };
    }
    let ped_walk = clump_get_association(ped.rw_object().read(), 0);
    let target_walk = clump_get_association(task_complex_walk_alongside_ped.target_ped().get().rw_object().read(), 0);
    let ms = intel_get_move_state_from_go_to_task(task_complex_walk_alongside_ped.target_ped().get().intelligence().read());
    let moving = matches!(ms, 4 | 6 | 7);
    let pp = entity_pos(ped.into());
    let tp = entity_pos(GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().read()));
    let dx = X87::from_f32(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32();
    let dy = X87::from_f32(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32();
    let d = X87::from_f32(dy).fmul_m(dy).fadd(X87::from_f32(dx).fmul_m(dx));
    let dist2 = d.to_f32();
    let give_up = X87::from_f32(task_complex_walk_alongside_ped.give_up_dist().read());
    if !d.fcom(give_up.fmul(give_up)).test_any(0x41) {
        return GPtr::NULL;
    }
    let mut ped_flag = false;
    let mut target_flag = false;
    let sub = GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read());
    if v_task_type(sub) == 0x38B {
        let intel = PedIntelligence::from(ped.intelligence().read());
        let off = [task_complex_walk_alongside_ped.offset().x().bits().read(), task_complex_walk_alongside_ped.offset().y().bits().read(), task_complex_walk_alongside_ped.offset().z().bits().read()];
        let counter_high = intel.another_static_counter().read() > 8;
        let seek = GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read());
        for (k, v) in off.iter().enumerate() {
            wr::<u32>(seek, 0x44 + 4 * k as isize, *v);
        }
        wr::<f32>(seek, 0x20, 3.0);
        let route = GPtr::<u8>::from(TaskManager::from(ped.intelligence().read().byte_add(4)).find_active_task_by_type(0x38A));
        let go_to = GPtr::<u8>::from(TaskManager::from(ped.intelligence().read().byte_add(4)).find_active_task_by_type(0x384));
        if !go_to.is_null() && route.is_null() {
            // The original's frame: point at +0, the 2D difference at +0xC, the `2 * forward` temporary at +8.
            let mut buf = [0u32; 6];
            let base: GPtr<u8> = GPtr::from_raw(buf.as_mut_ptr()).cast();
            let point = base;
            let diff = base.byte_add(0xC);
            matrix_mul_vec(point.cast::<u8>(), GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().get().matrix().read()), this.byte_add(0x14));
            let ped_pos = entity_pos(ped.into());
            vector_sub(diff, point, ped_pos);
            wr::<f32>(diff, 8, 0.0);
            if moving {
                let tm = GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().get().matrix().read());
                let fwd = tm.byte_add(0x10);
                let pt = |k: isize| rd::<f32>(point, 4 * k);
                let neg = X87::from_f32(pt(1))
                    .fmul_m(rd::<f32>(tm, 0x14))
                    .fadd(X87::from_f32(pt(2)).fmul_m(rd::<f32>(tm, 0x18)))
                    .fadd(X87::from_f32(pt(0)).fmul_m(rd::<f32>(tm, 0x10)))
                    .fchs()
                    .to_f32();
                let v = X87::from_f64_exact(vector_dot_product(ped_pos, fwd).to_f64()).fadd_m(neg);
                if !v.fcom(X87::from_f32(ZERO.get())).test_parity(5) {
                    let m2 = X87::from_f64_exact(vector_magnitude_sqr(diff.cast::<u8>()).to_f64()).to_f32();
                    if !ped_walk.is_null() {
                        if !X87::from_f32(m2).fcom(X87::from_f32(kf(K_TWO))).test_parity(5) {
                            let tmp = base.byte_add(8);
                            vector_scale(tmp, fwd, 2.0);
                            vector_add_assign(point, tmp);
                        }
                        let c = X87::from_f32(m2).fcom(X87::from_f32(ONE_SIXTEENTH.get()));
                        if !c.test_parity(5) {
                            // Closer than 0.25: the ped slows down, the target speeds up.
                            let s = max_f(SPEED_MIN, step(rd::<f32>(ped_walk, 0x24), false)).to_f64();
                            wr::<f32>(ped_walk, 0x24, X87::from_f64_exact(s).to_f32());
                            ped_flag = true;
                            if !target_walk.is_null() {
                                let s = min_f(SPEED_MAX.to_bits(), step(rd::<f32>(target_walk, 0x24), true).to_bits()).to_f64();
                                wr::<f32>(target_walk, 0x24, X87::from_f64_exact(s).to_f32());
                                target_flag = true;
                            }
                        } else if !c.test_any(0x41) {
                            // Farther than 0.25: the ped speeds up, the target slows down.
                            let s = min_f(SPEED_MAX.to_bits(), step(rd::<f32>(ped_walk, 0x24), true).to_bits()).to_f64();
                            wr::<f32>(ped_walk, 0x24, X87::from_f64_exact(s).to_f32());
                            ped_flag = true;
                            if !target_walk.is_null() {
                                let s = max_f(SPEED_MIN, step(rd::<f32>(target_walk, 0x24), false)).to_f64();
                                wr::<f32>(target_walk, 0x24, X87::from_f64_exact(s).to_f32());
                                target_flag = true;
                            }
                        } else {
                            settle_speed(ped, ped_walk);
                            ped_flag = true;
                            if !target_walk.is_null() {
                                settle_speed(Ped::from(GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().read())), target_walk);
                                target_flag = true;
                            }
                        }
                    }
                }
            }
            go_to_point_update_point(go_to, point, HALF_AT_86FC78.get(), 0);
        }
        if counter_high
            && !X87::from_f32(dist2).fcom(X87::from_f32(FOUR.get())).test_parity(5)
            && v_task_make_abortable(GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read()), ped.into(), 1, 0) != 0
        {
            task_complex_walk_alongside_ped.offset().x().write(dx);
            task_complex_walk_alongside_ped.offset().y().write(dy);
            task_complex_walk_alongside_ped.offset().z().write(0.0);
            return walk_alongside_create_sub_task(this, 0xCB, ped.into());
        }
    }
    set_move_anim_speed_flag(ped, ped_flag);
    set_move_anim_speed_flag(Ped::from(GPtr::<u8>::from(task_complex_walk_alongside_ped.target_ped().read())), target_flag);
    GPtr::<u8>::from(task_complex_walk_alongside_ped.sub_task().read())
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[HOOK_WALK_ALONGSIDE_CONTROL_SUB_TASK];
