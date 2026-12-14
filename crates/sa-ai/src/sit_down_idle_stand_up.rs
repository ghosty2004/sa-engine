//! Sitting at an attractor (batch `attr-1`): `CTaskComplexSitDownThenIdleThenStandUp` (vtable 0x86DF60; 0x14 bytes:
//! +0xC duration, +0x10 sit-on-step, +0x11 instant, +0x12 the "attractors" anim block reference taken) and its three
//! simple tasks `CTaskSimpleSitDown` (0x86DEF4), `CTaskSimpleSitIdle` (0x86DF18) and `CTaskSimpleStandUp` (0x86DF3C).
//! Ported from the 1.0 US bytes (gta-reversed as a reading aid; where it differs, the bytes are followed). Unverified
//! (docs/verify/HOWTO.md).
//!
//! Simple task layouts: sit down / stand up (0x10 bytes) +8 sit-on-step, +9 anim finished, +0xC the anim; sit idle
//! (0x20 bytes) +8 sit-after-step, +0xC duration, +0x10 the anim, +0x14 / +0x18 / +0x1C / +0x1D a `CTaskTimer`
//! (start, interval, started, changed).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use sa_anim::bindings::ik_abort_look_at;
use sa_world::bindings::ped_scanner_get_closest_ped_in_range as scanner_closest_ped;
use crate::bindings::task_complex_dtor;
use sa_core::bindings::general_random_int_in_range as random_int;
use sa_stream::bindings::streaming_request_model;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_core::bindings::get_animation_block_index as anim_get_block_index;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::placeable_get_top_direction as placeable_get_forward;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use sa_world::bindings::get_right_direction as placeable_get_right;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::stand_still_ctor;
use sa_core::rdata::MINUS_FIVE_THOUSAND;
use crate::views::TaskSimpleStandUp;
use crate::views::TaskSimpleSitIdle;
use crate::views::TaskSimpleSitDown;
use crate::views::TaskComplexSitDownThenIdleThenStandUp;
use sa_anim::views::AnimBlendAssociation;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int priority, const CEvent*)` (vtable slot 0x18, `ret 0xC`)
    fn task_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskSimpleSitDown(bool sitOnStep)` (0x631030, `ret 4`)
    fn sit_down_ctor(t: GPtr<u8>, on_step: u32) -> GPtr<u8> = thiscall 0x631030 => unported;
    /// `CTaskSimpleSitIdle(int durationMs, bool sitAfterStep)` (0x631160, `ret 8`)
    fn sit_idle_ctor(t: GPtr<u8>, ms: u32, on_step: u32) -> GPtr<u8> = thiscall 0x631160 => unported;
    /// `CTaskSimpleSitIdle::StartAnim(CPed*)` (0x631260, `ret 4`)
    fn sit_idle_start_anim(t: GPtr<u8>, ped: Ped) = thiscall 0x631260 => unported;
    fn create_sub_task_o(t: GPtr<u8>, ty: u32) -> GPtr<u8> = thiscall 0x631550 => sit_create_sub_task;
    fn sit_down_start_anim_o(t: GPtr<u8>, ped: Ped) = thiscall 0x6379F0 => sit_down_start_anim;
    fn stand_up_start_anim_o(t: GPtr<u8>, ped: Ped) = thiscall 0x631410 => stand_up_start_anim;
}

/// `"attractors"` (the anim block name)
const ATTRACTORS: usize = 0x86DF8C;
/// `"TaskSitIdle"` (the look-at owner name)
const TASK_SIT_IDLE: u32 = 0x86E624;
/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;
/// `CAnimManager::ms_aAnimBlocks[0].bLoaded` (0x20-byte blocks)
const ANIM_BLOCK_LOADED: usize = 0xB5D4B0;
/// `CDefaultAnimCallback::DefaultAnimCB`
const DEFAULT_ANIM_CB: u32 = 0x4D1390;

use sa_anim::ik::ik_chain_man as ik;

use sa_world::world::common::entity_pos as pos_of;
use sa_world::views::Ped;
use sa_core::rdata;

// ---------------------------------------------------------------------------------------------------------------
// CTaskComplexSitDownThenIdleThenStandUp

/// `CTaskComplexSitDownThenIdleThenStandUp::~CTaskComplexSitDownThenIdleThenStandUp()` (0x6314A0, thiscall, SEH
/// frame): vtable 0x86DF60; when +0x12 is set, `RemoveAnimBlockRef(GetAnimationBlockIndex("attractors"))` and +0x12 =
/// 0; then `CTaskComplex::~CTaskComplex`.
#[hook(addr = 0x6314A0, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::Destructor",
       expect = "6A FF 68 C8 04 84 00", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn sit_complex_dtor(this: GPtr<u8>) {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    task_complex_sit_down_then_idle_then_stand_up.vtable().write(0x86DF60);
    if task_complex_sit_down_then_idle_then_stand_up.block_ref_added().read_raw() != 0 {
        anim_remove_block_ref(anim_get_block_index(GPtr::from_addr(ATTRACTORS)) as u32);
        task_complex_sit_down_then_idle_then_stand_up.block_ref_added().write_raw(0);
    }
    task_complex_dtor(this);
}

/// `CTaskComplexSitDownThenIdleThenStandUp::MakeAbortable(CPed*, int, const CEvent*)` (0x631510, thiscall, `ret 0xC`):
/// priority 2 (immediate) tail-jumps to the sub-task's `MakeAbortable(ped, 2, event)`; otherwise the duration (+0xC) =
/// 0 and the sub-task's `MakeAbortable(ped, 0, event)` (priority 0, not the caller's), result false.
#[hook(addr = 0x631510, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::MakeAbortable",
       expect = "83 7C 24 08 02 75 10", route = "L2", hazards = "none", recs = "grove-walk")]
pub fn sit_complex_make_abortable(this: GPtr<u8>, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    if prio == 2 {
        return task_make_abortable(GPtr::<u8>::from(task_complex_sit_down_then_idle_then_stand_up.sub_task().read()), ped, 2, ev);
    }
    task_complex_sit_down_then_idle_then_stand_up.duration_ms().write(0);
    task_make_abortable(GPtr::<u8>::from(task_complex_sit_down_then_idle_then_stand_up.sub_task().read()), ped, 0, ev);
    0
}

/// `CTaskComplexSitDownThenIdleThenStandUp::CreateSubTask(eTaskType)` (0x631550, thiscall, `ret 4`): 0xDC a
/// `CTaskSimpleSitDown(+0x10)` (0x10 bytes), 0xDD a `CTaskSimpleSitIdle(+0xC, +0x10)` (0x20), 0xDE a
/// `CTaskSimpleStandUp(+0x10)` (0x10, constructor inlined: vtable 0x86DF3C, +9 = 0, +0xC = 0); anything else null.
#[hook(addr = 0x631550, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::CreateSubTask",
       expect = "64 A1 00 00 00 00 6A FF", route = "L2", hazards = "heap-writes",
       recs = "grove-walk")]
pub fn sit_create_sub_task(this: GPtr<u8>, ty: u32) -> GPtr<u8> {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    match ty {
        0xDC => {
            let t = task_new(0x10);
            if t.is_null() { GPtr::NULL } else { sit_down_ctor(t, task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw() as u32) }
        }
        0xDD => {
            let t = task_new(0x20);
            if t.is_null() {
                GPtr::NULL
            } else {
                sit_idle_ctor(t, task_complex_sit_down_then_idle_then_stand_up.duration_ms().read() as u32, task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw() as u32)
            }
        }
        0xDE => {
            let t = task_new(0x10);
            if t.is_null() {
                return GPtr::NULL;
            }
            let on_step = task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw();
            task_simple_ctor(t);
            wr::<u32>(t, 0, 0x86DF3C);
            wr::<u8>(t, 8, on_step);
            wr::<u8>(t, 9, 0);
            wr::<u32>(t, 0xC, 0);
            t
        }
        _ => GPtr::NULL,
    }
}

/// `CTaskComplexSitDownThenIdleThenStandUp::Clone()` (0x636390, thiscall): a new 0x14-byte task with the same
/// duration and flags, +0x12 = 0.
#[hook(addr = 0x636390, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::Clone",
       expect = "6A FF 68 5B 0C 84 00", route = "L2", hazards = "heap-writes",
       recs = "grove-walk")]
pub fn sit_complex_clone(this: GPtr<u8>) -> GPtr<u8> {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    let t = task_new(0x14);
    if t.is_null() {
        return GPtr::NULL;
    }
    let on_step = task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw();
    let instant = task_complex_sit_down_then_idle_then_stand_up.do_instantly().read_raw();
    let ms = task_complex_sit_down_then_idle_then_stand_up.duration_ms().read() as u32;
    task_complex_ctor(t.addr() as u32);
    wr::<u8>(t, 0x11, instant);
    wr::<u32>(t, 0, 0x86DF60);
    wr::<u32>(t, 0xC, ms);
    wr::<u8>(t, 0x10, on_step);
    wr::<u8>(t, 0x12, 0);
    t
}

/// `CTaskComplexSitDownThenIdleThenStandUp::CreateNextSubTask(CPed*)` (0x637DB0, thiscall, `ret 4`), on the
/// sub-task's type: stand still (0xCB) → when sitting on a step without the anim block yet, another
/// `CTaskSimpleStandStill(100, 0, 0, 8.0)`; else a sit idle (instant) or `CreateSubTask(0xDC)`; sit down (0xDC) → a
/// `CTaskSimpleSitIdle(+0xC, +0x10)`; sit idle (0xDD) → `CreateSubTask(0xDE)`; anything else null.
#[hook(addr = 0x637DB0, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::CreateNextSubTask",
       expect = "6A FF 68 9C 10 84 00", route = "L2", hazards = "heap-writes",
       recs = "grove-walk")]
pub fn sit_create_next_sub_task(this: GPtr<u8>, _ped: GPtr<u8>) -> GPtr<u8> {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    let new_sit_idle = |this: GPtr<u8>| {
        let t = task_new(0x20);
        if t.is_null() {
            GPtr::NULL
        } else {
            sit_idle_ctor(t, rd::<u32>(this, 0xC), rd::<u8>(this, 0x10) as u32)
        }
    };
    match task_get_type(GPtr::<u8>::from(task_complex_sit_down_then_idle_then_stand_up.sub_task().read())) {
        0xCB => {
            if task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw() != 0 && task_complex_sit_down_then_idle_then_stand_up.block_ref_added().read_raw() == 0 {
                let t = task_new(0x20);
                return if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, 100, 0, 0, f32::from_bits(0x4100_0000)) };
            }
            if task_complex_sit_down_then_idle_then_stand_up.do_instantly().read_raw() != 0 { new_sit_idle(this) } else { create_sub_task_o(this, 0xDC) }
        }
        0xDC => new_sit_idle(this),
        0xDD => create_sub_task_o(this, 0xDE),
        _ => GPtr::NULL,
    }
}

/// `CTaskComplexSitDownThenIdleThenStandUp::ControlSubTask(CPed*)` (0x631730, thiscall, `ret 4`): sitting on a step
/// without the "attractors" block reference: when the block is loaded, `AddAnimBlockRef` and +0x12 = 1, else
/// `CStreaming::RequestModel(index + 0x63E7, 8)`. Returns the sub-task.
#[hook(addr = 0x631730, conv = thiscall, name = "CTaskComplexSitDownThenIdleThenStandUp::ControlSubTask",
       expect = "56 8B F1 8A 46 12 84 C0", route = "L2", hazards = "none",
       recs = "grove-walk")]
pub fn sit_control_sub_task(this: GPtr<u8>, _ped: GPtr<u8>) -> GPtr<u8> {
    let task_complex_sit_down_then_idle_then_stand_up = TaskComplexSitDownThenIdleThenStandUp::from(this);
    if task_complex_sit_down_then_idle_then_stand_up.block_ref_added().read_raw() == 0 && task_complex_sit_down_then_idle_then_stand_up.sit_on_step().read_raw() != 0 {
        let i = anim_get_block_index(GPtr::from_addr(ATTRACTORS));
        let loaded = g::<u8>(ANIM_BLOCK_LOADED.wrapping_add((i as usize).wrapping_shl(5))).read();
        if loaded == 1 {
            anim_add_block_ref(i);
            task_complex_sit_down_then_idle_then_stand_up.block_ref_added().write_raw(1);
        } else {
            streaming_request_model(i.wrapping_add(0x63E7), 8);
        }
    }
    GPtr::<u8>::from(task_complex_sit_down_then_idle_then_stand_up.sub_task().read())
}

// ---------------------------------------------------------------------------------------------------------------
// CTaskSimpleSitDown / CTaskSimpleStandUp

fn blend_with_callback(this: GPtr<u8>, ped: Ped, step_anim: u32, seat_anim: u32, cb: u32) {
    let clump = ped.rw_object().bits().read();
    let a = if rd::<u8>(this, 8) != 0 {
        anim_blend_animation(GPtr::from_addr(clump as usize), 0x35, step_anim, f32::from_bits(0x4080_0000))
    } else {
        anim_blend_animation(GPtr::from_addr(clump as usize), 0, seat_anim, f32::from_bits(0x4080_0000))
    };
    wr::<GPtr<u8>>(this, 0xC, a);
    anim_set_finish_callback(a, cb, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
}

/// `CTaskSimpleSitDown::StartAnim(CPed*)` (0x6379F0, thiscall, `ret 4`): blends (0x35, 0x134) on a step, else (0,
/// 0x94), delta 4.0, into +0xC; finish callback 0x631150 with the task (no null check).
#[hook(addr = 0x6379F0, conv = thiscall, name = "CTaskSimpleSitDown::StartAnim", expect = "56 8B F1 8A 46 08 84 C0",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn sit_down_start_anim(this: GPtr<u8>, ped: Ped) {
    blend_with_callback(this, ped, 0x134, 0x94, 0x631150);
}

/// `CTaskSimpleStandUp::StartAnim(CPed*)` (0x631410, thiscall, `ret 4`): as the sit-down one with (0x35, 0x135) /
/// (0, 0x95) and callback 0x631400.
#[hook(addr = 0x631410, conv = thiscall, name = "CTaskSimpleStandUp::StartAnim", expect = "56 8B F1 8A 46 08 84 C0",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn stand_up_start_anim(this: GPtr<u8>, ped: Ped) {
    blend_with_callback(this, ped, 0x135, 0x95, 0x631400);
}

/// `CTaskSimpleSitDown::ProcessPed(CPed*)` (0x639960, thiscall, `ret 4`): true once the anim finished (+9); starts
/// the anim when there is none.
#[hook(addr = 0x639960, conv = thiscall, name = "CTaskSimpleSitDown::ProcessPed", expect = "8A 41 09 84 C0 74 05 B0",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn sit_down_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_sit_down = TaskSimpleSitDown::from(this);
    if task_simple_sit_down.finished().read_raw() != 0 {
        return 1;
    }
    if !task_simple_sit_down.anim().is_some() {
        sit_down_start_anim_o(this, ped);
    }
    0
}

/// `CTaskSimpleStandUp::ProcessPed(CPed*)` (0x637D60, thiscall, `ret 4`): as the sit-down one.
#[hook(addr = 0x637D60, conv = thiscall, name = "CTaskSimpleStandUp::ProcessPed", expect = "8A 41 09 84 C0 74 05 B0",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn stand_up_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_stand_up = TaskSimpleStandUp::from(this);
    if task_simple_stand_up.has_anim_finished().read_raw() != 0 {
        return 1;
    }
    if !task_simple_stand_up.anim().is_some() {
        stand_up_start_anim_o(this, ped);
    }
    0
}

fn clone_sit_or_stand(this: GPtr<u8>, vtable: u32) -> GPtr<u8> {
    let t = task_new(0x10);
    if t.is_null() {
        return GPtr::NULL;
    }
    let on_step = rd::<u8>(this, 8);
    task_simple_ctor(t);
    wr::<u8>(t, 8, on_step);
    wr::<u32>(t, 0, vtable);
    wr::<u8>(t, 9, 0);
    wr::<u32>(t, 0xC, 0);
    t
}

/// `CTaskSimpleSitDown::Clone()` (0x636200, thiscall): a new 0x10-byte sit-down task with the same flag.
#[hook(addr = 0x636200, conv = thiscall, name = "CTaskSimpleSitDown::Clone", expect = "6A FF 68 FB 0B 84 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn sit_down_clone(this: GPtr<u8>) -> GPtr<u8> {
    clone_sit_or_stand(this, 0x86DEF4)
}

/// `CTaskSimpleStandUp::Clone()` (0x636310, thiscall): a new 0x10-byte stand-up task with the same flag.
#[hook(addr = 0x636310, conv = thiscall, name = "CTaskSimpleStandUp::Clone", expect = "6A FF 68 3B 0C 84 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn stand_up_clone(this: GPtr<u8>) -> GPtr<u8> {
    clone_sit_or_stand(this, 0x86DF3C)
}

// ---------------------------------------------------------------------------------------------------------------
// CTaskSimpleSitIdle

/// `CTaskSimpleSitIdle::Clone()` (0x636280, thiscall): a new 0x20-byte task with the same flag (+8) and duration
/// (+0xC), no anim, a cleared timer.
#[hook(addr = 0x636280, conv = thiscall, name = "CTaskSimpleSitIdle::Clone", expect = "6A FF 68 1B 0C 84 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn sit_idle_clone(this: GPtr<u8>) -> GPtr<u8> {
    let task_simple_sit_idle = TaskSimpleSitIdle::from(this);
    let t = task_new(0x20);
    if t.is_null() {
        return GPtr::NULL;
    }
    let on_step = task_simple_sit_idle.sit_after_step().read_raw();
    let ms = task_simple_sit_idle.duration_ms().read() as u32;
    task_simple_ctor(t);
    wr::<u32>(t, 0xC, ms);
    wr::<u32>(t, 0x10, 0);
    wr::<u32>(t, 0, 0x86DF18);
    wr::<u8>(t, 8, on_step);
    wr::<u32>(t, 0x14, 0);
    wr::<u32>(t, 0x18, 0);
    wr::<u8>(t, 0x1C, 0);
    wr::<u8>(t, 0x1D, 0);
    t
}

/// `CTaskSimpleSitIdle::MakeAbortable(CPed*, int, const CEvent*)` (0x6311E0, thiscall, `ret 0xC`). Immediate (2): the
/// anim's blend delta (+0x1C) = -1000.0, default finish callback, anim = null; the look-at is aborted (750 ms) when
/// the ped is looking; true. Otherwise the duration (+0xC) and the timer interval (+0x18) become -1 (the original
/// overwrites the duration too), the timer starts now; false.
#[hook(addr = 0x6311E0, conv = thiscall, name = "CTaskSimpleSitIdle::MakeAbortable", expect = "83 7C 24 08 02 56 8B F1",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn sit_idle_make_abortable(this: GPtr<u8>, ped: Ped, prio: i32, _ev: GPtr<u8>) -> u8 {
    let task_simple_sit_idle = TaskSimpleSitIdle::from(this);
    if prio != 2 {
        task_simple_sit_idle.duration_ms().write(-1);
        let now = g::<u32>(TIME_MS).read();
        task_simple_sit_idle.started_timer().interval().write(-1);
        task_simple_sit_idle.started_timer().start_time().write(now);
        task_simple_sit_idle.started_timer().started().write_raw(1);
        return 0;
    }
    let a = GPtr::<u8>::from(task_simple_sit_idle.anim().read());
    if !a.is_null() {
        AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
        anim_set_finish_callback(GPtr::<u8>::from(task_simple_sit_idle.anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        task_simple_sit_idle.anim().clear();
    }
    if ik_is_looking(ik(), ped.into()) != 0 {
        ik_abort_look_at(ik(), ped.into(), 750);
    }
    1
}

/// `CTaskSimpleSitIdle::ProcessPed(CPed*)` (0x637A60, thiscall, `ret 4`). Starts the anim when there is none. When the
/// ped is not looking and `ftol((rand() & 0xFFFF) * 2^-15 * 100.0) < 5`: look time = `(float)(3000 - ftol((rand() &
/// 0xFFFF) * 2^-15 * -5000.0))`; the scanner's closest ped, when in front (`dot(other - ped, forward) > 0.2`, products
/// summed z, y, x) and `GetRandomNumberInRange(0, 100) < 25`, is looked at (bone 5); otherwise a point `pos + forward *
/// (rand * [1/RAND_MAX] * 4 + 1) + right * (rand * [1/RAND_MAX] * 8 - 4)` (bone -1). Both look-ats: "TaskSitIdle",
/// speed 0.25, blend 750, priority 3. Then, when the timer runs (+0x1C) and is out of time, the look-at is aborted
/// (750) when looking and the task ends (true).
#[hook(addr = 0x637A60, conv = thiscall, name = "CTaskSimpleSitIdle::ProcessPed", expect = "83 EC 1C 53 8B D9 8B 43",
       route = "L2", hazards = "none", recs = "grove-walk",
       note = "rand() at 0x637A91, 0x637AD0, 0x637BCF, 0x637C38; GetRandomNumberInRange at 0x637B76")]
pub fn sit_idle_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_sit_idle = TaskSimpleSitIdle::from(this);
    if !task_simple_sit_idle.anim().is_some() {
        sit_idle_start_anim(this, ped);
    }
    if ik_is_looking(ik(), ped.into()) == 0 {
        let r = at_site(0x637A91, rand) & 0xFFFF;
        let v = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(rdata::HUNDRED.get()));
        if v < 5 {
            let scanner = ped.intelligence().read().byte_add(0x124);
            let other = scanner_closest_ped(scanner);
            let r = at_site(0x637AD0, rand) & 0xFFFF;
            let t = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(MINUS_FIVE_THOUSAND.get()));
            let look_time = f32_of(xi(3000i32.wrapping_sub(t)));
            let mut buf = [0f32; 3];
            let out = GPtr::from_raw(buf.as_mut_ptr()).cast::<u8>();
            let mut looked = false;
            if !other.is_null() {
                let pp = pos_of(ped.into());
                let op = pos_of(other);
                let d = [
                    f32_of(x(rd::<f32>(op, 0)).fsub_m(rd::<f32>(pp, 0))),
                    f32_of(x(rd::<f32>(op, 4)).fsub_m(rd::<f32>(pp, 4))),
                    f32_of(x(rd::<f32>(op, 8)).fsub_m(rd::<f32>(pp, 8))),
                ];
                let f = GPtr::<f32>::cast::<u8>(placeable_get_forward(ped.into(), out.cast::<f32>()));
                let dot = x(d[2])
                    .fmul_m(rd::<f32>(f, 8))
                    .fadd(x(d[1]).fmul_m(rd::<f32>(f, 4)))
                    .fadd(x(d[0]).fmul_m(rd::<f32>(f, 0)));
                if !dot.fcom(x(rdata::ONE_FIFTH.get())).test_any(0x41) && random_int(0, 100) < 25 {
                    ik_look_at(ik(), GPtr::from_addr(TASK_SIT_IDLE as usize), ped.into(), other, (ftol32(x(look_time)) as u32) as i32, 5, GPtr::NULL, 0, f32::from_bits(0x3E80_0000), 750, 3, 0);
                    looked = true;
                }
            }
            if !looked {
                let pp = pos_of(ped.into());
                let mut p = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)];
                let r = at_site(0x637BCF, rand);
                let s1 = f32_of(
                    xi(r).fmul_m(rdata::ONE_OVER_32767.get()).fmul_m(rdata::FOUR.get()).fadd_m(rdata::ONE.get()),
                );
                let f = GPtr::<f32>::cast::<u8>(placeable_get_forward(ped.into(), out.cast::<f32>()));
                let fx = x(s1).fmul_m(rd::<f32>(f, 0));
                let fy = x(s1).fmul_m(rd::<f32>(f, 4));
                let fz = f32_of(x(s1).fmul_m(rd::<f32>(f, 8)));
                p[0] = f32_of(fx.fadd_m(p[0]));
                p[1] = f32_of(x(p[1]).fadd(fy));
                p[2] = f32_of(x(p[2]).fadd_m(fz));
                let r = at_site(0x637C38, rand);
                let s2 = f32_of(
                    xi(r).fmul_m(rdata::ONE_OVER_32767.get()).fmul_m(rdata::EIGHT.get()).fsub_m(rdata::FOUR.get()),
                );
                let rv = GPtr::<f32>::cast::<u8>(placeable_get_right(ped.into(), out.cast::<f32>()));
                let rx = x(s2).fmul_m(rd::<f32>(rv, 0));
                let ry = x(s2).fmul_m(rd::<f32>(rv, 4));
                let rz = f32_of(x(s2).fmul_m(rd::<f32>(rv, 8)));
                p[0] = f32_of(rx.fadd_m(p[0]));
                p[1] = f32_of(ry.fadd_m(p[1]));
                p[2] = f32_of(x(rz).fadd_m(p[2]));
                let pg = GPtr::from_raw(p.as_mut_ptr()).cast::<u8>();
                ik_look_at(ik(), GPtr::from_addr(TASK_SIT_IDLE as usize), ped.into(), GPtr::NULL, (ftol32(x(look_time)) as u32) as i32, (-1i32 as u32) as i32, pg, 0, f32::from_bits(0x3E80_0000), 750, 3, 0);
            }
        }
    }
    if task_simple_sit_idle.started_timer().started().read_raw() == 0 {
        return 0;
    }
    if task_simple_sit_idle.started_timer().stopped().read_raw() != 0 {
        task_simple_sit_idle.started_timer().start_time().write(g::<u32>(TIME_MS).read());
        task_simple_sit_idle.started_timer().stopped().write_raw(0);
    }
    let end = task_simple_sit_idle.started_timer().start_time().read().wrapping_add(task_simple_sit_idle.started_timer().interval().read() as u32);
    if g::<u32>(TIME_MS).read() < end {
        return 0;
    }
    if ik_is_looking(ik(), ped.into()) != 0 {
        ik_abort_look_at(ik(), ped.into(), 750);
    }
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_SIT_COMPLEX_DTOR,
    HOOK_SIT_COMPLEX_MAKE_ABORTABLE,
    HOOK_SIT_CREATE_SUB_TASK,
    HOOK_SIT_COMPLEX_CLONE,
    HOOK_SIT_CREATE_NEXT_SUB_TASK,
    HOOK_SIT_CONTROL_SUB_TASK,
    HOOK_SIT_DOWN_START_ANIM,
    HOOK_STAND_UP_START_ANIM,
    HOOK_SIT_DOWN_PROCESS_PED,
    HOOK_STAND_UP_PROCESS_PED,
    HOOK_SIT_DOWN_CLONE,
    HOOK_STAND_UP_CLONE,
    HOOK_SIT_IDLE_CLONE,
    HOOK_SIT_IDLE_MAKE_ABORTABLE,
    HOOK_SIT_IDLE_PROCESS_PED,
];
