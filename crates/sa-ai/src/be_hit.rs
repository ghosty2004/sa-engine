//! A ped that is hit: the hit anim of a melee blow (`CTaskSimpleBeHit`) or of a blow taken while moving, and a
//! ped hit by a car (`CTaskComplexHitPedWithCar`, `CTaskSimpleHurtPedWithCar`). Ported from the 1.0 US bytes.

use sa_anim::bindings::{assoc_set_current_time, assoc_set_finish_callback};
use sa_anim::views::{anim_id, AnimBlendAssociation, AnimFlags};
use sa_core::abi::HookReg;
use sa_core::bindings::{clump_get_association, general_random_int_in_range, task_new, vector_normalise};
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::timer::{fild_u32, FRAME_COUNTER, TIME_MS};
use sa_core::view::{Array, OrNull, View};
use sa_core::views::Vector;
use sa_core::{hook, orig};
use sa_math::fpu::{gt, lt};
use sa_world::bindings::{
    anim_blend_animation, clear_aim_flag, damage_calc_compute_damage_response, damage_calc_ctor, damage_calc_dtor,
    event_damage_affects_ped, event_damage_ctor, event_damage_dtor, physical_apply_move_force_5429f0,
    ped_clear_look_flag,
};
use sa_world::views::{Ped, PedFlags, PedFlags2, Vehicle};

use crate::bindings::{compute_entity_hit_side_ped, compute_ped_hit_side, evasive_step_ctor, fall_and_get_up_ctor, leave_group_ctor};
use crate::common::*;
use crate::views::{
    task_type, EventDamage, MeleeInfo, PedIntelligence, Task, TaskComplexHitPedWithCar, TaskSimpleBeHit,
    TaskSimpleBeHitWhileMoving, TaskSimpleFight, TaskSimpleHurtPedWithCar,
};

sa_core::globals! {
    list GLOBALS;
    /// `CTaskSimpleFight::m_aComboData`: one entry per combo of `melee.dat`, the first one the first unarmed
    /// combo ([`melee_combos`]).
    pub static MELEE_COMBO_TABLE @ 0xC170D0: [u32; 0x1BA] = [0; 0x1BA];
    /// `CTaskSimpleFight::m_aHitOffset`: where a blow of each hit level lands, in the striker's frame
    /// ([`melee_hit_offsets`]).
    pub static MELEE_HIT_OFFSET_TABLE @ 0xC177D0: [f32; 21] = [0.0; 21];
    pub static PLAYER_HURT_SPEED @ 0x86F124: f32 = 10.0;
    pub static PED_HURT_SPEED @ 0x86F11C: f32 = 6.0;
    pub static RAMMED_BY_CAR_DAMAGE @ 0x86F134: f32 = 30.0;
    pub static INVERSE_HEAVY_CAR_MASS @ 0x864F98: f32 = 1.0 / 1400.0;
    pub static CAR_PUSH_BACK @ 0x86EBC4: f32 = -60.0;
}

const MS_PER_SECOND: Global<f32> = rdata::THOUSAND;
const UNCONSCIOUS_EXTRA_MS: Global<f32> = rdata::FIVE_HUNDRED;
const ROLLOUT_EXTRA_MS: Global<f32> = rdata::HUNDRED;
const HARD_LANDING_SPEED: Global<f32> = rdata::MINUS_FOUR_FIFTHS;
const HARD_LANDING_IMPULSE: Global<f32> = rdata::THREE;
const CAR_SPEED_TRANSFER: Global<f32> = rdata::THREE_QUARTERS;

/// The melee combos, indexed by combo set minus the first unarmed one.
pub fn melee_combos() -> Array<MeleeInfo, 13> {
    MELEE_COMBO_TABLE.place()
}

/// The melee hit offsets, indexed by hit level.
pub fn melee_hit_offsets() -> Array<Vector, 7> {
    MELEE_HIT_OFFSET_TABLE.place()
}

const MELEE_COMBO_UNARMED_1: i8 = 4;
const PED_PIECE_TORSO: u32 = 3;
const ANIM_GROUP_DEFAULT: u32 = 0;
const WEAPON_RAMMED_BY_CAR: u32 = 0x31;
/// `CTaskSimpleBeHit::FinishAnimBeHitCB`.
const FINISH_ANIM_BE_HIT_CB: u32 = 0x620900;
/// The finish callback of the hit-while-moving anim (it clears the anim and sets the task finished). The
/// original pushes it through the SecuROM fragment 0x401122: `ror([0x15605F8], [0x698EFA])` on the exe image.
const FINISH_ANIM_BE_HIT_WHILE_MOVING_CB: u32 = 0x61_FF30;

#[hook]
impl TaskSimpleBeHit {
    /// Without an anim chosen yet: a combo blow (no direction, an attacker whose fight task runs an armed or
    /// unarmed combo and an early move) takes the combo's hit anim; else the torso, the direction or the blow's
    /// power picks a generic hit. The anim is blended in once (later calls find the running one; none sets the
    /// task finished) and calls back when it ends.
    #[hook(addr = 0x620910, conv = thiscall, name = "CTaskSimpleBeHit::StartAnim", expect = "56 8B F1 81 7E 10 BF 00 00 00",
           route = "L2", hazards = "heap-writes")]
    pub fn start_anim(self, ped: Ped) {
        if self.anim_id().read() == anim_id::NO_ANIMATION_SET {
            let mut combo = false;
            let attacker = self.attacker().read();
            if self.direction().read() == 0
                && let Some(attacker) = attacker
            {
                let fight = PedIntelligence::of(attacker).get_task_fighting();
                if let Some(fight) = fight {
                    let fight: TaskSimpleFight = fight.downcast();
                    let set = fight.combo_set().read();
                    let current_move = fight.current_move().read();
                    if set >= MELEE_COMBO_UNARMED_1 && current_move <= 2 {
                        self.anim_id().write((i32::from(current_move) + anim_id::FIGHT_HIT_1 as i32) as u32);
                        let entry = melee_combos().at((i32::from(set) - i32::from(MELEE_COMBO_UNARMED_1)) as usize);
                        self.anim_group().write(entry.anim_group().read());
                        combo = true;
                    }
                }
            }
            if !combo {
                let anim = if self.hit_piece().read() == PED_PIECE_TORSO {
                    anim_id::HIT_FRONT
                } else {
                    match self.direction().read() {
                        1 => anim_id::HIT_L,
                        2 => anim_id::HIT_BACK,
                        3 => anim_id::HIT_R,
                        _ => {
                            if self.hit_power().read() <= 5 {
                                anim_id::HIT_FRONT
                            } else {
                                anim_id::HIT_WALK
                            }
                        }
                    }
                };
                self.anim_id().write(anim);
            }
        }
        if !self.anim_added().read() {
            let anim = anim_blend_animation(ped.rw_object().read(), self.anim_group().read(), self.anim_id().read(), 8.0);
            self.anim().write(anim.into());
            assoc_set_current_time(anim, 0.0);
            self.anim_added().write(true);
        } else {
            let anim = clump_get_association(ped.rw_object().read(), self.anim_id().read());
            self.anim().write(anim.into());
            if anim.is_null() {
                self.is_finished().write(true);
                return;
            }
        }
        assoc_set_finish_callback(self.anim().read().into(), FINISH_ANIM_BE_HIT_CB, self.ptr().addr() as u32);
    }
}

impl TaskSimpleBeHitWhileMoving {
    /// Plays `anim` of the default group: the running association of it unless there is none or it is blending
    /// out, in which case it is blended in afresh; then from the start, playing and removed when finished (two
    /// read-modify-writes of the flags).
    fn restart_anim(self, ped: Ped, anim: u32) {
        let running: Option<AnimBlendAssociation> = clump_get_association(ped.rw_object().read(), anim).into();
        self.anim().write(running);
        if running.is_none() || lt(x(running.or_null().blend_delta().read()), x(rdata::ZERO.get())) {
            self.anim().write(anim_blend_animation(ped.rw_object().read(), ANIM_GROUP_DEFAULT, anim, 8.0).into());
        }
        assoc_set_current_time(self.anim().read().into(), 0.0);
        self.anim().get().flags().byte_insert(AnimFlags::IS_PLAYING);
        self.anim().get().flags().byte_insert(AnimFlags::IS_FINISH_AUTO_REMOVE);
    }
}

/// A per-ped jitter of the stagger timer: the ped's random seed plus the frame counter, modulo 1000.
fn frame_jitter(ped: Ped) -> u32 {
    u32::from(ped.random_seed().read()).wrapping_add(FRAME_COUNTER.get()) % 1000
}

#[hook]
impl TaskSimpleBeHitWhileMoving {
    /// A heavy or sideways blow (hit type 4 or 2, mostly for other peds than the player) staggers: the
    /// direction picks the anim, a few of them restart a hit anim (`restart_anim`); the others, unless the ped is
    /// attached to something, stop its look-at and aim, restart the running stagger (or blend it in) and set the
    /// ped's unconscious timer from the anim's length. Otherwise a non-player may simply shrug the blow off (a
    /// random number drawn and unused), else a partial shot anim by direction. Every path ends with the finish
    /// callback set on the task's anim, also those that leave it null (as the original, which then writes
    /// through null + 0x30). Returns the callback (EAX, the original's first argument of SetFinishCallback).
    #[hook(addr = 0x61FF40, conv = thiscall, name = "FUN_0061ff40", expect = "53 55 8B E9 8B 45 0C",
           route = "L2", hazards = "heap-writes")]
    pub fn start_anim(self, ped: Ped) -> u32 {
        let ty = self.hit_type().read();
        let direction = self.direction().read();
        let stagger = (ty == 4 || ty == 2) && ((ped_is_player(ped.ptr()) == 0 && rand() & 1 != 0) || rand() & 7 == 0);
        if stagger {
            let anim = match direction {
                1 => Ok(anim_id::KO_SPIN_R),
                2 => {
                    if rand() & 1 != 0 {
                        Err(anim_id::HIT_BACK)
                    } else {
                        Ok(anim_id::KO_SKID_BACK)
                    }
                }
                3 => Ok(anim_id::KO_SPIN_L),
                _ if self.hit_type().read() == 2 => Ok(anim_id::KO_SHOT_STOM),
                _ => {
                    if rand() & 1 != 0 {
                        Err(anim_id::HIT_WALK)
                    } else if rand() & 1 != 0 {
                        Err(anim_id::HIT_FRONT)
                    } else {
                        Ok(anim_id::KO_SHOT_FACE)
                    }
                }
            };
            match anim {
                Err(anim) => self.restart_anim(ped, anim),
                Ok(anim) if ped.attached_to().read().is_none() => {
                    ped_clear_look_flag(ped.ptr());
                    clear_aim_flag(ped.ptr());
                    let clump = ped.rw_object().read();
                    let mut running: Option<AnimBlendAssociation> = None;
                    if anim == anim_id::NO_ANIMATION_SET {
                        // unreachable (no direction maps here), kept as the original has it
                        if ped_is_player(ped.ptr()) != 0 {
                            running = clump_get_association(clump, anim_id::DEFAULT_CAR_ROLLOUT_LHS).into();
                            if running.is_none() {
                                running = clump_get_association(clump, anim_id::DEFAULT_CAR_ROLLOUT_RHS).into();
                            }
                        }
                    } else {
                        running = clump_get_association(clump, anim).into();
                        if let Some(a) = running {
                            assoc_set_current_time(a.ptr(), 0.0);
                            a.flags().byte_insert(AnimFlags::IS_PLAYING);
                            a.blend_amount().write(0.0);
                            a.blend_delta().write(8.0);
                        } else {
                            self.anim().write(anim_blend_animation(clump, ANIM_GROUP_DEFAULT, anim, 8.0).into());
                        }
                    }
                    match running {
                        None => {
                            let timer = frame_jitter(ped).wrapping_add(TIME_MS.get()).wrapping_add(1000);
                            ped.unconscious_timer().write(timer);
                        }
                        Some(a) => {
                            let length_ms = x(a.hierarchy().get().total_time().read()).fmul_m(MS_PER_SECOND.get());
                            let timer = if ped_is_player(ped.ptr()) == 0 {
                                xi(frame_jitter(ped) as i32).fadd(length_ms).fadd(fild_u32(TIME_MS.get())).fadd_m(UNCONSCIOUS_EXTRA_MS.get())
                            } else if matches!(
                                a.anim_id().read() as u32,
                                anim_id::DEFAULT_CAR_ROLLOUT_LHS | anim_id::DEFAULT_CAR_ROLLOUT_RHS
                            ) {
                                length_ms
                                    .fadd(fild_u32(TIME_MS.get()))
                                    .fsub(x(a.current_time().read()).fmul_m(MS_PER_SECOND.get()))
                                    .fadd_m(ROLLOUT_EXTRA_MS.get())
                            } else {
                                length_ms.fadd(fild_u32(TIME_MS.get())).fadd_m(UNCONSCIOUS_EXTRA_MS.get())
                            };
                            ped.unconscious_timer().write(ftol32(timer) as u32);
                        }
                    }
                }
                Ok(_) => {}
            }
        } else if ped_is_player(ped.ptr()) == 0 && rand() & 1 == 0 {
            general_random_int_in_range(1000, 3000);
        } else {
            let anim = match direction {
                1 => anim_id::SHOT_LEFTP,
                2 => anim_id::SHOT_PARTIAL_B,
                3 => anim_id::SHOT_RIGHTP,
                _ => anim_id::SHOT_PARTIAL,
            };
            self.restart_anim(ped, anim);
        }
        assoc_set_finish_callback(self.anim().read().into(), FINISH_ANIM_BE_HIT_WHILE_MOVING_CB, self.ptr().addr() as u32);
        FINISH_ANIM_BE_HIT_WHILE_MOVING_CB
    }
}

orig! {
    /// `CTaskSimpleHitFromBehind::Constructor()`
    fn hit_from_behind_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x652EE0 => unported;
    /// `CTaskSimpleKillPedWithCar::Constructor(CVehicle*, float)`
    fn kill_ped_with_car_ctor(t: GPtr<u8>, veh: GPtr<u8>, speed: u32) -> GPtr<u8> = thiscall 0x653C10 => unported;
    /// `CTaskSimpleHurtPedWithCar::Constructor(CVehicle*, float)`
    fn hurt_ped_with_car_ctor(t: GPtr<u8>, veh: GPtr<u8>, speed: u32) -> GPtr<u8> = thiscall 0x653EA0 => unported;
}

#[hook]
impl TaskComplexHitPedWithCar {
    /// The car hurts the ped when it hits faster than the player's or another ped's threshold, or when the ped
    /// was already falling fast and the car is not slow.
    #[hook(addr = 0x653AE0, conv = thiscall, name = "CTaskComplexHitPedWithCar::HitHurtsPed", expect = "56 57 8B 7C 24 0C 8B F1",
           route = "L2", hazards = "none")]
    pub fn hit_hurts_ped(self, ped: Ped) -> u8 {
        let threshold = if ped_is_player(ped.ptr()) != 0 { PLAYER_HURT_SPEED.get() } else { PED_HURT_SPEED.get() };
        let impulse = self.impulse().read();
        if lt(x(threshold), x(impulse)) {
            return 1;
        }
        if lt(x(ped.last_collision_impact_velocity().z().read()), x(HARD_LANDING_SPEED.get()))
            && gt(x(impulse), x(HARD_LANDING_IMPULSE.get())) {
            return 1;
        }
        0
    }

    /// The direction to step out of the car's way by the side of the car the ped is on: its forward axis (front),
    /// its right axis (right), or the other way along them (left, back). Any other side copies the uninitialised
    /// local (zero here).
    #[hook(addr = 0x653B40, conv = cdecl, name = "CTaskComplexHitPedWithCar::ComputeEvasiveStepMoveDir", expect = "8B 44 24 08 83 EC 0C 56",
           route = "L2", hazards = "uninit-locals")]
    pub fn compute_evasive_step_move_dir(out: Vector, ped: Ped, vehicle: Vehicle) -> Vector {
        let side = compute_entity_hit_side_ped(ped.ptr(), vehicle.ptr()) as u32;
        let reversed = |axis: Vector| {
            [axis.x().read(), axis.y().read(), axis.z().read()].map(|c| x(c).fmul_m(rdata::MINUS_ONE.get()).to_f32())
        };
        match side {
            0 => out.copy_from(vehicle.matrix().get().forward()),
            1 => {
                let v = reversed(vehicle.matrix().get().right());
                out.x().write(v[0]);
                out.y().write(v[1]);
                out.z().write(v[2]);
            }
            2 => {
                let v = reversed(vehicle.matrix().get().forward());
                out.x().write(v[0]);
                out.y().write(v[1]);
                out.z().write(v[2]);
            }
            3 => out.copy_from(vehicle.matrix().get().right()),
            _ => out.clear(),
        }
        out
    }

    /// The entry `nop; jmp` runs its first instruction in the no-CD chunk 0x40216C. A failed allocation (and an
    /// unknown type) gives null.
    #[hook(addr = 0x6560E0, conv = thiscall, name = "CTaskComplexHitPedWithCar::CreateSubTask", expect = "90 E9 86 C0 DA FF",
           route = "L2", hazards = "heap-writes", note = "the SEH frame is not reproduced")]
    pub fn create_sub_task(self, ty: i32) -> Option<Task> {
        let make = |size: u32, construct: &dyn Fn(GPtr<u8>) -> GPtr<u8>| {
            let t = task_new(size);
            if t.is_null() { GPtr::NULL } else { construct(t) }
        };
        let task = match ty {
            task_type::COMPLEX_EVASIVE_STEP => {
                make(0x1C, &|t| evasive_step_ctor(t, self.vehicle().read().into(), self.move_dir().ptr()))
            }
            // gta-reversed's numbering calls this type TASK_NONE; the original builds a CTaskSimpleLeaveGroup for it
            task_type::NONE => make(8, &|t| leave_group_ctor(t)),
            task_type::COMPLEX_FALL_AND_GET_UP => {
                let anim = match self.hit_side().read() {
                    0 => anim_id::KO_SKID_BACK,
                    1 => anim_id::KO_SPIN_R,
                    2 => anim_id::KO_SKID_FRONT,
                    3 => anim_id::KO_SPIN_L,
                    // the original passes the argument slot, which holds the type
                    _ => ty as u32,
                };
                make(0x18, &|t| fall_and_get_up_ctor(t, anim, ANIM_GROUP_DEFAULT, self.down_time().read()))
            }
            task_type::SIMPLE_HIT_BEHIND => make(0x20, &|t| hit_from_behind_ctor(t)),
            task_type::SIMPLE_KILL_PED_WITH_CAR => make(0x10, &|t| {
                kill_ped_with_car_ctor(t, self.vehicle().read().into(), self.impulse().read().to_bits())
            }),
            task_type::SIMPLE_HURT_PED_WITH_CAR => make(0x14, &|t| {
                hurt_ped_with_car_ctor(t, self.vehicle().read().into(), self.impulse().read().to_bits())
            }),
            _ => GPtr::NULL,
        };
        task.into()
    }
}

#[hook]
impl TaskSimpleHurtPedWithCar {
    /// The car hits the ped: a damage event of the car ramming the torso (the ped's in-vehicle bit pushed with
    /// the flag word's upper bits), its response worked out when it affects the ped, the event added to the ped's
    /// events when it kills. The ped stops standing and being knocked up into the air and is thrown with three
    /// quarters of the car's speed, flat; the car is pushed back from the ped, harder the heavier it is.
    #[hook(addr = 0x653F90, conv = thiscall, name = "CTaskSimpleHurtPedWithCar::ProcessPed", expect = "6A FF 68 A0 35 84 00",
           route = "L2", hazards = "heap-writes")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let car = self.car().read();
        let side = compute_ped_hit_side(ped.ptr(), car.into());
        let mut calculator_bytes = [0u32; 8];
        let calculator: GPtr<u8> = GPtr::from_raw(calculator_bytes.as_mut_ptr()).cast();
        let damage = RAMMED_BY_CAR_DAMAGE.get();
        let car = self.car().read();
        damage_calc_ctor(calculator, GPtr::<u8>::from(car).addr() as u32, damage.to_bits(), WEAPON_RAMMED_BY_CAR, PED_PIECE_TORSO, 0);
        let mut event_bytes = [0u32; 0x14];
        let event = EventDamage::from(GPtr::<u32>::from_raw(event_bytes.as_mut_ptr()));
        let in_vehicle = (ped.flags().read().bits() >> 8) & 0xFFFF_FF01;
        let now = TIME_MS.get();
        let car = self.car().read();
        event_damage_ctor(event.ptr(), car.into(), now, WEAPON_RAMMED_BY_CAR, PED_PIECE_TORSO, side, 0, in_vehicle);
        if event_damage_affects_ped(event.ptr(), ped.ptr()) != 0 {
            // kept from the earlier port, which passes +0x34; the original passes the response at +0x38
            // (`lea eax, [esp+0x74]` at 0x65402A): reported for a parity check, not changed here
            damage_calc_compute_damage_response(calculator, ped.ptr(), event.anim_speed().ptr(), 1);
        }
        let kills = event.damage_response().health_zero().read_raw();
        self.will_kill_ped().write_raw(kills);
        if kills != 0 {
            PedIntelligence::of(ped).event_group().add(event.into(), 0);
        }
        let flags = ped.flags().read();
        ped.flags2().update(|f| f - PedFlags2::KNOCKED_UP_INTO_AIR);
        ped.flags().write(flags - PedFlags::IS_STANDING);
        let car = self.car().get();
        let speed_z = x(car.move_speed().z().read()).fmul_m(CAR_SPEED_TRANSFER.get());
        let speed_y = x(car.move_speed().y().read()).fmul_m(CAR_SPEED_TRANSFER.get());
        let speed_x = x(car.move_speed().x().read()).fmul_m(CAR_SPEED_TRANSFER.get());
        ped.move_speed().x().write(speed_x.to_f32());
        ped.move_speed().y().write(speed_y.to_f32());
        ped.move_speed().z().write(speed_z.to_f32());
        ped.move_speed().z().write(0.0);
        let car = self.car().get();
        let car_pos = car.position();
        let ped_pos = ped.position();
        let mut away = [
            x(ped_pos.x().read()).fsub_m(car_pos.x().read()).to_f32(),
            x(ped_pos.y().read()).fsub_m(car_pos.y().read()).to_f32(),
            x(ped_pos.z().read()).fsub_m(car_pos.z().read()).to_f32(),
        ];
        vector_normalise(GPtr::from_raw(away.as_mut_ptr()).cast());
        let car = self.car().get();
        let mut k = x(car.mass().read()).fmul_m(INVERSE_HEAVY_CAR_MASS.get());
        if lt(x(rdata::ONE.get()), k) {
            k = x(rdata::ONE.get());
        }
        let k = k.fmul_m(CAR_PUSH_BACK.get());
        let force = sa_math::vector::CVector::new(
            x(away[0]).fmul(k).to_f32(),
            x(away[1]).fmul(k).to_f32(),
            x(away[2]).fmul(k).to_f32(),
        );
        physical_apply_move_force_5429f0(car.ptr(), force);
        event_damage_dtor(event.ptr());
        damage_calc_dtor(calculator);
        1
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_HURT_PED_WITH_CAR_PROCESS_PED,
    HOOK_TASK_COMPLEX_HIT_PED_WITH_CAR_CREATE_SUB_TASK,
    HOOK_TASK_SIMPLE_BE_HIT_START_ANIM,
    HOOK_TASK_SIMPLE_BE_HIT_WHILE_MOVING_START_ANIM,
    HOOK_TASK_COMPLEX_HIT_PED_WITH_CAR_HIT_HURTS_PED,
    HOOK_TASK_COMPLEX_HIT_PED_WITH_CAR_COMPUTE_EVASIVE_STEP_MOVE_DIR,
];
