//! MVP-A AI ports, batch `mvpa-ai-2`: functions whose entries pass through no-CD protection fragments
//! (`CPedGeometryAnalyser::ComputeEntityHitSide` (normals), `CTaskComplexWalkRoundBuildingAttempt::CreateSubTask`, the
//! `CTaskComplexWander` destructor), the anim task constructors and `StartAnim`s, the car-drive bopping helpers, the
//! event-handler history queries, `CTaskTimer::IsOutOfTime` and the entity seek-position calculators. Ported from
//! the 1.0 US bytes (protection fragments inlined; the exe wins over gta-reversed). Every call to another catalogued
//! function goes through `orig!` at the original address.
#![allow(clippy::unreadable_literal)]

use crate::bindings::compute_clear_target;
use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::anim_blend_animation as blend_animation;
use crate::bindings::bbox_corners_uncached;
use sa_core::bindings::clump_get_association;
use crate::bindings::hit_wall_ctor;
use crate::bindings::line_up_dtor;
use crate::bindings::line_up_ped_with_car_ctor as line_up_ctor;
use crate::bindings::task_complex_dtor;
use crate::bindings::vehicle_clear_getting_out_flags;
use sa_core::bindings::crt_free_8214bd as crt_free;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use crate::bindings::task_new as task_new_o;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::ctor_48df30;
use sa_world::bindings::look_about_ctor;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_simple_dtor;
use sa_world::bindings::vector_magnitude_sqr as vector_magnitude;
use sa_world::bindings::vector_sub;
use crate::bindings::bbox_planes_uncached;
use crate::bindings::go_to_point_ctor;
use sa_anim::bindings::anim_set_delete_callback as assoc_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback;
use sa_core::bindings::general_get_radian_angle_between_points as radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle as limit_radian_angle;
use sa_core::bindings::get_animation_block_index as anim_block_index_by_name;
use sa_world::bindings::achieve_heading_ctor;
use sa_core::bindings::crt_new as operator_new;
use sa_world::bindings::follow_point_route_ctor;
use crate::views::TaskComplexWalkRoundBuildingAttempt;
use crate::views::EventHandlerHistory;
use sa_core::views::Vector;
use sa_core::rdata::ZERO;
use sa_math::x87::X87;
use sa_core::shared_globals::CAM_VECTOR;
use sa_core::shared_globals::CAM_ENTITY;
use sa_core::rdata::HALF_AT_86FC78;
use crate::globals::K_ROUTE_RADIUS;
use sa_core::timer::FRAME_COUNTER;
use crate::views::TaskSimpleRunTimedAnim;
use crate::views::TaskComplexWander;
use crate::views::Event;
orig! {
    /// `CEvent::GetEventType` (vtable +4)
    fn v_get_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskSimpleRunTimedAnim::StartAnim(CPed*)` (0x61AC50, `ret 4`)
    fn start_timed_anim(t: GPtr<u8>, ped: Ped) = thiscall 0x61AC50 => crate::mvpa_ai2::run_timed_anim_start_anim;
    impl TaskSimpleCarDrive {
        /// `CTaskSimpleCarDrive::ProcessHeadBopping(CPed*, bool, float)` (0x6428C0, `ret 0xC`)
        pub fn process_head_bopping(self, ped: Ped, b: u32, dist: u32) = thiscall 0x6428C0 => unported;
    }
}

/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;
/// `CTaskSimpleAnim::FinishRunAnimCB` (0x61A8A0)
const FINISH_RUN_ANIM_CB: u32 = 0x61A8A0;


use sa_core::field::ptr_of as local;

use sa_world::world::common::entity_pos as pos;
use crate::views::TaskManager;
use crate::views::{EntitySeekPosCalculatorStandard, EntitySeekPosCalculatorXyOffset, EventHandler, TaskComplexCarDrive, TaskSimpleAnim, TaskSimpleAnimFlags, TaskSimpleCarDrive, TaskSimpleCarDriveFlags, TaskSimplePlayerOnFoot, TaskSimpleRunAnim, TaskTimer};
use sa_anim::views::AnimFlags;
use sa_world::views::Ped;
use sa_core::view::View;

/// The f32 an `fstp dword` stores of an ST0 result.
fn st0_f32(v: f64) -> f32 {
    X87::from_f64_exact(v).to_f32()
}

/// `CPedGeometryAnalyser::ComputeEntityHitSide(const CVector& pos, const CVector* normals, const float* distances)`
/// (0x5F1450, cdecl; the counter start 4 is set in the protection fragment 0x4014D8): for k = 4..7, a = (k-1)&3,
/// c = k&3: returns c (EAX) when `((n[a].y*p.y + n[a].z*p.z) + p.x*n[a].x) + d[a]` is not below [0x858B50] (C0
/// clear) and the same sum for c is below it (`test ah, 5` / `jnp`). Else 0.
#[hook(addr = 0x5F1450, conv = cdecl, name = "CPedGeometryAnalyser::ComputeEntityHitSide-2", expect = "8B 54 24 04 53 55",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn compute_entity_hit_side_2(p: GPtr<u8>, normals: GPtr<u8>, d: GPtr<u8>) -> u32 {
    let side = |i: u32| -> X87 {
        let n = normals.byte_add(0xC * i as isize);
        x(rd::<f32>(n, 4))
            .fmul_m(rd::<f32>(p, 4))
            .fadd(x(rd::<f32>(n, 8)).fmul_m(rd::<f32>(p, 8)))
            .fadd(x(rd::<f32>(p, 0)).fmul_m(rd::<f32>(n, 0)))
            .fadd_m(rd::<f32>(d, 4 * i as isize))
    };
    let zero = X87::from_f32(ZERO.get());
    for k in 4u32..8 {
        let a = (k - 1) & 3;
        let c = k & 3;
        if side(a).fcom(zero).c0() {
            continue;
        }
        if !side(c).fcom(zero).test_parity(5) {
            return c;
        }
    }
    0
}

/// `CTaskComplexWander` destructor (0x669D20, entered through the protection fragment 0x40387C that stores the
/// vtable): vtable 0x86FE84, then `CTaskComplex::~CTaskComplex` (0x61A3D0, tail jump).
#[hook(addr = 0x669D20, conv = thiscall, name = "thunk_FUN_0040387c", expect = "90 E9 56 9B D9 FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn task_complex_wander_dtor(this: GPtr<u8>) {
    let task_complex_wander = TaskComplexWander::from(this);
    task_complex_wander.vtable().write(0x86FE84);
    task_complex_dtor(this);
}

/// `CTaskComplexWalkRoundBuildingAttempt::CreateSubTask(int32 taskType, CPed*)` (0x654C80, `ret 8`; prologue in the
/// protection fragment 0x403788): a new task from the task pool (null when the pool is full):
/// 203 `CTaskSimpleStandStill(1000, false, false, 8.0)`; 411 `CTaskSimpleHitWall`; 421 the 0x48DF30 task; 422
/// `CTaskSimpleLookAbout(1000)`; 900 `CTaskSimpleGoToPoint(moveState (i8 +0x48), &target (+0x14), [0x86FC78], 0,
/// 0)`; 902 `CTaskSimpleAchieveHeading(LimitRadianAngle(GetRadianAngleBetweenPoints(d.x, d.y, 0, 0)), 1.0, 0.1)`
/// with d = normalised (first route point (+0xC -> +4) - ped position); 905 `CTaskComplexFollowPointRoute(moveState,
/// route (+0xC), 0, [0x86FC98], [0x86FC98], false, false, true)`. Every other type: null. The two angles are stored
/// as f32 (into the original's argument slots).
#[hook(addr = 0x654C80, conv = thiscall, name = "CTaskComplexWalkRoundBuildingAttempt::CreateSubTask", expect = "90 E9 02 EB DA FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn walk_round_building_attempt_create_sub_task(this: GPtr<u8>, ty: i32, ped: Ped) -> GPtr<u8> {
    let task_complex_walk_round_building_attempt = TaskComplexWalkRoundBuildingAttempt::from(this);
    let ms = task_complex_walk_round_building_attempt.move_state().read() as i32;
    match ty {
        203 => {
            let t = task_new_o(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            stand_still_ctor(t, 1000, 0, 0, f32::from_bits(0x4100_0000))
        }
        411 => {
            let t = task_new_o(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            hit_wall_ctor(t)
        }
        421 => {
            let t = task_new_o(0x20);
            if t.is_null() {
                return GPtr::NULL;
            }
            ctor_48df30(t)
        }
        422 => {
            let t = task_new_o(0x34);
            if t.is_null() {
                return GPtr::NULL;
            }
            look_about_ctor(t, 1000)
        }
        900 => {
            let t = task_new_o(0x30);
            if t.is_null() {
                return GPtr::NULL;
            }
            go_to_point_ctor(t, ms as u32, this.byte_add(0x14), HALF_AT_86FC78.ptr().cast::<u32>().read(), 0, 0)
        }
        902 => {
            let p = pos(ped.into());
            let r = task_complex_walk_round_building_attempt.route().read().byte_add(4);
            let mut v = [0u32; 3];
            let vp = local(&mut v);
            wr::<f32>(vp, 0, f32_of(x(rd::<f32>(r, 0)).fsub_m(rd::<f32>(p, 0))));
            wr::<f32>(vp, 4, f32_of(x(rd::<f32>(r, 4)).fsub_m(rd::<f32>(p, 4))));
            wr::<f32>(vp, 8, f32_of(x(rd::<f32>(r, 8)).fsub_m(rd::<f32>(p, 8))));
            vector_normalise(vp.cast::<[f32;3]>());
            let a = st0_f32(radian_angle_between_points(rd::<f32>(vp, 0), rd::<f32>(vp, 4), 0.0, 0.0).to_f64());
            let h = st0_f32(limit_radian_angle(a));
            let t = task_new_o(0x18);
            if t.is_null() {
                return GPtr::NULL;
            }
            achieve_heading_ctor(t, h, 0x3F80_0000, 0x3DCC_CCCD)
        }
        905 => {
            let t = task_new_o(0x3C);
            if t.is_null() {
                return GPtr::NULL;
            }
            let r = K_ROUTE_RADIUS.get();
            follow_point_route_ctor(t, ms as u32, task_complex_walk_round_building_attempt.route().read(), 0, r, r, 0, 0, 1)
        }
        _ => GPtr::NULL,
    }
}

#[hook]
impl EventHandler {
    /// `CEventHandler::GetCurrentEventType` (0x4B8CC0): the type (vtable +4, tail call) of the current event (+0xC),
    /// else of the stored event (+8); -1 when neither is set.
    #[hook(addr = 0x4B8CC0, conv = thiscall, name = "CEventHandler::GetCurrentEventType", expect = "8B 51 0C 83 C8 FF",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn get_current_event_type(self) -> i32 {
        let mut e: GPtr<u8> = self.history().current_temp_event().read().into();
        if e.is_null() {
            e = self.history().current_non_temp_event().read().into();
            if e.is_null() {
                return -1;
            }
        }
        v_get_event_type(e)
    }
}

/// `CEventHandlerHistory::IsRespondingToEvent(int32 type)` (0x4B8B90, `ret 4`, AL): for -1, whether the current
/// event (+4) or the stored event (+0xC) is set; else whether either one's type (vtable +4, current first, both
/// queried) equals `type`. The upper EAX bits are left from the pointer / type the original last loaded.
#[hook(addr = 0x4B8B90, conv = thiscall, name = "CEventHandlerHistory::IsRespondingToEvent", expect = "56 57 8B 7C 24 0C",
       route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
pub fn event_handler_history_is_responding_to_event(this: GPtr<u8>, ty: i32) -> u8 {
    let event_handler_history = EventHandlerHistory::from(this);
    if ty == -1 {
        return (event_handler_history.current_non_temp_event().bits().read() != 0 || event_handler_history.stored_event_active().is_some()) as u8;
    }
    let mut r = 0u8;
    let cur = GPtr::<u8>::from(event_handler_history.current_non_temp_event().read());
    if !cur.is_null() && v_get_event_type(cur) == ty {
        r = 1;
    }
    let st = GPtr::<u8>::from(event_handler_history.stored_event_active().read());
    if !st.is_null() && v_get_event_type(st) == ty {
        return 1;
    }
    r
}

#[hook]
impl TaskTimer {
    /// `CTaskTimer::IsOutOfTime` (0x420E30, a `.HOODLUM` stub; body 0x156D5D0, the time load obfuscated): false (AL 0,
    /// upper EAX bits untouched) when not started (+8); when the reset flag (+9) is set, start (+0) = now and the flag is
    /// cleared; then 1 when `now >= start + interval (+4)` (unsigned), else 0 (full EAX).
    #[hook(addr = 0x420E30, conv = thiscall, name = "CTaskTimer::IsOutOfTime", expect = "E9 9B C7 14 01",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn is_out_of_time(self) -> u32 {
        if self.started().read_raw() == 0 {
            return 0;
        }
        if self.stopped().read_raw() != 0 {
            self.start_time().write(g::<u32>(TIME_MS).read());
            self.stopped().write_raw(0);
        }
        let end = (self.interval().read() as u32).wrapping_add(self.start_time().read());
        (g::<u32>(TIME_MS).read() >= end) as u32
    }
}

#[hook]
impl EntitySeekPosCalculatorStandard {
    /// `CEntitySeekPosCalculatorStandard::ComputeEntitySeekPos(const CPed&, const CEntity&, CVector& out)` (0x46AF20,
    /// `ret 0xC`): out = the entity's position (matrix, else placement), dword copies.
    #[hook(addr = 0x46AF20, conv = thiscall, name = "CEntitySeekPosCalculatorStandard::ComputeEntitySeekPos", expect = "8B 4C 24 08 8B 41 14",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn compute_entity_seek_pos(self, _ped: GPtr<u8>, e: GPtr<u8>, out: GPtr<u8>) {
        let vector = Vector::from(out);
        let p = pos(e);
        vector.x().bits().write(rd::<u32>(p, 0));
        vector.y().bits().write(rd::<u32>(p, 4));
        vector.z().bits().write(rd::<u32>(p, 8));
    }
}

#[hook]
impl EntitySeekPosCalculatorXyOffset {
    /// `CEntitySeekPosCalculatorXYOffset::ComputeEntitySeekPos(const CPed&, const CEntity&, CVector& out)` (0x6946A0,
    /// `ret 0xC`): target = (e.x + off.x, off.y + e.y, off.z + e.z) with the offset at +4 (f32 each), then
    /// `ComputeClearTarget(ped, target, out)` (EAX passed on).
    #[hook(addr = 0x6946A0, conv = thiscall, name = "CEntitySeekPosCalculatorXYOffset::ComputeEntitySeekPos", expect = "8B 54 24 08 8B 42 14",
           route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_entity_seek_pos(self, ped: Ped, e: GPtr<u8>, out: GPtr<u8>) -> u32 {
        let p = pos(e);
        let mut t = [0u32; 3];
        let tp = local(&mut t);
        wr::<f32>(tp, 0, f32_of(x(rd::<f32>(p, 0)).fadd_m(self.offset_xy().x().read())));
        wr::<f32>(tp, 4, f32_of(x(self.offset_xy().y().read()).fadd_m(rd::<f32>(p, 4))));
        wr::<f32>(tp, 8, f32_of(x(self.offset_xy().z().read()).fadd_m(rd::<f32>(p, 8))));
        compute_clear_target(ped.into(), tp, out)
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::GetTaskType` (0x63C450): 709.
    #[hook(addr = 0x63C450, conv = thiscall, name = "CTaskSimpleCarDrive::GetTaskType", expect = "B8 C5 02 00 00",
           route = "L2", hazards = "none", recs = "driving")]
    pub fn get_task_type(self) -> u32 {
        0x2C5
    }
}

#[hook]
impl TaskComplexCarDrive {
    /// `CTaskComplexCarDrive::Drive` (0x63CAD0, `ret 4`): returns +8 (the argument is ignored).
    #[hook(addr = 0x63CAD0, conv = thiscall, name = "CTaskComplexCarDrive::Drive", expect = "8B 41 08 C2 04 00",
           route = "L2", hazards = "none", recs = "driving")]
    pub fn drive(self, _ped: u32) -> u32 {
        self.sub_task().bits().read()
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::UpdateBopping` (0x63C900): with e = now - start (+0x20) and the period +0x28: +0x2C =
    /// `(float)(e % period) / period` (fild/fidiv, f32) and +0x30 = `(e / period) % 2` (C remainder, signed).
    #[hook(addr = 0x63C900, conv = thiscall, name = "CTaskSimpleCarDrive::UpdateBopping", expect = "83 EC 08 A1 84 CB B7 00",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn update_bopping(self) {
        let e = g::<i32>(TIME_MS).read().wrapping_sub(self.bopping_start_time().read());
        let period = self.bopping_end_time().read();
        let q = e / period;
        let r = e % period;
        self.bopping_progress().write(f32_of(xi(r).fdiv(xi(period))));
        self.bopping_completed_times().write(q % 2);
    }

    /// `CTaskSimpleCarDrive::ProcessBopping(CPed*, bool)` (0x642E70, `ret 8`; one load in the protection fragment
    /// 0x4012DB): nothing when the ped's vehicle (+0x58C) is driven (+0x460) by `FindPlayerPed(0)`, the ped type (+0x598)
    /// is 6, the ped has an active task of type 824, the vehicle's +0x590 is non-zero or +0x594 is 2, or ped byte +0x484
    /// is 2. Else `UpdateBopping` when +0x20 != -1, dist = |ped position - camera position| (f32), then
    /// `ProcessHeadBopping` and `ProcessArmBopping` (ped, flag, dist); finally +0x20 = -1 when it is not -1 and +0x5C has
    /// neither bit 0 nor bit 1. The original stores dist in its first argument slot.
    #[hook(addr = 0x642E70, conv = thiscall, name = "CTaskSimpleCarDrive::ProcessBopping", expect = "83 EC 0C 56 8B 74 24 14",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn process_bopping(self, ped: Ped, flag: u32) {
        let player = find_player_ped(0);
        let veh = ped.vehicle().get();
        if veh.driver().get() == player || (ped.ped_type().read() as u32) == 6 {
            return;
        }
        let tm = ped.intelligence().read().byte_add(4);
        if TaskManager::from(tm).find_active_task_by_type(0x338).is_some() {
            return;
        }
        let veh = ped.vehicle().get();
        if rd::<u32>(veh.ptr(), 0x590) != 0 || rd::<u32>(veh.ptr(), 0x594) == 2 || ped.created_by().read() == 2 {
            return;
        }
        if self.bopping_start_time().read() != -1 {
            self.update_bopping();
        }
        let cm = CAM_ENTITY.get();
        let cam = if cm.is_null() { CAM_VECTOR.ptr().cast::<u8>() } else { cm.byte_add(0x30) };
        let mut v = [0u32; 3];
        let vp = local(&mut v);
        vector_sub(vp, pos(ped.into()), cam);
        let dist = st0_f32(vector_magnitude(vp.cast::<u8>()).to_f64()).to_bits();
        self.process_head_bopping(ped, flag, dist);
        self.process_arm_bopping(ped, flag as u8, f32::from_bits(dist));
        if self.bopping_start_time().read() != -1 && self.flags_5c().read().bits() & 3 == 0 {
            self.bopping_start_time().write(-1);
        }
    }
}

#[hook]
impl TaskSimpleRunAnim {
    /// `CTaskSimpleRunAnim::CTaskSimpleRunAnim(AssocGroupId, AnimationId, float blendDelta, bool holdLastFrame)`
    /// (0x61A8B0, `ret 0x10`): `CTaskSimple` base; flag byte +0xC bit 2 = hold (bits 0..1 and 3..7 kept), +0x14 anim,
    /// +8 = 0, vtable 0x86D528, +0x10 group, +0x18 blend delta, word +0x1C = 400 (task type). Returns this.
    #[hook(addr = 0x61A8B0, conv = thiscall, name = "CTaskSimpleRunAnim::Constructor", expect = "56 8B F1 E8 D8 FA FF FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn constructor(self, group: u32, anim: u32, delta: u32, hold: u8) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.flags().write(TaskSimpleAnimFlags::from_bits_retain(((hold & 1) << 2) | (self.flags().read().bits() & 0xF8)));
        self.anim_id().write(anim as i32);
        self.anim().clear();
        self.vtable().write(0x86D528);
        self.anim_group().write(group as i32);
        self.blend_delta().write(f32::from_bits(delta));
        self.task_type().write(0x190);
        self.into()
    }

    /// `CTaskSimpleRunAnim::CTaskSimpleRunAnim(AssocGroupId, AnimationId, float blendDelta, eTaskType, const char*,
    /// bool holdLastFrame)` (0x61A900, `ret 0x18`): as the 4-argument constructor with the word task type (+0x1C) from
    /// the fourth argument; the name is unused.
    #[hook(addr = 0x61A900, conv = thiscall, name = "CTaskSimpleRunAnim::Constructor2", expect = "56 8B F1 E8 88 FA FF FF",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn constructor_2(self, group: u32, anim: u32, delta: u32, ty: u32, _name: u32, hold: u8) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.flags().write(TaskSimpleAnimFlags::from_bits_retain(((hold & 1) << 2) | (self.flags().read().bits() & 0xF8)));
        self.anim_group().write(group as i32);
        self.anim_id().write(anim as i32);
        self.anim().clear();
        self.vtable().write(0x86D528);
        self.blend_delta().write(f32::from_bits(delta));
        self.task_type().write(ty as u16);
        self.into()
    }
}

/// `CTaskSimpleRunTimedAnim::CTaskSimpleRunTimedAnim(AssocGroupId, AnimationId, float blendDelta, float blendOut,
/// int32 duration, eTaskType, const char*, bool holdLastFrame)` (0x61ABE0, `ret 0x20`; one load in the protection
/// fragment 0x40685A): `CTaskSimple` base; +0xC bit 2 = hold; +0x10..+0x20 = the first five arguments; +8, +0x24,
/// +0x28 = 0, bytes +0x2C/+0x2D = 0, vtable 0x86D570, word +0x30 = task type. Returns this.
#[hook(addr = 0x61ABE0, conv = thiscall, name = "CTaskSimpleRunTimedAnim::Constructor-2", expect = "56 8B F1 E8 A8 F7 FF FF",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
#[allow(clippy::too_many_arguments)]
pub fn run_timed_anim_ctor2(this: GPtr<u8>, group: u32, anim: u32, delta: u32, out: u32, dur: u32, ty: u32, _name: u32, hold: u8) -> GPtr<u8> {
    let task_simple_run_timed_anim = TaskSimpleRunTimedAnim::from(this);
    task_simple_ctor(this);
    task_simple_run_timed_anim.flags().write(TaskSimpleAnimFlags::from_bits_retain(((hold & 1) << 2) | (task_simple_run_timed_anim.flags().read().bits() & 0xF8)));
    task_simple_run_timed_anim.grp_id().write(group as i32);
    task_simple_run_timed_anim.id().write(anim as i32);
    task_simple_run_timed_anim.blend_delta().bits().write(delta);
    task_simple_run_timed_anim.unused1().bits().write(out);
    task_simple_run_timed_anim.anim().clear();
    task_simple_run_timed_anim.vtable().write(0x86D570);
    task_simple_run_timed_anim.duration_ms().write(dur);
    task_simple_run_timed_anim.timer().start_time().write(0);
    task_simple_run_timed_anim.timer().interval().write(0);
    task_simple_run_timed_anim.timer().started().write_raw(0);
    task_simple_run_timed_anim.timer().stopped().write_raw(0);
    task_simple_run_timed_anim.task_id().ptr().cast::<u16>().write(ty as u16);
    this
}

#[hook]
impl TaskSimpleRunAnim {
    /// `CTaskSimpleRunAnim::StartAnim(CPed*)` (0x61A950, `ret 4`): +8 = `BlendAnimation(ped clump (+0x18), group
    /// (+0x10), anim (+0x14), delta (+0x18))`, then its finish callback = `FinishRunAnimCB(this)` (no null test).
    #[hook(addr = 0x61A950, conv = thiscall, name = "CTaskSimpleRunAnim::StartAnim", expect = "56 8B F1 8B 46 18",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn start_anim(self, ped: Ped) {
        let a = blend_animation(ped.rw_object().read(), self.anim_group().read() as u32, self.anim_id().read() as u32, self.blend_delta().read());
        wr(self.into(), 8, a);
        assoc_set_finish_callback(a, FINISH_RUN_ANIM_CB, self.ptr().addr() as u32);
    }
}

/// `CTaskSimpleRunTimedAnim::StartAnim(CPed*)` (0x61AC50, `ret 4`): as `CTaskSimpleRunAnim::StartAnim` but with
/// `SetDeleteCallback` (0x4CEBC0).
#[hook(addr = 0x61AC50, conv = thiscall, name = "CTaskSimpleRunTimedAnim::StartAnim", expect = "56 8B F1 8B 46 18",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn run_timed_anim_start_anim(this: GPtr<u8>, ped: Ped) {
    let task_simple_run_timed_anim = TaskSimpleRunTimedAnim::from(this);
    let a = blend_animation(ped.rw_object().read(), task_simple_run_timed_anim.grp_id().read() as u32, task_simple_run_timed_anim.id().read() as u32, f32::from_bits(task_simple_run_timed_anim.blend_delta().bits().read()));
    wr(this, 8, a);
    assoc_set_delete_callback(a, FINISH_RUN_ANIM_CB, this.addr() as u32);
}

/// The event destructors of shape `vtbl = V; if (ref) CleanUpOldReference(&ref); vtbl = CEvent` (the SEH frame has
/// no other effect).
pub(crate) fn event_dtor_with_ref(this: GPtr<u8>, vt: u32, off: isize) {
    let event = Event::from(this);
    event.vtable().write(vt);
    let e = rd::<GPtr<u8>>(this, off);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), this.byte_add(off));
    }
    event.vtable().write(0x85AB38);
}

/// `CEventPlayerCommandToGroup::~CEventPlayerCommandToGroup` (0x4B2470): vtable 0x85B800, releases the reference
/// at +0x18, then the `CEvent` vtable.
#[hook(addr = 0x4B2470, conv = thiscall, name = "FUN_004b2470", expect = "6A FF 68 98 A2 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_player_command_to_group_dtor(this: GPtr<u8>) {
    event_dtor_with_ref(this, 0x85B800, 0x18);
}

/// `CEventPedCollisionWithPed::~CEventPedCollisionWithPed` (0x4ACA70): vtable 0x85AC68, releases the reference at
/// +0x14, then the `CEvent` vtable.
#[hook(addr = 0x4ACA70, conv = thiscall, name = "FUN_004aca70", expect = "6A FF 68 E8 99 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_ped_collision_with_ped_dtor(this: GPtr<u8>) {
    event_dtor_with_ref(this, 0x85AC68, 0x14);
}

/// `CEventBuildingCollision::~CEventBuildingCollision` (0x4ACFF0): vtable 0x85ACE8, releases the reference at
/// +0x14, then the `CEvent` vtable.
#[hook(addr = 0x4ACFF0, conv = thiscall, name = "FUN_004acff0", expect = "6A FF 68 68 9A 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_building_collision_dtor(this: GPtr<u8>) {
    event_dtor_with_ref(this, 0x85ACE8, 0x14);
}

/// `CEventPotentialWalkIntoVehicle::~CEventPotentialWalkIntoVehicle` (0x4AE3C0): vtable 0x85AED0, releases the
/// reference at +0x14, then the `CEvent` vtable.
#[hook(addr = 0x4AE3C0, conv = thiscall, name = "FUN_004ae3c0", expect = "6A FF 68 E8 9B 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_potential_walk_into_vehicle_dtor(this: GPtr<u8>) {
    event_dtor_with_ref(this, 0x85AED0, 0x14);
}

/// `CEventPotentialWalkIntoPed::~CEventPotentialWalkIntoPed` (0x4AE7A0): vtable 0x85AF60, releases the reference at
/// +0x20, then the `CEvent` vtable.
#[hook(addr = 0x4AE7A0, conv = thiscall, name = "FUN_004ae7a0", expect = "6A FF 68 68 9C 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn event_potential_walk_into_ped_dtor(this: GPtr<u8>) {
    event_dtor_with_ref(this, 0x85AF60, 0x20);
}

/// `CPointRoute::operator=(const CPointRoute&)` (0x63A040, `ret 4`): count (+0) copied, then while i < this->count
/// (re-read each step) point i (+4, 0xC each) copied as three dwords. EAX: the count when it is <= 0, else the
/// address after the last copied point (what the original leaves).
#[hook(addr = 0x63A040, conv = thiscall, name = "FUN_0063a040", expect = "56 8B 74 24 08",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn point_route_assign(this: GPtr<u8>, src: GPtr<u8>) -> u32 {
    let n = rd::<i32>(src, 0);
    wr::<i32>(this, 0, n);
    if n <= 0 {
        return n as u32;
    }
    let mut i = 0isize;
    loop {
        let off = 4 + 0xC * i;
        wr::<u32>(this, off, rd::<u32>(src, off));
        wr::<u32>(this, off + 4, rd::<u32>(src, off + 4));
        wr::<u32>(this, off + 8, rd::<u32>(src, off + 8));
        i += 1;
        if i as i32 >= rd::<i32>(this, 0) {
            return this.byte_add(4 + 0xC * i).addr() as u32;
        }
    }
}

/// `CPedGeometryAnalyser::ComputeEntityBoundingBoxPlanes(float z, CEntity&, CVector* normals, float* distances)`
/// (0x5F3660, cdecl): the box corners at `z` into a local array, then `ComputeEntityBoundingBoxPlanesUncached(z,
/// corners, normals, distances)`.
#[hook(addr = 0x5F3660, conv = cdecl, name = "CPedGeometryAnalyser::ComputeEntityBoundingBoxPlanes", expect = "8B 4C 24 08 83 EC 30",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn compute_entity_bounding_box_planes(z: u32, e: GPtr<u8>, normals: GPtr<u8>, d: GPtr<u8>) {
    let mut c = [0u32; 12];
    let cp = local(&mut c);
    bbox_corners_uncached(f32::from_bits(z), e, cp);
    bbox_planes_uncached(z, cp, normals, d);
}

#[hook]
impl TaskComplexCarDrive {
    /// `CTaskComplexCarDrive::~CTaskComplexCarDrive` (0x63CA40): vtable 0x86E934; with a vehicle (+0xC): when byte
    /// +0x20 is set, restores the vehicle's bytes +0x3B9/+0x3BA/+0x3D0 from +0x1D/+0x1E/+0x1F, then releases the
    /// reference; then `CTaskComplex::~CTaskComplex`.
    #[hook(addr = 0x63CA40, conv = thiscall, name = "CTaskComplexCarDrive::Destructor", expect = "6A FF 68 B8 18 84 00",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn destructor(self) {
        self.vtable().write(0x86E934);
        if !self.veh().get().is_null() {
            if self.is_car_set_up().read_raw() != 0 {
                self.veh().get().auto_pilot().car_driving_style().write(self.original_driving_style().read());
                self.veh().get().auto_pilot().car_mission().write(self.original_mission().read() as u8);
                self.veh().get().auto_pilot().cruise_speed().write(self.original_speed().read());
            }
            let v = self.veh().get();
            if !v.is_null() {
                entity_clean_up_old_reference(v.into(), self.ptr().byte_add(0xC));
            }
        }
        task_complex_dtor(self.into());
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::~CTaskSimpleCarDrive` (0x63C460): vtable 0x86E904; releases the vehicle reference (+8);
    /// destroys and frees (`_free`) the line-up utility (+0x10) and clears it; when +0x5C has bit 0x20, the anim (+0xC,
    /// no null test) gets finish callback 0x4D1390 with null data and the vehicle (when set) `ClearGettingOutFlags(1)`;
    /// then `CTaskSimple::~CTaskSimple`.
    #[hook(addr = 0x63C460, conv = thiscall, name = "CTaskSimpleCarDrive::Destructor", expect = "6A FF 68 38 18 84 00",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn destructor(self) {
        self.vtable().write(0x86E904);
        let v = self.vehicle().get();
        if !v.is_null() {
            entity_clean_up_old_reference(v.into(), self.ptr().byte_add(8));
        }
        let u = self.task_utility_line_up_ped_with_car().get();
        if !u.is_null() {
            line_up_dtor(u.into());
            crt_free(u.into());
            self.task_utility_line_up_ped_with_car().clear();
        }
        if self.flags_5c().read().bits() & 0x20 != 0 {
            assoc_set_finish_callback(self.anim_close_door_rolling().read().into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
            let v = self.vehicle().get();
            if !v.is_null() {
                vehicle_clear_getting_out_flags(v.into(), 1);
            }
        }
        task_simple_dtor(self.into());
    }
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::CTaskSimplePlayerOnFoot` (0x685750): `CTaskSimple` base, vtable 0x8708EC, +8 =
    /// `CAnimManager::GetAnimationBlockIndex("ped" name at 0x86D1EC)`, +0x14 = 0, +0xC = `CTimer::m_FrameCounter`
    /// (0xB7CB4C), +0x10 = 0, +0x18 = 0. Returns this.
    #[hook(addr = 0x685750, conv = thiscall, name = "CTaskSimplePlayerOnFoot::Constructor", expect = "6A FF 68 18 6B 84 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn constructor(self) -> GPtr<u8> {
        task_simple_ctor(self.into());
        self.vtable().write(0x8708EC);
        let b = anim_block_index_by_name(sa_core::options::player_idles_block_name()) as u32;
        self.player_idles_anim_block_id().write(b);
        self.dword_14().write(0);
        self.timer().write(0);
        self.looking_at_entity().clear();
        self.frame_counter().write(FRAME_COUNTER.get());
        self.into()
    }
}

#[hook]
impl TaskSimpleCarDrive {
    /// `CTaskSimpleCarDrive::CTaskSimpleCarDrive(CVehicle*, CTaskUtilityLineUpPedWithCar*, bool updateCurrentVehicle)`
    /// (0x63C340, `ret 0xC`): `CTaskSimple` base; +8 vehicle, vtable 0x86E904; +0xC..+0x18, +0x4C..+0x54 = 0, bytes
    /// +0x1C/+0x1D/+0x58/+0x59 = 0; flag byte +0x5C bits 2/3 = (update & 1) | 2 (bits 0..1, 4, 5 kept... mask 0xCB);
    /// registers the vehicle reference; with a line-up template: +0x10 = a new (CRT heap, 0x1C) `CTaskUtilityLineUpPed
    /// WithCar((0,0,0), 0, template+0x14, template+0x18)` (null when the allocation fails); then +0x5C bits 0..1
    /// cleared, +0x44/+0x3C/+0x40 = 0, +0x20 = -1. Returns this.
    #[hook(addr = 0x63C340, conv = thiscall, name = "CTaskSimpleCarDrive::Constructor", expect = "6A FF 68 23 18 84 00",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn constructor(self, veh: GPtr<u8>, util: GPtr<u8>, update: u8) -> GPtr<u8> {
        task_simple_ctor(self.into());
        wr(self.into(), 8, veh);
        self.vtable().write(0x86E904);
        for off in [0xC, 0x10, 0x14, 0x18] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.field_1_c().write(0);
        self.field_1_d().write(0);
        self.time_passed_since_car_up_side_down().write(0);
        self.cop_car_stolen_timer().start_time().write(0);
        self.cop_car_stolen_timer().interval().write(0);
        self.cop_car_stolen_timer().started().write_raw(0);
        self.cop_car_stolen_timer().stopped().write_raw(0);
        self.flags_5c().write(TaskSimpleCarDriveFlags::from_bits_retain((((update & 1) | 2) << 2) | (self.flags_5c().read().bits() & 0xCB)));
        let v = self.vehicle().get();
        if !v.is_null() {
            entity_register_reference(v.into(), self.ptr().byte_add(8));
        }
        if !util.is_null() {
            let p = operator_new(0x1C);
            let r = if p.is_null() {
                GPtr::NULL
            } else {
                let mut z = [0u32; 3];
                line_up_ctor(p, local(&mut z), 0, rd::<u32>(util, 0x14), rd::<u32>(util, 0x18))
            };
            wr(self.into(), 0x10, r);
        }
        self.flags_5c().write(TaskSimpleCarDriveFlags::from_bits_retain(self.flags_5c().read().bits() & 0xFC));
        self.head_bopping_factor().write(f32::from_bits(0));
        self.head_bopping_orientation().write(f32::from_bits(0));
        self.random_head_bopping_multiplier().write(f32::from_bits(0));
        self.bopping_start_time().write(-1);
        self.into()
    }
}

#[hook]
impl TaskSimpleAnim {
    /// `CTaskSimpleAnim::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x61A790, `ret 0xC`, AL): delta = -4.0;
    /// priority 2 (immediate) clears hold bit 2 of +0xC and uses -1000.0. Unless immediate, a task with bit 1 of +0xC
    /// returns false for an event that is not of type 32. For a type-32 event whose task (+0x10) has type 401, the anim
    /// (+8, when set) only gets flag 4 (word +0x2E). Otherwise the anim (when set) gets flag 4 and, unless +0xC bit 2,
    /// either its blend delta (+0x1C) = delta (anim flag 0x10) or `BlendAnimation(ped clump, ped anim group (+0x4D4), 3,
    /// -delta)`. Then priorities 1 and 2 and held tasks (bit 2) succeed: the anim's finish callback becomes 0x4D1390
    /// (null data), +0xC bit 0 set, +8 = 0, true; others return false. Upper EAX bits are not reproduced.
    #[hook(addr = 0x61A790, conv = thiscall, name = "CTaskSimpleAnim::MakeAbortable", expect = "51 53 55 8B 6C 24 14",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn make_abortable(self, ped: GPtr<u8>, prio: i32, ev: GPtr<u8>) -> u8 {
        let mut delta: u32 = 0xC080_0000;
        let flags = self.flags().read().bits();
        if prio == 2 {
            delta = 0xC47A_0000;
            self.flags().write(TaskSimpleAnimFlags::from_bits_retain(flags & 0xFB));
        } else if flags & 2 != 0 {
            if ev.is_null() {
                return self.finish_abortable(Ped::from(ped), prio, delta, false);
            }
            if v_get_event_type(ev) != 0x20 {
                return 0;
            }
        }
        let special = !ev.is_null() && v_get_event_type(ev) == 0x20 && {
            let t = rd::<GPtr<u8>>(ev, 0x10);
            !t.is_null() && v_get_task_type(t) == 0x191
        };
        self.finish_abortable(Ped::from(ped), prio, delta, special)
    }

    /// The tail of [`TaskSimpleAnim::make_abortable_port`] from 0x61A7FE / 0x61A80B.
    fn finish_abortable(self, ped: Ped, prio: i32, delta: u32, special: bool) -> u8 {
        let a = self.anim().get();
        if !a.is_null() {
            a.flags().write(AnimFlags::from_bits_retain(a.flags().read().bits() | 4));
            if !special && self.flags().read().bits() & 4 == 0 {
                let a = self.anim().get();
                if (rd::<u8>(a.ptr(), 0x2E) >> 4) & 1 != 0 {
                    a.blend_delta().write(f32::from_bits(delta));
                } else {
                    let neg = f32_of(x(f32::from_bits(delta)).fchs());
                    blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(neg.to_bits()));
                }
            }
        }
        if prio != 1 && prio != 2 && self.flags().read().bits() & 4 == 0 {
            return 0;
        }
        let a = self.anim().get();
        if !a.is_null() {
            assoc_set_finish_callback(a.into(), 0x4D1390, GPtr::<u8>::addr(GPtr::NULL) as u32);
            self.flags().write(TaskSimpleAnimFlags::from_bits_retain(self.flags().read().bits() | 1));
            self.anim().clear();
        }
        1
    }
}

/// `CTaskSimpleRunTimedAnim::ProcessPed(CPed*)` (0x61BBE0, `ret 4`, AL): finished (+0xC bit 0) returns true (upper
/// EAX untouched). With the timer started (+0x2C): a pending reset (+0x2D) sets start (+0x24) = now; when `now >=
/// start + interval (+0x28)` (unsigned) the task's `MakeAbortable(ped, 0, null)` (vtable +0x18). Without an anim (+8)
/// and no association of anim +0x14 on the ped's clump: start = now, interval = duration (+0x20), started, then
/// `StartAnim(ped)`. Returns +0xC bit 0.
#[hook(addr = 0x61BBE0, conv = thiscall, name = "CTaskSimpleRunTimedAnim::ProcessPed", expect = "56 8B F1 F6 46 0C 01",
       route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
pub fn run_timed_anim_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_run_timed_anim = TaskSimpleRunTimedAnim::from(this);
    if task_simple_run_timed_anim.flags().read().contains(TaskSimpleAnimFlags::IS_FINISHED) {
        return 1;
    }
    if task_simple_run_timed_anim.timer().started().read_raw() != 0 {
        if task_simple_run_timed_anim.timer().stopped().read_raw() != 0 {
            task_simple_run_timed_anim.timer().start_time().write(g::<u32>(TIME_MS).read());
            task_simple_run_timed_anim.timer().stopped().write_raw(0);
        }
        let end = (task_simple_run_timed_anim.timer().interval().read() as u32).wrapping_add(task_simple_run_timed_anim.timer().start_time().read());
        if g::<u32>(TIME_MS).read() >= end {
            v_make_abortable(this, ped, 0, 0);
        }
    }
    if task_simple_run_timed_anim.anim().bits().read() == 0 && clump_get_association(ped.rw_object().read(), task_simple_run_timed_anim.id().read() as u32).is_null() {
        let dur = task_simple_run_timed_anim.duration_ms().read();
        task_simple_run_timed_anim.timer().start_time().write(g::<u32>(TIME_MS).read());
        task_simple_run_timed_anim.timer().interval().write(dur as i32);
        task_simple_run_timed_anim.timer().started().write_raw(1);
        start_timed_anim(this, ped);
    }
    task_simple_run_timed_anim.flags().read().bits() & 1
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_DRIVE_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_ANIM_MAKE_ABORTABLE,
    HOOK_RUN_TIMED_ANIM_PROCESS_PED,
    HOOK_EVENT_PLAYER_COMMAND_TO_GROUP_DTOR,
    HOOK_EVENT_PED_COLLISION_WITH_PED_DTOR,
    HOOK_EVENT_BUILDING_COLLISION_DTOR,
    HOOK_EVENT_POTENTIAL_WALK_INTO_VEHICLE_DTOR,
    HOOK_EVENT_POTENTIAL_WALK_INTO_PED_DTOR,
    HOOK_POINT_ROUTE_ASSIGN,
    HOOK_COMPUTE_ENTITY_BOUNDING_BOX_PLANES,
    HOOK_TASK_COMPLEX_CAR_DRIVE_DESTRUCTOR,
    HOOK_TASK_SIMPLE_CAR_DRIVE_DESTRUCTOR,
    HOOK_COMPUTE_ENTITY_HIT_SIDE_2,
    HOOK_TASK_COMPLEX_WANDER_DTOR,
    HOOK_WALK_ROUND_BUILDING_ATTEMPT_CREATE_SUB_TASK,
    HOOK_EVENT_HANDLER_GET_CURRENT_EVENT_TYPE,
    HOOK_EVENT_HANDLER_HISTORY_IS_RESPONDING_TO_EVENT,
    HOOK_TASK_TIMER_IS_OUT_OF_TIME,
    HOOK_ENTITY_SEEK_POS_CALCULATOR_STANDARD_COMPUTE_ENTITY_SEEK_POS,
    HOOK_ENTITY_SEEK_POS_CALCULATOR_XY_OFFSET_COMPUTE_ENTITY_SEEK_POS,
    HOOK_TASK_SIMPLE_CAR_DRIVE_GET_TASK_TYPE,
    HOOK_TASK_COMPLEX_CAR_DRIVE_DRIVE,
    HOOK_TASK_SIMPLE_CAR_DRIVE_UPDATE_BOPPING,
    HOOK_TASK_SIMPLE_CAR_DRIVE_PROCESS_BOPPING,
    HOOK_TASK_SIMPLE_RUN_ANIM_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_RUN_ANIM_CONSTRUCTOR_2,
    HOOK_RUN_TIMED_ANIM_CTOR2,
    HOOK_TASK_SIMPLE_RUN_ANIM_START_ANIM,
    HOOK_RUN_TIMED_ANIM_START_ANIM,
];
