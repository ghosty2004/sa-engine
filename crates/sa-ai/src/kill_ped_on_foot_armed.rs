//! `CTaskComplexKillPedOnFootArmed` (FRONTIER-2 part 3, batch `frontier2-6`): the armed attack the police run on a
//! criminal (crossing scenario, 4000 frames). `CreateFirstSubTask` 0x62BF00, `CreateSubTask` 0x626FC0 and
//! `LineOfSightClearForAttack` 0x621500, ported from the 1.0 US bytes (gta-reversed reverses the first and the last
//! with differences noted on each function; it does not reverse `CreateSubTask`).
//!
//! Fields: +8 sub-task, +0xC target, +0x10 shoot timer, +0x14 last attack time, +0x20 duck length, +0x30 competence
//! (signed byte), +0x34 new target, +0x35 aim immediately, +0x38 our position and +0x44 the target's position when
//! the line of sight was last blocked, +0x50 the time it was blocked, +0x54 the time it was last clear, +0x58 the
//! time the ped started to move in closer.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt, st0};

use crate::bindings::intel_set_task_duck_secondary;
use crate::bindings::ped_groups_get_peds_group as peds_group;
use crate::bindings::stand_still_dtor;
use crate::bindings::stand_still_process_ped;
use crate::bindings::throw_control_ctor;
use sa_core::crt::rand_at;
use crate::common::*;
use sa_core::bindings::general_random_int_in_range as random_in_range;
use sa_core::bindings::get_weapon_info;
use sa_core::bindings::vector_normalise;
use sa_core::bindings::{intel_get_task_use_gun, vector_difference, vector_dot_product, vector_magnitude};
use crate::bindings::{duck_control_duck_move, use_gun_control_gun_move};
use sa_world::bindings::{membership_get_leader, vec_mul_assign, vector_add_assign, vector_magnitude_sqr, vector_mul_scalar, vector_sub};
use crate::bindings::intel_clear_task_duck_secondary;
use sa_math::x87::X87;
use sa_world::bindings::{
    duck_ctor, go_to_point_and_stand_still_ctor, pause_ctor, ped_get_weapon_skill,
    ped_say, seek_entity_standard_ctor, stand_still_ctor, task_gun_control_ctor, weapon_is_type_melee,
};
use sa_core::bindings::ped_get_transformed_bone_position;
use sa_core::field::gf as fc;
use sa_world::world::common::{entity_pos, entity_pos3 as pos3};
use sa_world::world::garage_update::now;
use crate::views::TaskManager;
use crate::views::TaskComplexKillPedOnFootArmed;
use sa_world::views::Ped;
use sa_core::view::View;
use sa_world::views::PedFlags;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::FOUR_FIFTHS;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::ONE;
use sa_core::rdata::HUNDRED;
use sa_core::rdata::TEN;
use sa_core::rdata::THREE;
use sa_core::rdata::SIX;
use sa_core::rdata::FOUR;
use sa_core::rdata::TWENTY;
use sa_core::rdata::TWO_TO_THE_32;
use sa_core::rdata::FIVE;
use sa_core::rdata::THIRTY;
use sa_core::rdata::THREE_FIFTHS;
use sa_core::rdata::TWELVE;
use sa_core::rdata::ONE_THOUSANDTH;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::TWENTY_THREE;
use sa_core::rdata::THREE_THOUSAND;
use sa_core::rdata::EIGHT_THOUSAND;
use crate::globals::SEEK_B;
use crate::globals::SEEK_C;
use sa_core::rdata::FOUR_HUNDRED;
use sa_core::rdata::HALF_AT_86FC84;
use sa_core::rdata::TWO_AT_86FC88;
use crate::globals::STAND_STILL_TIME;

orig! {
    /// `CPed::ReleaseCoverPoint()` (0x5E0270)
    fn release_cover_point(ped: Ped) = thiscall 0x5E0270 => unported;
    /// `CCover::FindAndReserveCoverPoint(CPed*, const CVector&, bool)` (0x6992B0)
    fn find_and_reserve_cover_point(ped: Ped, pos: GPtr<u8>, b: u32) -> GPtr<u8> = cdecl 0x6992B0 => unported;
    /// `CCover::FindCoordinatesCoverPoint(CCoverPoint*, CPed*, const CVector&, CVector&)` (0x699570)
    fn find_coordinates_cover_point(cp: GPtr<u8>, ped: Ped, pos: GPtr<u8>, out: GPtr<u8>) -> u8 = cdecl 0x699570 => unported;
    /// `CTaskComplex::CreateFirstSubTask(CPed*)` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CTaskSimpleDuck::SetDuckTimer(uint16)` (0x692530, `ret 4`)
    fn duck_set_duck_timer(d: GPtr<u8>, t: u32) = thiscall 0x692530 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CCover::DoesCoverPointStillProvideCover(CCoverPoint*, CVector)` (0x698DD0, the vector by value)
    fn cover_still_provides(cp: GPtr<u8>, x: u32, y: u32, z: u32) -> u8 = cdecl 0x698DD0 => unported;
}



fn target(this: GPtr<u8>) -> GPtr<u8> {
    let task_complex_kill_ped_on_foot_armed = TaskComplexKillPedOnFootArmed::from(this);
    GPtr::<u8>::from(task_complex_kill_ped_on_foot_armed.target().read())
}


/// The `CWeaponInfo` of the ped's current weapon at its current skill.
pub(crate) fn current_weapon_info(ped: Ped) -> GPtr<u8> {
    let slot = isize::from(ped.active_weapon_slot().read());
    let wt = ped.weapons().at(slot as usize).weapon_type().read();
    get_weapon_info(wt, ped_get_weapon_skill(ped.into()))
}


/// `ped.Say(id, offset, 1.0, 0, 0, 0)`
fn say(ped: GPtr<u8>, id: u32, offset: u32) -> i16 {
    ped_say(ped, id, offset, 1.0, 0, 0, 0)
}

#[hook]
impl TaskComplexKillPedOnFootArmed {
    /// `CTaskComplexKillPedOnFootArmed::CreateFirstSubTask(CPed*)` (0x62BF00, `ret 4`): clears the new-target flag, takes
    /// the ped's weapon info (before the target test), then with a target: the distance `d` (`sqrt` of the x87 sum
    /// `(dx² + dy²) + dz²`, the squared sum stored as `d²`) and whether the target's weapon is not melee. A ped not told to
    /// stay in place, `rand() & 1` (0x62BFDC), competence > 0 and `d > 30` (or `d > 6` against a non-melee weapon) looks
    /// for cover: `ReleaseCoverPoint`, `FindAndReserveCoverPoint` (stored at +0x788), `FindCoordinatesCoverPoint` (its
    /// result ignored), z + 1, and when the cover point sees the ped (buildings, vehicles) a duck secondary task (6000) and
    /// a `CTaskSimpleGoToPoint(run, cover, 0.5, true)` is returned (a failed allocation falls through); a blocked line
    /// releases the cover point. Otherwise the sub-task: gun control when `d² <= (range² * 0.25)` and the line is clear;
    /// seek when the ped may move; else pause when the line is clear or the weapon is thrown, gun control otherwise.
    /// gta-reversed compares squared distances against 30² / 6² and reads the cover coordinates only when found; the bytes
    /// compare the root and leave them uninitialised (zero here) when not.
    #[hook(addr = 0x62BF00, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::CreateFirstSubTask", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes,uninit-locals",
           note = "rand site 0x62BFDC; crossing 4000 (police kill a criminal on foot)")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        self.new_target().write_raw(0);
        let wi = current_weapon_info(ped);
        let tg = target(self.into());
        if tg.is_null() {
            return GPtr::NULL;
        }
        let (o, t) = (pos3(ped.into()), pos3(tg));
        let dz = x(t[2]).fsub_m(o[2]);
        let dy = x(t[1]).fsub_m(o[1]);
        let dx = x(t[0]).fsub_m(o[0]);
        let sum = dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz));
        let dsq = f32_of(sum);
        let dist = f32_of(sum.fsqrt());
        let tslot = isize::from(rd::<i8>(tg, 0x718));
        let not_melee = weapon_is_type_melee(tg.byte_add(0x5A0 + tslot * 0x1C)) == 0;
        if ped.ped_flags().read().bits() & 0x200000 == 0 && rand_at(0x62BFDC) & 1 != 0 && self.competence().read() > 0 {
            let go = if gt(x(dist), x(THIRTY.get())) {
                true
            } else {
                !le_or_nan(x(dist), x(SIX.get())) && not_melee
            };
            if go {
                release_cover_point(ped);
                let cp = find_and_reserve_cover_point(ped, entity_pos(target(self.into())), 0);
                ped.cover_point().write(cp);
                if !cp.is_null() {
                    let mut cover = [0f32; 3];
                    let cv: GPtr<u8> = GPtr::from_raw(cover.as_mut_ptr()).cast();
                    find_coordinates_cover_point(cp, ped, entity_pos(target(self.into())), cv);
                    wr::<f32>(cv, 8, f32_of(x(rd::<f32>(cv, 8)).fadd_m(ONE.get())));
                    if world_get_is_line_of_sight_clear(cv, entity_pos(ped.into()), 1, 1, 0, 0, 0, 0, 0) != 0 {
                        intel_set_task_duck_secondary(ped.intelligence().read(), 6000);
                        let t = task_new(0x30);
                        let t = if t.is_null() { GPtr::NULL } else { crate::bindings::go_to_point_ctor(t, 6, cv, 0x3F00_0000, 1, 0) };
                        if !t.is_null() {
                            return t;
                        }
                    } else {
                        release_cover_point(ped);
                    }
                }
            }
        }
        let r = rd::<f32>(wi, 4);
        let lim = x(r).fmul(x(r)).fmul_m(fc(0x858C84));
        if le_or_nan(x(dsq), lim) && self.line_of_sight_clear_for_attack(ped) != 0 {
            return self.create_sub_task(0x3FC, ped);
        }
        let ty = if ped.ped_flags().read().bits() & 0x600000 == 0 {
            0x38B
        } else if self.line_of_sight_clear_for_attack(ped) != 0 || (rd::<u32>(wi, 0x18) >> 8) & 1 != 0 {
            0xCA
        } else {
            0x3FC
        };
        self.create_sub_task(ty, ped)
    }
}

/// A `CTaskComplexSeekEntity<CEntitySeekPosCalculatorStandard>(target, 50000, 1000, radius, [0x859E30], [0x859E34],
/// true, true)` (0x4C bytes).
fn seek(this: GPtr<u8>, radius: f32) -> GPtr<u8> {
    let t = task_new(0x4C);
    if t.is_null() {
        return GPtr::NULL;
    }
    seek_entity_standard_ctor(t, target(this), 50000, 1000, radius, SEEK_B.get(), SEEK_C.get(), 1, 1)
}

/// A `CTaskComplexGoToPointAndStandStill(run, pos, [0x86FC84], [0x86FC88], false, false)` (0x28 bytes).
fn go_to(pos: GPtr<u8>) -> GPtr<u8> {
    let t = task_new(0x28);
    if t.is_null() {
        return GPtr::NULL;
    }
    go_to_point_and_stand_still_ctor(t, 6, pos.cast(), HALF_AT_86FC84.get(), TWO_AT_86FC88.get(), 0, 0)
}

#[hook]
impl TaskComplexKillPedOnFootArmed {
    /// `CTaskComplexKillPedOnFootArmed::CreateSubTask(eTaskType, CPed*)` (0x626FC0, `ret 8`; the tail passes through the
    /// island 0x401C26). The ped's weapon info first, then by type:
    /// - 0xCA pause: a stack `CTaskSimpleStandStill(0, false, false, 8.0)` runs `ProcessPed` once and is destroyed, then a
    ///   new `CTaskSimplePause(100)`;
    /// - 0xCB stand still: `CTaskSimpleStandStill([0x86DB24], false, false, 8.0)`; 0x19F duck: `CTaskSimpleDuck(0, duck
    ///   length +0x20 (word), -1)`;
    /// - 0x3FC gun control: a thrown weapon (info +0x18 bit 8) gets `CTaskSimpleThrowControl(target, null)`; otherwise
    ///   `CTaskSimpleGunControl(target, null, null, command, 5, -1)` with command 3 when the line of sight is clear, else 0
    ///   (the byte written over the ped argument's slot: the upper three bytes are the ped pointer's), its +0x3A = aim
    ///   immediately (+0x35, then cleared), the shoot timer +0x10 = now + `GetRandomNumberInRange(4000, 8000)` and a group
    ///   member says 0xCF; both set +0x14 = now and +0x50 = 0;
    /// - 0x38B seek: without a move-in-closer time (+0x58), or less than [0x859A94] ms after it (unsigned difference), a
    ///   seek with radius 6; at most [0x859C38] ms after it a seek with radius `6 - (t - [0x859A94]) * [0x858CDC]`; later
    ///   the points beside the target (the normalised 2D direction turned by 90°, times [0x858CE8], on either side) are
    ///   tried in turn with a line of sight from the target (buildings, vehicles, dummies) and the first clear one is the
    ///   destination of a go-to-point-and-stand-still, else a seek with radius 1. A player target then hears a cop (type
    ///   6) say 0x2B (wanted level byte +0x18 > 1) or 0xC7 and answers 0x2C / 0xDAC when it did; another ped in a group
    ///   says 0x2B;
    /// - any other type: null.
    #[hook(addr = 0x626FC0, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::CreateSubTask", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes")]
    pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> {
        let wi = current_weapon_info(ped);
        match ty {
            0x38B => {
                let started = self.need_to_move_in_closer_time().read() as u32;
                let t = 'pick: {
                    if started == 0 {
                        break 'pick seek(self.into(), 6.0);
                    }
                    let d = now().wrapping_sub(started) as i32;
                    let mut v = xi(d);
                    if d < 0 {
                        v = v.fadd_m(TWO_TO_THE_32.get());
                    }
                    let tf = f32_of(v);
                    if !ge_or_nan(v, x(THREE_THOUSAND.get())) {
                        break 'pick seek(self.into(), 6.0);
                    }
                    if le_or_nan(x(tf), x(EIGHT_THOUSAND.get())) {
                        let r = f32_of(x(tf).fsub_m(THREE_THOUSAND.get()).fmul_m(ONE_THOUSANDTH.get()).fsubr_m(SIX.get()));
                        break 'pick seek(self.into(), r);
                    }
                    let (o, t) = (pos3(ped.into()), pos3(target(self.into())));
                    let mut dir = [f32_of(x(t[0]).fsub_m(o[0])), f32_of(x(t[1]).fsub_m(o[1])), 0.0];
                    vector_normalise(GPtr::from_raw(&mut dir));
                    let k = ONE_AND_A_HALF.get();
                    let ox = f32_of(x(dir[1]).fchs().fmul_m(k));
                    let oy = x(dir[0]).fmul_m(k);
                    let t = pos3(target(self.into()));
                    let mut p1 = [f32_of(x(ox).fadd_m(t[0])), f32_of(oy.fadd_m(t[1])), t[2]];
                    let t = pos3(target(self.into()));
                    let mut p2 = [f32_of(x(t[0]).fsub_m(ox)), f32_of(x(t[1]).fsub(oy)), t[2]];
                    let a: GPtr<u8> = GPtr::from_raw(p1.as_mut_ptr()).cast();
                    let b: GPtr<u8> = GPtr::from_raw(p2.as_mut_ptr()).cast();
                    if world_get_is_line_of_sight_clear(entity_pos(target(self.into())), a, 1, 1, 0, 0, 1, 0, 0) != 0 {
                        break 'pick go_to(a);
                    }
                    if world_get_is_line_of_sight_clear(entity_pos(target(self.into())), b, 1, 1, 0, 0, 1, 0, 0) != 0 {
                        break 'pick go_to(b);
                    }
                    seek(self.into(), 1.0)
                };
                let tg = target(self.into());
                if tg.is_null() || ped_is_player(tg) == 0 {
                    return t;
                }
                if ped.ped_type().read() == 6 {
                    let id = if rd::<u8>(find_player_wanted(-1), 0x18) > 1 { 0x2B } else { 0xC7 };
                    if say(ped.into(), id, 0) >= 0 {
                        say(target(self.into()), 0x2C, 0xDAC);
                    }
                } else if peds_group(ped.ptr().addr() as u32) != 0 {
                    say(ped.into(), 0x2B, 0);
                }
                t
            }
            0xCA => {
                let mut buf = [0u32; 8];
                let local: GPtr<u8> = GPtr::from_raw(buf.as_mut_ptr()).cast();
                stand_still_ctor(local, 0, 0, 0, 8.0);
                stand_still_process_ped(local, ped.into());
                stand_still_dtor(local);
                let t = task_new(0x18);
                if t.is_null() { GPtr::NULL } else { pause_ctor(t, 100) }
            }
            0xCB => {
                let t = task_new(0x20);
                if t.is_null() { GPtr::NULL } else { stand_still_ctor(t, STAND_STILL_TIME.ptr().cast::<i32>().read(), 0, 0, 8.0) }
            }
            0x19F => {
                let t = task_new(0x28);
                if t.is_null() { GPtr::NULL } else { duck_ctor(t, 0, u32::from(self.length_of_duck().ptr().cast::<u16>().read()), 0xFFFF_FFFF) }
            }
            0x3FC => {
                let t = if (rd::<u32>(wi, 0x18) >> 8) & 1 != 0 {
                    let t = task_new(0x1C);
                    if t.is_null() { GPtr::NULL } else { throw_control_ctor(t, target(self.into()).addr() as u32, GPtr::NULL) }
                } else {
                    let mut cmd = (ped.ptr().addr() as u32 & 0xFFFF_FF00) | 3;
                    if self.line_of_sight_clear_for_attack(ped) == 0 {
                        cmd &= 0xFFFF_FF00;
                    }
                    let t = task_new(0x3C);
                    let t = if t.is_null() { GPtr::NULL } else { task_gun_control_ctor(t, target(self.into()), GPtr::NULL, 0, cmd, 5, 0xFFFF_FFFF) };
                    wr::<u8>(t, 0x3A, u8::from(self.aim_immediate().read_raw() != 0));
                    self.aim_immediate().write_raw(0);
                    let start = now();
                    self.shoot_timer().write((random_in_range(4000, 8000) as u32).wrapping_add(start));
                    if peds_group(ped.ptr().addr() as u32) != 0 {
                        say(ped.into(), 0xCF, 0);
                    }
                    t
                };
                self.last_attack_time().write(now());
                self.los_blocked_time().write(0);
                t
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexKillPedOnFootArmed::LineOfSightClearForAttack(CPed*)` (0x621500, `ret 4`, AL; the prologue passes
    /// through the island 0x405932). The ped's weapon info is fetched (unused). Window and squared distance: 5000 ms (and
    /// 4.0 instead of 9.0 when [0xB7298C] < 2) for a ped with +0x2F set, or a player target when [0xB72914] != 0 or the
    /// ped's +0x484 byte is 2; 10000 ms and 9.0 otherwise. Clear within the window of the last clear time (+0x54) → true.
    /// Blocked within the window of the last blocked time (+0x50) with both the target and the ped within the distance
    /// of where they were (+0x44 / +0x38; a null target skips its test) → false. Otherwise a line of sight (buildings,
    /// vehicles, objects, see-through) from the ped (its head bone 5 from (0.1, 0, 0) when not ducking; its position +
    /// 0.25 z when ducking: gta-reversed has these the other way round) to the target's head, with the
    /// target's vehicle's collision flag (+0x1C bit 0) cleared meanwhile and restored after; clear → +0x54 = now, +0x50 =
    /// 0; blocked → +0x54 = 0, +0x50 = now and both positions saved.
    #[hook(addr = 0x621500, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::LineOfSightClearForAttack", expect = "83 EC 18 53 55 56 57",
           route = "L2", hazards = "heap-writes")]
    pub fn line_of_sight_clear_for_attack(self, ped: Ped) -> u8 {
        let _ = current_weapon_info(ped);
        let mut window = 10000u32;
        let mut dsq = f32::from_bits(0x4110_0000);
        let special = ped.area_code().read() != 0 || {
            let tg = target(self.into());
            !tg.is_null()
                && ped_is_player(tg) != 0
                && (g::<u32>(0xB72914).read() != 0 || ped.created_by().read() == 2)
        };
        if special {
            window = 5000;
            if g::<i32>(0xB7298C).read() < 2 {
                dsq = 4.0;
            }
        }
        let t0 = now();
        if t0.wrapping_sub(self.los_clear_time().read()) < window {
            return 1;
        }
        let near = |p: [f32; 3], off: isize| {
            let dx = x(p[0]).fsub_m(rd::<f32>(self.ptr(), off));
            let dy = x(p[1]).fsub_m(rd::<f32>(self.ptr(), off + 4));
            let dz = x(p[2]).fsub_m(rd::<f32>(self.ptr(), off + 8));
            le_or_nan(dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz)), x(dsq))
        };
        if t0.wrapping_sub(self.los_blocked_time().read()) <= window {
            let tg = target(self.into());
            if (tg.is_null() || near(pos3(tg), 0x44)) && near(pos3(ped.into()), 0x38) {
                return 0;
            }
        }
        let mut a = [f32::from_bits(0x3DCC_CCCD), 0.0, 0.0];
        let ap: GPtr<u8> = GPtr::from_raw(a.as_mut_ptr()).cast();
        if ped.ped_flags().read().bits() & 0x0400_0000 != 0 {
            let p = pos3(ped.into());
            wr::<f32>(ap, 0, p[0]);
            wr::<f32>(ap, 4, p[1]);
            wr::<f32>(ap, 8, f32_of(x(p[2]).fadd_m(fc(0x858C84))));
        } else {
            ped_get_transformed_bone_position(ped.into(), ap, 5, 0);
        }
        let mut b = [f32::from_bits(0x3DCC_CCCD), 0.0, 0.0];
        let bp: GPtr<u8> = GPtr::from_raw(b.as_mut_ptr()).cast();
        ped_get_transformed_bone_position(target(self.into()), bp, 5, 0);
        let tg = target(self.into());
        let mut saved: Option<u8> = None;
        if !tg.is_null() && rd::<u32>(tg, 0x46C) & 0x100 != 0 {
            let veh = rd::<GPtr<u8>>(tg, 0x58C);
            if !veh.is_null() {
                saved = Some(rd::<u8>(veh, 0x1C) & 1);
                wr::<u32>(veh, 0x1C, rd::<u32>(veh, 0x1C) & !1);
            }
        }
        let clear = world_get_is_line_of_sight_clear(ap, bp, 1, 1, 0, 1, 0, 1, 0) != 0;
        let r = if clear {
            self.los_clear_time().write(now());
            self.los_blocked_time().write(0);
            1
        } else {
            self.los_clear_time().write(0);
            self.los_blocked_time().write(now());
            let t = pos3(target(self.into()));
            let p = pos3(ped.into());
            for i in 0..3 {
                wr::<f32>(self.ptr(), 0x44 + 4 * i as isize, t[i]);
                wr::<f32>(self.ptr(), 0x38 + 4 * i as isize, p[i]);
            }
            0
        };
        if let Some(bit) = saved {
            let veh = rd::<GPtr<u8>>(target(self.into()), 0x58C);
            let v = rd::<u32>(veh, 0x1C);
            wr::<u32>(veh, 0x1C, v ^ ((u32::from(bit) ^ v) & 1));
        }
        r
    }
}

/// `ped.m_pIntelligence`
fn intel(ped: Ped) -> GPtr<u8> {
    ped.intelligence().read()
}

#[hook]
impl TaskComplexKillPedOnFootArmed {
    /// `CTaskComplexKillPedOnFootArmed::ControlSubTask(CPed*)` (0x62CCE0, `ret 4`). The sub-task is noted and the weapon
    /// info fetched first. A new target restarts with `CreateFirstSubTask` (virtual). No target, or one whose health
    /// (+0x540) is not above 0, → null. Ducking: with condition bit 4, more than duck length + last duck + 2000 ms after
    /// the last duck and the ped not ducking, a target closer than 20 (squared magnitude < 400) gets a duck secondary
    /// task when `GetRandomNumberInRange(0, 100)` < the chance, and the duck time is noted either way; otherwise with
    /// condition bit 1 and a shot by the player the same draw restarts the current duck's timer or starts one. A
    /// running duck gets +0x1B = 1. When the sub-task changed meanwhile, or is neither gun control nor seek, it is
    /// returned. Gun control: the 2D distance `d` decides whether the use-gun task (+0x2E) is set to 6 (fire, +0x34 = 0)
    /// — out of range, beyond half the range and 2500 ms after the last attack (unless told to stay), beyond 4 and past
    /// the shoot timer (unless told to stay), or the line blocked; then a group member says 0xCF and the strafe of the
    /// running use-gun task (or the duck) is chosen: none while the target has +0x40 bit 8, the stored direction (+0x31:
    /// left, right, back, forward) until +0x2C, forward when closer than 4, else the strafe direction flips (+0x32) with
    /// a new 2500 ms period; a duck moves only for sideways strafes or every 3000 ms (+0x18), else (0, 0). Seek: gun
    /// control when the ped is in its leader's firing line, or (after closing within half the range and the target
    /// moving towards it, or 2000 ms after the last attack, or told to stay) the line is clear, or the target has +0x40
    /// bit 8 and the line is clear; otherwise a group member says 0x41.
    #[hook(addr = 0x62CCE0, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::ControlSubTask", expect = "83 EC 30 53 55 56 57",
           route = "L2", hazards = "heap-writes")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let orig = self.sub_task().get();
        let wi = current_weapon_info(ped);
        if self.new_target().read_raw() != 0 {
            return v_create_first_sub_task(self.into(), ped);
        }
        let tg = target(self.into());
        if tg.is_null() || !x(rd::<f32>(tg, 0x540)).fcom(x(ZERO.get())).test_parity(0x41) {
            return GPtr::NULL;
        }
        let flags = self.ducking_conditions().read();
        let len = || u32::from(self.length_of_duck().ptr().cast::<u16>().read());
        let staying = || ped.ped_flags().read().bits() & 0x200000 != 0;
        if flags & 4 != 0
            && now() > self.length_of_duck().read().wrapping_add(self.last_duck_time().read()).wrapping_add(2000)
            && ped.ped_flags().read().bits() & 0x0400_0000 == 0
        {
            let mut tmp = [0f32; 3];
            let d = vector_sub(GPtr::from_raw(tmp.as_mut_ptr()).cast(), entity_pos(tg), entity_pos(ped.into()));
            if !ge_or_nan(vector_magnitude_sqr(d), x(FOUR_HUNDRED.get()))
                && (random_in_range(0, 100) as u32) < self.duck_chance_perc().read()
            {
                intel_set_task_duck_secondary(intel(ped), len());
            }
            self.last_duck_time().write(now());
        } else if flags & 1 != 0 && self.shot_fired_by_player().read_raw() != 0 && (random_in_range(0, 100) as u32) < self.duck_chance_perc().read() {
            if !intel_get_task_duck(intel(ped), 1).is_null() {
                duck_set_duck_timer(intel_get_task_duck(intel(ped), 1), len());
            } else {
                intel_set_task_duck_secondary(intel(ped), len());
            }
        }
        let duck = intel_get_task_duck(intel(ped), 1);
        if !duck.is_null() {
            wr::<u8>(duck, 0x1B, 1);
        }
        if self.sub_task().get() != orig {
            return orig.into();
        }
        match task_get_type(orig.into()) {
            0x3FC => {
                let mut tmp = [0f32; 3];
                let d = vector_sub(GPtr::from_raw(tmp.as_mut_ptr()).cast(), entity_pos(target(self.into())), entity_pos(ped.into()));
                let dist = st0(vector_magnitude(d.cast()));
                let d2 = f32_of(dist);
                let range = rd::<f32>(wi, 4);
                let half_late = !ge_or_nan(x(range).fmul_m(HALF.get()), x(d2))
                    && !staying()
                    && now() > self.last_attack_time().read().wrapping_add(2500);
                let timer_out = !le_or_nan(x(d2), x(FOUR.get())) && !staying() && now() > self.shoot_timer().read();
                let fire = gt(dist, x(range)) || half_late || timer_out || self.line_of_sight_clear_for_attack(ped) == 0;
                if fire {
                    let sub = self.sub_task().get();
                    if rd::<u8>(sub.ptr(), 0x2E) != 6 {
                        wr::<u8>(sub.ptr(), 0x2E, 6);
                        wr::<u32>(sub.ptr(), 0x34, 0);
                    }
                }
                let gun = intel_get_task_use_gun(intel(ped));
                if gun.is_null() {
                    return orig.into();
                }
                if peds_group(ped.ptr().addr() as u32) != 0 {
                    say(ped.into(), 0xCF, 0);
                }
                let mut strafe = [0f32; 2];
                if rd::<u32>(target(self.into()), 0x40) & 0x100 != 0 {
                } else if now() < self.last_strafe_time().read() && !staying() {
                    match self.strafe_dir().read() {
                        0 => strafe = [-1.0, 0.0],
                        1 => strafe = [1.0, 0.0],
                        2 => strafe = [0.0, -1.0],
                        3 => strafe = [0.0, 1.0],
                        _ => {}
                    }
                } else if !ge_or_nan(x(d2), x(FOUR.get())) && !staying() {
                    strafe = [0.0, 1.0];
                } else if self.strafe_back().read_raw() != 0 {
                    let dir = self.strafe_dir().read();
                    if dir <= 3 {
                        self.strafe_dir().write([1, 0, 3, 2][usize::from(dir)]);
                    }
                    self.strafe_back().write_raw(0);
                    self.last_strafe_time().write(now().wrapping_add(2500));
                }
                if !duck.is_null() {
                    let dir = self.strafe_dir().read();
                    if dir != 0 && dir != 1 {
                        duck_control_duck_move(duck, strafe[0], strafe[1]);
                    } else if now() > self.last_roll_time().read().wrapping_add(3000) {
                        duck_control_duck_move(duck, strafe[0], strafe[1]);
                        self.last_roll_time().write(now());
                    } else {
                        duck_control_duck_move(duck, 0.0, 0.0);
                    }
                } else {
                    use_gun_control_gun_move(gun, GPtr::from_raw(strafe.as_mut_ptr()).cast());
                }
                orig.into()
            }
            0x38B => {
                let mut closing = false;
                if !staying() {
                    let m = ped.matrix().get();
                    let tg = target(self.into());
                    let mut tmp = [0f32; 3];
                    let d = vector_sub(GPtr::from_raw(tmp.as_mut_ptr()).cast(), entity_pos(tg), entity_pos(ped.into()));
                    let dist = st0(vector_magnitude(d.cast()));
                    if gt(x(rd::<f32>(wi, 4)).fmul_m(HALF.get()), dist) {
                        let dot = vector_dot_product(tg.byte_add(0x44), GPtr::from_addr(m.ptr().addr() + 0x10));
                        closing = lt(dot, x(ZERO.get())) || now().wrapping_sub(self.last_attack_time().read()) > 2000;
                    }
                }
                if self.is_ped_in_leader_firing_line(ped) != 0
                    || ((closing || staying()) && self.line_of_sight_clear_for_attack(ped) != 0)
                    || (rd::<u32>(target(self.into()), 0x40) & 0x100 != 0 && self.line_of_sight_clear_for_attack(ped) != 0)
                {
                    return self.create_sub_task(0x3FC, ped);
                }
                if peds_group(ped.ptr().addr() as u32) != 0 {
                    say(ped.into(), 0x41, 0);
                }
                orig.into()
            }
            _ => orig.into(),
        }
    }

    /// `CTaskComplexKillPedOnFootArmed::IsPedInLeaderFiringLine(CPed*)` (0x621300, `ret 4`, AL): false unless the ped's
    /// group has a leader who is a player with a target (+0x71C) and a non-melee weapon. Then, with `a` the 2D unit
    /// vector from the leader to its target and `b` = ped - leader, the closest point `leader + a (a·b)` (dot as `(ay by +
    /// bz az) + ax bx`, rounded to f32) must lie within 2 (squared 2D distance < 4) of the ped, the ped must be in front
    /// ((target - leader)·b > 0) and within 10 of the leader (squared distance < 100).
    #[hook(addr = 0x621300, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::IsPedInLeaderFiringLine", expect = "83 EC 24 53 55",
           route = "L2", hazards = "none")]
    pub fn is_ped_in_leader_firing_line(self, ped: Ped) -> u8 {
        let grp = peds_group(ped.ptr().addr() as u32);
        if grp == 0 {
            return 0;
        }
        let leader = membership_get_leader(GPtr::from_addr(grp as usize + 8));
        if leader.is_null() || ped_is_player(leader) == 0 || Ped::from(leader).targeted_object().bits().read() == 0 {
            return 0;
        }
        let slot = isize::from(Ped::from(leader).active_weapon_slot().read());
        if weapon_is_type_melee(leader.byte_add(0x5A0 + slot * 0x1C)) != 0 {
            return 0;
        }
        let lp = entity_pos(leader);
        let tpos = || entity_pos(GPtr::<u8>::from(Ped::from(leader).targeted_object().read()));
        let mut a = [0f32; 3];
        let mut b = [0f32; 3];
        let mut c = [0f32; 3];
        let ap: GPtr<u8> = GPtr::from_raw(a.as_mut_ptr()).cast();
        let bp: GPtr<u8> = GPtr::from_raw(b.as_mut_ptr()).cast();
        let cp: GPtr<u8> = GPtr::from_raw(c.as_mut_ptr()).cast();
        vector_difference(ap, tpos(), lp);
        wr::<f32>(ap, 8, 0.0);
        vector_normalise(ap.cast());
        vector_difference(bp, entity_pos(ped.into()), lp);
        let (ax, ay, az) = (rd::<f32>(ap, 0), rd::<f32>(ap, 4), rd::<f32>(ap, 8));
        let (bx, by, bz) = (rd::<f32>(bp, 0), rd::<f32>(bp, 4), rd::<f32>(bp, 8));
        let dot = f32_of(x(ay).fmul_m(by).fadd(x(bz).fmul_m(az)).fadd(x(ax).fmul_m(bx)));
        for (i, v) in [ax, ay, az].into_iter().enumerate() {
            wr::<f32>(cp, 4 * i as isize, v);
        }
        vec_mul_assign(cp, dot);
        vector_add_assign(cp, lp);
        let pp = entity_pos(ped.into());
        wr::<f32>(ap, 0, f32_of(x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pp, 0))));
        wr::<f32>(ap, 4, f32_of(x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pp, 4))));
        wr::<f32>(ap, 8, 0.0);
        if ge_or_nan(vector_magnitude_sqr(ap), x(FOUR.get())) {
            return 0;
        }
        vector_difference(cp, tpos(), lp);
        vector_difference(bp, entity_pos(ped.into()), lp);
        let d = x(rd::<f32>(bp, 8))
            .fmul_m(rd::<f32>(cp, 8))
            .fadd(x(rd::<f32>(bp, 4)).fmul_m(rd::<f32>(cp, 4)))
            .fadd(x(rd::<f32>(bp, 0)).fmul_m(rd::<f32>(cp, 0)));
        if le_or_nan(d, x(ZERO.get())) {
            return 0;
        }
        vector_difference(bp, entity_pos(ped.into()), lp);
        if ge_or_nan(vector_magnitude_sqr(bp), x(HUNDRED.get())) {
            return 0;
        }
        1
    }
}

/// The ped's cover point (`CPed::m_pCoverPoint`, +0x788).
fn cover_point(ped: Ped) -> GPtr<u8> {
    ped.cover_point().read()
}

#[hook]
impl TaskComplexKillPedOnFootArmed {
    /// `CTaskComplexKillPedOnFootArmed::CreateNextSubTask(CPed*)` (0x62C190, `ret 4`; the epilogue passes through the
    /// island 0x401EAE; FRONTIER-2 part 4, crossing 4000 and the shoot-a-driver run). Unreversed in gta-reversed; from the
    /// bytes. Null without a target. `notMelee` = the target's weapon is not melee, `wi` / `range` = the ped's weapon info
    /// and its target range (+4), `dist` = `sqrt((dx² + dy²) + dz²)` (target - ped, rounded to a float). By the finished
    /// sub-task's type:
    /// - 0x19F duck: gun control (0x3FC) when the line of sight is clear, else pause (0xCA); clears ped +0x46C bit 26;
    /// - 0xCA / 0xCB: a ped that may not move (+0x46C & 0x600000) takes gun control when `range² > |target - ped|²` and the
    ///   line is clear, else pause; any other says 0x90 and seeks (0x38B), starting the move-in-closer time (+0x58) if unset;
    /// - 0x384: gun control when the line is clear, else pause; 0x387 / 0x38B: gun control when the line is clear, else
    ///   pause through the seek tail (starts +0x58);
    /// - 0x516 and any other type: null; every path above clears +0x58 except the ones through the seek tail;
    /// - 0x385, 0x3FC, 0x3FD (the attack, [`attack_next`] then [`attack_tail`]).
    #[hook(addr = 0x62C190, conv = thiscall, name = "CTaskComplexKillPedOnFootArmed::CreateNextSubTask", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes",
           note = "rand sites 0x62C6F6, 0x62C777, 0x62C876, 0x62C9FF, 0x62CAE4, 0x62CAF5, 0x62CC19, 0x62CC22, 0x62CC71; crossing 4000")]
    pub fn create_next_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        let ped_view = Ped::from(ped);
        let tg = target(self.into());
        if tg.is_null() {
            return GPtr::NULL;
        }
        let tslot = isize::from(rd::<i8>(tg, 0x718));
        let not_melee = weapon_is_type_melee(tg.byte_add(0x5A0 + tslot * 0x1C)) == 0;
        let wi = current_weapon_info(Ped::from(ped));
        let range = rd::<f32>(wi, 4);
        let (o, t) = (pos3(ped), pos3(tg));
        let dz = x(t[2]).fsub_m(o[2]);
        let dy = x(t[1]).fsub_m(o[1]);
        let dx = x(t[0]).fsub_m(o[0]);
        let dist = f32_of(dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz)).fsqrt());
        let clear_58 = |r: GPtr<u8>| {
            self.need_to_move_in_closer_time().write(0);
            r
        };
        match v_task_type(self.sub_task().read().into()) {
            0x19F => {
                let ty = if self.line_of_sight_clear_for_attack(Ped::from(ped)) != 0 { 0x3FC } else { 0xCA };
                let r = self.create_sub_task(ty, Ped::from(ped));
                ped_view.ped_flags().update(|f| f - PedFlags::IS_DUCKING);
                clear_58(r)
            }
            0xCA | 0xCB => {
                if ped_view.ped_flags().read().bits() & 0x600000 != 0 {
                    let wi2 = current_weapon_info(Ped::from(ped));
                    let mut d = [0f32; 3];
                    let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
                    vector_sub(dp, entity_pos(target(self.into())), entity_pos(ped));
                    let r2 = rd::<f32>(wi2, 4);
                    let m = vector_magnitude_sqr(dp);
                    let ty = if gt(x(r2).fmul_m(r2), m) && self.line_of_sight_clear_for_attack(Ped::from(ped)) != 0 { 0x3FC } else { 0xCA };
                    clear_58(self.create_sub_task(ty, Ped::from(ped)))
                } else {
                    say(ped, 0x90, 0);
                    self.seek_tail(self.create_sub_task(0x38B, Ped::from(ped)))
                }
            }
            0x384 => {
                let ty = if self.line_of_sight_clear_for_attack(Ped::from(ped)) != 0 { 0x3FC } else { 0xCA };
                clear_58(self.create_sub_task(ty, Ped::from(ped)))
            }
            0x387 | 0x38B => {
                if self.line_of_sight_clear_for_attack(Ped::from(ped)) != 0 {
                    clear_58(self.create_sub_task(0x3FC, Ped::from(ped)))
                } else {
                    self.seek_tail(self.create_sub_task(0xCA, Ped::from(ped)))
                }
            }
            0x385 | 0x3FC | 0x3FD => {
                let r = self.attack_next(ped, wi, range, dist, not_melee);
                self.attack_tail(ped, r)
            }
            _ => clear_58(GPtr::NULL),
        }
    }

    /// 0x62C310: the result, starting the move-in-closer time (+0x58) when it is not set.
    fn seek_tail(self, r: GPtr<u8>) -> GPtr<u8> {
        if (self.need_to_move_in_closer_time().read() as u32) == 0 {
            self.need_to_move_in_closer_time().write(now() as i32);
        }
        r
    }
}

/// The strafe timer: +0x2C = now + 2000, +0x32 = 0.
fn strafe_timer(this: GPtr<u8>) {
    let task_complex_kill_ped_on_foot_armed = TaskComplexKillPedOnFootArmed::from(this);
    task_complex_kill_ped_on_foot_armed.last_strafe_time().write(now().wrapping_add(2000));
    task_complex_kill_ped_on_foot_armed.strafe_back().write_raw(0);
}

/// 0x62CC55: pause (0xCA), +0x14 = now.
fn pause_now(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_complex_kill_ped_on_foot_armed = TaskComplexKillPedOnFootArmed::from(this);
    let r = TaskComplexKillPedOnFootArmed::from(this).create_sub_task(0xCA, ped);
    task_complex_kill_ped_on_foot_armed.last_attack_time().write(now());
    r
}

/// 0x62CC42: gun control, pause when it fails.
fn gun_or_pause(this: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let r = TaskComplexKillPedOnFootArmed::from(this).create_sub_task(0x3FC, ped);
    if r.is_null() { pause_now(this, ped) } else { r }
}

/// 2D length `sqrt(x² + y²)` of a vector (x87, not rounded).
fn len2d(v: GPtr<u8>) -> X87 {
    let (vy, vx) = (x(rd::<f32>(v, 4)), x(rd::<f32>(v, 0)));
    vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt()
}

impl TaskComplexKillPedOnFootArmed {
    /// The attack case of [`TaskComplexKillPedOnFootArmed::create_next_sub_task_port`] (0x62C411), up to the tail: pause when the ped stays in place
    /// (+0x46C bit 21); gun control (pause when it fails) closer than 3; beyond `min(range * 0.8, 23)` a ped that may move
    /// seeks with radius `min(range * 0.6, 20)` (pause otherwise or when it fails). Else:
    /// 1. a finished gun control with its +0x39 flag (and a ped that may move) says 0x90 and seeks with radius 2; otherwise,
    ///    with a non-melee target and a cover point that still covers and whose coordinates lie within 0.75 (2D) of the ped:
    ///    a crouching point (+1 == 0) closer than 12, the ped not ducking, `rand() & 3 == 0` and no secondary task says 0x55
    ///    and ducks (2500 ms); a standing point, on `rand() & 1 == 0` and a weapon that is not thrown, gets a gun control
    ///    (command 3, burst 5) aiming at once (+0x35, cleared) with the strafe timers (+0x10 now + 5000, +0x14 now, +0x2C
    ///    now + 2500, +0x31 1 (0 for type 1), +0x32 1) and clears the duck secondary task; failures release the cover point;
    /// 2. competence > 0, dist > 6, a non-melee target and `rand() & 1`: a new cover point (`FindAndReserveCoverPoint(ped,
    ///    target, competence == 2)`, its coordinates' z + 1) within `range * 0.75` (2D) of the target and in sight of the
    ///    ped: a group member says 0x41, a duck secondary task (6000) and a run to it; else it is released;
    /// 3. beyond 10, `rand() & 3`: 0 says 0x90 and seeks with radius `dist - 4`, 1 starts a strafe (+0x31 = 2) — both only
    ///    for a ped that may move;
    /// 4. beyond 5 and `rand() & 3 == 0`: a strafe side (+0x31 = `rand() & 1`) checked with a line of sight from the ped to
    ///    2.5 m along its right axis (side 1 to the right, else to the left; a blocked side switches), the strafe timer;
    /// 5. without a result: gun control when the line is clear (pause when it fails); else on `rand() & 3 == 0` a random
    ///    strafe side (`rand() < 0x3FFF`) and the timer; then pause, with +0x14 = now.
    fn attack_next(self, ped: GPtr<u8>, wi: GPtr<u8>, range: f32, dist: f32, not_melee: bool) -> GPtr<u8> {
        let flags = rd::<u32>(ped, 0x46C);
        if flags & 0x200000 != 0 {
            return pause_now(self.into(), Ped::from(ped));
        }
        if lt(x(dist), x(THREE.get())) {
            return gun_or_pause(self.into(), Ped::from(ped));
        }
        let mut lim = x(range).fmul_m(FOUR_FIFTHS.get());
        if !lt(lim, x(TWENTY_THREE.get())) {
            lim = x(TWENTY_THREE.get());
        }
        if gt(x(dist), lim) {
            if flags & 0x400000 != 0 {
                return pause_now(self.into(), Ped::from(ped));
            }
            let l2 = x(range).fmul_m(THREE_FIFTHS.get());
            let radius = if lt(l2, x(TWENTY.get())) { f32_of(l2) } else { 20.0 };
            let r = seek(self.into(), radius);
            return if r.is_null() { pause_now(self.into(), Ped::from(ped)) } else { r };
        }
        // 1. the current cover point
        'cover: {
            let sub = self.sub_task().get();
            if v_task_type(sub.into()) == 0x3FC && rd::<u8>(self.sub_task().get().ptr(), 0x39) != 0 && rd::<u32>(ped, 0x46C) & 0x600000 == 0 {
                say(ped, 0x90, 0);
                let r = seek(self.into(), 2.0);
                if !r.is_null() {
                    return r;
                }
                break 'cover;
            }
            let cp = cover_point(Ped::from(ped));
            if !not_melee || cp.is_null() {
                break 'cover;
            }
            let tp = entity_pos(target(self.into()));
            if cover_still_provides(cp, rd::<u32>(tp, 0), rd::<u32>(tp, 4), rd::<u32>(tp, 8)) == 0 {
                break 'cover;
            }
            let mut cov = [0f32; 3];
            let cv: GPtr<u8> = GPtr::from_raw(cov.as_mut_ptr()).cast();
            if find_coordinates_cover_point(cover_point(Ped::from(ped)), Ped::from(ped), entity_pos(target(self.into())), cv) == 0 {
                break 'cover;
            }
            let mut d = [0f32; 3];
            let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
            let near = lt(len2d(vector_sub(dp, entity_pos(ped), cv)), x(THREE_QUARTERS.get()));
            let task = 'pick: {
                if !near {
                    break 'pick GPtr::NULL;
                }
                if rd::<u8>(cover_point(Ped::from(ped)), 1) == 0 {
                    if !lt(x(dist), x(TWELVE.get())) || rd::<u8>(ped, 0x46F) & 1 != 0 || rand_at(0x62C6F6) & 3 != 0 {
                        break 'pick GPtr::NULL;
                    }
                    if TaskManager::from(rd::<GPtr<u8>>(ped, 0x47C).byte_add(4)).get_task_secondary(1).is_some() {
                        break 'pick GPtr::NULL;
                    }
                    say(ped, 0x55, 0);
                    let t = task_new(0x28);
                    if t.is_null() { GPtr::NULL } else { duck_ctor(t, 0, 0x9C4, 0xFFFF_FFFF) }
                } else {
                    if rand_at(0x62C777) & 1 != 0 || (rd::<u32>(wi, 0x18) >> 8) & 1 != 0 {
                        break 'pick GPtr::NULL;
                    }
                    let t = task_new(0x3C);
                    let t = if t.is_null() { GPtr::NULL } else { task_gun_control_ctor(t, target(self.into()), GPtr::NULL, 0, 3, 5, 0xFFFF_FFFF) };
                    wr::<u8>(t, 0x3A, u8::from(self.aim_immediate().read_raw() != 0));
                    self.aim_immediate().write_raw(0);
                    self.shoot_timer().write(now().wrapping_add(5000));
                    self.last_attack_time().write(now());
                    self.last_strafe_time().write(now().wrapping_add(2500));
                    self.strafe_dir().write(1);
                    self.strafe_back().write_raw(1);
                    if rd::<u8>(cover_point(Ped::from(ped)), 1) == 1 {
                        self.strafe_dir().write(0);
                    }
                    intel_clear_task_duck_secondary(rd::<GPtr<u8>>(ped, 0x47C));
                    t
                }
            };
            if !task.is_null() {
                return task;
            }
            release_cover_point(Ped::from(ped));
        }
        // 2. a new cover point (0x62C849)
        if self.competence().read() > 0 && gt(x(dist), x(SIX.get())) && not_melee && rand_at(0x62C876) & 1 != 0 {
            release_cover_point(Ped::from(ped));
            let cp = find_and_reserve_cover_point(Ped::from(ped), entity_pos(target(self.into())), u32::from((self.competence().read() as u8) == 2));
            wr::<GPtr<u8>>(ped, 0x788, cp);
            if !cp.is_null() {
                let mut cov = [0f32; 3];
                let cv: GPtr<u8> = GPtr::from_raw(cov.as_mut_ptr()).cast();
                find_coordinates_cover_point(cp, Ped::from(ped), entity_pos(target(self.into())), cv);
                wr::<f32>(cv, 8, f32_of(x(rd::<f32>(cv, 8)).fadd_m(ONE.get())));
                let mut d = [0f32; 3];
                let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
                let len = len2d(vector_sub(dp, cv, entity_pos(target(self.into()))));
                if gt(x(range).fmul_m(THREE_QUARTERS.get()), len) && world_get_is_line_of_sight_clear(cv, entity_pos(ped), 1, 1, 0, 0, 0, 0, 0) != 0 {
                    if peds_group(ped.addr() as u32) != 0 {
                        say(ped, 0x41, 0);
                    }
                    intel_set_task_duck_secondary(rd::<GPtr<u8>>(ped, 0x47C), 6000);
                    let t = task_new(0x30);
                    let t = if t.is_null() { GPtr::NULL } else { crate::bindings::go_to_point_ctor(t, 6, cv, 0x3F00_0000, 1, 0) };
                    if !t.is_null() {
                        return t;
                    }
                } else {
                    release_cover_point(Ped::from(ped));
                }
            }
        }
        // 3. (0x62C9E5)
        let mut res = GPtr::NULL;
        if gt(x(dist), x(TEN.get())) {
            match rand_at(0x62C9FF) & 3 {
                0 if rd::<u32>(ped, 0x46C) & 0x400000 == 0 => {
                    let radius = f32_of(x(dist).fsub_m(FOUR.get()));
                    say(ped, 0x90, 0);
                    res = seek(self.into(), radius);
                }
                1 if rd::<u32>(ped, 0x46C) & 0x400000 == 0 => {
                    self.strafe_dir().write(2);
                    strafe_timer(self.into());
                }
                _ => {}
            }
        }
        // 4. (0x62CACA)
        if gt(x(dist), x(FIVE.get())) && rand_at(0x62CAE4) & 3 == 0 {
            self.strafe_dir().write(0);
            if rand_at(0x62CAF5) & 1 != 0 {
                self.strafe_dir().write(1);
            }
            let mut p = [0f32; 3];
            let pp: GPtr<u8> = GPtr::from_raw(p.as_mut_ptr()).cast();
            let src = entity_pos(ped);
            for i in 0..3 {
                wr::<u32>(pp, 4 * i, rd::<u32>(src, 4 * i));
            }
            let mut side = [0f32; 3];
            let sp: GPtr<u8> = GPtr::from_raw(side.as_mut_ptr()).cast();
            vector_mul_scalar(sp, rd::<GPtr<u8>>(ped, 0x14), 2.5);
            let right = self.strafe_dir().read() == 1;
            for i in 0..3 {
                let (a, b) = (rd::<f32>(sp, 4 * i), rd::<f32>(pp, 4 * i));
                wr::<f32>(sp, 4 * i, f32_of(if right { x(a).fadd_m(b) } else { x(b).fsub_m(a) }));
            }
            if world_get_is_line_of_sight_clear(pp, sp, 1, 1, 0, 1, 0, 0, 0) == 0 {
                self.strafe_dir().write(u8::from(!right));
            }
            strafe_timer(self.into());
        }
        // 5. (0x62CC04)
        if !res.is_null() {
            return res;
        }
        if self.line_of_sight_clear_for_attack(Ped::from(ped)) != 0 {
            return gun_or_pause(self.into(), Ped::from(ped));
        }
        if rand_at(0x62CC19) & 3 == 0 {
            self.strafe_dir().write(u8::from(rand_at(0x62CC22) < 0x3FFF));
            strafe_timer(self.into());
        }
        pause_now(self.into(), Ped::from(ped))
    }

    /// 0x62CC6C: the attack case's tail. On `rand() & 1`, competence > 0, a ped not ducking (+0x46F bit 0) and no cover
    /// point of type 1 or 2: a duck secondary task (6000). +0x58 = 0.
    fn attack_tail(self, ped: GPtr<u8>, r: GPtr<u8>) -> GPtr<u8> {
        if rand_at(0x62CC71) & 1 != 0 && self.competence().read() > 0 && rd::<u8>(ped, 0x46F) & 1 == 0 {
            let cp = cover_point(Ped::from(ped));
            if cp.is_null() || !matches!(rd::<u8>(cp, 1), 1 | 2) {
                intel_set_task_duck_secondary(rd::<GPtr<u8>>(ped, 0x47C), 6000);
            }
        }
        self.need_to_move_in_closer_time().write(0);
        r
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_IS_PED_IN_LEADER_FIRING_LINE,
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_CREATE_SUB_TASK,
    HOOK_TASK_COMPLEX_KILL_PED_ON_FOOT_ARMED_LINE_OF_SIGHT_CLEAR_FOR_ATTACK,
];

