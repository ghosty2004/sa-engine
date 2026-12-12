//! `CTaskSimpleClimb::ProcessPed`, the per-frame climb: the ped is pulled to the handhold offset of its height,
//! the anim heights advance on the pad's jump input, and the task finishes (stand-up / vault) or aborts. Ported
//! from the 1.0 US bytes; gta-reversed (`TaskSimpleClimb.cpp`) as a reading aid (its frame-rate speed fix is
//! NOTSA and not ported). x87 arithmetic follows the original's instruction order.

use sa_anim::views::{anim_id, AnimBlendAssociation, AnimFlags};
use sa_core::abi::HookReg;
use sa_core::bindings::{matrix_mul_vec, vector_magnitude};
use sa_core::field::copy3;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::timer::TIME_STEP;
use sa_core::view::View;
use sa_core::views::{EntityFlags, Physical, PhysicalFlags, Vector};
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_stream::bindings::{ped_is_player, simple_transform_update_matrix};
use sa_world::bindings::{
    event_sound_quiet_ctor, get_event_global_group, get_pad_from_player, pad_get_exit_vehicle,
    physical_apply_move_force_5429f0, physical_get_speed, placeable_allocate_matrix, placeable_set_posn,
    set_orientation, vec_mul_assign, vector_add_assign, vector_div, vector_scale, vector_sub,
};
use sa_world::views::{Ped, PedFlags, Vehicle, VehicleKind};

use crate::bindings::{event_sound_quiet_dtor, pad_jump_just_down};
use crate::climb_test::{
    AT_EDGE_OFFSET_HORZ, AT_EDGE_OFFSET_VERT, HANGING_OFFSET_HORZ, HANGING_OFFSET_VERT, STAND_UP_OFFSET_HORZ,
    STAND_UP_OFFSET_VERT, VAULT_OFFSET_HORZ, VAULT_OFFSET_VERT,
};
use crate::common::*;
use crate::views::{EventGroup, TaskSimpleClimb};

sa_core::globals! {
    list GLOBALS;
    /// The vaulting ped's speed when the climb ends: its forward axis times this, plus this down.
    pub static VAULT_FINISH_FORWARD_SPEED @ 0x8D2F90: f32 = 0.02;
    pub static VAULT_FINISH_FALL_SPEED @ 0x8D2F8C: f32 = -0.05;
}

const MAX_TRAIN_SPEED: Global<f32> = rdata::ONE_TENTH;
const MOVE_SNAP_DISTANCE_SQ: Global<f32> = rdata::ONE_TENTH;
const APPROACH_FRACTION: Global<f32> = rdata::QUARTER;
const MAX_APPROACH_SPEED: Global<f32> = rdata::ONE_FIFTH;
const SECONDS_PER_STEP: Global<f32> = rdata::ONE_FIFTIETH;
const MS_PER_SECOND: Global<f32> = rdata::THOUSAND;
const STUCK_PUSH_BACK: Global<f32> = rdata::MINUS_ONE_TENTH;
const FINISH_FORWARD_SPEED: Global<f32> = rdata::ONE_TWENTIETH;
const FINISH_FALL_SPEED: Global<f32> = rdata::ONE_HUNDREDTH;

orig! {
    /// `CTaskSimpleClimb::StartSpeech(CPed*)`
    fn climb_start_speech(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x67A320 => unported;
    /// `CPad::GetJump()`
    fn pad_get_jump(pad: GPtr<u8>) -> u8 = thiscall 0x540750 => unported;
}

const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_OBJECT: u8 = 4;
const ABORT_PRIORITY_URGENT: i32 = 1;
const CLIMB_HEIGHT_GRAB: i8 = 1;
const CLIMB_HEIGHT_PULL_UP: i8 = 2;
const CLIMB_HEIGHT_STAND_UP: i8 = 3;
const CLIMB_HEIGHT_FINISHED: u8 = 4;
const CLIMB_HEIGHT_VAULT: i8 = 5;
const CLIMB_HEIGHT_FINISHED_VAULT: i8 = 6;
const STUCK_MS: i16 = 1000;
const STUCK_HANGING_MS: i16 = 500;
const QUIET_SOUND_VOLUME: f32 = 50.0;
const FADE_OUT_DELTA: f32 = -8.0;

fn buf<T>(v: &mut [T]) -> GPtr<u8> {
    GPtr::from_raw(v.as_mut_ptr()).cast()
}

/// `blend == 1.0` as `test ah, 0x44; jp`: equal only.
fn blend_is_one(anim: AnimBlendAssociation) -> bool {
    !x(anim.blend_amount().read()).fcom(x(rdata::ONE.get())).test_parity(0x44)
}

impl TaskSimpleClimb {
    /// Clears the ped's ignored-collision entity when it is the climb entity.
    fn release_ignored(self, ped: Ped) {
        if ped.entity_ignored_collision().read() == GPtr::<u8>::from(self.climb_entity().read()) {
            ped.entity_ignored_collision().write(None);
        }
    }

    fn abort(self, ped: Ped) {
        self.make_abortable(ped, ABORT_PRIORITY_URGENT, None);
    }
}

#[hook]
impl TaskSimpleClimb {
    /// Finished: the ped stops ignoring the climb entity. A missing entity, a movable object or a moving train
    /// aborts. The ped is pulled to the handhold offset of the position height (snapped when the height just
    /// changed), carried along by a moving entity; a pull that takes too long marks the climb invalid, aborts and
    /// pushes the ped back. Reaching the stand-up or vault height ends the climb with a step forward (and a
    /// quiet sound for the player). Otherwise the anim height advances at the anim's end (by its kind, on the
    /// pad's jump), exit-vehicle aborts, a blocked stand-up aborts, a free vault is taken; the ped faces the
    /// handhold.
    #[hook(addr = 0x680DC0, conv = thiscall, name = "CTaskSimpleClimb::ProcessPed",
           expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "x87-transcendental,heap-writes,ax-al-return,uninit-locals",
           recs = "grove-walk",
           note = "fsin / fcos / fpatan; a position height outside 1..6 reads uninitialised offsets (0 here)")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.has_finished().read() {
            self.release_ignored(ped);
            return 1;
        }
        let Some(entity) = self.climb_entity().read() else {
            self.abort(ped);
            return 1;
        };
        let kind = entity.info().kind().get();
        if kind == ENTITY_TYPE_OBJECT {
            let flags = entity.flags().read();
            if !flags.contains(EntityFlags::IS_STATIC)
                && !flags.contains(EntityFlags::IS_STATIC_WAITING_FOR_COLLISION)
                && !entity.downcast::<Physical>().physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE)
            {
                self.abort(ped);
                return 1;
            }
        }
        if kind == ENTITY_TYPE_VEHICLE && entity.downcast::<Vehicle>().sub_kind().read() == VehicleKind::Train {
            let speed = entity.downcast::<Physical>().move_speed();
            let (vx, vy, vz) = (x(speed.x().read()), x(speed.y().read()), x(speed.z().read()));
            let magnitude = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt();
            if !magnitude.fcom(x(MAX_TRAIN_SPEED.get())).test_any(0x41) {
                self.abort(ped);
                return 1;
            }
        }
        if kind == ENTITY_TYPE_VEHICLE {
            ped.entity_ignored_collision().write(Some(entity));
        }
        if self.anim().read().is_none() || self.has_to_change_animation().read() {
            self.start_anim(ped);
            climb_start_speech(self.ptr(), ped.ptr());
        }

        let mut heading = self.handhold_heading().read();
        let hold = self.handhold_pos();
        let mut hand = [hold.x().read(), hold.y().read(), hold.z().read()];
        let entity = self.climb_entity().get();
        let entity_kind = entity.info().kind().get();
        let physical = entity_kind > 1 && entity_kind < 5;
        if physical {
            if entity.matrix().read().is_none() {
                placeable_allocate_matrix(entity.ptr().into());
                simple_transform_update_matrix(entity.placement().ptr(), entity.matrix().read().into());
            }
            let mut out = [0f32; 3];
            let moved = Vector::from(matrix_mul_vec(buf(&mut out), entity.matrix().read().into(), buf(&mut hand)));
            hand = [moved.x().read(), moved.y().read(), moved.z().read()];
            let holder = self.climb_entity().get();
            let entity_heading = match holder.matrix().read() {
                Some(m) => x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read())),
                None => x(holder.placement().heading().read()),
            };
            heading = entity_heading.fadd_m(heading).to_f32();
        }
        let hand_ptr = buf(&mut hand);
        let mut new_height = false;
        if self.has_to_change_position().read()
            && let Some(anim) = self.anim().read()
            && blend_is_one(anim)
        {
            new_height = true;
            self.has_to_change_position().write(false);
            self.height_for_pos().write(self.height_for_anim().read());
        }
        let pos_height = self.height_for_pos().read();
        if pos_height > 0 {
            let (horz, vert) = match pos_height {
                CLIMB_HEIGHT_GRAB | CLIMB_HEIGHT_PULL_UP => (HANGING_OFFSET_HORZ.get(), HANGING_OFFSET_VERT.get()),
                CLIMB_HEIGHT_STAND_UP | CLIMB_HEIGHT_VAULT => (AT_EDGE_OFFSET_HORZ.get(), AT_EDGE_OFFSET_VERT.get()),
                4 => (STAND_UP_OFFSET_HORZ.get(), STAND_UP_OFFSET_VERT.get()),
                CLIMB_HEIGHT_FINISHED_VAULT => (VAULT_OFFSET_HORZ.get(), VAULT_OFFSET_VERT.get()),
                _ => (0.0, 0.0),
            };
            let mut target = [
                x(hand[0]).fsub(x(heading).fsin().fmul_m(horz)).to_f32(),
                x(heading).fcos().fmul_m(horz).fadd_m(hand[1]).to_f32(),
                x(hand[2]).fadd(x(vert)).to_f32(),
            ];
            let target_ptr = buf(&mut target);
            let ped_pos = ped.position();
            let mut carried = [0f32; 3];
            let dz = x(target[2]).fsub_m(ped_pos.z().read()).to_f32();
            let dy = x(target[1]).fsub_m(ped_pos.y().read()).to_f32();
            let dx = x(target[0]).fsub_m(ped_pos.x().read()).to_f32();
            let mut delta = [dx, dy, dz];
            let distance_sq = x(dx).fmul_m(dx).fadd(x(dy).fmul_m(dy)).fadd(x(dz).fmul_m(dz)).to_f32();
            let entity_flags = entity.flags().read();
            if !entity_flags.contains(EntityFlags::IS_STATIC)
                && !entity_flags.contains(EntityFlags::IS_STATIC_WAITING_FOR_COLLISION)
                && physical
            {
                let mut rel = [0f32; 3];
                let r = Vector::from(vector_sub(buf(&mut rel), target_ptr, entity.position().ptr()));
                let point = CVector::new(r.x().read(), r.y().read(), r.z().read());
                let mut out = [0f32; 3];
                let s = Vector::from(physical_get_speed(entity.ptr(), buf(&mut out).cast(), point).cast::<u8>());
                carried = [s.x().read(), s.y().read(), s.z().read()];
            }
            let move_speed = ped.move_speed();
            if new_height {
                placeable_set_posn(ped.ptr(), target_ptr.cast());
                copy3(move_speed.ptr(), buf(&mut carried));
            } else if !x(distance_sq).fcom(x(MOVE_SNAP_DISTANCE_SQ.get())).test_parity(0x05) {
                ped.ped_flags().update(|f| f - PedFlags::IS_STANDING);
                let mut out = [0f32; 3];
                let r = vector_div(buf(&mut out), buf(&mut delta), TIME_STEP.get());
                copy3(move_speed.ptr(), r);
                vector_add_assign(move_speed.ptr(), buf(&mut carried));
                let anim = self.anim().get();
                if !anim.flags().byte_intersects(AnimFlags::IS_PLAYING)
                    && self.height_for_anim().read() == CLIMB_HEIGHT_STAND_UP
                {
                    if self.test_for_vault(ped, hand_ptr.into(), heading) != 0 {
                        self.height_for_anim().write(CLIMB_HEIGHT_VAULT);
                        self.has_to_change_animation().write(true);
                    } else {
                        self.anim().get().flags().byte_insert(AnimFlags::IS_PLAYING);
                    }
                }
            } else {
                ped.ped_flags().update(|f| f - PedFlags::IS_STANDING);
                let mut quarter = [
                    x(dx).fmul_m(APPROACH_FRACTION.get()).to_f32(),
                    x(dy).fmul_m(APPROACH_FRACTION.get()).to_f32(),
                    x(dz).fmul_m(APPROACH_FRACTION.get()).to_f32(),
                ];
                let mut out = [0f32; 3];
                let r = vector_div(buf(&mut out), buf(&mut quarter), TIME_STEP.get());
                copy3(move_speed.ptr(), r);
                let speed = X87::from_f64_exact(vector_magnitude(move_speed.ptr().cast()));
                if !speed.fcom(x(MAX_APPROACH_SPEED.get())).test_any(0x41) {
                    vec_mul_assign(move_speed.ptr(), x(MAX_APPROACH_SPEED.get()).fdiv(speed).to_f32());
                }
                vector_add_assign(move_speed.ptr(), buf(&mut carried));
                let anim = self.anim().get();
                if !anim.flags().byte_intersects(AnimFlags::IS_PLAYING) || anim.anim_id().read() as u32 == anim_id::CLIMB_IDLE {
                    let step_ms =
                        ftol32(x(TIME_STEP.get()).fmul_m(SECONDS_PER_STEP.get()).fmul_m(MS_PER_SECOND.get())) as u16;
                    let counter = self.get_to_pos_counter().read().wrapping_add(step_ms);
                    self.get_to_pos_counter().write(counter);
                    let counter = counter as i16;
                    if counter > STUCK_MS || (anim.anim_id().read() as u32 == anim_id::CLIMB_IDLE && counter > STUCK_HANGING_MS) {
                        self.is_invalid_climb().write(true);
                        self.make_abortable(ped, ABORT_PRIORITY_URGENT, None);
                        let push = x(ped.mass().read()).fmul_m(STUCK_PUSH_BACK.get()).to_f32();
                        let mut out = [0f32; 3];
                        let r = Vector::from(vector_scale(buf(&mut out), push, ped.matrix().get().forward().ptr()));
                        physical_apply_move_force_5429f0(ped.ptr(), CVector::new(r.x().read(), r.y().read(), r.z().read()));
                    }
                }
            }
        }
        if new_height && matches!(self.height_for_pos().read() as u8, CLIMB_HEIGHT_FINISHED | 6) {
            self.has_finished().write(true);
            let mut flags = ped.ped_flags().read() - (PedFlags::IS_IN_THE_AIR | PedFlags::IS_LANDING);
            ped.ped_flags().write(flags);
            let forward = ped.matrix().get().forward();
            let move_speed = ped.move_speed();
            if self.height_for_pos().read() == CLIMB_HEIGHT_FINISHED_VAULT {
                let mut out = [0f32; 3];
                let r = Vector::from(vector_scale(buf(&mut out), VAULT_FINISH_FORWARD_SPEED.get(), forward.ptr()));
                let z = x(VAULT_FINISH_FALL_SPEED.get()).fadd_m(r.z().read()).to_f32();
                let (rx, ry) = (r.x().read(), r.y().read());
                move_speed.x().write(rx);
                move_speed.y().write(ry);
                move_speed.z().write(z);
                flags = (flags - PedFlags::IS_STANDING) | PedFlags::WAS_STANDING;
            } else {
                let z = x(forward.z().read()).fmul_m(FINISH_FORWARD_SPEED.get()).fsub_m(FINISH_FALL_SPEED.get()).to_f32();
                let y = x(forward.y().read()).fmul_m(FINISH_FORWARD_SPEED.get()).to_f32();
                let x_speed = x(forward.x().read()).fmul_m(FINISH_FORWARD_SPEED.get()).to_f32();
                flags |= PedFlags::IS_STANDING | PedFlags::WAS_STANDING;
                move_speed.x().write(x_speed);
                move_speed.y().write(y);
                move_speed.z().write(z);
            }
            ped.ped_flags().write(flags);
            if ped_is_player(ped.ptr()) != 0 {
                let mut pos = [0f32; 3];
                let mut event = [0u32; 16];
                let event = buf(&mut event);
                event_sound_quiet_ctor(event, ped.ptr(), QUIET_SOUND_VOLUME, u32::MAX, buf(&mut pos));
                EventGroup::from(get_event_global_group()).add(event.into(), 0);
                event_sound_quiet_dtor(event);
            }
            if let Some(anim) = self.anim().read() {
                anim.blend_delta().write(FADE_OUT_DELTA);
            }
            self.release_ignored(ped);
            return 1;
        }
        let pad = if ped_is_player(ped.ptr()) != 0 { get_pad_from_player(ped.ptr()) } else { GPtr::NULL };
        let anim = self.anim().read();
        if let Some(anim) = anim
            && blend_is_one(anim)
        {
            let total = || x(anim.hierarchy().get().total_time().read());
            let at_end = || !total().fcom(x(anim.current_time().read())).test_parity(0x44);
            let past_end = || !total().fcom(x(anim.time_step().read()).fadd_m(anim.current_time().read())).test_parity(0x41);
            let advance = || {
                self.height_for_anim().update(|h| h.wrapping_add(1));
                self.has_to_change_animation().write(true);
            };
            match anim.anim_id().read() as i32 as u32 {
                anim_id::CLIMB_JUMP => {
                    if past_end() {
                        if self.has_to_force_climb().read() || (!pad.is_null() && pad_get_jump(pad) != 0) {
                            advance();
                        }
                        self.start_anim(ped);
                    }
                }
                anim_id::CLIMB_IDLE => {
                    if self.has_to_force_climb().read() || pad.is_null() || pad_get_jump(pad) != 0 {
                        advance();
                    }
                }
                anim_id::CLIMB_PULL | anim_id::CLIMB_STAND => {
                    if at_end() {
                        advance();
                    }
                }
                anim_id::CLIMB_JUMP_B => {
                    if past_end() {
                        advance();
                    }
                }
                _ => {
                    if at_end() && ((!pad.is_null() && pad_jump_just_down(pad) != 0) || self.has_to_force_climb().read()) {
                        advance();
                    }
                }
            }
        }
        if !pad.is_null() && pad_get_exit_vehicle(pad) != 0 {
            self.abort(ped);
        } else {
            let pos_height = self.height_for_pos().read();
            let anim = self.anim().read();
            if (pos_height == CLIMB_HEIGHT_STAND_UP || pos_height == CLIMB_HEIGHT_VAULT)
                && anim.is_some_and(|a| a.flags().byte_intersects(AnimFlags::IS_PLAYING))
            {
                if self.test_for_stand_up(ped, hand_ptr.into(), heading) == 0 {
                    self.abort(ped);
                }
            } else if self.height_for_anim().read() == CLIMB_HEIGHT_STAND_UP
                && pos_height < CLIMB_HEIGHT_STAND_UP
                && self.test_for_vault(ped, hand_ptr.into(), heading) != 0
            {
                self.height_for_anim().write(CLIMB_HEIGHT_VAULT);
            }
        }
        ped.aiming_rotation().write(heading);
        ped.current_rotation().write(heading);
        set_orientation(ped.ptr(), 0.0, 0.0, heading);
        0
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_CLIMB_PROCESS_PED];
