//! The climb task's animation side, `CTaskSimpleClimb::StartAnim`. Ported from the 1.0 US bytes;
//! gta-reversed (`TaskSimpleClimb.cpp`) as a reading aid.

use sa_anim::bindings::anim_set_delete_callback;
use sa_anim::views::{anim_id, AnimBlendAssociation, AnimFlags};
use sa_core::abi::HookReg;
use sa_core::field::wr;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_world::bindings::{anim_blend_animation, ped_set_move_state, stats_get_fat_and_muscle_modifier};
use sa_world::views::Ped;

use crate::common::{ped_set_move_anim, X87};
use crate::views::TaskSimpleClimb;

/// `CDefaultAnimCallback::DefaultAnimCB` and `CTaskSimpleClimb::DeleteAnimCB`, passed as the original addresses.
const DEFAULT_ANIM_CB: u32 = 0x4D_1390;
const DELETE_ANIM_CB: u32 = 0x67_A380;
const ANIM_GROUP_DEFAULT: u32 = 0;
const PEDMOVE_STILL: i32 = 1;
const STAT_PLAYER_MUSCLE: u32 = 1;

const CLIMB_HEIGHT_NONE: i8 = 0;
const CLIMB_HEIGHT_GRAB: i8 = 1;
const CLIMB_HEIGHT_PULL_UP: i8 = 2;
const CLIMB_HEIGHT_STAND_UP: i8 = 3;
const CLIMB_HEIGHT_FINISHED: i8 = 4;
const CLIMB_HEIGHT_VAULT: i8 = 5;
const CLIMB_HEIGHT_FINISHED_VAULT: i8 = 6;

impl TaskSimpleClimb {
    /// Detaches the current anim with the default delete callback.
    fn release_anim(self) {
        if let Some(anim) = self.anim().read() {
            anim_set_delete_callback(anim.ptr(), DEFAULT_ANIM_CB, 0);
        }
    }

    fn set_anim(self, anim: GPtr<u8>, change_position: bool) {
        self.anim().write(anim.into());
        self.has_to_change_position().write(change_position);
        self.has_to_change_animation().write(false);
    }
}

#[hook]
impl TaskSimpleClimb {
    /// By the anim height: grab (the idle hang after an anim, else the jump to the handhold), pull up (from the
    /// grab: straight to standing, paused; else the pull), stand up, vault (quickly after standing), finished
    /// (the ped's idle anim, standing still, the player's move blend ratio cleared, then the finishing anim).
    /// Grab and pull-up keep the position, the rest change it. Then the anim calls back when deleted and, for
    /// the player while it plays, the pull, stand and vault run at the player's muscle modifier.
    #[hook(addr = 0x67DBE0, conv = thiscall, name = "CTaskSimpleClimb::StartAnim",
           expect = "53 56 8B F1 0F BE 46 0D",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn start_anim(self, ped: Ped) {
        let clump = ped.rw_object().read();
        match self.height_for_anim().read() {
            CLIMB_HEIGHT_GRAB => {
                let anim = if self.anim().read().is_some() {
                    self.release_anim();
                    anim_blend_animation(clump, ANIM_GROUP_DEFAULT, anim_id::CLIMB_IDLE, 4.0)
                } else {
                    anim_blend_animation(clump, ANIM_GROUP_DEFAULT, anim_id::CLIMB_JUMP, 8.0)
                };
                self.height_for_pos().write(CLIMB_HEIGHT_GRAB);
                self.set_anim(anim, false);
            }
            CLIMB_HEIGHT_PULL_UP => {
                if self.height_for_pos().read() == CLIMB_HEIGHT_NONE {
                    self.height_for_anim().write(CLIMB_HEIGHT_STAND_UP);
                    self.height_for_pos().write(CLIMB_HEIGHT_STAND_UP);
                    let anim = anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, anim_id::CLIMB_STAND, 4.0);
                    self.anim().write(anim.into());
                    AnimBlendAssociation::from(anim).flags().byte_remove(AnimFlags::IS_PLAYING);
                    self.has_to_change_position().write(false);
                    self.has_to_change_animation().write(false);
                } else {
                    self.release_anim();
                    let anim = anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, anim_id::CLIMB_PULL, 1000.0);
                    self.anim().write(anim.into());
                    self.height_for_pos().write(CLIMB_HEIGHT_PULL_UP);
                    self.has_to_change_position().write(false);
                    self.has_to_change_animation().write(false);
                }
            }
            CLIMB_HEIGHT_STAND_UP => {
                self.release_anim();
                self.set_anim(
                    anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, anim_id::CLIMB_STAND, 1000.0),
                    true,
                );
            }
            CLIMB_HEIGHT_VAULT => {
                self.release_anim();
                let anim = self.anim().read();
                let delta = if anim.is_some_and(|a| a.anim_id().read() as u32 == anim_id::CLIMB_STAND) { 16.0 } else { 1000.0 };
                self.set_anim(anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, anim_id::CLIMB_JUMP_B, delta), true);
            }
            CLIMB_HEIGHT_FINISHED | CLIMB_HEIGHT_FINISHED_VAULT => {
                anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), anim_id::IDLE, 1000.0);
                ped_set_move_state(ped.ptr(), PEDMOVE_STILL);
                ped_set_move_anim(ped.ptr());
                let player_data = ped.player_data().read();
                if !player_data.is_null() {
                    // CPlayerPedData's view is in sa-ped, which this crate does not depend on: its move blend ratio
                    wr::<f32>(player_data, 0x14, 0.0);
                }
                self.release_anim();
                let id = if self.height_for_anim().read() == CLIMB_HEIGHT_FINISHED_VAULT {
                    anim_id::CLIMB_JUMP2FALL
                } else {
                    anim_id::CLIMB_STAND_FINISH
                };
                self.set_anim(anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, id, 1000.0), true);
            }
            _ => {}
        }
        let Some(anim) = self.anim().read() else {
            return;
        };
        anim_set_delete_callback(anim.ptr(), DELETE_ANIM_CB, self.ptr().addr() as u32);
        if ped.player_data().read().is_null() {
            return;
        }
        let anim = self.anim().get();
        if !anim.flags().byte_intersects(AnimFlags::IS_PLAYING) {
            return;
        }
        if matches!(anim.anim_id().read() as u32, anim_id::CLIMB_PULL | anim_id::CLIMB_STAND | anim_id::CLIMB_JUMP_B) {
            let speed = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(STAT_PLAYER_MUSCLE)).to_f32();
            self.anim().get().speed().write(speed);
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_CLIMB_START_ANIM];
