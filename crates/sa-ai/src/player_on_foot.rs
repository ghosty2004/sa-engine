//! `CTaskSimplePlayerOnFoot`: `ProcessPed`, `MakeAbortable`, `PlayerControlZelda` and `PlayIdleAnimations`
//! (batch `mvpj-ai-3`). Ported from the 1.0 US bytes (gta-reversed `TaskSimplePlayerOnFoot.cpp` as a reading
//! aid; the bytes win). Unverified (docs/verify/HOWTO.md).
//!
//! Ped fields used: +0x18 clump, +0x46C/+0x478 flags, +0x47C intelligence, +0x480 player data, +0x4D4 anim
//! group, +0x528 flags, +0x534 move state, +0x55C rotation target, +0x568 contact entity, +0x598 player
//! number, +0x5A0 weapon slots (0x1C each, +0 type), +0x718 current slot (i8), +0x71C weapon lock target,
//! +0xBA contact surface, +0xFC attached-to entity. Player data: +0xC/+0x10 cleared each Zelda frame,
//! +0x14 move blend ratio, +0x34 flags, +0x84 "can't sprint" byte.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_anim::manager::{anim_blocks, assoc_group};
use sa_core::view::View;
use crate::bindings::intel_clear_task_duck_secondary;
use sa_input::views::Pad;
use sa_anim::views::PedIkFlags;
use sa_world::views::PedFlags;

/// `CTimer::m_FrameCounter` (0xB7CB4C)
const TIMER_FRAME_COUNTER: usize = 0xB7CB4C;
/// `CTimer::ms_fTimeStep` (0xB7CB5C)
const TIMER_TIME_STEP: usize = 0xB7CB5C;
/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84)
const TIMER_TIME_MS: usize = 0xB7CB84;
/// `TheCamera` (0xB6F028)
const THE_CAMERA: usize = 0xB6F028;
/// `TheCamera.m_bWideScreenOn` (0xB6F065)
const CAMERA_WIDESCREEN: usize = 0xB6F065;
/// `TheCamera.m_nActiveCam` (0xB6F081)
const CAMERA_ACTIVE_CAM: usize = 0xB6F081;
/// `TheCamera` +0x150: the camera orientation the stick direction is relative to (0xB6F178)
const CAMERA_ORIENTATION: usize = 0xB6F178;
/// `TheCamera.m_aCams[0].m_nMode` (0xB6F1A8; cams are 0x238 bytes)
const CAMERA_CAM0_MODE: usize = 0xB6F1A8;
/// `CWorld::Players[0].m_pPed` (0xB7CD98)
const PLAYER1_PED: usize = 0xB7CD98;
/// `CWorld::Players[1].m_pPed` (0xB7CF28)
const PLAYER2_PED: usize = 0xB7CF28;
/// `CAnimManager::ms_aAnimations` (0xB4EA40, 0x18 bytes each)
const ANIMATIONS: usize = 0xB4EA40;
/// `g_surfaceInfos` (0xB79538)
const SURFACE_INFOS: usize = 0xB79538;
/// `gLastTouchTimeDelta` (0xC19664)
const LAST_TOUCH_TIME_DELTA: usize = 0xC19664;
/// `gLastRandomNumberForIdleAnimationID` (0x8D2FEC)
const LAST_IDLE_ANIM: usize = 0x8D2FEC;
/// 1/60 (0x859044): the stick magnitude scale
const K_STICK_SCALE: usize = 0x859044;
/// 0.07 (0x858CA8): the move blend ratio step per time step
const K_BLEND_STEP: usize = 0x858CA8;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::assoc_group_get_animation_4ce090 as assoc_group_get_animation;
use sa_core::bindings::clump_get_association;
use crate::bindings::pad_jump_just_down;
use sa_world::bindings::ped_set_move_state;
use sa_world::bindings::player_control_button_sprint;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::general_random_int_in_range;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_core::bindings::intel_get_task_use_gun;
use sa_stream::bindings::set_model_is_deletable as streaming_set_model_is_deletable;
use sa_stream::bindings::streaming_request_model;
use sa_core::bindings::tm_get_active_task;
use sa_world::bindings::anim_get_next_association;
use sa_world::bindings::camera_clear_player_weapon_mode;
use sa_world::bindings::camera_using_1st_person_weapon_mode;
use sa_world::bindings::complex_jump_ctor;
use sa_world::bindings::get_pad_from_player as player_get_pad;
use sa_world::bindings::get_stat_value as stats_get_stat_value;
use sa_world::bindings::intel_get_task_fighting;
use sa_world::bindings::intel_get_task_hold;
use sa_world::bindings::pad_get_sprint;
use sa_world::bindings::pad_get_target;
use sa_world::bindings::ped_say;
use sa_world::bindings::player_clear_weapon_target;
use sa_world::bindings::player_set_real_move_anim;
use sa_world::bindings::surface_cant_sprint_on;
use sa_core::bindings::clump_get_first_association;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_world::bindings::clear_cross_hair as weapon_effects_clear_cross_hair;
use sa_world::bindings::game_logic_allowed_direction as game_logic_is_player_allowed_to_go_in_this_direction;
use sa_world::bindings::pad_get_ped_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down;
use sa_world::bindings::pad_get_touched_time_delta;
use crate::bindings::intel_set_task_duck_secondary;
orig! {
    /// `CEvent::GetEventType` (vtable +4)
    fn v_event_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetEventPriority` (vtable +8)
    fn v_event_priority(e: GPtr<u8>) -> i32 = thiscall vslot 0x8 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_task_make_abortable(t: GPtr<u8>, p: GPtr<u8>, prio: u32, e: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CPad::DuckJustDown(CPed*)` (0x540720; the argument is not pushed here)
    fn pad_duck_just_down(pad: GPtr<u8>) -> u8 = thiscall 0x540720 => unported;
    /// `CPad::SetTouched()` (0x53F200)
    fn pad_set_touched(pad: GPtr<u8>) = thiscall 0x53F200 => unported;
    /// `CTaskSimpleDuck::CanPedDuck(CPed*)` (0x692610)
    fn duck_can_ped_duck(p: GPtr<u8>) -> u8 = cdecl 0x692610 => unported;
}

fn intel(ped: Ped) -> GPtr<u8> {
    ped.intelligence().read()
}

fn task_manager(ped: Ped) -> GPtr<u8> {
    intel(ped).byte_add(4)
}

/// The current weapon's `CWeaponInfo` (skill 1).
fn current_weapon_info(ped: Ped) -> GPtr<u8> {
    let slot = i32::from(ped.active_weapon_slot().read());
    weapon_info_get(rd::<u32>(ped.ptr(), 0x5A0 + slot as isize * 0x1C) as i32, 1)
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::ProcessPed(CPed*)` (0x688810, thiscall, `ret 4`). No pad
    /// (`GetPadFromPlayer`) → +0xC = `CTimer::m_FrameCounter`, AL = 0 (EAX = 0). Else: "fighting allowed" =
    /// move state (+0x534) ≥ 4, or a chainsaw (type 9) in the current slot with a fight task whose +0x25 is 4
    /// (the original keeps it in its own `ped` argument slot); `SetMoveState(PEDMOVE_STILL)`; then ducking
    /// (+0x46C bit 26) → `PlayerControlDucked`, else a fight task and not that flag → `PlayerControlFighter`,
    /// else a use-gun task whose weapon info (+0x30) has flag bit 1 clear → `PlayerControlZeldaWeapon`, else
    /// `PlayerControlZelda(ped, false)`; `ProcessPlayerWeapon`; +0xC = the frame counter; AL = 0 (EAX's upper
    /// bytes are the frame counter's, reproduced).
    #[hook(addr = 0x688810, conv = thiscall, name = "CTaskSimplePlayerOnFoot::ProcessPed", expect = "56 8B 74 24 08 57 8B F9",
           route = "L2", hazards = "ax-al-return,stack-residue", recs = "grove-walk",
           note = "writes a flag byte into its own ped argument slot (popped by ret 4)")]
    pub fn process_ped(self, ped: Ped) -> u32 {
        if player_get_pad(ped.into()).is_null() {
            let fc = g::<u32>(TIMER_FRAME_COUNTER).read();
            self.frame_counter().write(fc);
            return 0;
        }
        let mut fight_ok = ped.move_state().read() >= 4;
        let slot = i32::from(ped.active_weapon_slot().read());
        if rd::<u32>(ped.ptr(), 0x5A0 + slot as isize * 0x1C) == 9
            && !intel_get_task_fighting(intel(ped)).is_null()
            && rd::<u8>(intel_get_task_fighting(intel(ped)), 0x25) == 4
        {
            fight_ok = true;
        }
        ped_set_move_state(ped.into(), 1);
        if ped.ped_flags().read().bits() & 0x0400_0000 != 0 {
            self.player_control_ducked(ped);
        } else if !intel_get_task_fighting(intel(ped)).is_null() && !fight_ok {
            self.player_control_fighter(ped);
        } else if !intel_get_task_use_gun(intel(ped)).is_null()
            && !rd::<GPtr<u8>>(intel_get_task_use_gun(intel(ped)), 0x30).is_null()
            && (rd::<u32>(rd::<GPtr<u8>>(intel_get_task_use_gun(intel(ped)), 0x30), 0x18) >> 1) & 1 == 0
        {
            self.player_control_zelda_weapon(ped);
        } else {
            self.player_control_zelda_port(ped, 0);
        }
        self.process_player_weapon(ped);
        let fc = g::<u32>(TIMER_FRAME_COUNTER).read();
        self.frame_counter().write(fc);
        fc & 0xFFFF_FF00
    }

    /// `CTaskSimplePlayerOnFoot::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x6857E0, thiscall, `ret
    /// 0xC`). Priority 2: player data +0x14 = 0, `BlendAnimation(clump, anim group, ANIM_ID_IDLE (3), 1000.0)`,
    /// result 1. Priority 1: with a secondary task (slot 0): an event of priority below 0x3D → AL = 0 at once; a
    /// damage event (type 9) → when the secondary task is of type 0x3FA or the event's +0x25 bit 1 is set, the
    /// secondary task's `MakeAbortable(ped, 1, event)` (result ignored), result 1; any other event or none →
    /// the secondary task's `MakeAbortable(ped, 1, event)` decides (not 1 → returned at once). Without a
    /// secondary task: 1. Other priorities → AL = 0 at once. Result 1 then: with a weapon lock target (+0x71C),
    /// player data +0x34 bit 3 or `TheCamera.Using1stPersonWeaponMode()`, and an event of type 9 or 0x42: type
    /// 0x42, or a damage event with +0x40 and +0xC set, or one with no attached-to entity (+0xFC) and +0x25 bit 1
    /// set, or weapon type (+0x1C) above 0x2F and not 0x34 → `ClearPlayerWeaponMode`,
    /// `CWeaponEffects::ClearCrossHair(player number)`, the lock target's `CleanUpOldReference` and cleared.
    /// EAX's upper bytes are left from earlier calls in the original (not reproduced).
    #[hook(addr = 0x6857e0, conv = thiscall, name = "CTaskSimplePlayerOnFoot::MakeAbortable", expect = "8B 44 24 08 53 56 32 DB",
           route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
    pub fn make_abortable(self, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 {
        let r: u8;
        if prio == 2 {
            wr::<u32>(ped.player_data().read(), 0x14, 0);
            anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), 3, f32::from_bits(1000f32.to_bits()));
            r = 1;
        } else if prio == 1 {
            let tm = task_manager(ped);
            if TaskManager::from(tm).get_task_secondary(0).is_none() {
                r = 1;
            } else if !ev.is_null() && v_event_priority(ev) < 0x3D {
                return 0;
            } else if !ev.is_null() && v_event_type(ev) == 9 {
                if v_task_type(GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0))) == 0x3FA || rd::<u8>(ev, 0x25) & 2 != 0 {
                    v_task_make_abortable(GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0)), ped.into(), 1, ev);
                }
                r = 1;
            } else {
                let s = GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0));
                if s.is_null() {
                    r = 1;
                } else {
                    let b = v_task_make_abortable(s, ped.into(), 1, ev);
                    if b != 1 {
                        return b;
                    }
                    r = 1;
                }
            }
        } else {
            return 0;
        }
        let target = ped.ptr().byte_add(0x71C);
        if ped.targeted_object().bits().read() == 0
            && rd::<u8>(ped.player_data().read(), 0x34) & 8 == 0
            && camera_using_1st_person_weapon_mode(g::<u8>(THE_CAMERA)) == 0
        {
            return r;
        }
        if ev.is_null() {
            return r;
        }
        if v_event_type(ev) != 9 && v_event_type(ev) != 0x42 {
            return r;
        }
        if v_event_type(ev) == 9 && !(rd::<u8>(ev, 0x40) != 0 && rd::<u8>(ev, 0xC) != 0) {
            if ped.attached_to().is_some() {
                return r;
            }
            if rd::<u8>(ev, 0x25) & 2 == 0 {
                let w = rd::<i32>(ev, 0x1C);
                if w <= 0x2F || w == 0x34 {
                    return r;
                }
            }
        }
        camera_clear_player_weapon_mode(g::<u8>(THE_CAMERA));
        weapon_effects_clear_cross_hair(ped.ped_type().read() as u32);
        let t = rd::<GPtr<u8>>(target, 0);
        if !t.is_null() {
            entity_clean_up_old_reference(t.into(), target.cast::<u8>());
        }
        wr::<u32>(target, 0, 0);
        r
    }

    /// `CTaskSimplePlayerOnFoot::PlayerControlZelda(CPlayerPed*, bool noJumpDuck)` (stub 0x6883D0, thiscall, `ret
    /// 8`). x87. Player data +0xC/+0x10 = 0; lr, ud = the pad's ped walk axes (int16); r = f32(sqrt(ud*ud +
    /// lr*lr) * (1/60)), 0 when attached (+0xFC). Pad +0x2A set and r above 1 → r = 1 (skipping the next test);
    /// else r not above 0 → blend ratio (+0x14) = 0. Otherwise a = `LimitRadianAngle(f32(
    /// GetRadianAngleBetweenPoints(0, 0, -lr, ud) - camera orientation))`, stored f32 at +0x55C; with FSIN/FCOS
    /// of the register value, `IsPlayerAllowedToGoInThisDirection(ped, (-f32 sin, f32 cos, 0), 0)` false →
    /// ratio 0; true → the ratio moves toward r by at most `ms_fTimeStep * 0.07` (register compares; equal to r
    /// when within). Sprint: unless the weapon has flag bit 9, a contact entity (+0x568) with flags +0x40 bit 2
    /// set and bit 3 clear, or a hold task with +0x38: player data +0x84, `CantSprintOn(surface +0xBA)` or
    /// anims 1 and 2 of the ped's anim group sharing +0x10 → `GetSprint` sets move state 6; else
    /// `ControlButtonSprint(0)` not below 1.0 sets 7. `SetRealMoveAnim`; two `RpAnimBlendClumpGetAssociation`
    /// (0xB, 0xC; unused). Duck just pressed and `CanPedDuck` and not `noJumpDuck` → `SetTaskDuckSecondary(0)`.
    /// Unless `noJumpDuck`, ped flag +0x46C bit 9, the weapon flag bit 9, no jump press, `GetTarget`, attached or
    /// the active camera mode 7/8/0x33/0x22/0x2D/0x2E: `ClearWeaponTarget`, and with an active task not of type
    /// 0xD3 a new `CTaskComplexJump(0)` set as primary task 3. `PlayIdleAnimations`; ped +0x528 |= 8.
    ///
    /// Stack: the original keeps r in its own `ped` argument slot and the new task in its `noJumpDuck` slot (popped
    /// by `ret 8`); not reproduced.
    #[hook(addr = 0x6883d0, conv = thiscall, name = "CTaskSimplePlayerOnFoot::PlayerControlZelda", expect = "6A FF E9 2E F8 D7 FF",
           route = "L2", hazards = "x87-transcendental,stack-residue", recs = "grove-walk",
           note = "FSIN/FCOS of the move direction; argument slots overwritten (see doc)")]
    pub fn player_control_zelda(self, ped: Ped, no_jump_duck: u8) {
        let cam = g::<f32>(CAMERA_ORIENTATION).read();
        let pd = ped.player_data().read();
        wr::<u32>(pd, 0xC, 0);
        wr::<u32>(pd, 0x10, 0);
        let pad = player_get_pad(ped.into());
        let lr = f32::from((pad_get_ped_walk_left_right(pad) as u32) as i16);
        let ud = f32::from((pad_get_ped_walk_up_down(pad) as u32) as i16);
        let mut r = x(ud).fmul_m(ud).fadd(x(lr).fmul_m(lr)).fsqrt().fmul_m(g::<f32>(K_STICK_SCALE).read()).to_f32();
        if ped.attached_to().is_some() {
            r = 0.0;
        }
        let capped = rd::<u16>(pad, 0x2A) != 0 && !x(r).fcom(X87::one()).test_any(0x41);
        if capped {
            r = 1.0;
        }
        let mut moving = capped || !x(r).fcom(X87::zero()).test_any(0x41);
        if moving {
            let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(lr).fchs().to_f32(), ud).to_f64());
            let a1 = a0.fsub_m(cam).to_f32();
            let a = X87::from_f64_exact(general_limit_radian_angle(a1));
            ped.aiming_rotation().write(a.to_f32());
            let s = a.fsin().to_f32();
            let c = a.fcos().to_f32();
            let ns = x(s).fchs().to_f32();
            if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), ns, c, 0.0, 0.0) == 0 {
                moving = false;
            } else {
                let step = x(g::<f32>(TIMER_TIME_STEP).read()).fmul_m(g::<f32>(K_BLEND_STEP).read());
                let cur = rd::<f32>(pd, 0x14);
                if !x(r).fsub_m(cur).fcom(step).test_any(0x41) {
                    wr::<f32>(pd, 0x14, step.fadd_m(cur).to_f32());
                } else if !step.fchs().fcom(x(r).fsub_m(cur)).test_any(0x41) {
                    wr::<f32>(pd, 0x14, x(cur).fsub(step).to_f32());
                } else {
                    wr::<f32>(pd, 0x14, r);
                }
            }
        }
        if !moving {
            wr::<u32>(pd, 0x14, 0);
        }
        if (rd::<u32>(current_weapon_info(ped), 0x18) >> 9) & 1 == 0 {
            let contact = ped.standing_on_entity().get();
            let blocked_by_contact = !contact.is_null() && {
                let f = rd::<u32>(contact.ptr(), 0x40);
                f & 4 != 0 && f & 8 == 0
            };
            let holding = !blocked_by_contact
                && !intel_get_task_hold(intel(ped), 0).is_null()
                && rd::<u32>(intel_get_task_hold(intel(ped), 0), 0x38) != 0;
            if !blocked_by_contact && !holding {
                let group = assoc_group(ped.anim_group().read() as i32).ptr();
                let mut use_pad_sprint = rd::<u8>(pd, 0x84) != 0
                    || surface_cant_sprint_on(g::<u8>(SURFACE_INFOS), u32::from(ped.contact_surface().read())) != 0;
                if !use_pad_sprint {
                    let a1 = rd::<u32>(assoc_group_get_animation(group, 1), 0x10);
                    if a1 == rd::<u32>(assoc_group_get_animation(group, 2), 0x10) {
                        use_pad_sprint = true;
                    } else if !X87::from_f64_exact(player_control_button_sprint(ped.into(), 0)).fcom(X87::one()).c0() {
                        ped.move_state().write(7);
                    }
                }
                if use_pad_sprint && pad_get_sprint(pad) != 0 {
                    ped.move_state().write(6);
                }
            }
        }
        player_set_real_move_anim(ped.into());
        clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0xB);
        clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0xC);
        let ducked = pad_duck_just_down(pad) != 0 && duck_can_ped_duck(ped.into()) != 0;
        if ducked && no_jump_duck == 0 {
            intel_set_task_duck_secondary(intel(ped), 0);
        }
        if no_jump_duck == 0 && try_jump(ped, pad) {
            player_clear_weapon_target(ped.into());
            let tm = task_manager(ped);
            if !tm_get_active_task(tm).is_null() && v_task_type(tm_get_active_task(tm)) != 0xD3 {
                let mut t = task_new(0x14);
                if !t.is_null() {
                    t = complex_jump_ctor(t, 0);
                }
                TaskManager::from(tm).set_task(t.into(), 3, 0);
            }
        }
        self.play_idle_animations_port(ped);
        ped.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
    }
}

/// The jump conditions of `PlayerControlZelda` after `noJumpDuck` (in the original's order).
fn try_jump(ped: Ped, pad: GPtr<u8>) -> bool {
    if ped.ped_flags().read().bits() & 0x200 != 0 {
        return false;
    }
    if (rd::<u32>(current_weapon_info(ped), 0x18) >> 9) & 1 != 0 {
        return false;
    }
    if pad_jump_just_down(pad) == 0 || pad_get_target(pad) != 0 || ped.attached_to().is_some() {
        return false;
    }
    let cam = u32::from(g::<u8>(CAMERA_ACTIVE_CAM).read());
    let mode = g::<u16>(CAMERA_CAM0_MODE + cam as usize * 0x238).read();
    !matches!(mode, 7 | 8 | 0x33 | 0x22 | 0x2D | 0x2E)
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::PlayIdleAnimations(CPlayerPed*)` (0x6872C0, thiscall, `ret 4`). Nothing in co-op
    /// (both player peds set). The pad is `SetTouched` unless the player is idle (no widescreen, not ducking,
    /// +0x478 bit 1 clear, no hold task, pad +0x10E word 0, move state ≤ 1) with anim group 0x36..0x38. Block B
    /// = `ms_aAnimBlocks[this+8]`. Touch delta above 10000: `RequestModel(this+8 + 0x63E7, 2)`; with B loaded,
    /// no association of the clump playing an animation of B (index of +0x14 in `ms_aAnimations`, 0x18 each),
    /// ped +0x46C bits 2/3 clear and delta - `gLastTouchTimeDelta` above 20000: r = a random 0..3 other than the
    /// last (`GetRandomNumberInRange(0, 4)` until different), `BlendAnimation(clump, 0x31, 0x105 + r, 8.0)` with
    /// its flags +0x2F bit 1 set; last delta = delta, last idle = r; then with stat 0x12F not 0 and the time
    /// above 1200000 ms, `Say(0x150, 0, 0.2, 0, 0, 0)`. Delta not above 10000: with B loaded,
    /// `SetModelIsDeletable(this+8 + 0x63E7)` and every association with flag bit 9 (+0x2E) gets blend delta
    /// (+0x1C) -8.0; the last delta = 0 (also when B is not loaded).
    #[hook(addr = 0x6872c0, conv = thiscall, name = "CTaskSimplePlayerOnFoot::PlayIdleAnimations", expect = "83 EC 20 53 55 8B 6C 24 2C",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "writes animation associations (RW heap)")]
    pub fn play_idle_animations(self, ped: Ped) {
        let pad = player_get_pad(ped.into());
        if g::<u32>(PLAYER1_PED).read() != 0 && g::<u32>(PLAYER2_PED).read() != 0 {
            return;
        }
        let busy = g::<u8>(CAMERA_WIDESCREEN).read() != 0
            || ped.ped_flags().read().bits() & 0x0400_0000 != 0
            || ped.ped_flags4().read().bits() & 2 != 0
            || !intel_get_task_hold(intel(ped), 0).is_null()
            || Pad::from(pad).disable_player_controls().read().bits() != 0
            || ped.move_state().read() > 1;
        if busy || !matches!(ped.anim_group().read(), 0x36..=0x38) {
            pad_set_touched(pad);
        }
        let table: [(u32, u32); 4] = [(0x105, 0x31), (0x106, 0x31), (0x107, 0x31), (0x108, 0x31)];
        let block_idx = self.player_idles_anim_block_id().read() as i32;
        let block = anim_blocks().at(block_idx as usize).ptr();
        let dt = pad_get_touched_time_delta(pad) as i32;
        let clump = ped.rw_object().bits().read();
        if dt > 10000 {
            streaming_request_model(block_idx + 0x63E7, 2);
            if rd::<u8>(block, 0x10) == 0 {
                return;
            }
            let mut a = clump_get_first_association(GPtr::from_addr(clump as usize));
            while !a.is_null() {
                let idx = (rd::<GPtr<u8>>(a, 0x14).addr().wrapping_sub(g::<u8>(ANIMATIONS).addr()) as i32) / 0x18;
                let first = rd::<i32>(block, 0x14);
                if idx >= first && idx < rd::<i32>(block, 0x18).wrapping_add(first) {
                    return;
                }
                a = anim_get_next_association(a);
            }
            if ped.ped_flags().byte_intersects(PedFlags::IS_LOOKING | PedFlags::IS_RESTORING_LOOK) {
                return;
            }
            if dt.wrapping_sub(g::<i32>(LAST_TOUCH_TIME_DELTA).read()) <= 20000 {
                return;
            }
            let mut r;
            loop {
                r = general_random_int_in_range(0, 4);
                if g::<i32>(LAST_IDLE_ANIM).read() != r {
                    break;
                }
            }
            let (anim, group) = table[r as usize];
            let assoc = anim_blend_animation(GPtr::from_addr(clump as usize), group, anim, f32::from_bits(8f32.to_bits()));
            wr::<u8>(assoc, 0x2F, rd::<u8>(assoc, 0x2F) | 2);
            g::<i32>(LAST_TOUCH_TIME_DELTA).write(dt);
            g::<i32>(LAST_IDLE_ANIM).write(r);
            if X87::from_f64_exact(stats_get_stat_value(0x12F)).fcom(X87::zero()).test_parity(0x44)
                && g::<u32>(TIMER_TIME_MS).read() > 0x124F80
            {
                ped_say(ped.into(), 0x150, 0, f32::from_bits(0.2f32.to_bits()), 0, 0, 0);
            }
            return;
        }
        if rd::<u8>(block, 0x10) != 0 {
            streaming_set_model_is_deletable(block_idx + 0x63E7);
            let mut a = clump_get_first_association(GPtr::from_addr(clump as usize));
            while !a.is_null() {
                if (u32::from(rd::<u16>(a, 0x2E)) >> 9) & 1 != 0 {
                    wr::<u32>(a, 0x1C, 0xC100_0000);
                }
                a = anim_get_next_association(a);
            }
        }
        g::<i32>(LAST_TOUCH_TIME_DELTA).write(0);
    }
}

use crate::bindings::duck_control_duck_move;
use sa_world::bindings::game_logic_is_player_use_2player_controls;
use sa_world::bindings::pad_exit_vehicle_just_down;
use sa_world::bindings::vector_sub;
use sa_world::bindings::weapon_is_type_melee;
use crate::bindings::use_gun_control_gun_move;

/// `CAnimManager` blend delta used by the duck/gun/stand-up blends (0x8D2FF0, 4.0)
const K_DUCK_BLEND_DELTA: usize = 0x8D2FF0;
/// 1/128 (0x858B88): the duck stick scale
const K_DUCK_STICK_SCALE: usize = 0x858B88;
/// 0.0 (0x858B50): the duck direction z weight, and the move ratio when the direction is blocked
const K_ZERO_F32: usize = 0x858B50;
/// 0.5 (0x858B8C): the stand-up move threshold
const K_HALF: usize = 0x858B8C;

/// The blend delta at 0x8D2FF0 (as raw float bits, read at the call).
fn blend_delta() -> u32 {
    g::<u32>(K_DUCK_BLEND_DELTA).read()
}

use sa_world::world::common::entity_pos;

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::PlayerControlDucked(CPlayerPed*)` (0x687F30, thiscall, `ret 4`; `this` unused). x87.
    ///
    /// The secondary task 1 (duck) NULL → nothing. `pad = GetPadFromPlayer()`; `sx = f32(lr * 1/128)`, `sy = f32(ud *
    /// 1/128)` (the pad's ped walk axes, int16); `r = f32(sqrt(sx*sx + sy*sy))`, 0 when attached (+0xFC), else 1 when
    /// above 1. Duck task +0x18 or +0x19 set → nothing more.
    ///
    /// - Duck pressed, sprint, jump pressed, exit-vehicle pressed or `!CanPedDuck` → `ClearTaskDuckSecondary`; with a
    ///   use-gun task whose weapon info (+0x30) has flag bit 1 clear: r above 0.5 → `BlendAnimation(clump, 0, 0x32,
    ///   4.0)` (+0x2E |= 1), player data +0x14 = 1.0, `ControlGunMove(&(1.0, 0))`. Otherwise r above 0.5:
    ///   `BlendAnimation(clump, anim group, sprint ? 1 : 0, 4.0)` (+0x2E |= 1), +0x14 = 1.5, move state +0x534 and
    ///   +0x538 = 6 (sprint) or 4.
    /// - Targeting with a non-melee weapon: two-player controls → `a = LimitRadianAngle(f32(GetRadianAngleBetweenPoints(0,
    ///   0, -sx, sy) - camera orientation))`, `s = -f32(fsin a)` (register value), `c = f32(fcos f32(a))` (the stored
    ///   value), `m = IsPlayerAllowedToGoInThisDirection(ped, (s, c, 0), 0) ? r : 0.0`; with the ped matrix rows `R`
    ///   (+0) and `F` (+0x10): `sx = f32((c*R.y + s*R.x + R.z*0.0) * m)`, `sy = f32(-((c*F.y + F.z*0.0 + s*F.x) * m))`;
    ///   +0x55C = with a weapon lock target (+0x71C) `fpatan(-d.x, d.y)` of `d = target - ped` (`VectorSub`), else
    ///   f32(a). Then (any targeting case) `ControlDuckMove(sx, sy)` and player data +0x14 = 0.
    /// - Otherwise: r above 0.0 → +0x55C = f32(a) as above, FSIN/FCOS of the register value, not allowed → r = 0;
    ///   player data +0x14 = r, `ControlDuckMove(0.0, -r)`.
    ///
    /// Stack: the original keeps the axes and r in its own `ped` argument slot (popped by `ret 4`); not reproduced.
    #[hook(addr = 0x687f30, conv = thiscall, name = "CTaskSimplePlayerOnFoot::PlayerControlDucked", expect = "83 EC 18 55 56",
           route = "L2", hazards = "x87-transcendental,stack-residue", recs = "grove-walk",
           note = "FSIN/FCOS/FSQRT/FPATAN of the duck move direction; argument slot overwritten (see doc)")]
    pub fn player_control_ducked(self, ped: Ped) {
        let duck = GPtr::<u8>::from(TaskManager::from(task_manager(ped)).get_task_secondary(1));
        if duck.is_null() {
            return;
        }
        let pad = player_get_pad(ped.into());
        let ud = f32::from((pad_get_ped_walk_up_down(pad) as u32) as i16);
        let lr = f32::from((pad_get_ped_walk_left_right(pad) as u32) as i16);
        let k = g::<f32>(K_DUCK_STICK_SCALE).read();
        let mut sx = x(lr).fmul_m(k).to_f32();
        let mut sy = x(ud).fmul_m(k).to_f32();
        let mut r = x(sx).fmul_m(sx).fadd(x(sy).fmul_m(sy)).fsqrt().to_f32();
        if ped.attached_to().is_some() {
            r = 0.0;
        } else if !x(r).fcom(X87::one()).test_any(0x41) {
            r = 1.0;
        }
        if rd::<u8>(duck, 0x18) != 0 || rd::<u8>(duck, 0x19) != 0 {
            return;
        }
        let stop = pad_duck_just_down(pad) != 0
            || pad_get_sprint(pad) != 0
            || pad_jump_just_down(pad) != 0
            || pad_exit_vehicle_just_down(pad) != 0
            || duck_can_ped_duck(ped.into()) == 0;
        if stop {
            let half = g::<f32>(K_HALF).read();
            intel_clear_task_duck_secondary(intel(ped));
            if !intel_get_task_use_gun(intel(ped)).is_null()
                && (rd::<u32>(rd::<GPtr<u8>>(intel_get_task_use_gun(intel(ped)), 0x30), 0x18) >> 1) & 1 == 0
            {
                if !x(r).fcom(x(half)).test_any(0x41) {
                    let a = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 0x32, f32::from_bits(blend_delta()));
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
                    wr::<u32>(ped.player_data().read(), 0x14, 0x3F80_0000);
                    let mut mv = [1.0f32, 0.0];
                    use_gun_control_gun_move(intel_get_task_use_gun(intel(ped)), GPtr::from_raw(mv.as_mut_ptr()).cast());
                }
                return;
            }
            let sprint = pad_get_sprint(pad) != 0;
            if x(r).fcom(x(half)).test_any(0x41) {
                return;
            }
            let a = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), u32::from(sprint), f32::from_bits(blend_delta()));
            wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
            wr::<u32>(ped.player_data().read(), 0x14, 0x3FC0_0000);
            let st = if sprint { 6 } else { 4 };
            ped.move_state().write(st as i32);
            ped.swimming_move_state().write(st as i32);
            return;
        }
        let cam = g::<f32>(CAMERA_ORIENTATION).read();
        let slot = i32::from(ped.active_weapon_slot().read());
        let targeting = pad_get_target(pad) != 0 && weapon_is_type_melee(ped.ptr().byte_add(0x5A0 + slot as isize * 0x1C)) == 0;
        if targeting {
            if game_logic_is_player_use_2player_controls(ped.into()) != 0 {
                let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(sx).fchs().to_f32(), sy).to_f64());
                let a1 = a0.fsub_m(cam).to_f32();
                let a = X87::from_f64_exact(general_limit_radian_angle(a1));
                let af = a.to_f32();
                let s = a.fsin().fchs().to_f32();
                let c = x(af).fcos().to_f32();
                let m = if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), s, c, 0.0, 0.0) == 0 {
                    x(g::<f32>(K_ZERO_F32).read())
                } else {
                    x(r)
                };
                let z = g::<f32>(K_ZERO_F32).read();
                let mat = ped.matrix().get();
                let row = |o: isize| rd::<f32>(mat.ptr(), o);
                sx = x(c).fmul_m(row(4)).fadd(x(s).fmul_m(row(0))).fadd(x(row(8)).fmul_m(z)).fmul(m).to_f32();
                sy = x(c).fmul_m(row(0x14)).fadd(x(row(0x18)).fmul_m(z)).fadd(x(s).fmul_m(row(0x10))).fmul(m).fchs().to_f32();
                let target = ped.targeted_object().get();
                if target.is_null() {
                    ped.aiming_rotation().write(af);
                } else {
                    let mut d = [0.0f32; 3];
                    vector_sub(GPtr::from_raw(d.as_mut_ptr()).cast(), entity_pos(target.into()), entity_pos(ped.into()));
                    ped.aiming_rotation().write(x(d[0]).fchs().fpatan(x(d[1])).to_f32());
                }
            }
            duck_control_duck_move(duck, sx, sy);
            wr::<u32>(ped.player_data().read(), 0x14, 0);
            return;
        }
        if !x(r).fcom(X87::from_f64_exact(0.0)).test_any(0x41) {
            let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(sx).fchs().to_f32(), sy).to_f64());
            let a1 = a0.fsub_m(cam).to_f32();
            let a = X87::from_f64_exact(general_limit_radian_angle(a1));
            ped.aiming_rotation().write(a.to_f32());
            let s = a.fsin().fchs().to_f32();
            let c = a.fcos().to_f32();
            if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), s, c, 0.0, 0.0) == 0 {
                r = 0.0;
            }
        }
        wr::<f32>(ped.player_data().read(), 0x14, r);
        duck_control_duck_move(duck, 0.0, x(r).fchs().to_f32());
    }
}

orig! {
    /// `CPad::GetPedWalkUpDown(CPed*)` (0x540E20, `ret 4`; int16 in AX)
    fn pad_get_ped_walk_up_down_ped(pad: GPtr<u8>, p: GPtr<u8>) -> u32 = thiscall 0x540E20 => unported;
    /// `CPad::GetPedWalkLeftRight(CPed*)` (0x540DC0, `ret 4`; int16 in AX)
    fn pad_get_ped_walk_left_right_ped(pad: GPtr<u8>, p: GPtr<u8>) -> u32 = thiscall 0x540DC0 => unported;
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::PlayerControlZeldaWeapon(CPlayerPed*)` (0x687C20, thiscall, `ret 4`; `this` unused).
    /// x87.
    ///
    /// No use-gun task, or attached (+0xFC) → nothing. `pad = GetPadFromPlayer()`; the move `(mx, my)` starts at 0. The
    /// stick: the gun's weapon info (+0x30) flag bit 2 set and not two-player controls → in 1st-person weapon mode
    /// the ped variants `GetPedWalkUpDown(ped)` / `GetPedWalkLeftRight(ped)`, otherwise (0, 0); else the plain
    /// `GetPedWalkUpDown()` / `GetPedWalkLeftRight()`. `mx = f32(lr * 1/128)`, `my = f32(ud * 1/128)`.
    ///
    /// Two-player controls: `r = sqrt(mx² + my²)` (stored f32); r above 0 → `a = LimitRadianAngle(f32(
    /// GetRadianAngleBetweenPoints(0, 0, -mx, my) - camera orientation))`, `s = f32(-fsin a)`, `c = f32(fcos a)`
    /// (register a), `m = IsPlayerAllowedToGoInThisDirection(ped, (s, c, 0), 0) ? f32 r : 0.0`; with a weapon lock
    /// target (+0x71C): `mx = f32((c*R.y + s*R.x + R.z*0.0) * m)`, `my = f32(-((c*F.y + s*F.x + F.z*0.0) * m))` (ped
    /// matrix rows R +0, F +0x10); without: +0x55C = f32(a), `mx = 0`, `my = f32(-m)`. Then (r above 0 or not) a lock
    /// target sets +0x55C = `fpatan(-(t.x - p.x), t.y - p.y)` (x87 differences of the positions).
    ///
    /// Then `len = sqrt(mx² + my²)` above 1 → `inv = 1 / len`, `mx = f32(mx * inv)`, `my = f32(inv * my)`;
    /// `ControlGunMove(&(mx, my))`; duck pressed and `CanPedDuck` → `SetTaskDuckSecondary(0)`.
    ///
    /// Stack: the original keeps the axes and r in its own `ped` argument slot (popped by `ret 4`); not reproduced.
    #[hook(addr = 0x687c20, conv = thiscall, name = "CTaskSimplePlayerOnFoot::PlayerControlZeldaWeapon", expect = "83 EC 1C 53 56",
           route = "L2", hazards = "x87-transcendental,stack-residue", recs = "grove-walk,weapon-combat",
           note = "FSIN/FCOS/FSQRT/FPATAN of the aiming move direction; argument slot overwritten (see doc)")]
    pub fn player_control_zelda_weapon(self, ped: Ped) {
        let gun = intel_get_task_use_gun(intel(ped));
        if gun.is_null() || ped.attached_to().is_some() {
            return;
        }
        let pad = player_get_pad(ped.into());
        let (lr, ud);
        if (rd::<u32>(GPtr::<u8>::from(TaskSimpleUseGun::from(gun).weapon_info().read()), 0x18) >> 2) & 1 != 0 && game_logic_is_player_use_2player_controls(ped.into()) == 0 {
            if camera_using_1st_person_weapon_mode(GPtr::from_addr(THE_CAMERA)) != 0 {
                ud = f32::from(pad_get_ped_walk_up_down_ped(pad, ped.into()) as i16);
                lr = f32::from(pad_get_ped_walk_left_right_ped(pad, ped.into()) as i16);
            } else {
                ud = 0.0;
                lr = 0.0;
            }
        } else {
            ud = f32::from((pad_get_ped_walk_up_down(pad) as u32) as i16);
            lr = f32::from((pad_get_ped_walk_left_right(pad) as u32) as i16);
        }
        let k = g::<f32>(K_DUCK_STICK_SCALE).read();
        let mut mx = x(lr).fmul_m(k).to_f32();
        let mut my = x(ud).fmul_m(k).to_f32();
        if game_logic_is_player_use_2player_controls(ped.into()) != 0 {
            let z = g::<f32>(K_ZERO_F32).read();
            let r = x(mx).fmul_m(mx).fadd(x(my).fmul_m(my)).fsqrt();
            let rf = r.to_f32();
            if !r.fcom(x(z)).test_any(0x41) {
                let cam = g::<f32>(CAMERA_ORIENTATION).read();
                let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(mx).fchs().to_f32(), my).to_f64());
                let a1 = a0.fsub_m(cam).to_f32();
                let a = X87::from_f64_exact(general_limit_radian_angle(a1));
                let s = a.fsin().fchs().to_f32();
                let c = a.fcos().to_f32();
                if ped.targeted_object().is_some() {
                    let m = if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), s, c, 0.0, 0.0) == 0 { x(z) } else { x(rf) };
                    let mat = ped.matrix().get();
                    let row = |o: isize| rd::<f32>(mat.ptr(), o);
                    mx = x(c).fmul_m(row(4)).fadd(x(s).fmul_m(row(0))).fadd(x(row(8)).fmul_m(z)).fmul(m).to_f32();
                    my = x(c).fmul_m(row(0x14)).fadd(x(s).fmul_m(row(0x10))).fadd(x(row(0x18)).fmul_m(z)).fmul(m).fchs().to_f32();
                } else {
                    ped.aiming_rotation().write(a.to_f32());
                    let m = if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), s, c, 0.0, 0.0) == 0 { z } else { rf };
                    mx = 0.0;
                    my = x(m).fchs().to_f32();
                }
            }
            let target = ped.targeted_object().get();
            if !target.is_null() {
                let (t, p) = (entity_pos(target.into()), entity_pos(ped.into()));
                let dx = x(rd::<f32>(t, 0)).fsub_m(rd::<f32>(p, 0));
                let dy = x(rd::<f32>(t, 4)).fsub_m(rd::<f32>(p, 4));
                ped.aiming_rotation().write(dx.fchs().fpatan(dy).to_f32());
            }
        }
        let one = g::<f32>(K_ONE).read();
        let len = x(mx).fmul_m(mx).fadd(x(my).fmul_m(my)).fsqrt();
        if !len.fcom(x(one)).test_any(0x41) {
            let inv = len.fdivr_m(one);
            mx = x(mx).fmul(inv).to_f32();
            my = inv.fmul_m(my).to_f32();
        }
        let mut mv = [mx, my];
        use_gun_control_gun_move(gun, GPtr::from_raw(mv.as_mut_ptr()).cast());
        if pad_duck_just_down(pad) != 0 && duck_can_ped_duck(ped.into()) != 0 {
            intel_set_task_duck_secondary(intel(ped), 0);
        }
    }
}

/// 1.0 (0x858624)
const K_ONE: usize = 0x858624;
/// 0.02 (0x858B38) and 1000.0 (0x858C4C): the fight idle timer's milliseconds per time step
const K_FIGHT_TIMER_A: usize = 0x858B38;
const K_FIGHT_TIMER_B: usize = 0x858C4C;
/// 2^32 (0x858C54): `fild` of an unsigned dword
const K_TWO_POW_32: usize = 0x858C54;
/// 2000.0 (0x870870): the fight idle time before the idle moves
const K_FIGHT_IDLE_MS: usize = 0x870870;
/// 16.0 (0x87086C): the squared lock-on distance beyond which the fighter may run
const K_FIGHT_LOCK_DIST_SQ: usize = 0x87086C;
/// -0.5 (0x858F40): the forward stick threshold of the lock-on move
const K_FIGHT_FORWARD: usize = 0x858F40;

use crate::bindings::task_fight_control_fight as fight_control_fight;
orig! {
    /// `CPad::GetDuck()` (0x540700)
    fn pad_get_duck(pad: GPtr<u8>) -> u8 = thiscall 0x540700 => unported;
}

/// The player data's move blend (+0xC / +0x10) one step of `step` toward `want` (the original's register
/// compares: `|want - cur| > step` → `cur ± step` by the sign of the difference, else `want`). `sign_f32`: the
/// sign test reads the difference back as an f32 (the free-move path), else the register (the lock-on path).
fn fighter_approach(pd: GPtr<u8>, off: isize, want: f32, step: f32, sign_f32: bool) {
    let cur = rd::<f32>(pd, off);
    let d = x(want).fsub_m(cur);
    if !d.fabs().fcom(x(step)).test_any(0x41) {
        let ds = if sign_f32 { x(d.to_f32()) } else { d };
        if !ds.fcom(x(g::<f32>(K_ZERO_F32).read())).test_any(0x41) {
            wr::<f32>(pd, off, x(step).fadd_m(rd::<f32>(pd, off)).to_f32());
        } else {
            wr::<f32>(pd, off, x(rd::<f32>(pd, off)).fsub_m(step).to_f32());
        }
    } else {
        wr::<f32>(pd, off, want);
    }
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::PlayerControlFighter(CPlayerPed*)` (0x687530, thiscall, `ret 4`). x87.
    ///
    /// No fight task → nothing. `fire` = the current weapon's info (skill 1) dword +0 non-zero. `lr`, `ud` = the pad's
    /// ped walk axes (f32 of int16); `mx = f32(lr/128)`, `my = f32(ud/128)`; `step = f32(ms_fTimeStep * 0.07)`.
    ///
    /// 1. Move: two-player controls → `r = f32 sqrt(mx² + my²)`; above 0: `a = LimitRadianAngle(f32(
    ///    GetRadianAngleBetweenPoints(0, 0, -mx, my) - camera orientation))`, `s = f32(-fsin a)`, `c = f32(fcos a)`;
    ///    `IsPlayerAllowedToGoInThisDirection(ped, (s, c, 0), 0)` → `mx = f32((c*R.y + s*R.x + R.z*0) * r)`, `my =
    ///    f32(-((c*F.y + s*F.x + F.z*0) * r))` (ped matrix rows R +0, F +0x10), else mx = my = 0. Otherwise, with a
    ///    weapon lock target (+0x71C) or (byte 0xB6EC2E and `GetTarget`): r as above, above 0 → r capped at 1.0 and the
    ///    same rotation with the unrounded register sine/cosine (`fchs`/`fcos` on the stack, no allowed test).
    /// 2. Locked on (lock target, or byte 0xB6EC2E and `GetTarget`): player data +0x10 approaches my, +0xC approaches mx
    ///    by `step`; the target farther than 4 (squared x87 distance above 16) and fight byte +0x27 below 11 (signed) →
    ///    sprint test; else `GetSprint` or `fire` → sprint test; else the idle direction. Sprint test: `GetSprint` →
    ///    `ControlFight(NULL, 0x11)`; my below -0.5 → `(NULL, 0x10)`; else `(NULL, 0xF)`.
    /// 3. Free: `a0 = f32 GetRadianAngleBetweenPoints(0, 0, -lr, ud)`, `r = f32 sqrt(mx² + my²)`; above 1 → r = 1;
    ///    r zero (C3 only) → player data +0xC = +0x10 = 0; else my above 0 or unordered → nothing; else +0x10
    ///    approaches -r, +0xC = 0, +0x55C = f32 `LimitRadianAngle(f32(a0 - camera orientation))`. Then no lock target,
    ///    my not above 0 and fight byte +0x27 below 11 → the task's +0x10 += `_ftol(ms_fTimeStep * 0.02 * 1000)`, else
    ///    +0x10 = 0. Then no `GetSprint`, no `GetDuck`, no `fire`, my not above 0 and the task's +0x10 (unsigned, x87)
    ///    below 2000 → the idle direction; else `GetSprint` (result unused), duck pressed and `CanPedDuck` →
    ///    `SetTaskDuckSecondary(0)` and `ControlFight(NULL, 0x12)`, else `ControlFight(NULL, r > 0.5 ? 0x10 : 0xF)`.
    /// 4. Idle direction (player data +0xC, +0x10): |+0x10| above 0 and above |+0xC| → `ControlFight(NULL, +0x10
    ///    below 0 ? 3 : 5)`; else |+0xC| above 0 → `(NULL, +0xC above 0 ? 6 : 4)`; else nothing.
    ///
    /// Stack: the original keeps the axes and r in its own `ped` argument slot (popped by `ret 4`); not reproduced.
    #[hook(addr = 0x687530, conv = thiscall, name = "CTaskSimplePlayerOnFoot::PlayerControlFighter", expect = "83 EC 28 53 55",
           route = "L2", hazards = "x87-transcendental,stack-residue", recs = "grove-walk,weapon-combat",
           note = "FSIN/FCOS/FSQRT of the fight move direction, _ftol of the idle timer; argument slot overwritten (see doc)")]
    pub fn player_control_fighter(self, ped: Ped) {
        let fight = intel_get_task_fighting(intel(ped));
        if fight.is_null() {
            return;
        }
        let fire = rd::<u32>(current_weapon_info(ped), 0) != 0;
        let pad = player_get_pad(ped.into());
        let lr = f32::from((pad_get_ped_walk_left_right(pad) as u32) as i16);
        let ud = f32::from((pad_get_ped_walk_up_down(pad) as u32) as i16);
        let k = g::<f32>(K_DUCK_STICK_SCALE).read();
        let z = g::<f32>(K_ZERO_F32).read();
        let mut mx = x(lr).fmul_m(k).to_f32();
        let mut my = x(ud).fmul_m(k).to_f32();
        let step = x(g::<f32>(TIMER_TIME_STEP).read()).fmul_m(g::<f32>(K_BLEND_STEP).read()).to_f32();
        let cam = || g::<f32>(CAMERA_ORIENTATION).read();
        let angle = |mx: f32, my: f32| {
            let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(mx).fchs().to_f32(), my).to_f64());
            X87::from_f64_exact(general_limit_radian_angle(a0.fsub_m(cam()).to_f32()))
        };
        let locked = |pad: GPtr<u8>| rd::<u32>(ped.ptr(), 0x71C) != 0 || (g::<u8>(0xB6EC2E).read() != 0 && pad_get_target(pad) != 0);
        if game_logic_is_player_use_2player_controls(ped.into()) != 0 {
            let rr = x(mx).fmul_m(mx).fadd(x(my).fmul_m(my)).fsqrt();
            let r = rr.to_f32();
            if !rr.fcom(x(z)).test_any(0x41) {
                let a = angle(mx, my);
                let s = a.fsin().fchs().to_f32();
                let c = a.fcos().to_f32();
                if game_logic_is_player_allowed_to_go_in_this_direction(ped.into(), s, c, 0.0, 0.0) != 0 {
                    let mat = ped.matrix().get();
                    let row = |o: isize| rd::<f32>(mat.ptr(), o);
                    mx = x(c).fmul_m(row(4)).fadd(x(s).fmul_m(row(0))).fadd(x(row(8)).fmul_m(z)).fmul_m(r).to_f32();
                    my = x(c).fmul_m(row(0x14)).fadd(x(s).fmul_m(row(0x10))).fadd(x(row(0x18)).fmul_m(z)).fmul_m(r).fchs().to_f32();
                } else {
                    mx = 0.0;
                    my = 0.0;
                }
            }
        } else if locked(pad) {
            let rr = x(mx).fmul_m(mx).fadd(x(my).fmul_m(my)).fsqrt();
            let mut r = rr.to_f32();
            if !rr.fcom(x(z)).test_any(0x41) {
                if !x(r).fcom(x(g::<f32>(K_ONE).read())).test_any(0x41) {
                    r = 1.0;
                }
                let a = angle(mx, my);
                let s = a.fsin().fchs();
                let c = a.fcos();
                let mat = ped.matrix().get();
                let row = |o: isize| rd::<f32>(mat.ptr(), o);
                mx = c.fmul_m(row(4)).fadd(s.fmul_m(row(0))).fadd(x(row(8)).fmul_m(z)).fmul_m(r).to_f32();
                my = c.fmul_m(row(0x14)).fadd(s.fmul_m(row(0x10))).fadd(x(row(0x18)).fmul_m(z)).fmul_m(r).fchs().to_f32();
            }
        }
        let pd = ped.player_data().read();
        let my_not_above_zero = |my: f32| !x(my).fcom(x(z)).test_parity(0x41);
        let sprint_test = |fight: GPtr<u8>| {
            if pad_get_sprint(pad) != 0 {
                fight_control_fight(fight, GPtr::NULL, 0x11);
            } else if !x(my).fcom(x(g::<f32>(K_FIGHT_FORWARD).read())).test_parity(5) {
                fight_control_fight(fight, GPtr::NULL, 0x10);
            } else {
                fight_control_fight(fight, GPtr::NULL, 0xF);
            }
        };
        if locked(pad) {
            fighter_approach(pd, 0x10, my, step, false);
            fighter_approach(pd, 0xC, mx, step, false);
            let target = ped.targeted_object().get();
            if !target.is_null() {
                let (t, p) = (entity_pos(target.into()), entity_pos(ped.into()));
                let dx = x(rd::<f32>(t, 0)).fsub_m(rd::<f32>(p, 0));
                let dy = x(rd::<f32>(t, 4)).fsub_m(rd::<f32>(p, 4));
                let dz = x(rd::<f32>(t, 8)).fsub_m(rd::<f32>(p, 8));
                let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
                if !d2.fcom(x(g::<f32>(K_FIGHT_LOCK_DIST_SQ).read())).test_any(0x41) && rd::<i8>(fight, 0x27) < 11 {
                    sprint_test(fight);
                    return;
                }
            }
            if pad_get_sprint(pad) != 0 || fire {
                sprint_test(fight);
                return;
            }
            fighter_idle_direction(fight, pd);
            return;
        }
        let a0 = X87::from_f64_exact(general_get_radian_angle_between_points(0.0, 0.0, x(lr).fchs().to_f32(), ud).to_f64()).to_f32();
        let rr = x(mx).fmul_m(mx).fadd(x(my).fmul_m(my)).fsqrt();
        let mut r = rr.to_f32();
        let mut turn = true;
        if !rr.fcom(x(g::<f32>(K_ONE).read())).test_any(0x41) {
            r = 1.0;
        } else if !x(r).fcom(x(z)).test_parity(0x44) {
            wr::<u32>(pd, 0xC, 0);
            wr::<u32>(pd, 0x10, 0);
            turn = false;
        }
        if turn && my_not_above_zero(my) {
            fighter_approach(pd, 0x10, x(r).fchs().to_f32(), step, true);
            wr::<u32>(pd, 0xC, 0);
            let a = X87::from_f64_exact(general_limit_radian_angle(x(a0).fsub_m(cam()).to_f32()));
            ped.aiming_rotation().write(a.to_f32());
        }
        let t = self.ptr().byte_add(0x10).cast::<u32>();
        if rd::<u32>(ped.ptr(), 0x71C) == 0 && my_not_above_zero(my) && rd::<i8>(fight, 0x27) < 11 {
            let add = x(g::<f32>(TIMER_TIME_STEP).read())
                .fmul_m(g::<f32>(K_FIGHT_TIMER_A).read())
                .fmul_m(g::<f32>(K_FIGHT_TIMER_B).read())
                .ftol() as u32;
            t.write(t.read().wrapping_add(add));
        } else {
            t.write(0);
        }
        if pad_get_sprint(pad) == 0 && pad_get_duck(pad) == 0 && !fire && my_not_above_zero(my) {
            let v = t.read() as i32;
            let mut fv = X87::from_i32(v);
            if v < 0 {
                fv = fv.fadd_m(g::<f32>(K_TWO_POW_32).read());
            }
            if fv.fcom(x(g::<f32>(K_FIGHT_IDLE_MS).read())).c0() {
                fighter_idle_direction(fight, pd);
                return;
            }
        }
        pad_get_sprint(pad);
        let cmd = if !x(r).fcom(x(g::<f32>(K_HALF).read())).test_any(0x41) { 0x10 } else { 0xF };
        if pad_duck_just_down(pad) != 0 && duck_can_ped_duck(ped.into()) != 0 {
            intel_set_task_duck_secondary(intel(ped), 0);
            fight_control_fight(fight, GPtr::NULL, 0x12);
            return;
        }
        fight_control_fight(fight, GPtr::NULL, cmd);
    }
}

/// Part 4 of `PlayerControlFighter` (the idle direction from the player data's +0xC / +0x10).
fn fighter_idle_direction(fight: GPtr<u8>, pd: GPtr<u8>) {
    let z = x(g::<f32>(K_ZERO_F32).read());
    let a10 = x(rd::<f32>(pd, 0x10)).fabs();
    if !a10.fcom(z).test_any(0x41) && !a10.fcom(x(rd::<f32>(pd, 0xC)).fabs()).test_any(0x41) {
        let cmd = if x(rd::<f32>(pd, 0x10)).fcom(z).test_parity(5) { 5 } else { 3 };
        fight_control_fight(fight, GPtr::NULL, cmd);
        return;
    }
    if !x(rd::<f32>(pd, 0xC)).fabs().fcom(z).test_any(0x41) {
        let cmd = if !x(rd::<f32>(pd, 0xC)).fcom(z).test_any(0x41) { 6 } else { 4 };
        fight_control_fight(fight, GPtr::NULL, cmd);
    }
}

use crate::bindings::duck_is_task_in_use_by_other_tasks;
use crate::bindings::fight_ctor;
use sa_anim::bindings::ik_abort_look_at;
use sa_world::bindings::intel_is_in_seeing_range;
use crate::bindings::stealth_kill_ctor;
use crate::bindings::ug_abort_ik_orig as use_gun_abort_ik;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::camera_set_new_player_weapon_mode;
use sa_world::bindings::damage_calc_compute_damage_response;
use sa_world::bindings::damage_calc_ctor;
use sa_world::bindings::damage_calc_dtor;
use sa_world::bindings::event_damage_affects_ped;
use sa_world::bindings::event_damage_ctor;
use sa_world::bindings::event_damage_dtor;
use sa_world::bindings::event_group_event_ctor;
use sa_world::bindings::event_group_event_dtor;
use sa_world::bindings::event_gun_aimed_at_ctor;
use sa_world::bindings::event_gun_aimed_at_dtor;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::intel_get_task_duck;
use sa_world::bindings::intel_get_task_throw;
use sa_world::bindings::is_coop_game_going_on as game_logic_is_coop_game_going_on;
use crate::bindings::localisation_kicking_when_down;
use sa_world::bindings::pad_get_enter_targeting;
use sa_world::bindings::pad_get_weapon;
use sa_world::bindings::pad_melee_attack_just_down;
use sa_world::bindings::ped_get_weapon_skill;
use sa_world::bindings::ped_groups_are_in_same_group;
use crate::bindings::ped_groups_get_peds_group;
use sa_world::bindings::ped_set_ped_state;
use sa_world::bindings::ped_weapon_audio_add_audio_event;
use sa_world::bindings::placeable_get_top_direction;
use sa_world::bindings::report_crime as crime_report_crime;
use sa_world::bindings::task_use_goggles_ctor as use_goggles_ctor;
use crate::bindings::ik_get_look_at_entity;
use crate::bindings::weapon_fire;
use sa_world::bindings::aim_weapon_left_right as pad_aim_weapon_left_right;
use sa_world::bindings::aim_weapon_up_down as pad_aim_weapon_up_down;
use sa_world::bindings::does_target_have_to_be_broken_call as player_does_target_have_to_be_broken;
use sa_world::bindings::get_crouch_reload_animation_id_call as weapon_info_get_crouch_reload_anim_id;
use crate::bindings::group_intelligence_add_event as group_intel_add_event;
use sa_world::bindings::pad_weapon_just_down;
use sa_world::bindings::vector_add_assign;
use crate::bindings::use_gun_ctor;
use crate::bindings::use_gun_control_gun;
use crate::bindings::use_gun_require_pistol_whip;
use crate::bindings::throw_projectile_ctor;
use crate::views::{EventGroup, TaskManager};
use crate::views::{PedIntelligence, TaskSimplePlayerOnFoot, TaskSimpleThrowProjectile, TaskSimpleUseGun};
use sa_world::views::Ped;
use crate::views::PedGroupIntelligence;
orig! {
    /// `CPlayerPed::PlayerHasJustAttackedSomeone()` (0x60D5A0)
    fn player_has_just_attacked_someone(p: GPtr<u8>) = thiscall 0x60D5A0 => unported;
    /// `CPad::GetMeleeAttack(bool)` (0x540340, `ret 4`)
    fn pad_get_melee_attack(pad: GPtr<u8>, b: u32) -> u8 = thiscall 0x540340 => unported;
    /// `CPedIntelligence::TestForStealthKill(CPed*, bool)` (0x601E00, `ret 8`)
    fn intel_test_for_stealth_kill(i: GPtr<u8>, target: GPtr<u8>, full: u32) -> u8 = thiscall 0x601E00 => crate::frontier_a_t4::test_for_stealth_kill;
    /// `CPlayerPed::PedCanBeTargettedVehicleWise(CPed*)` (0x609D90)
    fn player_ped_can_be_targetted_vehicle_wise(p: GPtr<u8>) -> u8 = cdecl 0x609D90 => unported;
    /// `CPad::ShiftTargetLeftJustDown()` (0x540850; AL, EAX passed on whole once)
    fn pad_shift_target_left_just_down(pad: GPtr<u8>) -> u32 = thiscall 0x540850 => unported;
    /// `CPad::ShiftTargetRightJustDown()` (0x540880)
    fn pad_shift_target_right_just_down(pad: GPtr<u8>) -> u8 = thiscall 0x540880 => unported;
    /// `CPlayerPed::FindNextWeaponLockOnTarget(CEntity*, bool)` (0x60E530, `ret 8`)
    fn player_find_next_weapon_lock_on_target(p: GPtr<u8>, t: GPtr<u8>, left: u32) -> u8 = thiscall 0x60E530 => unported;
    /// `CPlayerPed::FindWeaponLockOnTarget()` (0x60DC50)
    fn player_find_weapon_lock_on_target(p: GPtr<u8>) -> u8 = thiscall 0x60DC50 => unported;
    /// `CPlayerPed::Compute3rdPersonMouseTarget(bool)` (0x60B650, `ret 4`; the bool goes as a whole dword)
    fn player_compute_3rd_person_mouse_target(p: GPtr<u8>, melee: u32) = thiscall 0x60B650 => unported;
    /// `CCamera::UpdateAimingCoors(const CVector&)` (0x50CB10, `ret 4`)
    fn camera_update_aiming_coors(cam: GPtr<u8>, v: GPtr<u8>) = thiscall 0x50CB10 => unported;
    /// `CPlayerPed::Clear3rdPersonMouseTarget()` (0x609ED0)
    fn player_clear_3rd_person_mouse_target(p: GPtr<u8>) = thiscall 0x609ED0 => unported;
    impl TaskSimpleThrowProjectile {
        /// `CTaskSimpleThrowProjectile::ControlThrow(bool, CEntity*, CVector*)` (0x61F810, `ret 0xC`)
        pub fn control_throw(self, b: u32, target: GPtr<u8>, pos: GPtr<u8>) -> u8 = thiscall 0x61F810 => unported;
    }
    impl PedIntelligence {
        /// `CPedIntelligence::GetActivePrimaryTask()` (0x4B85B0)
        pub fn get_active_primary_task(self) -> GPtr<u8> = thiscall 0x4B85B0 => unported;
    }
}

/// `CCamera::m_bUseMouse3rdPerson` (0xB6EC2E)
const CAMERA_USE_MOUSE_3RD_PERSON: usize = 0xB6EC2E;
/// `TheCamera.m_bJustJumpedOutOf1stPersonBecauseOfTarget` (0xB6F048)
const CAMERA_JUMPED_OUT_OF_1ST_PERSON: usize = 0xB6F048;
/// 1.9 (0x866C0C): the stealth-kill move blend limit
const K_STEALTH_MOVE_BLEND: usize = 0x866C0C;
/// -20° in radians (0x8D610C): the fire extinguisher's aim pitch
const K_EXTINGUISHER_PITCH: usize = 0x8D610C;
/// 5.0 (0x858C80): the free-aim distance
const K_FREE_AIM_DISTANCE: usize = 0x858C80;
/// 100.0 (0x858628): the aim stick threshold that breaks a lock
const K_AIM_STICK_BREAK: usize = 0x858628;
/// 50.0 (0x858B40) / -50.0 (0x859B60): the walk stick thresholds of the gun's strafe control
const K_WALK_STICK_POS: usize = 0x858B40;
const K_WALK_STICK_NEG: usize = 0x859B60;
/// The crouch reload switch (0x8D2FE8, byte)
const CROUCH_RELOAD_ENABLED: usize = 0x8D2FE8;
/// "ProcPlyrWeapon" (0x870910)
const S_PROC_PLYR_WEAPON: u32 = 0x870910;
/// `g_ikChainMan` (0xC15448)
const IK_CHAIN_MAN: usize = 0xC15448;

fn tm_secondary(ped: Ped, i: u32) -> GPtr<u8> {
    GPtr::<u8>::from(TaskManager::from(task_manager(ped)).get_task_secondary(i as i32))
}
fn is_ped(e: GPtr<u8>) -> bool {
    rd::<u8>(e, 0x36) & 7 == 3
}
fn weapon_slot(ped: Ped) -> GPtr<u8> {
    ped.ptr().byte_add(0x5A0 + isize::from(ped.active_weapon_slot().read()) * 0x1C)
}
fn player_data(ped: Ped) -> GPtr<u8> {
    ped.player_data().read()
}
fn or_u32(p: GPtr<u8>, off: isize, v: u32) {
    wr::<u32>(p, off, rd::<u32>(p, off) | v);
}
fn and_u32(p: GPtr<u8>, off: isize, v: u32) {
    wr::<u32>(p, off, rd::<u32>(p, off) & v);
}
fn cam() -> GPtr<u8> {
    GPtr::from_addr(THE_CAMERA)
}

/// The secondary task 0 (use gun) for `cmd`: none → a new `CTaskSimpleUseGun(target, (0, 0, 0), cmd, 1, false)` as
/// secondary 0 (returns true); one not of type 0x3F9 → `MakeAbortable(ped, 1, NULL)`; else, with a use-gun task,
/// `ControlGun(ped, target, cmd)`.
fn ppw_use_gun(ped: Ped, cmd: u32) -> bool {
    if tm_secondary(ped, 0).is_null() {
        let t = task_new(0x3C);
        let t = if t.is_null() { t } else { use_gun_ctor(t, ped.targeted_object().read().into(), 0, 0, 0, cmd, 1, 0) };
        TaskManager::from(task_manager(ped)).set_task_secondary(t.into(), 0);
        return true;
    }
    if v_task_type(tm_secondary(ped, 0)) != 0x3F9 {
        v_task_make_abortable(tm_secondary(ped, 0), ped.into(), 1, GPtr::NULL);
    } else if !intel_get_task_use_gun(intel(ped)).is_null() {
        use_gun_control_gun(tm_secondary(ped, 0), ped.into(), ped.targeted_object().read().into(), cmd);
    }
    false
}

impl TaskSimplePlayerOnFoot {
    /// The melee part of `ProcessPlayerWeapon` (fire type 0).
    fn ppw_melee(self, ped: Ped, pad: GPtr<u8>, wi: GPtr<u8>) {
        let _ = self;
        let mut s20: u8 = 0;
        let mut bl: u8;
        let target = ped.targeted_object().get();
        let clump = || ped.rw_object().bits().read();
        if target.is_null() && pad_get_target(pad) == 0 && tm_secondary(ped, 0).is_null() {
            bl = 0;
            if pad_melee_attack_just_down(pad, 0) != 0 {
                bl = 0xB;
                s20 = 0xB;
            }
            let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x15B);
            if !a.is_null() {
                wr::<u32>(a, 0x18, 0xC000_0000);
            }
            if bl == 0 {
                ppw_fight_task(ped, pad);
                return;
            }
            ppw_start_fight(ped, bl, s20);
            return;
        }
        let mut victim = GPtr::NULL;
        if !target.is_null() && is_ped(target.into()) {
            victim = target.into();
        }
        if target.is_null() && g::<u8>(CAMERA_USE_MOUSE_3RD_PERSON).read() != 0 && rd::<u32>(ped.ptr(), 0x79C) != 0 {
            victim = rd::<GPtr<u8>>(ped.ptr(), 0x79C);
        }
        let stealth_ready = !victim.is_null()
            && pad_get_target(pad) != 0
            && {
                let c = x(rd::<f32>(player_data(ped), 0x14)).fcom(x(g::<f32>(K_STEALTH_MOVE_BLEND).read()));
                !c.test_parity(5)
            }
            && (ped.move_state().read() as u32) != 7
            && tm_secondary(ped, 0).is_null()
            && rd::<u32>(wi, 0x1C) != 0
            && {
                let block = assoc_group(rd::<i32>(wi, 0x1C)).anim_block().read();
                block.is_some_and(|b| b.is_loaded().read_raw() != 0)
            }
            && intel_test_for_stealth_kill(intel(ped), victim, 0) != 0;
        let assoc = if stealth_ready {
            let blend = || anim_blend_animation(GPtr::from_addr(clump() as usize), rd::<u32>(wi, 0x1C), 0x15B, f32::from_bits(0x4100_0000));
            if ped.ped_flags().read().bits() & 0x0400_0000 != 0 {
                if !intel_get_task_duck(intel(ped), 1).is_null() && duck_is_task_in_use_by_other_tasks(intel_get_task_duck(intel(ped), 1)) != 0 {
                    clump_get_first_association(GPtr::from_addr(clump() as usize))
                } else {
                    blend()
                }
            } else {
                blend()
            }
        } else {
            let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x15B);
            if !a.is_null() {
                wr::<u32>(a, 0x18, 0xC000_0000);
            }
            a
        };
        let mut s10: u8 = 0;
        if ped.targeted_object().bits().read() != 0 || pad_get_target(pad) != 0 {
            s10 = 1;
        }
        bl = pad_melee_attack_just_down(pad, u32::from(s10));
        if bl != 0
            && !assoc.is_null()
            && !x(rd::<f32>(assoc, 0x18)).fcom(x(g::<f32>(K_HALF).read())).test_any(0x41)
            && !victim.is_null()
            && intel_test_for_stealth_kill(intel(ped), victim, 1) != 0
        {
            ppw_stealth_kill(ped, wi, victim);
            return;
        }
        match bl {
            1 => {
                bl = 0xB;
                s20 = 0xB;
            }
            4 => {
                let ty = rd::<u32>(weapon_slot(ped), 0);
                bl = 0xC;
                s20 = 0xC;
                if (rd::<u32>(weapon_info_get(ty as i32, 1), 0x18) >> 9) & 1 != 0 {
                    bl = 0xB;
                    s20 = 0xB;
                }
            }
            3 => {
                bl = 2;
                s20 = 2;
            }
            _ => {
                if pad_get_melee_attack(pad, 0) != 0 && rd::<u32>(weapon_slot(ped), 0) == 9 && !tm_secondary(ped, 0).is_null() {
                    bl = 0xB;
                    s20 = 0xB;
                } else {
                    ppw_fight_task(ped, pad);
                    return;
                }
            }
        }
        ppw_start_fight(ped, bl, s20);
    }
}

/// No secondary task → a new `CTaskSimpleFight(target, (int8) cmd, 2000)` as secondary 0; else, with a fight task,
/// the secondary's `ControlFight(target, cmd)`.
fn ppw_start_fight(ped: Ped, bl: u8, s20: u8) {
    if tm_secondary(ped, 0).is_null() {
        let t = task_new(0x28);
        let t = if t.is_null() { t } else { fight_ctor(t, ped.targeted_object().read().into(), bl as i8 as i32 as u32, 2000) };
        TaskManager::from(task_manager(ped)).set_task_secondary(t.into(), 0);
    } else if !intel_get_task_fighting(intel(ped)).is_null() {
        fight_control_fight(tm_secondary(ped, 0), ped.targeted_object().read().into(), u32::from(s20));
    }
}

/// An existing fight task: move state 1 and sprint → `ControlFight(target, 0xF)`; else `ControlFight(target, player
/// data +0x20 == the current slot ? 0 : 1)`.
fn ppw_fight_task(ped: Ped, pad: GPtr<u8>) {
    if intel_get_task_fighting(intel(ped)).is_null() {
        return;
    }
    let f = tm_secondary(ped, 0);
    if (ped.move_state().read() as u32) == 1 && pad_get_sprint(pad) != 0 {
        fight_control_fight(f, ped.targeted_object().read().into(), 0xF);
    } else {
        let cmd = u32::from(rd::<u8>(player_data(ped), 0x20) != (ped.active_weapon_slot().read() as u8));
        fight_control_fight(f, ped.targeted_object().read().into(), cmd);
    }
}

/// The stealth kill: a new `CTaskSimpleStealthKill(true, victim, anim group)` as primary task 3; a stack
/// `CPedDamageResponseCalculator(ped, 0, weapon, 3, false)` and `CEventDamage(ped, now, weapon, 3, 0, false, victim
/// +0x46C >> 8 & 0xFFFFFF01)`; the event affecting the victim → `ComputeDamageResponse(victim, event +0x38, false)`,
/// the victim's event group (+0x68) `Add(event)`, `ReportCrime(0x12, victim, ped)`, the weapon audio event 0x9C;
/// `ClearWeaponTarget`; both destructors.
fn ppw_stealth_kill(ped: Ped, wi: GPtr<u8>, victim: GPtr<u8>) {
    let t = task_new(0x20);
    let t = if t.is_null() { t } else { stealth_kill_ctor(t, 1, victim, rd::<u32>(wi, 0x1C)) };
    TaskManager::from(task_manager(ped)).set_task(t.into(), 3, 0);
    let mut calc = [0u32; 9];
    let mut ev = [0u32; 0x11];
    let calc_p: GPtr<u8> = GPtr::from_raw(calc.as_mut_ptr()).cast();
    let ev_p: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
    damage_calc_ctor(calc_p, ped.ptr().addr() as u32, f32::from_bits(0).to_bits(), rd::<u32>(weapon_slot(ped), 0), 3, 0);
    let flags = (rd::<u32>(victim, 0x46C) >> 8) & 0xFFFF_FF01;
    event_damage_ctor(ev_p, ped.into(), g::<u32>(TIMER_TIME_MS).read(), rd::<u32>(weapon_slot(ped), 0), 3, 0, 0, flags);
    if event_damage_affects_ped(ev_p, victim) != 0 {
        damage_calc_compute_damage_response(calc_p, victim, ev_p.byte_add(0x38), 0);
        EventGroup::from(intel(Ped::from(victim)).byte_add(0x68)).add(ev_p.into(), 0);
        crime_report_crime(0x12, victim, ped.into());
        ped_weapon_audio_add_audio_event(ped.ptr().byte_add(0x394), 0x9C);
    }
    player_clear_weapon_target(ped.into());
    event_damage_dtor(ev_p);
    damage_calc_dtor(calc_p);
}

/// The ranged part of `ProcessPlayerWeapon` (fire types 1..4).
fn ppw_gun(ped: Ped, pad: GPtr<u8>, wi: GPtr<u8>) {
    if pad_get_weapon(pad, ped.into()) == 0 {
        if !intel_get_task_throw(intel(ped)).is_null() {
            TaskSimpleThrowProjectile::from(tm_secondary(ped, 0)).control_throw(1, GPtr::NULL, GPtr::NULL);
        }
        return;
    }
    if (ped.move_state().read() as u32) == 7 || rd::<u8>(player_data(ped), 0x20) != (ped.active_weapon_slot().read() as u8) {
        return;
    }
    match rd::<u32>(wi, 0).wrapping_sub(1) {
        0 | 2 => {
            let mut s20: u8 = 2;
            if use_gun_require_pistol_whip(ped.into(), ped.targeted_object().read().into()) != 0 {
                s20 = 5;
            } else if rd::<u32>(weapon_slot(ped), 4) == 2 {
                if pad_get_target(pad) != 0 || ped.targeted_object().bits().read() != 0 || rd::<u8>(player_data(ped), 0x34) & 8 != 0 {
                    s20 = 1;
                } else {
                    return;
                }
            }
            if ppw_use_gun(ped, u32::from(s20)) {
                wr::<u32>(player_data(ped), 0x2C, 0);
            }
            if pad_get_target(pad) == 0 {
                if rd::<u32>(weapon_slot(ped), 0) == 0x2A {
                    wr::<f32>(player_data(ped), 0x54, x(g::<f32>(K_EXTINGUISHER_PITCH).read()).fchs().to_f32());
                } else {
                    wr::<u32>(player_data(ped), 0x54, 0);
                }
            }
        }
        1 => {
            let ty = rd::<u32>(weapon_slot(ped), 0);
            if ty == 0x23 || ty == 0x24 {
                let s20: u8 = if rd::<u32>(weapon_slot(ped), 4) == 2 { 1 } else { 2 };
                ppw_use_gun(ped, u32::from(s20));
                return;
            }
            if tm_secondary(ped, 0).is_null() && pad_weapon_just_down(pad, ped.into()) as u8 != 0 {
                let t = task_new(0x24);
                let t = if t.is_null() { t } else { throw_projectile_ctor(t, GPtr::NULL, 0, 0, 0) };
                TaskManager::from(task_manager(ped)).set_task_secondary(t.into(), 0);
                return;
            }
            if !tm_secondary(ped, 0).is_null() && v_task_type(tm_secondary(ped, 0)) != 0x3FA {
                v_task_make_abortable(tm_secondary(ped, 0), ped.into(), 1, GPtr::NULL);
                return;
            }
            if !intel_get_task_throw(intel(ped)).is_null() {
                let t = tm_secondary(ped, 0);
                let jd = pad_weapon_just_down(pad, ped.into());
                TaskSimpleThrowProjectile::from(t).control_throw(jd, GPtr::NULL, GPtr::NULL);
            }
        }
        3 => {
            let active = usize::from(g::<u8>(CAMERA_ACTIVE_CAM).read());
            if g::<u16>(CAMERA_CAM0_MODE + active * 0x238).read() != 0x2E {
                return;
            }
            if g::<u32>(TIMER_TIME_MS).read() <= rd::<u32>(weapon_slot(ped), 0x10) {
                return;
            }
            let mut v = [0u32, 0, 0x3F19_999A];
            let mut out = [0u32; 3];
            let r = matrix_mul_vec(GPtr::from_raw(out.as_mut_ptr()).cast(), ped.matrix().read().into(), GPtr::from_raw(v.as_mut_ptr()).cast());
            let mut fp = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
            weapon_fire(weapon_slot(ped), ped.into(), GPtr::from_raw(fp.as_mut_ptr()).cast(), GPtr::NULL, GPtr::NULL, GPtr::NULL, GPtr::NULL);
        }
        _ => {}
    }
}

/// The "use" part of `ProcessPlayerWeapon` (fire type 5): `WeaponJustDown(NULL)`; the detonator (0x28) fires at the
/// ped's position; night/thermal goggles (0x2C, 0x2D) with no primary task in intelligence +0x10 → a new
/// `CTaskComplexUseGoggles` as primary task 3 and player data +0x85 = 1.
fn ppw_use(ped: Ped, pad: GPtr<u8>) {
    if pad_weapon_just_down(pad, GPtr::NULL) as u8 == 0 {
        return;
    }
    let ty = rd::<i32>(weapon_slot(ped), 0);
    if ty == 0x28 {
        let m = ped.matrix().get();
        let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
        weapon_fire(weapon_slot(ped), ped.into(), pos, pos, GPtr::NULL, GPtr::NULL, GPtr::NULL);
    } else if ty > 0x2B && ty <= 0x2D && rd::<u32>(intel(ped), 0x10) == 0 {
        let t = task_new(0xC);
        let t = if t.is_null() { t } else { use_goggles_ctor(t) };
        TaskManager::from(task_manager(ped)).set_task(t.into(), 3, 0);
        wr::<u8>(player_data(ped), 0x85, 1);
    }
}

/// Reloading (slot state 2) with weapon info flag bit 12: a use-gun task → `ControlGun(ped, target, 4)`; else the
/// crouch reload: ducking with `GetCrouchReloadAnimationID()`, the switch 0x8D2FE8, a duck task not in use by other
/// tasks and that anim not playing → `BlendAnimation(clump, group, id, 4.0)`; standing: anim 0xE2 (flag bit 12) or 0
/// not playing → blend it.
fn ppw_reload(ped: Ped, wi: GPtr<u8>) {
    if rd::<u32>(weapon_slot(ped), 4) != 2 || (rd::<u32>(wi, 0x18) >> 0xC) & 1 == 0 {
        return;
    }
    if !intel_get_task_use_gun(intel(ped)).is_null() {
        use_gun_control_gun(tm_secondary(ped, 0), ped.into(), ped.targeted_object().read().into(), 4);
        return;
    }
    if ped.ped_flags().read().bits() & 0x0400_0000 != 0 {
        if weapon_info_get_crouch_reload_anim_id(wi) != 0
            && g::<u8>(CROUCH_RELOAD_ENABLED).read() != 0
            && !intel_get_task_duck(intel(ped), 1).is_null()
            && duck_is_task_in_use_by_other_tasks(intel_get_task_duck(intel(ped), 1)) == 0
            && clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), weapon_info_get_crouch_reload_anim_id(wi)).is_null()
        {
            let group = rd::<u32>(wi, 0x1C);
            let id = weapon_info_get_crouch_reload_anim_id(wi);
            anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), group, id, f32::from_bits(0x4080_0000));
        }
    } else {
        let id = |wi: GPtr<u8>| if (rd::<u32>(wi, 0x18) >> 0xC) & 1 != 0 { 0xE2 } else { 0 };
        if clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), id(wi)).is_null() {
            anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), rd::<u32>(wi, 0x1C), id(wi), f32::from_bits(0x4080_0000));
        }
    }
}

/// The `test ah, 0x41` / `je` "greater" test of `|(int16) v| > limit`.
fn stick_above(v: u32, limit: f32) -> bool {
    !X87::from_i32(i32::from(v as i16)).fabs().fcom(x(limit)).test_any(0x41)
}

impl TaskSimplePlayerOnFoot {
    /// The aiming part of `ProcessPlayerWeapon` (from 0x686897).
    fn ppw_aim(self, ped: Ped, pad: GPtr<u8>, wi: GPtr<u8>) {
        let target = || ped.targeted_object().get();
        let pd = || player_data(ped);
        let mouse = || g::<u8>(CAMERA_USE_MOUSE_3RD_PERSON).read() != 0;
        let aiming = pad_get_target(pad) != 0
            && rd::<u8>(pd(), 0x20) == (ped.active_weapon_slot().read() as u8)
            && !((ped.move_state().read() as u32) == 7 && rd::<u32>(wi, 0) != 0)
            && camera_using_1st_person_weapon_mode(cam()) == 0;
        if !aiming {
            ppw_not_aiming(ped, pad, wi);
            return;
        }
        let can_aim = rd::<u8>(wi, 0x18) & 1 != 0;
        if can_aim && rd::<u8>(pd(), 0x34) & 8 == 0 {
            if target().is_null() {
                if mouse() {
                    player_clear_weapon_target(ped.into());
                } else if pad_get_enter_targeting(pad) != 0
                    || g::<u8>(CAMERA_JUMPED_OUT_OF_1ST_PERSON).read() != 0
                    || self.frame_counter().read() < g::<u32>(TIMER_FRAME_COUNTER).read().wrapping_sub(1)
                {
                    player_find_weapon_lock_on_target(ped.into());
                }
            } else {
                let lim = g::<f32>(K_AIM_STICK_BREAK).read();
                let moved = stick_above(pad_aim_weapon_left_right(pad, ped.into()) as u32, lim) || stick_above(pad_aim_weapon_up_down(pad, ped.into()) as u32, lim);
                let keep = (!moved || game_logic_is_coop_game_going_on() != 0)
                    && !target().is_null()
                    && g::<u8>(CAMERA_USE_MOUSE_3RD_PERSON).read() != 1
                    && !(is_ped(target().into())
                        && (player_ped_can_be_targetted_vehicle_wise(target().into()) == 0
                            || (localisation_kicking_when_down() == 0 && matches!(rd::<u32>(target().into(), 0x530), 0x36 | 0x37))))
                    && player_does_target_have_to_be_broken(ped.into(), target().into(), weapon_slot(ped)) == 0
                    && (rd::<u8>(ped.ptr(), 0x46C) & 0x40 != 0 || {
                        let ty = rd::<u32>(weapon_slot(ped), 0);
                        rd::<u8>(weapon_info_get(ty as i32, ((ped_get_weapon_skill(ped.into()) as u32) as i32) as u8), 0x18) & 1 != 0
                    });
                if !keep {
                    player_clear_weapon_target(ped.into());
                    or_u32(pd(), 0x34, 8);
                }
                if !target().is_null() {
                    if pad_shift_target_left_just_down(pad) as u8 != 0 {
                        player_find_next_weapon_lock_on_target(ped.into(), target().into(), 1);
                    }
                    if pad_shift_target_right_just_down(pad) != 0 {
                        player_find_next_weapon_lock_on_target(ped.into(), target().into(), 0);
                    }
                }
                let ty = rd::<u32>(weapon_slot(ped), 0);
                let victim = target();
                if rd::<u32>(weapon_info_get(ty as i32, 1), 0) == 1
                    && !victim.is_null()
                    && is_ped(victim.into())
                    && intel_is_in_seeing_range(intel(Ped::from(victim.ptr())), entity_pos(ped.into())) != 0
                    && {
                        let t = PedIntelligence::from(intel(Ped::from(victim.ptr()))).get_active_primary_task();
                        t.is_null() || v_task_type(t) != 0x259
                    }
                {
                    if rd::<u32>(weapon_slot(ped), 0) != 0x17 {
                        ped_say(ped.into(), 0xB0, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
                    }
                    let grp: GPtr<u8> = GPtr::from_addr(ped_groups_get_peds_group(victim.ptr().addr() as u32) as usize);
                    if !grp.is_null() {
                        if ped_groups_are_in_same_group(victim.into(), ped.into()) == 0 {
                            let e = event_new(0x18);
                            let e = if e.is_null() { e } else { event_gun_aimed_at_ctor(e, ped.into()) };
                            let mut ge = [0u32; 0x10];
                            let ge_p: GPtr<u8> = GPtr::from_raw(ge.as_mut_ptr()).cast();
                            event_group_event_ctor(ge_p, victim.into(), e);
                            group_intel_add_event(PedGroupIntelligence::from(grp.byte_add(0x30)), ge_p);
                            event_group_event_dtor(ge_p);
                        }
                    } else {
                        let mut ev = [0u32; 0x10];
                        let ev_p: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
                        event_gun_aimed_at_ctor(ev_p, ped.into());
                        EventGroup::from(intel(Ped::from(victim.ptr())).byte_add(0x68)).add(ev_p.into(), 0);
                        event_gun_aimed_at_dtor(ev_p);
                    }
                }
            }
            if target().is_null() {
                or_u32(pd(), 0x34, 8);
            }
        } else if rd::<u8>(pd(), 0x34) & 8 != 0
            && can_aim
            && (pad_shift_target_left_just_down(pad) as u8 != 0 || pad_shift_target_right_just_down(pad) != 0)
            && !mouse()
        {
            if !target().is_null() {
                if pad_shift_target_left_just_down(pad) as u8 != 0 {
                    player_find_next_weapon_lock_on_target(ped.into(), target().into(), 1);
                }
                if pad_shift_target_right_just_down(pad) != 0 {
                    player_find_next_weapon_lock_on_target(ped.into(), target().into(), 0);
                }
            } else {
                let left = pad_shift_target_left_just_down(pad);
                player_find_next_weapon_lock_on_target(ped.into(), GPtr::NULL, left);
            }
        } else if (rd::<u32>(wi, 0x18) >> 3) & 1 != 0 && target().is_null() && rd::<u8>(pd(), 0x34) & 8 == 0 {
            or_u32(pd(), 0x34, 8);
        } else if mouse() && rd::<u8>(pd(), 0x34) & 8 != 0 {
            player_compute_3rd_person_mouse_target(ped.into(), u32::from(rd::<u32>(wi, 0) != 0));
        }
        if target().is_null() {
            if matches!(rd::<u32>(wi, 0), 0 | 2 | 5) {
                return;
            }
        } else if rd::<u32>(wi, 0) != 0 || ped.ped_flags().read().bits() & 0x0400_0000 != 0 {
            and_u32(pd(), 0x34, !8);
        }
        camera_set_new_player_weapon_mode(cam(), 0x35, 0, 0);
        if !target().is_null() {
            camera_update_aiming_coors(cam(), entity_pos(target().into()));
        } else {
            let m = ped.matrix().get();
            let fwd = [m.forward().x().read(), m.forward().y().read(), m.forward().z().read()];
            let z = x(rd::<f32>(pd(), 0x54)).fsin().fadd_m(fwd[2]);
            let k = g::<f32>(K_FREE_AIM_DISTANCE).read();
            let mut v = [x(fwd[0]).fmul_m(k).to_f32(), x(fwd[1]).fmul_m(k).to_f32(), z.fmul_m(k).to_f32()];
            let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
            vector_add_assign(vp, entity_pos(ped.into()));
            camera_update_aiming_coors(cam(), vp);
        }
        ppw_use_gun_aim(ped);
    }
}

/// No secondary task → a new `CTaskSimpleUseGun(target, (0, 0, 0), 1, 1, false)` as secondary 0; else, with a use-gun
/// task, the secondary's `ControlGun(ped, target, 1)`.
fn ppw_use_gun_aim(ped: Ped) {
    if tm_secondary(ped, 0).is_null() {
        let t = task_new(0x3C);
        let t = if t.is_null() { t } else { use_gun_ctor(t, ped.targeted_object().read().into(), 0, 0, 0, 1, 1, 0) };
        TaskManager::from(task_manager(ped)).set_task_secondary(t.into(), 0);
    } else if !intel_get_task_use_gun(intel(ped)).is_null() {
        use_gun_control_gun(tm_secondary(ped, 0), ped.into(), ped.targeted_object().read().into(), 1);
    }
}

/// Not aiming (from 0x686EBC).
fn ppw_not_aiming(ped: Ped, pad: GPtr<u8>, wi: GPtr<u8>) {
    let pd = || player_data(ped);
    let target = || ped.targeted_object().get();
    if (pad_get_target(pad) != 0 || ped.attached_to().is_some())
        && rd::<u8>(pd(), 0x20) == (ped.active_weapon_slot().read() as u8)
        && (ped.move_state().read() as u32) != 7
        && camera_using_1st_person_weapon_mode(cam()) != 0
    {
        ppw_use_gun_aim(ped);
        return;
    }
    if (!target().is_null() || rd::<u8>(pd(), 0x34) & 8 != 0) && !intel_get_task_fighting(intel(ped)).is_null() {
        let cmd = if x(rd::<f32>(pd(), 0x10)).fcom(x(g::<f32>(K_FIGHT_FORWARD).read())).test_parity(5) { 0xF } else { 0x10 };
        fight_control_fight(intel_get_task_fighting(intel(ped)), GPtr::NULL, cmd);
    }
    if !intel_get_task_use_gun(intel(ped)).is_null() {
        let strafe = pad_get_weapon(pad, GPtr::NULL) == 0 && {
            let pos = g::<f32>(K_WALK_STICK_POS).read();
            let neg = g::<f32>(K_WALK_STICK_NEG).read();
            let above = |v: u32| !X87::from_i32(i32::from(v as i16)).fcom(x(pos)).test_any(0x41);
            let below = |v: u32| !X87::from_i32(i32::from(v as i16)).fcom(x(neg)).test_parity(5);
            above(pad_get_ped_walk_up_down(pad) as u32)
                || below(pad_get_ped_walk_up_down(pad) as u32)
                || above(pad_get_ped_walk_left_right(pad) as u32)
                || below(pad_get_ped_walk_left_right(pad) as u32)
        };
        if strafe {
            use_gun_control_gun(intel_get_task_use_gun(intel(ped)), ped.into(), target().into(), 7);
        } else {
            TaskSimpleUseGun::from(intel_get_task_use_gun(intel(ped))).player_passive_control_gun();
        }
        if (rd::<u32>(wi, 0x18) >> 1) & 1 == 0 {
            let c = CAMERA_CAM0_MODE + usize::from(g::<u8>(CAMERA_ACTIVE_CAM).read()) * 0x238;
            if g::<u16>(c).read() == 4 {
                let a = x(g::<f32>(c + 0x184).read()).fchs().fpatan(x(g::<f32>(c + 0x188).read()));
                ped.aiming_rotation().write(a.to_f32());
            }
        }
        if !target().is_null() || rd::<u8>(pd(), 0x34) & 8 != 0 {
            use_gun_abort_ik(intel_get_task_use_gun(intel(ped)), ped.into());
        }
    }
    if !target().is_null() {
        player_clear_weapon_target(ped.into());
    }
    player_clear_3rd_person_mouse_target(ped.into());
    and_u32(pd(), 0x34, !8);
}

impl TaskSimplePlayerOnFoot {
    /// The look-at part of `ProcessPlayerWeapon` (from 0x6870FC).
    fn ppw_look(self, ped: Ped, wi: GPtr<u8>) {
        let pd = player_data(ped);
        let has = u32::from(ped.targeted_object().is_some()) << 2;
        wr::<u32>(pd, 0x34, (rd::<u32>(pd, 0x34) & !4) | has);
        let t = ped.targeted_object().get();
        let mut abort_check = t.is_null();
        if !t.is_null() {
            let special = is_ped(t.into()) && (rd::<u32>(t.ptr(), 0x474) & 0x10_0000 != 0 || rd::<u32>(t.ptr(), 0x530) == 0x37);
            let look = if rd::<u32>(wi, 0) == 0 && (intel_get_task_fighting(intel(ped)).is_null() || special) {
                true
            } else {
                ped.ped_flags().read().bits() & 0x0400_0000 == 0 && (rd::<u32>(wi, 0x18) >> 1) & 1 != 0
            };
            abort_check = true;
            if look {
                let (pp, tp) = (entity_pos(ped.into()), entity_pos(t.into()));
                let d = [
                    x(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32(),
                    x(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32(),
                    x(rd::<f32>(tp, 8)).fsub_m(rd::<f32>(pp, 8)).to_f32(),
                ];
                let mut top = [0u32; 3];
                let up = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.into(), GPtr::<u8>::cast::<f32>(GPtr::from_raw(top.as_mut_ptr()).cast())));
                let dot = x(d[2]).fmul_m(rd::<f32>(up, 8)).fadd(x(d[1]).fmul_m(rd::<f32>(up, 4))).fadd(x(d[0]).fmul_m(rd::<f32>(up, 0)));
                if !dot.fcom(x(g::<f32>(K_ZERO_F32).read())).test_any(0x41) {
                    abort_check = false;
                    let ik = GPtr::from_addr(IK_CHAIN_MAN);
                    if ik_is_looking(ik, ped.into()) == 0 || ik_get_look_at_entity(ik, ped.into()) != t.ptr() {
                        let bone = if is_ped(t.into()) { 5 } else { -1 };
                        ik_look_at(ik, GPtr::from_addr(S_PROC_PLYR_WEAPON as usize), ped.into(), t.into(), 9_999_999, (bone as u32) as i32, GPtr::NULL, 0, f32::from_bits(0x3E80_0000), 500, 3, 0);
                    }
                }
            }
        }
        if abort_check {
            let ik = GPtr::from_addr(IK_CHAIN_MAN);
            if !self.looking_at_entity().get().is_null()
                && ik_is_looking(ik, ped.into()) != 0
                && ik_get_look_at_entity(ik, ped.into()) == self.looking_at_entity().read()
            {
                ik_abort_look_at(ik, ped.into(), 250);
            }
        }
        self.looking_at_entity().write(t.into());
    }
}

#[hook]
impl TaskSimplePlayerOnFoot {
    /// `CTaskSimplePlayerOnFoot::ProcessPlayerWeapon(CPlayerPed*)` (0x6859A0, thiscall, `ret 4`). x87 (FSIN, FPATAN).
    ///
    /// `wi` = `GetWeaponInfo(current type, GetWeaponSkill())`. Player data +0x34 bit 2 with no lock target (+0x71C) →
    /// `ClearPlayerWeaponMode`, `ClearCrossHair(+0x598)`. Accuracy +0x71A = 95 with `wi` flag bit 0, else 100.
    /// `WeaponJustDown(ped)` with a lock target or (mouse 3rd person 0xB6EC2E and +0x79C) → `PlayerHasJustAttackedSomeone`.
    ///
    /// 1st-person weapons (`wi` flag bit 2) without a fire (+0x730): entering targeting (`GetEnterTargeting`, 0xB6F048, or
    /// `GetTarget` with this +0xC below the frame counter - 1) → `SetNewPlayerWeaponMode` 8 (0x23), 0x33 (0x24; player data
    /// +0x94 = now, +0x98 = 0), 7 (0x22), 0x2E (0x2B) or 0x22, `SetPedState(0xC)`, done; else, not in 1st-person mode and one
    /// of those four weapons → `PlayerPassiveControlGun`, player data +0x34 bit 2 cleared, done. Others: no `GetTarget` with
    /// weapon 0x24 → player data +0x94 = +0x98 = 0.
    ///
    /// Then by fire type (`wi` +0): 0 melee (stealth kill with a damage event on the stack, `CTaskSimpleFight` creation or
    /// `ControlFight`), 5 use (detonator `Fire`, goggles task), else the ranged control (`CTaskSimpleUseGun` /
    /// `CTaskSimpleThrowProjectile` creation, `MakeAbortable`, `ControlGun`, `ControlThrow`, camera `Fire`); then the
    /// reload animations; the aiming (lock-on, breaking the lock, shifting targets, gun-aimed-at events, aiming
    /// coordinates, the use-gun task) or not-aiming control; then player data +0x34 bit 2 = has a lock target, the IK look
    /// at the target ("ProcPlyrWeapon", bone 5 for peds) or the abort of the previous look (this +0x18), this +0x18 = the
    /// target. See the helper functions for each part; byte commands go to their callees zero-extended (the original
    /// passes them over uninitialised stack dwords).
    #[hook(addr = 0x6859a0, conv = thiscall, name = "CTaskSimplePlayerOnFoot::ProcessPlayerWeapon", expect = "6A FF 68 CE 6B 84 00",
           route = "L2", hazards = "x87-transcendental,uninit-locals,heap-writes", recs = "grove-walk,weapon-combat",
           note = "byte commands over uninitialised stack dwords (upper bytes) to MeleeAttackJustDown, ControlFight and the UseGun constructor; the stealth-kill CEventDamage (0x44) and damage calculator and the gun-aimed-at events live on the Rust stack; the chunk at 0x6860AD is a no-CD fragment (movsx of the slot)")]
    pub fn process_player_weapon(self, ped: Ped) {
        let pad = player_get_pad(ped.into());
        let ty = rd::<u32>(weapon_slot(ped), 0);
        let wi = weapon_info_get(ty as i32, ((ped_get_weapon_skill(ped.into()) as u32) as i32) as u8);
        let pd = || player_data(ped);
        if rd::<u8>(pd(), 0x34) & 4 != 0 && !ped.targeted_object().is_some() {
            camera_clear_player_weapon_mode(cam());
            weapon_effects_clear_cross_hair(ped.ped_type().read() as u32);
        }
        ped.weapon_accuracy().write(if rd::<u8>(wi, 0x18) & 1 != 0 { 0x5F } else { 0x64 });
        if pad_weapon_just_down(pad, ped.into()) as u8 != 0
            && (ped.targeted_object().bits().read() != 0 || (g::<u8>(CAMERA_USE_MOUSE_3RD_PERSON).read() != 0 && rd::<u32>(ped.ptr(), 0x79C) != 0))
        {
            player_has_just_attacked_someone(ped.into());
        }
        if ped.fire().bits().read() == 0 && (rd::<u32>(wi, 0x18) >> 2) & 1 != 0 {
            let enter = pad_get_enter_targeting(pad) != 0
                || g::<u8>(CAMERA_JUMPED_OUT_OF_1ST_PERSON).read() != 0
                || (pad_get_target(pad) != 0 && self.frame_counter().read() < g::<u32>(TIMER_FRAME_COUNTER).read().wrapping_sub(1));
            if enter {
                let mode = match rd::<u32>(weapon_slot(ped), 0) {
                    0x23 => 8,
                    0x24 => {
                        wr::<u32>(pd(), 0x94, g::<u32>(TIMER_TIME_MS).read());
                        wr::<u32>(pd(), 0x98, 0);
                        0x33
                    }
                    0x22 => 7,
                    0x2B => 0x2E,
                    _ => 0x22,
                };
                camera_set_new_player_weapon_mode(cam(), mode, 0, 0);
                ped_set_ped_state(ped.into(), 0xC);
                return;
            }
            if camera_using_1st_person_weapon_mode(cam()) == 0 && matches!(rd::<u32>(weapon_slot(ped), 0), 0x23 | 0x24 | 0x22 | 0x2B) {
                if !intel_get_task_use_gun(intel(ped)).is_null() {
                    TaskSimpleUseGun::from(intel_get_task_use_gun(intel(ped))).player_passive_control_gun();
                }
                and_u32(pd(), 0x34, !4);
                return;
            }
        } else if pad_get_target(pad) == 0 && rd::<u32>(weapon_slot(ped), 0) == 0x24 {
            wr::<u32>(pd(), 0x94, 0);
            wr::<u32>(pd(), 0x98, 0);
        }
        match rd::<u32>(wi, 0) {
            0 => self.ppw_melee(ped, pad, wi),
            5 => ppw_use(ped, pad),
            _ => ppw_gun(ped, pad, wi),
        }
        ppw_reload(ped, wi);
        self.ppw_aim(ped, pad, wi);
        self.ppw_look(ped, wi);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PROCESS_PLAYER_WEAPON,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PLAYER_CONTROL_FIGHTER,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PLAYER_CONTROL_ZELDA_WEAPON,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PLAYER_CONTROL_DUCKED,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PROCESS_PED,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PLAYER_CONTROL_ZELDA,
    HOOK_TASK_SIMPLE_PLAYER_ON_FOOT_PLAY_IDLE_ANIMATIONS,
];
