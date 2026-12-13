//! FRONTIER-2 turn 10, lane A (batch `frontier2-a15`): the last AI frontier virtual, ported from the 1.0 US bytes
//! (gta-reversed read as an aid; where it differs the bytes win).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{task_simple_ctor, task_timer_is_out_of_time};
use sa_anim::bindings::{anim_add_block_ref, anim_get_animation, get_animation_block};
use sa_world::bindings::entity_register_reference;
use crate::common::{g, rd, wr, x};
use crate::frontier_a_t9::{are_anims_loaded, interior_blend_group, interior_start_timer, interior_step_to_info};
use sa_core::bindings::{clump_get_association, general_limit_radian_angle, matrix_mul_vec, matrix_set_rotate_z_only};
use sa_core::crt::rand_at;
use sa_world::bindings::{placeable_set_posn, ped_set_move_state};
use sa_world::world::common::entity_pos;
use crate::views::TaskSimpleHoldEntity;
use sa_core::view::View;
use sa_world::views::Ped;
use crate::views::TaskInteriorSitAtDesk;
use sa_core::views::EntityFlags;
use sa_core::views::Entity;
use sa_anim::views::AnimBlendAssociation;

orig! {
    /// `CTaskInteriorSitAtDesk::StartRandomLoopAnim(CPed*, float blendDelta)` (0x677780, `ret 8`)
    fn desk_start_random_loop_anim(t: GPtr<u8>, ped: GPtr<u8>, delta: f32) = thiscall 0x677780 => unported;
    /// `CTaskInteriorSitAtDesk::StartRandomOneOffAnim(CPed*)` (0x677880, `ret 4`)
    fn desk_start_random_one_off_anim(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x677880 => unported;
}

/// `CTaskInteriorSitAtDesk::FinishAnimCB` (0x676190).
const SIT_AT_DESK_FINISH_CB: u32 = 0x676190;
/// The desk offset vector (0xC18C6C).
const DESK_OFFSET: usize = 0xC18C6C;
/// 0x858CB8: pi
const PI: f32 = f32::from_bits(0x4049_0FDB);

#[hook]
impl TaskInteriorSitAtDesk {
    /// `CTaskInteriorSitAtDesk::ProcessPed(CPed*)` (0x677920, `ret 4`, AL). int_office anims (group 0x55): 0x148 sit
    /// down, 0x149 stand up, 0x14A..0x150 the loops / one-offs; anim +0x14, previous anim +0x18, the stand-up timer
    /// +0x1C, the one-off timer +0x28 (active +0x30), +0x34 "place the ped", +0x35 finished, +0x36 aborting, +0x10 start
    /// sitting. `SetMoveState(1)`. Finished with 0x149 gone: the ped turned by pi (`LimitRadianAngle`, +0x55C / +0x558
    /// and the matrix's Z rotation or +0x10), 1. Aborting: without the anims 1; sit-down → blend delta -8; a loop (not
    /// being placed) → stand-up blended (1000), 0; stand-up → its +0x24 = 2. No anim (with the anims): the first run
    /// sits down (blend 4) unless +0x10, which (like a finished sit-down) starts the timer and a random loop (1000,
    /// placed); after a one-off (0x14D..0x150) a random loop (4); 0. With an anim: placing moves the ped to its matrix
    /// times the desk offset (loops 0x14A..0x14C) or minus it (stand-up), else its own position, z kept; the timer out →
    /// stand-up; else the one-off timer out → `rand() < 0x3FFF` a one-off, else a loop (4); sitting down steps towards
    /// the interior info. 0.
    #[hook(addr = 0x677920, conv = thiscall, name = "CTaskInteriorSitAtDesk::ProcessPed", expect = "83 EC 24 53 55 56 8B F1",
           route = "L2", hazards = "heap-writes,ax-al-return,stack-residue",
           note = "the original stores floats over its own ped argument slot; AL result")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let anim = self.anim().get().ptr();
        let cur = if anim.is_null() { -1 } else { i32::from(AnimBlendAssociation::from(anim).anim_id().read()) };
        ped_set_move_state(ped.ptr(), 1);
        if self.task_finished().read() && clump_get_association(ped.rw_object().read(), 0x149).is_null() {
            let h = x(ped.current_rotation().read()).fadd_m(PI).to_f32();
            let h = general_limit_radian_angle(h) as f32;
            ped.aiming_rotation().write(h);
            ped.current_rotation().write(h);
            let m = ped.matrix().get().ptr();
            if m.is_null() {
                ped.placement().heading().write(h);
            } else {
                matrix_set_rotate_z_only(m, h);
            }
            return 1;
        }
        if self.task_aborting().read() {
            if are_anims_loaded(2) == 0 {
                return 1;
            }
            if cur == 0x148 {
                self.anim().get().blend_delta().write(-8.0);
            } else if (0x14A..=0x150).contains(&cur) {
                if !self.update_ped_pos().read() {
                    interior_blend_group(self.ptr(), ped.ptr(), 0x55, 0x149, 1000.0, SIT_AT_DESK_FINISH_CB, true);
                    self.update_ped_pos().write(true);
                    return 0;
                }
            } else if cur == 0x149 {
                self.anim().get().speed().write(2.0);
            }
        }
        if self.anim().get().ptr().is_null() {
            if are_anims_loaded(2) == 0 {
                return 0;
            }
            let prev = rd::<i32>(self.ptr(), 0x18);
            if prev == -1 {
                if !self.do_instantly().read() {
                    interior_blend_group(self.ptr(), ped.ptr(), 0x55, 0x148, 4.0, SIT_AT_DESK_FINISH_CB, false);
                    return 0;
                }
            } else if prev != 0x148 {
                if (0x14D..=0x150).contains(&prev) {
                    desk_start_random_loop_anim(self.ptr(), ped.ptr(), 4.0);
                }
                return 0;
            }
            interior_start_timer(self.ptr());
            desk_start_random_loop_anim(self.ptr(), ped.ptr(), 1000.0);
            self.update_ped_pos().write(true);
            return 0;
        }
        if self.update_ped_pos().read() {
            let m = ped.matrix().get().ptr();
            let mut p: [f32; 3] = core::array::from_fn(|i| rd::<f32>(entity_pos(ped.ptr()), 4 * i as isize));
            let z = p[2];
            if (0x14A..=0x14C).contains(&cur) {
                let mut o = [0f32; 3];
                matrix_mul_vec(GPtr::from_raw(o.as_mut_ptr()).cast(), m, GPtr::from_addr(DESK_OFFSET));
                p = o;
            } else if cur == 0x149 {
                let mut neg: [f32; 3] = core::array::from_fn(|i| x(g::<f32>(DESK_OFFSET + 4 * i).read()).fchs().to_f32());
                let mut o = [0f32; 3];
                matrix_mul_vec(GPtr::from_raw(o.as_mut_ptr()).cast(), m, GPtr::from_raw(neg.as_mut_ptr()).cast());
                p = o;
            }
            p[2] = z;
            placeable_set_posn(ped.ptr(), GPtr::from_raw(p.as_mut_ptr()));
            self.update_ped_pos().write(false);
        }
        if self.task_timer().started().read() && task_timer_is_out_of_time(self.task_timer().ptr()) != 0 {
            if self.anim().get().anim_id().read() != 0x149 {
                interior_blend_group(self.ptr(), ped.ptr(), 0x55, 0x149, 1000.0, SIT_AT_DESK_FINISH_CB, true);
                self.update_ped_pos().write(true);
            }
        } else if self.anim_timer().started().read() && task_timer_is_out_of_time(self.anim_timer().ptr()) != 0 {
            self.anim_timer().started().write(false);
            if rand_at(0x677C65) < 0x3FFF {
                desk_start_random_one_off_anim(self.ptr(), ped.ptr());
            } else {
                desk_start_random_loop_anim(self.ptr(), ped.ptr(), 4.0);
            }
        }
        if self.anim().get().anim_id().read() == 0x148 {
            interior_step_to_info(self.ptr(), ped);
        }
        0
    }
}

#[hook]
impl TaskSimpleHoldEntity {
    /// `CTaskSimpleHoldEntity::CTaskSimpleHoldEntity(CEntity*, const CVector* offset, uint8 boneFrameId, uint8 boneFlags,
    /// const char* animName, const char* animBlockName, eAnimationFlags)` (0x691470, `ret 0x1C`): the `CTaskSimple` base,
    /// vtable 0x870B2C, +8 the entity, +0xC..+0x14 the offset (0 without one), +0x18 / +0x19 the bone bytes, +0x20 = 0xBF
    /// (no anim id), +0x24 = 0, +0x34 = 0, +0x35 = 1, +0x36 = 0, +0x38 = 0; a held entity gets flag 0x400 in +0x1C and a
    /// registered reference; +0x28 the anim flags, +0x2C `GetAnimationBlock(animBlockName)`, +0x30
    /// `GetAnimation(animName, block)`, and the block gets a reference (`AddAnimBlockRef(block index)`). Returns this.
    #[hook(addr = 0x691470, conv = thiscall, name = "CTaskSimpleHoldEntity::Constructor-2", this = "CTaskSimpleHoldEntity",
           expect = "6A FF 68 68 72 84 00",
           route = "L2", hazards = "heap-writes")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, ent: GPtr<u8>,
        off: GPtr<u32>,
        bone: u8,
        bone_flags: u8,
        anim: GPtr<u8>,
        block_name: GPtr<u8>,
        anim_flags: u32,
    ) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        wr(self.ptr(), 8, ent);
        self.vtable().write(0x870B2C);
        for o in [0xC, 0x10, 0x14] {
            wr::<u32>(self.ptr(), o, 0);
        }
        self.bone_frame_id().write(bone);
        self.bone_flags().write(bone_flags);
        wr::<u32>(self.ptr(), 0x20, 0xBF);
        wr::<u32>(self.ptr(), 0x24, 0);
        self.entity_dropped().write(false);
        self.entity_requires_processing().write(true);
        self.disallow_dropping_on_anim_end().write(false);
        self.anim_blend_association().write(None);
        if !off.is_null() {
            self.position().x().bits().write(off.read());
            self.position().y().bits().write(off.wrapping_index(1).read());
            self.position().z().bits().write(off.wrapping_index(2).read());
        }
        let e = self.entity_to_hold().get().ptr();
        if !e.is_null() {
            Entity::from(e).flags().write(EntityFlags::from_bits_retain(Entity::from(e).flags().read().bits() | 0x400));
            entity_register_reference(self.entity_to_hold().get().ptr().into(), self.entity_to_hold().ptr());
        }
        self.flags().write(anim_flags as i32);
        let block = get_animation_block(block_name);
        wr(self.ptr(), 0x2C, block);
        wr(self.ptr(), 0x30, anim_get_animation(anim, block));
        anim_add_block_ref(((self.anim_block().bits().read().wrapping_sub(0xB5_D4A0)) as i32) >> 5);
        self.ptr()
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_INTERIOR_SIT_AT_DESK_PROCESS_PED, HOOK_TASK_SIMPLE_HOLD_ENTITY_CONSTRUCTOR];
