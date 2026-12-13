//! Hand-ported `CTaskSimpleUseGun` (PORT-AI-2, helper A). Ported from the 1.0 US bytes (the exe wins over gta-reversed and the specs).
//! Every call to another catalogued function goes through `orig!` at the original address; task objects
//! keep their original vtables and come from the original task pool (`common::task_new`).
//!
//! Field map (this): +8 finished, +9 in control, +0xA has move control, +0xB has fired, +0xC LOS blocked,
//! +0xD fire right (bit 0) / left (bit 1) this frame, +0xE skip aim, +0xF next command (i8), +0x10 last
//! command (i8), +0x14/+0x18 move command, +0x1C target entity, +0x20 target position, +0x2C anim,
//! +0x30 weapon info, +0x34 burst length (u16), +0x36 burst shots (i16), +0x38 countdown frames,
//! +0x39 arm IK in use, +0x3A look IK in use, +0x3B "aim immediately" flag.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_anim::bindings::{pedik_point_gun_at_position as ug_pedik_point_gun_at_position, pedik_point_gun_in_direction as ug_pedik_point_gun_in_direction};
use sa_core::{hook, orig};

use crate::be_hit::melee_hit_offsets;
use crate::common::*;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_anim::views::AnimBlendAssociation;
use sa_anim::views::PedIkFlags;
use sa_anim::views::AnimFlags;
use sa_core::rdata::ZERO;
use sa_core::rdata::NINE_TENTHS;
use sa_core::rdata::PI;
use sa_core::rdata::ONE;
use sa_core::rdata::FIFTY;
use sa_core::rdata::MINUS_FOUR_FIFTHS;
use sa_core::rdata::MINUS_PI;
use sa_core::rdata::NINETEEN_TWENTIETHS;
use sa_core::rdata::MINUS_THREE_QUARTERS;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::MINUS_FIFTY;
use sa_core::rdata::ZERO_DOUBLE;
use sa_core::rdata::MINUS_EIGHT_AT_85B320;
use sa_core::rdata::ZERO_POINT_99;
use sa_core::rdata::ZERO_POINT_98;
use sa_core::rdata::TWO_POINT_0071287;
use sa_core::rdata::MINUS_TWO_POINT_268928;
use sa_core::rdata::ZERO_POINT_69813174;
use sa_core::rdata::THREE_TWENTIETHS_AT_86D628;
use sa_core::rdata::EIGHT_FIFTIETHS;

/// `TheCamera` (CCamera)
const THE_CAMERA: usize = 0xB6F028;
/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;
/// `CDefaultAnimCallback::DefaultAnimCB`
const DEFAULT_ANIM_CB: u32 = 0x4D1390;
/// `CTaskSimpleUseGun::FinishGunAnimCB` (passed as the original address)
const FINISH_GUN_ANIM_CB: u32 = 0x61F3A0;
/// -4.0f
const MINUS_FOUR: u32 = 0xC080_0000;
/// 8.0f
const EIGHT: u32 = 0x4100_0000;

use sa_world::bindings::anim_blend_animation as ug_blend_animation;
use sa_anim::bindings::anim_set_delete_callback as ug_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback as ug_set_finish_callback;
use sa_anim::bindings::assoc_start as ug_assoc_start;
use sa_core::bindings::clump_get_association as ug_clump_get_association;
use crate::bindings::duck_is_task_in_use_by_other_tasks as ug_duck_in_use_by_other_tasks;
use crate::bindings::fight_6240b0 as ug_fight_6240b0;
use crate::bindings::fight_ctor as ug_fight_ctor;
use crate::bindings::fight_dtor_orig as ug_fight_dtor;
use sa_anim::bindings::ik_abort_look_at as ug_ik_abort_look_at;
use crate::bindings::ik_abort_point_arm as ug_ik_abort_point_arm;
use crate::bindings::ik_is_arm_pointing as ug_ik_is_arm_pointing;
use sa_world::bindings::ped_set_move_state as ug_ped_set_move_state;
use crate::bindings::ug_abort_ik_orig;
use sa_world::bindings::entity_clean_up_old_reference as ug_clean_up_old_reference;
use sa_world::bindings::entity_register_reference as ug_register_reference;
use sa_core::bindings::get_weapon_info as ug_get_weapon_info;
use sa_core::bindings::intel_get_task_use_gun as ug_get_task_use_gun;
use sa_core::bindings::matrix_mul_vec as ug_matrix_mul_vector;
use sa_core::bindings::ped_is_alive as ug_ped_is_alive;
use sa_core::bindings::tm_get_simplest_active_task as ug_get_simplest_active_task;
use sa_core::bindings::vector_normalise as ug_vector_normalise;
use sa_stream::bindings::ped_is_player as ug_ped_is_player;
use sa_world::bindings::get_pad_from_player as ug_player_get_pad;
use sa_world::bindings::ik_is_looking as ug_ik_is_looking;
use sa_world::bindings::intel_get_task_duck as ug_get_task_duck;
use sa_world::bindings::pad_get_ped_walk_left_right as ug_pad_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down as ug_pad_walk_up_down;
use sa_core::bindings::ped_get_bone_position as ug_ped_get_bone_position;
use sa_core::bindings::ped_get_transformed_bone_position as ug_ped_get_transformed_bone_position;
use sa_world::bindings::ped_get_weapon_skill as ug_ped_get_weapon_skill;
use crate::bindings::task_simple_ctor as ug_task_simple_ctor;
use crate::bindings::task_simple_dtor as ug_task_simple_dtor;
use sa_world::bindings::vector_add as ug_vector_add;
use sa_world::bindings::vector_sub as ug_vector_sub;
use sa_world::bindings::vector_sub_assign as ug_vector_sub_assign;
use crate::bindings::weapon_fire as ug_weapon_fire;
use sa_anim::bindings::assoc_set_current_time as ug_set_current_time;
use sa_world::bindings::add_animation as ug_add_animation;
use sa_world::bindings::get_at_direction as ug_get_at_direction;
use sa_world::bindings::ped_do_gun_flash as ug_ped_do_gun_flash;
use sa_world::bindings::ped_say as ug_ped_say;
use crate::bindings::ik_point_arm as ug_ik_point_arm;
use sa_world::bindings::camera_find_3rd_person_cam_target_vector as ug_find_3rd_person_cam_target_vector;
use sa_world::bindings::ik_look_at as ug_ik_look_at;
use crate::bindings::duck_force_stop_move as ug_duck_force_stop_move;
orig! {
    /// `IKChainManager_c::IsFacingTarget(ped, slot)` (0x618330)
    fn ug_ik_is_facing_target(m: GPtr<u8>, ped: Ped, slot: i32) -> u8 = thiscall 0x618330 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn ug_v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(ped, priority, event)` (vtable +0x18)
    fn ug_v_make_abortable(t: GPtr<u8>, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CWeaponInfo::GetAnimLoopStart(bool duck)` (0x608F00, result in ST0)
    fn ug_wi_loop_start(wi: GPtr<u8>, duck: u32) -> f64 = thiscall 0x608F00 => unported;
    /// `CWeaponInfo::GetAnimLoopEnd(bool duck)` (0x608F20, result in ST0)
    fn ug_wi_loop_end(wi: GPtr<u8>, duck: u32) -> f64 = thiscall 0x608F20 => unported;
    /// `CWeaponInfo::GetAnimLoopFire(bool duck)` (0x61C150, result in ST0)
    fn ug_wi_loop_fire(wi: GPtr<u8>, duck: u32) -> f64 = thiscall 0x61C150 => unported;
    /// `CTaskSimpleDuck::StopFireGun()` (0x61C420)
    fn ug_duck_stop_fire_gun(d: GPtr<u8>) -> u8 = thiscall 0x61C420 => unported;
}

use sa_anim::ik::ik_chain_man as ik;

use sa_core::field::gx as cf;

use sa_world::world::common::entity_pos as ent_pos;
use crate::views::TaskManager;
use crate::views::{PedIntelligence, TaskSimpleUseGun, TaskSimpleUseGunFlags};
    use sa_anim::views::PedIk;
use sa_world::views::{Ped, PedFlags3};
use sa_core::rdata;

/// Bit 26 of `ped+0x46C` (`bIsDucking`) as 0/1.
fn ducking(ped: Ped) -> u32 {
    (ped.ped_flags().read().bits() >> 26) & 1
}

/// The active weapon (`ped+0x5A0 + 0x1C * (i8)ped+0x718`).
fn active_weapon(ped: Ped) -> GPtr<u8> {
    ped.ptr().byte_add(0x5A0 + 0x1C * ped.active_weapon_slot().read() as isize)
}

/// `fld v; fcomp 0.0; test ah, 0x44; jp`: true unless `v == 0.0` (NaN counts as non-zero).
fn nonzero(v: f32) -> bool {
    x(v).fcom(X87::from_f32(ZERO.get())).test_parity(0x44)
}

fn wi_flags(this: GPtr<u8>) -> u32 {
    rd::<u32>(rd::<GPtr<u8>>(this, 0x30), 0x18)
}

#[hook]
impl TaskSimpleUseGun {
    /// `CTaskSimpleUseGun::CTaskSimpleUseGun(CEntity* target, CVector pos, uint8 cmd, uint16 burst, bool aimImmediate)`
    /// (0x61DE60, `ret 0x1C`): simple-task base, vtable 0x86D724, flags cleared (+9 in control = 1), +0xF = cmd,
    /// +0x10 = 0xFF, target registered at +0x1C, +0x20 = pos, +0x34 = burst, +0x38 = 0xFF, +0x3B = aimImmediate.
    #[hook(addr = 0x61DE60, conv = thiscall, name = "CTaskSimpleUseGun::Constructor", expect = "6A FF 68 D8 F3 83 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, target: GPtr<u8>, px: u32, py: u32, pz: u32, cmd: u32, burst: u32, aim_immediate: u32) -> GPtr<u8> {
        ug_task_simple_ctor(self.into());
        self.next_cmd().write(cmd as u8);
        self.vtable().write(0x86D724);
        self.is_finished().write_raw(0);
        self.is_in_control().write_raw(1);
        self.has_move_control().write_raw(0);
        self.has_fired_gun().write_raw(0);
        self.is_los_blocked().write_raw(0);
        self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(0));
        self.skip_aim().write_raw(0);
        self.last_cmd().write(0xFF);
        self.move_cmd().x().write(f32::from_bits(0));
        self.move_cmd().y().write(f32::from_bits(0));
        self.target_entity().set_raw(target);
        if !target.is_null() {
            ug_register_reference(target.into(), self.ptr().byte_add(0x1C));
        }
        self.target_pos().x().write(f32::from_bits(px));
        self.target_pos().y().write(f32::from_bits(py));
        self.target_pos().z().write(f32::from_bits(pz));
        self.burst_length().write(burst as u16);
        self.anim().clear();
        self.weapon_info().clear();
        self.burst_shots().write(0);
        self.is_arm_ik_in_use().write_raw(0);
        self.is_look_ik_in_use().write_raw(0);
        self.is_aim_immediate().write_raw(aim_immediate as u8);
        self.count_down_frames().write(0xFF);
        self.into()
    }

    /// `CTaskSimpleUseGun::GetTaskType` (0x61DF20): `mov eax, 0x3F9; ret` -> 1017.
    #[hook(addr = 0x61DF20, conv = thiscall, name = "CTaskSimpleUseGun::GetTaskType", expect = "B8 F9 03 00 00")]
    pub fn get_task_type(self) -> u32 {
        0x3F9
    }

    /// `CTaskSimpleUseGun::~CTaskSimpleUseGun` complete destructor (0x61DF30): vtable 0x86D724, releases the
    /// target reference, resets the anim's delete callback to the default one, then the simple-task base.
    #[hook(addr = 0x61DF30, conv = thiscall, name = "CTaskSimpleUseGun::Destructor", expect = "6A FF 68 F8 F3 83 00")]
    pub fn destructor(self) {
        self.vtable().write(0x86D724);
        let t = GPtr::<u8>::from(self.target_entity().read());
        if !t.is_null() {
            ug_clean_up_old_reference(t.into(), self.ptr().byte_add(0x1C));
        }
        let a = self.anim().get();
        if !a.is_null() {
            ug_set_delete_callback(a.into(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        ug_task_simple_dtor(self.into());
    }

    /// `CTaskSimpleUseGun::AbortIK(CPed*)` (0x61DFA0): with arm IK in use, aborts arm 0 and arm 1 pointing
    /// (blend 250) where pointing and clears +0x39; with look IK, aborts the look-at and clears +0x3A; always
    /// clears bit 4 of `ped+0x528`.
    #[hook(addr = 0x61DFA0, conv = thiscall, name = "CTaskSimpleUseGun::AbortIK", expect = "56 8B 74 24 08")]
    pub fn abort_ik(self, ped: Ped) {
        if self.is_arm_ik_in_use().read_raw() != 0 {
            if ug_ik_is_arm_pointing(ik(), 0, ped.into()) != 0 {
                ug_ik_abort_point_arm(ik(), 0, ped.into(), 0xFA);
            }
            if ug_ik_is_arm_pointing(ik(), 1, ped.into()) != 0 {
                ug_ik_abort_point_arm(ik(), 1, ped.into(), 0xFA);
            }
            self.is_arm_ik_in_use().write_raw(0);
        }
        if self.is_look_ik_in_use().read_raw() != 0 {
            if ug_ik_is_looking(ik(), ped.into()) != 0 {
                ug_ik_abort_look_at(ik(), ped.into(), 0xFA);
            }
            self.is_look_ik_in_use().write_raw(0);
        }
        ped.ped_ik().flags().update(|f| f - PedIkFlags::EVERYTHING_USED);
    }

    /// `CTaskSimpleUseGun::ControlGun(CPed*, CEntity* target, int8 cmd)` (0x61E040, `ret 0xC`): +9 = 1; a new
    /// target replaces the registered one and resets the IK (`AbortIK`, +0x39 = +0x3A = 0); a higher command
    /// (signed) replaces +0xF. Returns true.
    #[hook(addr = 0x61E040, conv = thiscall, name = "CTaskSimpleUseGun::ControlGun", expect = "55 8B 6C 24 0C")]
    pub fn control_gun(self, ped: Ped, target: GPtr<u8>, cmd: u32) -> u8 {
        let old = GPtr::<u8>::from(self.target_entity().read());
        self.is_in_control().write_raw(1);
        if target != old {
            if !old.is_null() {
                ug_clean_up_old_reference(old.into(), self.ptr().byte_add(0x1C));
            }
            self.target_entity().set_raw(target);
            if !target.is_null() {
                ug_register_reference(target.into(), self.ptr().byte_add(0x1C));
            }
            ug_abort_ik_orig(self.into(), ped.into());
            self.is_arm_ik_in_use().write_raw(0);
            self.is_look_ik_in_use().write_raw(0);
        }
        if cmd as i8 > (self.next_cmd().read() as i8) {
            self.next_cmd().write(cmd as u8);
        }
        1
    }

    /// `CTaskSimpleUseGun::PlayerPassiveControlGun()` (0x61E0A0): +9 = 1; when both commands (signed) are
    /// below FIRE, +0xF = END_LEISURE (6) and true, else false.
    #[hook(addr = 0x61E0A0, conv = thiscall, name = "CTaskSimpleUseGun::PlayerPassiveControlGun", expect = "8A 51 10 B0 02")]
    pub fn player_passive_control_gun(self) -> u8 {
        let last = self.last_cmd().read() as i8;
        self.is_in_control().write_raw(1);
        if last < 2 && (self.next_cmd().read() as i8) < 2 {
            self.next_cmd().write(6);
            return 1;
        }
        0
    }

    /// `CTaskSimpleUseGun::ControlGunMove(const CVector2D*)` (0x61E0C0, `ret 4`): each move component (y first,
    /// then x) moves towards the input by at most `ts * 0.07`: above `cur + t` -> `cur + t`, below `cur - t`
    /// -> `cur - t`, else (NaN too) the input copied. +0xA = 1. With the option `GunMoveTimeStep` off, `ts` is
    /// `sa_types::GUN_MOVE_FIXED_TIME_STEP` instead of `CTimer::ms_fTimeStep`.
    #[hook(addr = 0x61E0C0, conv = thiscall, name = "CTaskSimpleUseGun::ControlGunMove", expect = "D9 05 5C CB B7 00")]
    pub fn control_gun_move(self, mv: GPtr<u8>) {
        let ts = if sa_core::options::enabled(sa_core::options::Feature::GunMoveTimeStep) {
            cf(TIME_STEP)
        } else {
            x(sa_types::GUN_MOVE_FIXED_TIME_STEP)
        };
        let t = ts.fmul_m(rdata::SEVEN_HUNDREDTHS.get());
        for (src, dst) in [(4isize, 0x18isize), (0, 0x14)] {
            let d = x(rd::<f32>(mv, src)).fsub_m(rd::<f32>(self.ptr(), dst));
            if !d.fcom(t).test_any(0x41) {
                wr::<f32>(self.ptr(), dst, f32_of(t.fadd_m(rd::<f32>(self.ptr(), dst))));
            } else if !d.fcom(t.fchs()).test_parity(5) {
                wr::<f32>(self.ptr(), dst, f32_of(x(rd::<f32>(self.ptr(), dst)).fsub(t)));
            } else {
                wr::<u32>(self.ptr(), dst, rd::<u32>(mv, src));
            }
            if dst == 0x14 {
                self.has_move_control().write_raw(1);
            }
        }
    }
}

/// `CTaskSimpleUseGun::RequirePistolWhip(CPed*, CEntity* target)` (0x61E200, static cdecl): with the ped's
/// own use-gun task already pistol-whipping, false. Candidates: the target when it is a ped (only it), else
/// the ped intelligence's 16 scanned entities (+0x130). A candidate qualifies when alive, its bone 5 is
/// above the ped (z strictly, and below z + 1.5), the ped is not ducking (target flag 0x100000 of +0x474)
/// or its simplest active task is 0xCD, it is in front (forward dot > 0), within 2D distance < [0x8D2E68]
/// and `|right dot| / forward dot < [0x8D2E6C]`. The forward dot is stored into the caller's ped argument
/// slot (the original reuses it as a temporary).
#[hook(addr = 0x61E200, conv = cdecl, name = "CTaskSimpleUseGun::RequirePistolWhip", expect = "83 EC 10 8B 44 24 18")]
pub fn use_gun_require_pistol_whip(ped: Ped, target: GPtr<u8>) -> u8 {
    let entity = Entity::from(target);
    let intel = PedIntelligence::from(ped.intelligence().read());
    let mut cand = GPtr::<u8>::NULL;
    let mut i: i32 = 0;
    if !target.is_null() && entity.info().kind().get() == 3 {
        cand = target;
        i = 0xF;
    }
    let task = ug_get_task_use_gun(intel.into());
    if !task.is_null() && TaskSimpleUseGun::from(task).last_cmd().read() == 5 {
        return 0;
    }
    if i >= 0x10 {
        return 0;
    }
    loop {
        'cand: {
            if cand.is_null() {
                let e = rd::<GPtr<u8>>(intel.ptr(), 0x130 + 4 * i as isize);
                if e.is_null() {
                    break 'cand;
                }
                cand = e;
            }
            let mut bone = [0f32; 3];
            let bp: GPtr<u8> = GPtr::from_raw(&mut bone as *mut [f32; 3]).cast();
            ug_ped_get_bone_position(cand, bp, 5, 0);
            if ug_ped_is_alive(cand) as u8 == 0 {
                break 'cand;
            }
            let pp = ent_pos(ped.into());
            if x(rd::<f32>(bp, 8)).fcom(x(rd::<f32>(pp, 8))).test_any(0x41) {
                break 'cand;
            }
            if x(rd::<f32>(pp, 8))
                .fadd_m(rdata::ONE_AND_A_HALF.get())
                .fcom(x(rd::<f32>(bp, 8)))
                .test_any(0x41)
            {
                break 'cand;
            }
            if rd::<u32>(cand, 0x474) & 0x100000 != 0 {
                let t = ug_get_simplest_active_task(ped.intelligence().read().byte_add(4));
                if ug_v_get_task_type(t) != 0xCD {
                    break 'cand;
                }
            }
            let m = ped.matrix().get();
            let (pp, cp) = (ent_pos(ped.into()), ent_pos(cand));
            let dx = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pp, 4));
            let dz = x(rd::<f32>(cp, 8)).fsub_m(rd::<f32>(pp, 8));
            let fwd = dz
                .fmul_m(m.forward().z().read())
                .fadd(dy.fmul_m(m.forward().y().read()))
                .fadd(dx.fmul_m(m.forward().x().read()));
            // fst dword [esp+0x24]: the caller's ped argument slot
            let fwd_stored = f32_of(fwd);
            if fwd.fcom(X87::from_f32(ZERO.get())).test_any(0x41) {
                break 'cand;
            }
            let (pp, cp) = (ent_pos(ped.into()), ent_pos(cand));
            let dx = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pp, 4));
            let d2 = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt();
            if d2.fcom(cf(0x8D2E68)).test_parity(5) {
                break 'cand;
            }
            let (pp, cp) = (ent_pos(ped.into()), ent_pos(cand));
            let dx = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pp, 4));
            let dz = x(rd::<f32>(cp, 8)).fsub_m(rd::<f32>(pp, 8));
            let r = dz
                .fmul_m(m.right().z().read())
                .fadd(dy.fmul_m(m.right().y().read()))
                .fadd(dx.fmul_m(m.right().x().read()));
            let q = X87::from_f64_exact(r.to_f64().abs()).fdiv_m(fwd_stored);
            if !q.fcom(cf(0x8D2E6C)).test_parity(5) {
                return 1;
            }
        }
        cand = GPtr::NULL;
        i += 1;
        if i >= 0x10 {
            return 0;
        }
    }
}

#[hook]
impl TaskSimpleUseGun {
    /// `CTaskSimpleUseGun::SetMoveAnim(CPed*)` (0x61E3F0, `ret 4`). Looks up the move anims 0x31..0x35 first.
    /// Ducking: forces the duck task to stop moving while FIRE/FIREBURST/RELOAD, clears the move command and
    /// +0xA. Otherwise `sum = |y| + |x|` of the move command (0 without move control or for FIRE without
    /// weapon flag 0x20), `len = sqrt(x² + y²)`. `sum < 0.1`: blends the idle (aim-with-arm: SetMoveState(1)
    /// and anim 0xBE (ped types 6..15) or the group's 3; else 0x31 from group 0), stops the four strafe anims
    /// (PLAYING off; restarted at 0 once the new anim is above 0.95), clears the move command and +0xA.
    /// Moving with aim-with-arm: one of the strafe anims 0x35/0x33/0x34/0x32 by the command, SetMoveState(0).
    /// Moving otherwise: fades anim 0x31, then blends the strafe anims by the normalised command (speed
    /// `wi+0x3C * len`); a running AIM anim with flag 0x10 clear is blended out. The 0x32 association is kept
    /// in the caller's ped argument slot (the original reuses it as a local).
    #[hook(addr = 0x61E3F0, conv = thiscall, name = "CTaskSimpleUseGun::SetMoveAnim", expect = "83 EC 14 53 55")]
    pub fn set_move_anim(self, ped: Ped) {
        let a31 = ug_clump_get_association(ped.rw_object().read(), 0x31);
        let mut a32 = ug_clump_get_association(ped.rw_object().read(), 0x32);
        let mut a33 = ug_clump_get_association(ped.rw_object().read(), 0x33);
        let mut a34 = ug_clump_get_association(ped.rw_object().read(), 0x34);
        let mut a35 = ug_clump_get_association(ped.rw_object().read(), 0x35);
        if ped.ped_flags().read().bits() & 0x400_0000 != 0 {
            let duck = ug_get_task_duck(ped.intelligence().read(), 1);
            if !duck.is_null() {
                let c = self.last_cmd().read();
                if c == 2 || c == 3 || c == 4 {
                    ug_duck_force_stop_move(duck);
                }
            }
            self.move_cmd().x().write(f32::from_bits(0));
            self.move_cmd().y().write(f32::from_bits(0));
            self.has_move_control().write_raw(0);
            return;
        }
        let compute = self.has_move_control().read_raw() != 0 && (self.last_cmd().read() != 2 || wi_flags(self.into()) & 0x20 != 0);
        let (sum, len) = if compute {
            let ay = X87::from_f64_exact(x(self.move_cmd().y().read()).to_f64().abs());
            let ax = X87::from_f64_exact(x(self.move_cmd().x().read()).to_f64().abs());
            let sum = ay.fadd(ax);
            let (vy, vx) = (x(self.move_cmd().y().read()), x(self.move_cmd().x().read()));
            let l = vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt();
            (sum, f32_of(l))
        } else {
            (X87::from_f32(ZERO.get()), 0.0f32)
        };
        let mut l20: u32 = 0x3F80_0000;
        if !sum.fcom(cf(0x858B1C)).test_parity(5) {
            // sum < 0.1: stop
            let anim = if wi_flags(self.into()) & 2 != 0 {
                ug_ped_set_move_state(ped.into(), 1);
                let t = ped.ped_type().read();
                if (7..=0xF).contains(&t) || t == 6 {
                    ug_blend_animation(ped.rw_object().read(), 0, 0xBE, f32::from_bits(0x4080_0000))
                } else {
                    ug_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(EIGHT))
                }
            } else {
                ug_blend_animation(ped.rw_object().read(), 0, 0x31, f32::from_bits(EIGHT))
            };
            for a in [a32, a33, a34, a35] {
                if !a.is_null() {
                    wr::<u16>(a, 0x2E, rd::<u16>(a, 0x2E) & 0xFFFE);
                }
            }
            if !anim.is_null() && !x(rd::<f32>(anim, 0x18)).fcom(X87::from_f32(NINETEEN_TWENTIETHS.get())).test_any(0x41) {
                for a in [a32, a33, a34, a35] {
                    if !a.is_null() {
                        ug_set_current_time(a, f32::from_bits(0));
                    }
                }
            }
            self.move_cmd().x().write(f32::from_bits(0));
            self.move_cmd().y().write(f32::from_bits(0));
            self.has_move_control().write_raw(0);
            return;
        }
        if wi_flags(self.into()) & 2 != 0 {
            let id = if !x(self.move_cmd().x().read()).fcom(X87::from_f32(THREE_QUARTERS.get())).test_any(0x41) {
                0x35
            } else if !x(self.move_cmd().x().read()).fcom(X87::from_f32(MINUS_THREE_QUARTERS.get())).test_parity(5) {
                0x33
            } else if !x(self.move_cmd().y().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41) {
                0x34
            } else {
                0x32
            };
            let a = ug_blend_animation(ped.rw_object().read(), 0, id, f32::from_bits(EIGHT));
            wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
            ug_ped_set_move_state(ped.into(), 0);
            return;
        }
        if !a31.is_null() {
            if !x(rd::<f32>(a31, 0x1C)).fcom(X87::from_f32(ZERO.get())).test_any(0x01) {
                wr::<u32>(a31, 0x1C, 0);
                let mut v = x(rd::<f32>(a31, 0x18)).fsub(cf(TIME_STEP).fmul_m(EIGHT_FIFTIETHS.get()));
                if !X87::from_f32(ZERO.get()).fcom(v).test_any(0x41) {
                    v = X87::from_f32(ZERO.get());
                }
                wr::<f32>(a31, 0x18, f32_of(v));
            }
            let mut v2 = cf(TIME_STEP)
                .fmul_m(rd::<f32>(a31, 0x1C))
                .fmul_m(rdata::ONE_FIFTIETH.get())
                .fadd_m(rd::<f32>(a31, 0x18));
            let one = X87::from_f32(ONE.get());
            if !one.fcom(v2).test_parity(5) {
                // 1.0 < v2
                if !X87::from_f32(ONE.get()).fcom(v2).test_parity(5) {
                    v2 = X87::from_f32(ONE.get());
                }
            } else if !X87::from_f32(ZERO.get()).fcom(v2).test_any(0x41) {
                v2 = X87::from_f32(ZERO.get());
            } else if !X87::from_f32(ONE.get()).fcom(v2).test_parity(5) {
                v2 = X87::from_f32(ONE.get());
            }
            l20 = f32_of(X87::from_f32(ONE.get()).fsub(v2)).to_bits();
        }
        let inv = sum.fdivr_m(rdata::ONE.get());
        let sx = f32_of(inv.fmul_m(self.move_cmd().x().read()).fmul_m(f32::from_bits(l20)));
        let sy = f32_of(inv.fmul_m(self.move_cmd().y().read()).fmul_m(f32::from_bits(l20)));
        let speed = |task: TaskSimpleUseGun| f32_of(x(rd::<f32>(rd::<GPtr<u8>>(task.into(), 0x30), 0x3C)).fmul_m(len));
        if !x(sx).fcom(X87::from_f32(ZERO.get())).test_any(0x41) {
            if !a33.is_null() {
                wr::<u32>(a33, 0x18, 0);
                wr::<u32>(a33, 0x1C, 0);
            }
            if a35.is_null() {
                a35 = ug_add_animation(ped.rw_object().read(), 0, 0x35);
            }
            wr::<f32>(a35, 0x18, sx);
            wr::<u32>(a35, 0x1C, 0);
            wr::<u8>(a35, 0x2E, rd::<u8>(a35, 0x2E) | 1);
            wr::<f32>(a35, 0x24, speed(self));
        } else if !x(sx).fcom(X87::from_f32(ZERO.get())).test_parity(5) {
            if !a35.is_null() {
                wr::<u32>(a35, 0x18, 0);
                wr::<u32>(a35, 0x1C, 0);
            }
            if a33.is_null() {
                a33 = ug_add_animation(ped.rw_object().read(), 0, 0x33);
            }
            wr::<u32>(a33, 0x1C, 0);
            wr::<f32>(a33, 0x18, f32_of(x(sx).fchs()));
            wr::<u8>(a33, 0x2E, rd::<u8>(a33, 0x2E) | 1);
            wr::<f32>(a33, 0x24, speed(self));
        }
        if !x(sy).fcom(X87::from_f32(ZERO.get())).test_parity(5) {
            if !a34.is_null() {
                wr::<u32>(a34, 0x18, 0);
                wr::<u32>(a34, 0x1C, 0);
            }
            if a32.is_null() {
                a32 = ug_add_animation(ped.rw_object().read(), 0, 0x32);
            }
            wr::<f32>(a32, 0x18, f32_of(x(sy).fchs()));
            wr::<u32>(a32, 0x1C, 0);
            wr::<f32>(a32, 0x24, speed(self));
            wr::<u8>(a32, 0x2E, rd::<u8>(a32, 0x2E) | 1);
        } else if !x(sy).fcom(X87::from_f32(ZERO.get())).test_any(0x41) {
            if !a32.is_null() {
                wr::<u32>(a32, 0x18, 0);
                wr::<u32>(a32, 0x1C, 0);
            }
            if a34.is_null() {
                a34 = ug_add_animation(ped.rw_object().read(), 0, 0x34);
            }
            wr::<f32>(a34, 0x18, sy);
            wr::<u32>(a34, 0x1C, 0);
            wr::<f32>(a34, 0x24, speed(self));
            wr::<u8>(a34, 0x2E, rd::<u8>(a34, 0x2E) | 1);
        }
        if self.last_cmd().read() == 1 {
            let a = self.anim().get();
            if !a.is_null()
                && !x(a.blend_amount().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41)
                && !x(a.blend_delta().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x01)
                && wi_flags(self.into()) & 0x10 == 0
            {
                a.blend_delta().write(f32::from_bits(MINUS_FOUR));
            }
        }
        self.has_move_control().write_raw(0);
    }

    /// `CTaskSimpleUseGun::RemoveStanceAnims(CPed*, float)` (0x61E8E0, `ret 8`; the float is never read). A
    /// stopped gun anim still before its end is restarted at the loop end when exactly at the loop start, and
    /// set PLAYING. The five move anims 0x31..0x35 get FREEZE (flag 4); SetMoveState(1), ped+0x538 = 1. When
    /// any existed: a player whose pad walks (|stick| > 50, each axis read twice) blends walk (group, 0, 8.0),
    /// SetMoveState(4), +0x538 = 4 and player data +0x14 = 1.0 (no pad: like a non-player); others blend
    /// idle (group, 3, 8.0) and, for END_LEISURE outside groups 0x39..0x3B, 0x36 from group 0. The stick
    /// values are converted through the caller's ped argument slot (the original reuses it).
    #[hook(addr = 0x61E8E0, conv = thiscall, name = "CTaskSimpleUseGun::RemoveStanceAnims", expect = "51 53 55 56 57")]
    pub fn remove_stance_anims(self, ped: Ped, _delta: u32) {
        let a = self.anim().get();
        if !a.is_null()
            && rd::<u8>(a.ptr(), 0x2E) & 1 == 0
            && !x(a.hierarchy().get().total_time().read())
                .fcom(x(a.current_time().read()))
                .test_any(0x41)
        {
            let wi = self.weapon_info().get();
            if !wi.is_null()
                && !x(wi.anim_loop_start().read())
                    .fcom(x(a.current_time().read()))
                    .test_parity(0x44)
            {
                ug_set_current_time(a.into(), wi.anim_loop_end().read());
            }
            let a = self.anim().get();
            wr::<u8>(a.ptr(), 0x2E, rd::<u8>(a.ptr(), 0x2E) | 1);
        }
        let mut any = false;
        for id in 0x31..=0x35 {
            let s = ug_clump_get_association(ped.rw_object().read(), id);
            if !s.is_null() {
                wr::<u16>(s, 0x2E, rd::<u16>(s, 0x2E) | 4);
                any = true;
            }
        }
        ug_ped_set_move_state(ped.into(), 1);
        ped.swimming_move_state().write(1);
        if !any {
            return;
        }
        if ug_ped_is_player(ped.into()) != 0 {
            let pad = ug_player_get_pad(ped.into());
            if !pad.is_null() {
                let walk = !X87::from_i32(i32::from(ug_pad_walk_up_down(pad)))
                    .fcom(X87::from_f32(FIFTY.get()))
                    .test_any(0x41)
                    || !X87::from_i32(i32::from(ug_pad_walk_up_down(pad)))
                        .fcom(X87::from_f32(MINUS_FIFTY.get()))
                        .test_parity(5)
                    || !X87::from_i32(i32::from(ug_pad_walk_left_right(pad)))
                        .fcom(X87::from_f32(FIFTY.get()))
                        .test_any(0x41)
                    || !X87::from_i32(i32::from(ug_pad_walk_left_right(pad)))
                        .fcom(X87::from_f32(MINUS_FIFTY.get()))
                        .test_parity(5);
                if walk {
                    let w = ug_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 0, f32::from_bits(EIGHT));
                    wr::<u8>(w, 0x2E, rd::<u8>(w, 0x2E) | 1);
                    ug_ped_set_move_state(ped.into(), 4);
                    ped.swimming_move_state().write(4);
                    let pd = ped.player_data().read();
                    if !pd.is_null() {
                        wr::<u32>(pd, 0x14, 0x3F80_0000);
                    }
                    return;
                }
            }
        }
        let i = ug_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(EIGHT));
        wr::<u8>(i, 0x2E, rd::<u8>(i, 0x2E) | 1);
        if self.next_cmd().read() == 6 {
            let grp = ped.anim_group().read();
            if grp != 0x39 && grp != 0x3A && grp != 0x3B {
                ug_blend_animation(ped.rw_object().read(), 0, 0x36, f32::from_bits(EIGHT));
            }
        }
    }

    /// `CTaskSimpleUseGun::FireGun(CPed*, bool left)` (0x61EB10, `ret 8`). Source = the ped position raised by
    /// 0.7 (both vectors; ped+0x528 bit 0 set when bit 2 is set), or with ped flag 0x400 of +0x474 the hand
    /// bone (0x22 left / 0x18 right) raised by `0.15 + offset.z` and the weapon's fire offset (+0x24)
    /// transformed by that bone (ped+0x528 bit 0 = IsFacingTarget(slot 2 / 1) when bit 2 is set).
    /// `CWeapon::Fire(ped, &src, &src2, target, targetPos or null, null)` with the target position only when
    /// both its x and y are non-zero; `DoGunFlash([0x8D2E88], left)` when the weapon state is 1. Returns the
    /// last callee's EAX (callers ignore it).
    #[hook(addr = 0x61EB10, conv = thiscall, name = "CTaskSimpleUseGun::FireGun", expect = "83 EC 18 56 8B 74 24 20")]
    pub fn fire_gun(self, ped: Ped, left: u32) -> u32 {
        let off = self.weapon_info().get().ptr().byte_add(0x24);
        let mut v1 = [0u32; 3];
        let mut v2 = [rd::<u32>(off, 0), rd::<u32>(off, 4), rd::<u32>(off, 8)];
        let p1: GPtr<u8> = GPtr::from_raw(&mut v1 as *mut [u32; 3]).cast();
        let p2: GPtr<u8> = GPtr::from_raw(&mut v2 as *mut [u32; 3]).cast();
        if ped.ped_flags3().read().bits() & 0x400 == 0 {
            let pos = ent_pos(ped.into());
            let (px, py, pz) = (rd::<u32>(pos, 0), rd::<u32>(pos, 4), rd::<u32>(pos, 8));
            wr::<u32>(p1, 0, px);
            wr::<u32>(p1, 4, py);
            wr::<u32>(p1, 8, pz);
            let z = f32_of(x(f32::from_bits(pz)).fadd_m(rdata::SEVEN_TENTHS.get()));
            wr::<u32>(p2, 4, py);
            wr::<u32>(p2, 0, px);
            wr::<f32>(p1, 8, z);
            wr::<f32>(p2, 8, z);
            if ped.ped_ik().flags().read().contains(PedIkFlags::USE_ARM) {
                ped.ped_ik().flags().update(|f| f | PedIkFlags::GUN_REACHED_TARGET);
            }
        } else {
            let (bone, slot) = if left as u8 != 0 { (0x22, 2) } else { (0x18, 1) };
            ug_ped_get_bone_position(ped.into(), p1, bone as i32, 0);
            let z = X87::from_f32(THREE_TWENTIETHS_AT_86D628.get()).fadd_m(rd::<f32>(p2, 8)).fadd_m(rd::<f32>(p1, 8));
            wr::<f32>(p1, 8, f32_of(z));
            ug_ped_get_transformed_bone_position(ped.into(), p2, bone, 0);
            if ped.ped_ik().flags().read().contains(PedIkFlags::USE_ARM) {
                let r = ug_ik_is_facing_target(ik(), ped, slot);
                let f = ped.ped_ik().flags().read().bits();
                ped.ped_ik().flags().write(PedIkFlags::from_bits_retain(if r != 0 { f | 1 } else { f & 0xFFFF_FFFE }));
            }
        }
        // `test ah, 0x44; jnp` skips on equality: the position is used only when x != 0 and y != 0.
        let use_pos = nonzero(self.target_pos().x().read()) && nonzero(self.target_pos().y().read());
        let tpos = if use_pos { self.ptr().byte_add(0x20) } else { GPtr::NULL };
        let r = ug_weapon_fire(
            active_weapon(ped),
            ped.into(),
            p1,
            p2,
            GPtr::<u8>::from(self.target_entity().read()),
            tpos,
            GPtr::NULL,
        );
        if rd::<u32>(active_weapon(ped), 4) == 1 {
            return ug_ped_do_gun_flash(ped.into(), u32::from(g::<u16>(0x8D2E88).read()), left);
        }
        r
    }

    /// `CTaskSimpleUseGun::AimGun(CPed*)` (0x61ED10, `ret 4`; its tail continues through the protection island
    /// 0x40164F, a plain `test`/`jmp` back). Point-arm speed/blend come from [0x8D2E70]/[0x8D2E74] (1.0/0 once
    /// when +0x3B is set, which is cleared). Arm IK mode (ped+0x528 bit 2) is set for aim-with-arm weapons
    /// when not ducking (bit 4 cleared), else bit 2 cleared and bit 4 set (AbortIK first when bit 4 was clear).
    /// With a target: its aim point (a ped: player data's offset +0x74 transformed by bone +0x70, without
    /// player data bone 3; other entities: their position); non-players `Say(0xDC)`; arm mode: look-at (look
    /// IK unused and the anim's blend > 0.98) and point arm 0 (arm 1 too for twin pistols unless ped flag
    /// 0x20000) at the target, then the torso rotation towards the target position; otherwise
    /// `PointGunAtPosition`. Without a target: arm mode with a player aiming through the camera (player data
    /// +0x34 bit 3, zero target position, camera mode 0x35 or 0x41) points at
    /// `Find3rdPersonCamTargetVector(20, pos + (0, 0, 0.7))`; else at the target position (only when both x
    /// and y are non-zero; that look-at does not set +0x3A) or at bone 0x16 offset (0, 2, 0). Non-arm mode:
    /// `PointGunAtPosition` or `PointGunInDirection`. Twin pistols with ped flag 0x20000 finally abort arm 1.
    #[hook(addr = 0x61ED10, conv = thiscall, name = "CTaskSimpleUseGun::AimGun", expect = "83 EC 2C A1 70 2E 8D 00")]
    pub fn aim_gun(self, ped: Ped) {
        let mut speed = g::<u32>(0x8D2E70).read();
        let mut blend = g::<u32>(0x8D2E74).read();
        if self.is_aim_immediate().read_raw() != 0 {
            blend = 0;
            speed = 0x3F80_0000;
            self.is_aim_immediate().write_raw(0);
        }
        if ped.ped_flags().read().bits() & 0x400_0000 == 0 && wi_flags(self.into()) & 2 != 0 {
            let f = rd::<u32>(ped.ptr(), 0x528) | 4;
            wr::<u32>(ped.ptr(), 0x528, f);
            wr::<u32>(ped.ptr(), 0x528, f & 0xFFFF_FFEF);
        } else {
            if rd::<u32>(ped.ptr(), 0x528) & 0x10 == 0 {
                ug_abort_ik_orig(self.into(), ped.into());
            }
            let f = rd::<u32>(ped.ptr(), 0x528) & 0xFFFF_FFFB;
            wr::<u32>(ped.ptr(), 0x528, f);
            wr::<u32>(ped.ptr(), 0x528, f | 0x10);
        }
        let name_look: u32 = 0x86D760;
        let name_arm: u32 = 0x86D74C;
        let amount = |task: TaskSimpleUseGun| x(rd::<f32>(rd::<GPtr<u8>>(task.into(), 0x2C), 0x18));
        let look_ok = |task: TaskSimpleUseGun| !amount(task).fcom(X87::from_f32(ZERO_POINT_98.get())).test_any(0x41);
        let twin =
            |task: TaskSimpleUseGun, ped: GPtr<u8>| wi_flags(task.into()) & 0x800 != 0 && rd::<u32>(ped, 0x474) & 0x20000 == 0;
        let pedik = ped.ptr().byte_add(0x50C);
        let mut p = [0u32; 3];
        let pp: GPtr<u8> = GPtr::from_raw(&mut p as *mut [u32; 3]).cast();
        let target = rd::<GPtr<u8>>(self.ptr(), 0x1C);
        if !target.is_null() {
            if rd::<u8>(target, 0x36) & 7 == 3 {
                let pd = ped.player_data().read();
                if !pd.is_null() {
                    wr::<u32>(pp, 0, rd::<u32>(pd, 0x74));
                    wr::<u32>(pp, 4, rd::<u32>(pd, 0x78));
                    wr::<u32>(pp, 8, rd::<u32>(pd, 0x7C));
                    ug_ped_get_transformed_bone_position(target, pp, rd::<u32>(pd, 0x70), 0);
                } else {
                    ug_ped_get_bone_position(target, pp, 3, 0);
                }
            } else {
                let pos = ent_pos(target);
                wr::<u32>(pp, 0, rd::<u32>(pos, 0));
                wr::<u32>(pp, 4, rd::<u32>(pos, 4));
                wr::<u32>(pp, 8, rd::<u32>(pos, 8));
            }
            if ug_ped_is_player(ped.into()) == 0 {
                ug_ped_say(ped.into(), 0xDC, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            }
            if rd::<u32>(ped.ptr(), 0x528) & 4 != 0 {
                if !(self.is_arm_ik_in_use().read_raw() != 0 && self.is_look_ik_in_use().read_raw() != 0) {
                    let mut bone: i32 = -1;
                    if rd::<u8>(rd::<GPtr<u8>>(self.ptr(), 0x1C), 0x36) & 7 == 3 {
                        bone = if ug_ped_is_player(ped.into()) != 0 {
                            rd::<i32>(ped.player_data().read(), 0x70)
                        } else {
                            3
                        };
                    }
                    if self.is_look_ik_in_use().read_raw() == 0 && look_ok(self) {
                        ug_ik_look_at(
                            ik(),
                            GPtr::from_addr(name_look as usize),
                            ped.into(),
                            rd::<GPtr<u8>>(self.ptr(), 0x1C),
                            9_999_999,
                            bone,
                            GPtr::NULL,
                            1,
                            f32::from_bits(0x3E80_0000),
                            0xFA,
                            3,
                            0,
                        );
                        self.is_look_ik_in_use().write_raw(1);
                    }
                    if self.is_arm_ik_in_use().read_raw() == 0 {
                        ug_ik_point_arm(
                            ik(),
                            name_arm,
                            0,
                            ped.into(),
                            rd::<GPtr<u8>>(self.ptr(), 0x1C),
                            bone,
                            GPtr::NULL,
                            speed,
                            blend,
                            0x42C8_0000,
                        );
                        if twin(self, ped.into()) {
                            ug_ik_point_arm(
                                ik(),
                                name_arm,
                                1,
                                ped.into(),
                                rd::<GPtr<u8>>(self.ptr(), 0x1C),
                                bone,
                                GPtr::NULL,
                                speed,
                                blend,
                                0x42C8_0000,
                            );
                        }
                        self.is_arm_ik_in_use().write_raw(1);
                    }
                }
                PedIk::from(pedik).rotate_torso_for_arm(ent_pos(rd::<GPtr<u8>>(self.ptr(), 0x1C)).cast());
            } else {
                ug_pedik_point_gun_at_position(pedik, pp, f32_of(amount(self)).to_bits());
            }
        } else if rd::<u32>(ped.ptr(), 0x528) & 4 != 0 {
            let pd = ped.player_data().read();
            if !pd.is_null()
                && rd::<u8>(pd, 0x34) & 8 != 0
                && !nonzero(self.target_pos().x().read())
                && !nonzero(self.target_pos().y().read())
                && matches!(g::<u16>(0xB6F1A8).read(), 0x35 | 0x41)
            {
                wr::<u32>(pp, 0, 0);
                wr::<u32>(pp, 4, 0);
                wr::<u32>(pp, 8, 0x3F33_3333);
                let mut sum = [0u32; 3];
                let sp: GPtr<u8> = GPtr::from_raw(&mut sum as *mut [u32; 3]).cast();
                let r = ug_vector_add(sp, ent_pos(ped.into()), pp);
                let mut cam = [0u32; 3];
                let cp: GPtr<u8> = GPtr::from_raw(&mut cam as *mut [u32; 3]).cast();
                let (sx, sy, sz) = (rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8));
                ug_find_3rd_person_cam_target_vector(
                    GPtr::from_addr(THE_CAMERA),
                    f32::from_bits(0x41A0_0000),
                    f32::from_bits(sx),
                    f32::from_bits(sy),
                    f32::from_bits(sz),
                    cp,
                    pp,
                );
                if look_ok(self) {
                    ug_ik_look_at(
                        ik(),
                        GPtr::from_addr(name_look as usize),
                        ped.into(),
                        GPtr::NULL,
                        9_999_999,
                        -1,
                        pp,
                        1,
                        f32::from_bits(0x3E80_0000),
                        0xFA,
                        3,
                        0,
                    );
                    self.is_look_ik_in_use().write_raw(1);
                }
                ug_ik_point_arm(
                    ik(),
                    name_arm,
                    0,
                    ped.into(),
                    GPtr::NULL,
                    -1,
                    pp,
                    speed,
                    blend,
                    0x42C8_0000,
                );
                if twin(self, ped.into()) {
                    ug_ik_point_arm(
                        ik(),
                        name_arm,
                        1,
                        ped.into(),
                        GPtr::NULL,
                        -1,
                        pp,
                        speed,
                        blend,
                        0x42C8_0000,
                    );
                }
                self.is_arm_ik_in_use().write_raw(1);
                PedIk::from(pedik).rotate_torso_for_arm(pp.cast());
            } else if !(self.is_arm_ik_in_use().read_raw() != 0 && self.is_look_ik_in_use().read_raw() != 0) {
                let tp = self.ptr().byte_add(0x20);
                if nonzero(self.target_pos().x().read()) && nonzero(self.target_pos().y().read()) {
                    if look_ok(self) {
                        ug_ik_look_at(
                            ik(),
                            GPtr::from_addr(name_look as usize),
                            ped.into(),
                            GPtr::NULL,
                            9_999_999,
                            -1,
                            tp,
                            1,
                            f32::from_bits(0x3E80_0000),
                            0xFA,
                            3,
                            0,
                        );
                    }
                    ug_ik_point_arm(
                        ik(),
                        name_arm,
                        0,
                        ped.into(),
                        GPtr::NULL,
                        -1,
                        tp,
                        speed,
                        blend,
                        0x42C8_0000,
                    );
                    if twin(self, ped.into()) {
                        ug_ik_point_arm(
                            ik(),
                            name_arm,
                            1,
                            ped.into(),
                            GPtr::NULL,
                            -1,
                            tp,
                            speed,
                            blend,
                            0x42C8_0000,
                        );
                    }
                } else {
                    wr::<u32>(pp, 0, 0);
                    wr::<u32>(pp, 4, 0x4000_0000);
                    wr::<u32>(pp, 8, 0);
                    if look_ok(self) && self.is_look_ik_in_use().read_raw() == 0 {
                        ug_ik_look_at(
                            ik(),
                            GPtr::from_addr(name_look as usize),
                            ped.into(),
                            ped.into(),
                            9_999_999,
                            0x16,
                            pp,
                            1,
                            f32::from_bits(0x3E80_0000),
                            0xFA,
                            3,
                            0,
                        );
                        self.is_look_ik_in_use().write_raw(1);
                    }
                    ug_ik_point_arm(ik(), name_arm, 0, ped.into(), ped.into(), 0x16, pp, speed, blend, 0x42C8_0000);
                    if twin(self, ped.into()) {
                        ug_ik_point_arm(ik(), name_arm, 1, ped.into(), ped.into(), 0x16, pp, speed, blend, 0x42C8_0000);
                    }
                }
                self.is_arm_ik_in_use().write_raw(1);
            }
        } else if nonzero(self.target_pos().x().read()) && nonzero(self.target_pos().y().read()) {
            ug_pedik_point_gun_at_position(pedik, self.ptr().byte_add(0x20), f32_of(amount(self)).to_bits());
        } else if ug_ped_is_player(ped.into()) != 0 {
            let a = f32_of(amount(self)).to_bits();
            let d = rd::<u32>(ped.player_data().read(), 0x54);
            ug_pedik_point_gun_in_direction(pedik, ped.current_rotation().read().to_bits(), d, 0, a);
        } else {
            let a = f32_of(amount(self)).to_bits();
            ug_pedik_point_gun_in_direction(pedik, ped.look_direction().read().to_bits(), 0, 0, a);
        }
        if wi_flags(self.into()) & 0x800 != 0
            && ped.ped_flags3().read().bits() & 0x20000 != 0
            && ug_ik_is_arm_pointing(ik(), 1, ped.into()) != 0
        {
            ug_ik_abort_point_arm(ik(), 1, ped.into(), 0xFA);
        }
    }
}

/// `CTaskSimpleUseGun::FinishGunAnimCB(CAnimBlendAssociation*, void* task)` (0x61F3A0, cdecl): with burst
/// shots left (> 0, signed) and a reload anim (0xE2/0xE3) finishing during RELOAD, a pending command below
/// END_LEISURE becomes RELOAD; the task's anim pointer is cleared when it is this anim.
#[hook(addr = 0x61F3A0, conv = cdecl, name = "CTaskSimpleUseGun::FinishGunAnimCB", expect = "8B 44 24 08 66 83 78 36 00")]
pub fn use_gun_finish_gun_anim_cb(anim: GPtr<u8>, task: GPtr<u8>) {
    let anim_blend_association = AnimBlendAssociation::from(anim);
    if rd::<i16>(task, 0x36) > 0 {
        let id = anim_blend_association.anim_id().read() as u16;
        if (id == 0xE2 || id == 0xE3) && rd::<u8>(task, 0x10) == 4 && rd::<i8>(task, 0xF) < 6 {
            wr::<u8>(task, 0xF, 4);
        }
    }
    if rd::<GPtr<u8>>(task, 0x2C) == anim {
        wr::<u32>(task, 0x2C, 0);
    }
}

/// `CTaskSimpleUseGun` scalar deleting destructor (0x624DA0): the complete destructor, then
/// `CTask::operator delete` when `flags & 1`; returns this.
#[hook(addr = 0x624DA0, conv = thiscall, name = "CTaskSimpleUseGun::~CTaskSimpleUseGun", expect = "56 8B F1 E8 88 91 FF FF")]
pub fn use_gun_scalar_deleting_dtor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    TaskSimpleUseGun::from(this).destructor();
    if flags as u8 & 1 != 0 {
        task_delete(this);
    }
    this
}

#[hook]
impl TaskSimpleUseGun {
    /// `CTaskSimpleUseGun::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x624E30). Priorities other
    /// than 1 and 2: +0xF = END_LEISURE, false. Otherwise `RemoveStanceAnims(ped, -4)`; immediate (2) blends
    /// the idle (group, 3, 1000.0) and gives the gun anim blend delta -1000; the anim's delete callback is
    /// reset and +0x2C cleared; finished; `AbortIK`; the attack-button counter (player data +0x2C) is zeroed.
    #[hook(addr = 0x624E30, conv = thiscall, name = "CTaskSimpleUseGun::MakeAbortable", expect = "53 8B 5C 24 0C")]
    pub fn make_abortable(self, ped: Ped, priority: i32, _event: GPtr<u8>) -> u8 {
        if priority != 1 && priority != 2 {
            self.next_cmd().write(6);
            return 0;
        }
        self.remove_stance_anims(ped, MINUS_FOUR);
        if priority == 2 {
            ug_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(0x447A_0000));
        }
        let a = self.anim().get();
        if !a.is_null() {
            if priority == 2 {
                a.blend_delta().write(f32::from_bits(0xC47A_0000));
            }
            ug_set_delete_callback(self.anim().read().into(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            self.anim().clear();
        }
        self.is_finished().write_raw(1);
        ug_abort_ik_orig(self.into(), ped.into());
        let pd = ped.player_data().read();
        if !pd.is_null() {
            wr::<u32>(pd, 0x2C, 0);
        }
        1
    }

    /// `CTaskSimpleUseGun::SetPedPosition(CPed*)` (0x624ED0): while the active weapon's info is still +0x30,
    /// fires the right (+0xD bit 0) and left (bit 1) guns and clears +0xD. Returns false.
    #[hook(addr = 0x624ED0, conv = thiscall, name = "CTaskSimpleUseGun::SetPedPosition", expect = "53 56 57 8B 7C 24 10")]
    pub fn set_ped_position(self, ped: Ped) -> u8 {
        let ty = rd::<u32>(active_weapon(ped), 0);
        let skill = ug_ped_get_weapon_skill(ped.into()) as u32;
        let wi = ug_get_weapon_info(ty as i32, (skill as i32) as u8);
        if self.weapon_info().get() == wi {
            if self.flags_d().read().bits() & 1 != 0 {
                self.fire_gun(ped, 0);
            }
            if self.flags_d().read().bits() & 2 != 0 {
                self.fire_gun(ped, 1);
            }
            self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(0));
        }
        0
    }

    /// `CTaskSimpleUseGun::StartAnim(CPed*)` (0x624F30, `ret 4`). A previous anim is released (END_NOW with
    /// blend delta > -8, blend > 0 and last command below RELOAD: delta = -8 first). By the next command
    /// (+0xF, jump table 0x625230; values outside 0..7 just move it to +0x10): NONE / END_LEISURE and END_NOW
    /// remove the stance anims (4.0 / 8.0) and finish; AIM/FIRE/FIREBURST blend the fire anim (0xE0, crouch
    /// 0xE1 for ducking crouch-fire weapons) of the weapon's group, unless AIM without the need to fire (no
    /// movement or weapon flag 0x20, and the duck task not used by others) only turns a running FIRE/FIREBURST
    /// into AIM, or the duck task refuses (`StopFireGun`); during RELOAD with flag 0x4000 the new anim starts
    /// at the loop start; RELOAD blends 0xE2 (crouch 0xE3) and starts it while burst shots (set to 1, 2 for
    /// twin pistols, on a new reload) remain; PISTOLWHIP blends 0xD6 (+1 ducking) of group [0xC17730]. The
    /// finish callback is `FinishGunAnimCB` (0x61F3A0); +0x10 = +0xF, +0xF = 0.
    #[hook(addr = 0x624F30, conv = thiscall, name = "CTaskSimpleUseGun::StartAnim", expect = "53 55 56 57 8B 7C 24 14")]
    pub fn start_anim(self, ped: Ped) {
        let duck = if ped.ped_flags().read().bits() & 0x400_0000 != 0 {
            ug_get_task_duck(ped.intelligence().read(), 1)
        } else {
            GPtr::NULL
        };
        let a = self.anim().get();
        if !a.is_null() {
            if self.next_cmd().read() == 7
                && !x(a.blend_delta().read()).fcom(X87::from_f32(MINUS_EIGHT_AT_85B320.get())).test_any(0x41)
                && !x(a.blend_amount().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41)
                && (self.last_cmd().read() as i8) < 4
            {
                a.blend_delta().write(f32::from_bits(0xC100_0000));
            }
            ug_set_delete_callback(self.anim().read().into(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            self.anim().clear();
        }
        let finish = |task: TaskSimpleUseGun| {
            wr::<u8>(task.into(), 0x10, rd::<u8>(task.into(), 0xF));
            wr::<u8>(task.into(), 0xF, 0);
        };
        let cmd = self.next_cmd().read() as i8;
        let data = self.ptr().addr() as u32;
        match cmd {
            0 | 6 | 7 => {
                self.remove_stance_anims(ped, if cmd == 7 { EIGHT } else { 0x4080_0000 });
                self.is_finished().write_raw(1);
                finish(self);
            }
            1..=3 => {
                if cmd == 1 {
                    let moving = nonzero(self.move_cmd().x().read()) || nonzero(self.move_cmd().y().read());
                    let to_aim = if moving && wi_flags(self.into()) & 0x20 == 0 {
                        true
                    } else {
                        !duck.is_null() && ug_duck_in_use_by_other_tasks(duck) != 0
                    };
                    if to_aim {
                        let l = self.last_cmd().read();
                        if l == 2 || l == 3 {
                            self.last_cmd().write(1);
                        }
                        return;
                    }
                } else if !duck.is_null() && ug_duck_stop_fire_gun(duck) != 0 {
                    return;
                }
                if cmd == 3 {
                    self.burst_shots().write(self.burst_length().read());
                }
                let wi = self.weapon_info().get();
                let anim_id = if ped.ped_flags().read().bits() & 0x400_0000 != 0 && wi.flags().read().bits() & 0x2000 != 0 {
                    0xE1
                } else {
                    0xE0
                };
                let a = ug_blend_animation(ped.rw_object().read(), rd::<u32>(wi.ptr(), 0x1C), anim_id, f32::from_bits(EIGHT));
                self.anim().write(a.into());
                if self.last_cmd().read() == 4 && wi_flags(self.into()) & 0x4000 != 0 {
                    let t = ug_wi_loop_start(self.weapon_info().read().into(), ducking(ped));
                    ug_set_current_time(
                        self.anim().read().into(),
                        f32::from_bits(f32_of(X87::from_f64_exact(t)).to_bits()),
                    );
                    let a = self.anim().get();
                    wr::<u8>(a.ptr(), 0x2E, rd::<u8>(a.ptr(), 0x2E) & 0xFE);
                }
                ug_set_finish_callback(self.anim().read().into(), FINISH_GUN_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
                finish(self);
            }
            4 => {
                if !duck.is_null() && ug_duck_stop_fire_gun(duck) != 0 {
                    return;
                }
                if self.last_cmd().read() != 4 {
                    self.burst_shots().write(if wi_flags(self.into()) & 0x800 != 0 { 2 } else { 1 });
                }
                if (self.burst_shots().read() as i16) > 0 {
                    let wi = self.weapon_info().get();
                    let anim_id = if ped.ped_flags().read().bits() & 0x400_0000 != 0 && wi.flags().read().bits() & 0x2000 != 0
                    {
                        0xE3
                    } else {
                        0xE2
                    };
                    let a = ug_blend_animation(ped.rw_object().read(), rd::<u32>(wi.ptr(), 0x1C), anim_id, f32::from_bits(EIGHT));
                    self.anim().write(a.into());
                    ug_assoc_start(a, f32::from_bits(0));
                    ug_set_finish_callback(self.anim().read().into(), FINISH_GUN_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
                    let n = self.next_cmd().read();
                    self.burst_shots().write(self.burst_shots().read().wrapping_sub(1));
                    self.last_cmd().write(n);
                    self.next_cmd().write(0);
                } else {
                    self.next_cmd().write(0);
                    finish(self);
                }
            }
            5 => {
                if !duck.is_null() && ug_duck_in_use_by_other_tasks(duck) != 0 {
                    return;
                }
                let a = ug_blend_animation(
                    ped.rw_object().read(),
                    g::<u32>(0xC17730).read(),
                    0xD6 | ducking(ped),
                    f32::from_bits(EIGHT),
                );
                self.anim().write(a.into());
                ug_set_finish_callback(a, FINISH_GUN_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
                finish(self);
            }
            _ => finish(self),
        }
    }
}

#[hook]
impl PedIntelligence {
    /// `CPedIntelligence::GetTaskUseGun()` (0x600F70): the secondary attack task (slot 0) when its type is
    /// 0x3F9 (`GetTaskSecondary(0)` is called up to three times), else null.
    #[hook(addr = 0x600F70, conv = thiscall, name = "CPedIntelligence::GetTaskUseGun", expect = "56 8D 71 04 6A 00")]
    pub fn get_task_use_gun(self) -> GPtr<u8> {
        let tm = self.ptr().byte_add(4);
        if TaskManager::from(tm).get_task_secondary(0).is_none() {
            return GPtr::NULL;
        }
        let t = GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0));
        if ug_v_get_task_type(t) != 0x3F9 {
            return GPtr::NULL;
        }
        GPtr::<u8>::from(TaskManager::from(tm).get_task_secondary(0))
    }
}

impl TaskSimpleUseGun {
    /// ProcessPed tail 12a: `RemoveStanceAnims(ped, -4)` then 12b.
    fn pp_finish_a(self, ped: Ped) -> u8 {
        self.remove_stance_anims(ped, MINUS_FOUR);
        pp_finish_b(self.into(), ped)
    }
}

/// ProcessPed tail 12b (0x62AF27): `AbortIK`, the attack-button counter zeroed, true.
fn pp_finish_b(this: GPtr<u8>, ped: Ped) -> u8 {
    ug_abort_ik_orig(this, ped.into());
    let pd = ped.player_data().read();
    if !pd.is_null() {
        wr::<u32>(pd, 0x2C, 0);
    }
    1
}

fn anim_of(this: GPtr<u8>) -> GPtr<u8> {
    let task_simple_use_gun = TaskSimpleUseGun::from(this);
    GPtr::<u8>::from(task_simple_use_gun.anim().read())
}

fn cur(a: GPtr<u8>) -> f32 {
    rd::<f32>(a, 0x20)
}

fn step(a: GPtr<u8>) -> f32 {
    rd::<f32>(a, 0x28)
}

fn is_fire_cmd(c: i8) -> bool {
    c == 2 || c == 3
}

impl TaskSimpleUseGun {
    /// ProcessPed step 9, last command 1..3 with a non-negative blend delta (0x62A7F7..0x62AC99): loop
    /// times by the ducking state, pause/resume at the loop start, firing (continuous / single / twin), the
    /// not-playing restart logic, refiring past the loop end and the END_NOW breakout.
    fn pp_firing(self, ped: Ped, anim: GPtr<u8>) {
        let wi = self.weapon_info().get();
        let dk = ducking(ped);
        let s = f32_of(X87::from_f64_exact(ug_wi_loop_start(wi.into(), dk)));
        let e = f32_of(X87::from_f64_exact(ug_wi_loop_end(wi.into(), dk)));
        let f = f32_of(X87::from_f64_exact(ug_wi_loop_fire(wi.into(), dk)));
        let f2 = f32_of(x(e).fsub_m(s).fmul_m(rdata::HALF.get()).fadd_m(f));
        let reloading = |ped: GPtr<u8>| rd::<u32>(active_weapon(Ped::from(ped)), 4) == 2;
        // 9b (0x62A855)
        if is_fire_cmd(self.last_cmd().read() as i8) {
            let less = !x(rd::<f32>(anim, 0x18)).fcom(X87::from_f32(ZERO_POINT_99.get())).test_parity(5);
            if !less && !reloading(ped.into()) {
                if rd::<u8>(anim, 0x2E) & 1 == 0 && !x(cur(anim)).fcom(x(s)).test_parity(0x44) {
                    wr::<u8>(anim, 0x2E, rd::<u8>(anim, 0x2E) | 1);
                }
            } else if rd::<u8>(anim, 0x2E) & 1 != 0
                && !x(cur(anim)).fcom(x(s)).test_any(0x01)
                && !x(step(anim)).fsubr_m(cur(anim)).fcom(x(s)).test_parity(5)
            {
                wr::<u8>(anim, 0x2E, rd::<u8>(anim, 0x2E) & 0xFE);
                ug_set_current_time(anim_of(self.into()), f32::from_bits(s.to_bits()));
            }
        }
        // 9c (0x62A8D9)
        let dec_burst = |task: TaskSimpleUseGun| {
            let c = rd::<i16>(task.into(), 0x36);
            wr::<u8>(task.into(), 0xB, 1);
            if c > 0 {
                wr::<i16>(task.into(), 0x36, c - 1);
            }
        };
        if wi_flags(self.into()) & 0x400 != 0 {
            let dl = self.last_cmd().read() as i8;
            if is_fire_cmd(dl) {
                let a = anim_of(self.into());
                if !x(cur(a)).fcom(x(s)).test_any(0x41)
                    && !x(cur(a)).fcom(x(e)).test_parity(5)
                    && rd::<u8>(a, 0x2E) & 1 != 0
                {
                    if self.has_fired_gun().read_raw() != 0
                        && !(dl == 3 && (self.burst_shots().read() as i16) > 0)
                        && !is_fire_cmd(self.next_cmd().read() as i8)
                    {
                        wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xFE);
                        wr::<u32>(anim_of(self.into()), 0x1C, MINUS_FOUR);
                    } else {
                        self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(self.flags_d().read().bits() | 1));
                        self.has_fired_gun().write_raw(1);
                        let n = self.next_cmd().read() as i8;
                        if n > dl {
                            self.last_cmd().write(n as u8);
                        }
                        self.next_cmd().write(0);
                        let c = self.burst_shots().read() as i16;
                        if self.last_cmd().read() == 3 && c > 0 {
                            self.burst_shots().write((c - 1) as u16);
                        } else {
                            self.burst_shots().write(0);
                        }
                    }
                }
            }
        } else {
            let a = anim_of(self.into());
            if rd::<u8>(a, 0x2E) & 1 != 0
                && !x(cur(a)).fcom(x(f)).test_any(0x41)
                && !x(step(a)).fsubr_m(cur(a)).fcom(x(f)).test_parity(0x41)
                && is_fire_cmd(self.last_cmd().read() as i8)
            {
                self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(self.flags_d().read().bits() | 1));
                dec_burst(self);
            }
            if wi_flags(self.into()) & 0x800 != 0
                && ped.ped_flags3().read().bits() & 0x20000 == 0
                && rd::<u8>(a, 0x2E) & 1 != 0
                && !x(cur(a)).fcom(x(f2)).test_any(0x41)
                && !x(step(a)).fsubr_m(cur(a)).fcom(x(f2)).test_parity(0x41)
                && is_fire_cmd(self.last_cmd().read() as i8)
            {
                self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(self.flags_d().read().bits() | 2));
                dec_burst(self);
            }
        }
        // 9d (0x62AA48)
        let a = anim_of(self.into());
        let playing = rd::<u8>(a, 0x2E) & 1;
        if playing == 0 {
            // AIM with no higher command pending, or ended (total <= cur) while blending out: nothing here
            // (0x62AB35 then does nothing either, the anim is not playing).
            let dl = self.last_cmd().read() as i8;
            let skip = (dl == 1 && (self.next_cmd().read() as i8) <= 1)
                || (x(rd::<f32>(rd::<GPtr<u8>>(a, 0x14), 0x10))
                    .fcom(x(cur(a)))
                    .test_any(0x41)
                    && x(rd::<f32>(a, 0x1C)).fcom(X87::from_f32(ZERO.get())).test_any(0x01));
            if !skip {
                if dl > 4 || (self.next_cmd().read() as i8) > 4 {
                    if wi_flags(self.into()) & 0x40000 == 0 {
                        wr::<u32>(a, 0x1C, MINUS_FOUR);
                    } else {
                        wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
                        let a = anim_of(self.into());
                        if !x(cur(a)).fcom(x(s)).test_parity(0x41) {
                            ug_set_current_time(a, f32::from_bits(e.to_bits()));
                        }
                    }
                } else if !x(rd::<f32>(a, 0x18)).fcom(X87::from_f32(ZERO.get())).test_any(0x41)
                    && !x(rd::<f32>(a, 0x1C)).fcom(X87::from_f32(ZERO.get())).test_any(0x01)
                    && !reloading(ped.into())
                {
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
                }
                // 0x62AB05
                let n = self.next_cmd().read() as i8;
                if is_fire_cmd(n) {
                    self.last_cmd().write(n as u8);
                    self.next_cmd().write(0);
                    if n == 3 {
                        self.burst_shots().write(self.burst_length().read());
                    }
                } else if self.last_cmd().read() == 1 && n != 1 {
                    self.last_cmd().write(0);
                }
            }
        }
        if playing != 0 && self.last_cmd().read() == 1 {
            // 0x62AB35
            let stop =
                if x(cur(a)).fcom(x(s)).test_any(0x01) || x(step(a)).fsubr_m(cur(a)).fcom(x(s)).test_parity(5) {
                    !x(step(a)).fadd_m(cur(a)).fcom(x(s)).test_any(0x01)
                } else {
                    true
                };
            if stop {
                wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xFE);
                ug_set_current_time(anim_of(self.into()), f32::from_bits(s.to_bits()));
            }
        }
        // 9e (0x62AB80)
        let a = anim_of(self.into());
        if !x(cur(a)).fcom(x(e)).test_any(0x41) && !x(step(a)).fsubr_m(cur(a)).fcom(x(e)).test_parity(0x41) {
            let n = self.next_cmd().read() as i8;
            let refire = is_fire_cmd(n) || (self.last_cmd().read() == 3 && (self.burst_shots().read() as i16) > 0 && n != 4);
            if refire {
                ug_set_current_time(a, f32::from_bits(s.to_bits()));
                let rl = reloading(ped.into());
                let a = anim_of(self.into());
                if rl {
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xFE);
                } else {
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 1);
                }
                let n = self.next_cmd().read() as i8;
                if is_fire_cmd(n) {
                    if n > (self.last_cmd().read() as i8) {
                        self.last_cmd().write(n as u8);
                    }
                    if n == 3 && self.burst_shots().read() == 0 {
                        self.burst_shots().write(self.burst_length().read());
                    }
                    self.next_cmd().write(0);
                }
            } else if n == 1 {
                ug_set_current_time(a, f32::from_bits(s.to_bits()));
                let a = anim_of(self.into());
                wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xFE);
                self.last_cmd().write(1);
                self.next_cmd().write(0);
            }
        }
        // 9f (0x62AC36)
        let a = anim_of(self.into());
        if !x(cur(a))
            .fcom(x(self.weapon_info().get().breakout_time().read()))
            .test_any(0x41)
            && self.next_cmd().read() == 7
        {
            self.is_finished().write_raw(1);
            let d = if rd::<u16>(a, 0x2E) & 0x400 != 0 {
                0xBF80_0000
            } else {
                MINUS_FOUR
            };
            wr::<u32>(a, 0x1C, d);
        }
    }
}

#[hook]
impl TaskSimpleUseGun {
    /// `CTaskSimpleUseGun::ProcessPed(CPed*)` (0x62A380, SEH frame). Port of the bytes (see
    /// docs/re/specs/AI/CTaskSimpleUseGun.md steps 1-12, corrected here where the bytes differ):
    /// IK bookkeeping; weapon info (first frame: bail out while the player's chosen weapon differs, finish for
    /// non-firing/thrown weapons; later: `MakeAbortable(ped, 1)` on a weapon change); ped flag 0x8000 of +0x474
    /// unless a first-person weapon of a player; finished -> 12a; attack counter decay `* _CIpow(0.96, ts)`;
    /// not in control: countdown, finish at 0; in control: blocked arm handling, `StartAnim` / pistol-whip
    /// restart, the per-command anim logic, the skip-aim test and `AimGun` (any last command != 0 and below
    /// RELOAD, signed, so also -1) or `AbortIK`, then `SetMoveAnim` (unless an arm-aimed weapon, standing and
    /// without move control) and the next command reset (kept from END_LEISURE up, and RELOAD right after
    /// FIRE/FIREBURST). Stack objects: the CTaskSimpleFight (0x28 bytes) and the vectors are Rust locals.
    #[hook(addr = 0x62A380, conv = thiscall, name = "CTaskSimpleUseGun::ProcessPed", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        // the shared stack vector [esp+0x20] (aim point, also the pistol-whip VectorSub copy)
        let mut p = [0u32; 3];
        let pp: GPtr<u8> = GPtr::from_raw(&mut p as *mut [u32; 3]).cast();
        if self.is_look_ik_in_use().read_raw() != 0 {
            let r = ug_ik_is_looking(ik(), ped.into());
            if r == 0 {
                self.is_look_ik_in_use().write_raw(r);
            }
        }
        if self.is_arm_ik_in_use().read_raw() != 0 {
            let r = ug_ik_is_arm_pointing(ik(), 0, ped.into());
            if r == 0 {
                self.is_arm_ik_in_use().write_raw(r);
            }
        }
        let had_wi = self.weapon_info().is_some();
        self.flags_d().write(TaskSimpleUseGunFlags::from_bits_retain(0));
        if !had_wi {
            let pd = ped.player_data().read();
            if !pd.is_null() && rd::<u8>(pd, 0x20) != (ped.active_weapon_slot().read() as u8) {
                return 0;
            }
            let ty = rd::<u32>(active_weapon(ped), 0);
            let skill = ug_ped_get_weapon_skill(ped.into()) as u32;
            let wi = ug_get_weapon_info(ty as i32, (skill as i32) as u8);
            self.weapon_info().write(wi.into());
            if rd::<u32>(wi, 0) != 0 && rd::<u32>(wi, 0x18) & 0x100 == 0 {
                self.move_cmd().x().write(f32::from_bits(0));
                self.move_cmd().y().write(f32::from_bits(0));
            } else {
                self.is_finished().write_raw(1);
                self.weapon_info().clear();
                return pp_finish_b(self.into(), ped);
            }
        } else {
            let ty = rd::<u32>(active_weapon(ped), 0);
            let skill = ug_ped_get_weapon_skill(ped.into()) as u32;
            let wi = ug_get_weapon_info(ty as i32, (skill as i32) as u8);
            if self.weapon_info().get() != wi {
                ug_v_make_abortable(self.into(), ped, 1, GPtr::NULL);
            }
        }
        if wi_flags(self.into()) & 4 == 0 || ped.player_data().bits().read() == 0 {
            ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() | 0x8000));
        }
        if self.is_finished().read_raw() != 0 {
            return self.pp_finish_a(ped);
        }
        let pd = ped.player_data().read();
        if !pd.is_null()
            && !x(rd::<f32>(pd, 0x2C))
                .fcom(X87::from_f64_exact(ZERO_DOUBLE.get()))
                .test_any(0x41)
        {
            // fld [0x8D2E64]; fld ts; call _CIpow (st1 ^ st0)
            let pw = sa_core::orig::x87_binary(0x822130, cf(0x8D2E64).to_f64(), cf(TIME_STEP).to_f64());
            wr::<f32>(
                pd,
                0x2C,
                f32_of(X87::from_f64_exact(pw).fmul_m(rd::<f32>(pd, 0x2C))),
            );
        }
        if self.is_in_control().read_raw() == 0 {
            // 0x62AEFA
            self.has_fired_gun().write_raw(0);
            self.move_cmd().x().write(f32::from_bits(0));
            self.move_cmd().y().write(f32::from_bits(0));
            let c = self.count_down_frames().read();
            self.count_down_frames().write(c.wrapping_sub(1));
            if c != 0 {
                return 0;
            }
            self.is_finished().write_raw(1);
            return self.pp_finish_a(ped);
        }
        self.count_down_frames().write(0xFF);
        let duck = ducking(ped);
        let blocked = if duck != 0 {
            ped.ped_flags3().read().bits() & 0x40000 != 0
        } else {
            ped.ped_flags3().byte_intersects(PedFlags3::RIGHT_ARM_BLOCKED) && wi_flags(self.into()) & 2 == 0
        };
        // true: continue at 0x62A54D (anim start / per-command logic); false: straight to 0x62A56D
        let go_anim = if blocked {
            if self.last_cmd().read() == 5 {
                true
            } else {
                let cl = self.next_cmd().read() as i8;
                if cl == 5 && anim_of(self.into()).is_null() {
                    true
                } else {
                    let a = anim_of(self.into());
                    if a.is_null() && !(1..=3).contains(&cl) {
                        true
                    } else {
                        if !a.is_null() {
                            AnimBlendAssociation::from(a).blend_delta().bits().write(MINUS_FOUR);
                            let a = anim_of(self.into());
                            AnimBlendAssociation::from(a).flags().byte_remove(AnimFlags::IS_PLAYING);
                            let a = anim_of(self.into());
                            AnimBlendAssociation::from(a).flags().byte_insert(AnimFlags::IS_BLEND_AUTO_REMOVE);
                        }
                        ug_abort_ik_orig(self.into(), ped.into());
                        let l = self.last_cmd().read();
                        self.is_los_blocked().write_raw(1);
                        if l == 3 {
                            self.last_cmd().write(1);
                        }
                        false
                    }
                }
            }
        } else {
            if self.next_cmd().read() == 5 && (self.last_cmd().read() as i8) <= 3 {
                let a = anim_of(self.into());
                if !a.is_null() {
                    ug_set_delete_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                }
                self.anim().clear();
                ug_abort_ik_orig(self.into(), ped.into());
            }
            true
        };
        if go_anim {
            let anim = anim_of(self.into());
            if anim.is_null() {
                self.start_anim(ped);
                if anim_of(self.into()).is_null() {
                    ug_abort_ik_orig(self.into(), ped.into());
                }
            } else {
                // step 9 (0x62A657)
                let cl = self.last_cmd().read() as i8;
                if cl == 4 {
                    let id = AnimBlendAssociation::from(anim).anim_id().read() as u16;
                    if id != 0xE2 && id != 0xE3 && !x(AnimBlendAssociation::from(anim).blend_delta().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x01) {
                        AnimBlendAssociation::from(anim).blend_delta().bits().write(MINUS_FOUR);
                    }
                } else if cl == 5 {
                    let dk = ducking(ped) as usize;
                    let t = g::<f32>(0xC17738 + 4 * dk).read();
                    if !x(AnimBlendAssociation::from(anim).blend_amount().read()).fcom(X87::from_f32(NINE_TENTHS.get())).test_any(0x41)
                        && !x(AnimBlendAssociation::from(anim).blend_delta().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x01)
                        && !x(cur(anim)).fcom(x(t)).test_any(0x41)
                        && !x(cur(anim)).fsub(x(step(anim))).fcom(x(t)).test_parity(5)
                    {
                        let idx = g::<u8>(0xC17780 + dk).read() as usize;
                        let mut v = [0u32; 3];
                        let vp: GPtr<u8> = GPtr::from_raw(&mut v as *mut [u32; 3]).cast();
                        ug_matrix_mul_vector(
                            vp.cast::<u8>(),
                            ped.matrix().read().into(),
                            melee_hit_offsets().at(idx).ptr(),
                        );
                        let mut fight = [0u32; 10];
                        let fp: GPtr<u8> = GPtr::from_raw(&mut fight as *mut [u32; 10]).cast();
                        ug_fight_ctor(fp, GPtr::<u8>::from(self.target_entity().read()), 0xB, 0x4E20);
                        let a = anim_of(self.into());
                        wr::<u8>(fp, 0x24, 0x10);
                        wr::<u8>(fp, 0x25, dk as u8);
                        wr::<u8>(fp, 0x27, 0xB);
                        wr::<GPtr<u8>>(fp, 0x1C, a);
                        ug_fight_6240b0(fp, ped.into(), vp);
                        wr::<u32>(fp, 0x1C, 0);
                        ug_fight_dtor(fp);
                    }
                    let t = GPtr::<u8>::from(self.target_entity().read());
                    if !t.is_null() {
                        let (pp_ped, pp_t) = (ent_pos(ped.into()), ent_pos(t));
                        let mut d = [0u32; 3];
                        let dp: GPtr<u8> = GPtr::from_raw(&mut d as *mut [u32; 3]).cast();
                        let r = ug_vector_sub(dp, pp_t, pp_ped);
                        wr::<u32>(pp, 0, rd::<u32>(r, 0));
                        wr::<u32>(pp, 4, rd::<u32>(r, 4));
                        wr::<u32>(pp, 8, rd::<u32>(r, 8));
                        let h = x(rd::<f32>(pp, 0)).fchs().fpatan(x(rd::<f32>(pp, 4)));
                        ped.aiming_rotation().write(f32_of(h));
                    }
                } else if cl <= 0 {
                    if cl == 0
                        && !x(AnimBlendAssociation::from(anim).blend_amount().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41)
                        && !x(AnimBlendAssociation::from(anim).blend_delta().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x01)
                    {
                        AnimBlendAssociation::from(anim).blend_delta().bits().write(MINUS_FOUR);
                    }
                } else if cl < 4 && !x(AnimBlendAssociation::from(anim).blend_delta().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x01) {
                    self.pp_firing(ped, anim);
                }
                // step 10 (0x62AC99)
                let mut dead = false;
                self.skip_aim().write_raw(0);
                if ped.ped_ik().flags().read().contains(PedIkFlags::USE_ARM) {
                    let t = GPtr::<u8>::from(self.target_entity().read());
                    if !t.is_null() {
                        if Entity::from(t).info().kind().get() == 3 {
                            ug_ped_get_bone_position(t, pp, 3, 0);
                            let t = GPtr::<u8>::from(self.target_entity().read());
                            if !x(rd::<f32>(t, 0x540)).fcom(X87::from_f32(ZERO.get())).test_parity(0x41) {
                                dead = true;
                            }
                        } else {
                            let pos = ent_pos(t);
                            wr::<u32>(pp, 0, rd::<u32>(pos, 0));
                            wr::<u32>(pp, 4, rd::<u32>(pos, 4));
                            wr::<u32>(pp, 8, rd::<u32>(pos, 8));
                        }
                    } else if ug_ped_is_player(ped.into()) != 0 && g::<u16>(0xB6F1A8).read() == 0x35 {
                        let mut tmp = [0u32, 0, 0x3F33_3333];
                        let tp: GPtr<u8> = GPtr::from_raw(&mut tmp as *mut [u32; 3]).cast();
                        let mut sum = [0u32; 3];
                        let sp: GPtr<u8> = GPtr::from_raw(&mut sum as *mut [u32; 3]).cast();
                        let r = ug_vector_add(sp, ent_pos(ped.into()), tp);
                        let mut cam = [0u32; 3];
                        let cp: GPtr<u8> = GPtr::from_raw(&mut cam as *mut [u32; 3]).cast();
                        let (sx, sy, sz) = (rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8));
                        ug_find_3rd_person_cam_target_vector(
                            GPtr::from_addr(THE_CAMERA),
                            f32::from_bits(0x41A0_0000),
                            f32::from_bits(sx),
                            f32::from_bits(sy),
                            f32::from_bits(sz),
                            cp,
                            pp,
                        );
                    } else {
                        wr::<u32>(pp, 0, self.target_pos().x().read().to_bits());
                        wr::<u32>(pp, 4, self.target_pos().y().read().to_bits());
                        wr::<u32>(pp, 8, self.target_pos().z().read().to_bits());
                    }
                    if nonzero(rd::<f32>(pp, 0)) || nonzero(rd::<f32>(pp, 4)) {
                        ug_vector_sub_assign(pp, ent_pos(ped.into()));
                        ug_vector_normalise(pp.cast::<[f32;3]>());
                        let mut h = x(rd::<f32>(pp, 0))
                            .fchs()
                            .fpatan(x(rd::<f32>(pp, 4)))
                            .fsub_m(ped.current_rotation().read());
                        if !h.fcom(X87::from_f32(PI.get())).test_any(0x41) {
                            h = h.fsub_m(rdata::TWO_PI.get());
                        } else if !h.fcom(X87::from_f32(MINUS_PI.get())).test_parity(5) {
                            h = h.fadd_m(rdata::TWO_PI.get());
                        }
                        let k = X87::from_i32(i32::from(dead)).fmul_m(ZERO_POINT_69813174.get());
                        let skip = if !h.fcom(X87::from_f32(TWO_POINT_0071287.get()).fsub(k)).test_any(0x41) {
                            true
                        } else {
                            !h.fcom(X87::from_f32(MINUS_TWO_POINT_268928.get()).fadd(k)).test_parity(5)
                        };
                        if skip {
                            self.skip_aim().write_raw(1);
                        }
                        let mut at = [0u32; 3];
                        let atp: GPtr<u8> = GPtr::from_raw(&mut at as *mut [u32; 3]).cast();
                        let r = GPtr::<f32>::cast::<u8>(ug_get_at_direction(ped.into(), atp.cast::<f32>()));
                        if dead {
                            let d = x(rd::<f32>(pp, 4))
                                .fmul_m(rd::<f32>(r, 4))
                                .fadd(x(rd::<f32>(pp, 8)).fmul_m(rd::<f32>(r, 8)))
                                .fadd(x(rd::<f32>(pp, 0)).fmul_m(rd::<f32>(r, 0)));
                            if !d.fcom(X87::from_f32(MINUS_FOUR_FIFTHS.get())).test_parity(5) {
                                self.skip_aim().write_raw(1);
                            }
                        }
                    }
                    // 0x62AEB6: the bytes test NOT ducking (gta-reversed's comment has `bIsDucking &&`)
                    if ped.ped_flags().read().bits() & 0x400_0000 == 0 && ped.ped_flags3().byte_intersects(PedFlags3::RIGHT_ARM_BLOCKED) {
                        self.skip_aim().write_raw(1);
                    }
                }
                let l = self.last_cmd().read() as i8;
                if l != 0 && l < 4 && self.skip_aim().read_raw() == 0 {
                    self.aim_gun(ped);
                } else {
                    ug_abort_ik_orig(self.into(), ped.into());
                }
            }
        }
        // 0x62A56D: the bytes call SetMoveAnim unless aim-with-arm, standing and no move control
        if wi_flags(self.into()) & 2 == 0 || ped.ped_flags().read().bits() & 0x400_0000 != 0 || self.has_move_control().read_raw() != 0 {
            self.set_move_anim(ped);
        }
        let n = self.next_cmd().read() as i8;
        if n < 6 && !(n == 4 && is_fire_cmd(self.last_cmd().read() as i8)) {
            self.next_cmd().write(0);
        }
        self.is_in_control().write_raw(0);
        0
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_USE_GUN_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_USE_GUN_GET_TASK_TYPE,
    HOOK_TASK_SIMPLE_USE_GUN_DESTRUCTOR,
    HOOK_TASK_SIMPLE_USE_GUN_ABORT_IK,
    HOOK_TASK_SIMPLE_USE_GUN_CONTROL_GUN,
    HOOK_TASK_SIMPLE_USE_GUN_PLAYER_PASSIVE_CONTROL_GUN,
    HOOK_TASK_SIMPLE_USE_GUN_CONTROL_GUN_MOVE,
    HOOK_USE_GUN_REQUIRE_PISTOL_WHIP,
    HOOK_TASK_SIMPLE_USE_GUN_SET_MOVE_ANIM,
    HOOK_TASK_SIMPLE_USE_GUN_REMOVE_STANCE_ANIMS,
    HOOK_TASK_SIMPLE_USE_GUN_FIRE_GUN,
    HOOK_TASK_SIMPLE_USE_GUN_AIM_GUN,
    HOOK_USE_GUN_FINISH_GUN_ANIM_CB,
    HOOK_USE_GUN_SCALAR_DELETING_DTOR,
    HOOK_TASK_SIMPLE_USE_GUN_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_USE_GUN_SET_PED_POSITION,
    HOOK_TASK_SIMPLE_USE_GUN_START_ANIM,
    HOOK_PED_INTELLIGENCE_GET_TASK_USE_GUN,
    HOOK_TASK_SIMPLE_USE_GUN_PROCESS_PED,
];
