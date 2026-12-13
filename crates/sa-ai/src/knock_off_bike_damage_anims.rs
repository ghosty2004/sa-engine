//! `CEventKnockOffBike::CalcForcesAndAnims` / `SetPedSafePosition` and `CEventDamage::ComputeDeathAnim`, executed by
//! the original under SA:MP 0.3.7 (`catalog/samp-priority.csv`) (PORT-AI-8). Ported from the 1.0 US bytes (the
//! exe wins over gta-reversed). Every call to another catalogued function goes through `orig!` at the original
//! address.
//!
//! `CEventKnockOffBike`: +0xC move speed, +0x18 / +0x1C / +0x24 collision impulse x / y / damage scale, +0x30
//! damage intensity, +0x34 direction (i8), +0x35 flags, +0x36 knock-off type (i8), +0x37 exit door (i8), +0x38
//! vehicle. `CEventDamage`: +0x14 source, +0x1C weapon, +0x20 piece, +0x24 direction (u8), +0x25 flags, +0x28 anim
//! group, +0x2C anim id, +0x30 blend delta, +0x34 anim speed, +0x41 jumped-out flag.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_world::views::Vehicle;
use crate::views::EventKnockOffBikeFlags;
use crate::views::EventKnockOffBike;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::THREE_TENTHS;
use sa_core::rdata::FOUR_FIFTHS;


use sa_world::bindings::entity_clean_up_old_reference;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_core::bindings::vector2d_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::intel_get_task_fighting;
use sa_core::bindings::ped_get_bone_position;
use sa_world::bindings::ped_set_ped_position_in_car;
use sa_world::bindings::physical_apply_move_force;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force_v;
use sa_world::bindings::placeable_set_posn;
use crate::bindings::ped_position_ped_out_of_collision;
use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use sa_core::bindings::world_get_is_line_of_sight_clear as world_los_clear;
use sa_core::bindings::random_float_in_range as general_random_float_in_range;
use crate::bindings::fight_get_combo_anim_group_id;
use crate::views::TaskSimpleFight;
orig! {
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CPhysical::TestCollision(bool applySpeed)` (vtable +0x34, `ret 4`)
    fn v_test_collision(p: GPtr<u8>, b: u32) -> u8 = thiscall vslot 0x34 => unported;
}

use sa_core::field::ptr_of as local;


use sa_world::world::common::entity_pos as pos_of;

use sa_core::field::copy3;
use crate::views::{EventDamage, EventDamageFlags};
use sa_world::views::{Ped, PedFlags, PedFlags2};
use sa_core::view::View;
use sa_core::rdata::PI;
use sa_core::rdata::ONE_FIFTH;
use sa_core::rdata::ONE;
use sa_core::rdata::SIX;
use sa_core::rdata::FOUR;
use sa_core::rdata::TWENTY;
use sa_core::rdata::FIVE;
use sa_core::rdata::THREE_FIFTHS;
use sa_core::rdata::MINUS_FIVE_AT_858FC8;
use sa_core::rdata::EIGHT;
use sa_core::rdata::MINUS_SIX_AT_85A5C0;
use sa_core::rdata::MINUS_THREE_TENTHS_AT_85AB10;
use sa_core::rdata::MINUS_THREE_TENTHS_AT_85AB1C;
use sa_core::rdata::MINUS_ONE_FIFTH_AT_85AB28;
use sa_core::rdata::MINUS_EIGHT_AT_85B320;
use sa_core::rdata::NINE_HUNDREDTHS;
use sa_core::rdata::ZERO_POINT_014285714;

/// `|v|^2` of the vector at `v` in the original's order (`x x + y y + z z`).
fn mag_sq(v: GPtr<u8>) -> X87 {
    let (vx, vy, vz) = (x(rd::<f32>(v, 0)), x(rd::<f32>(v, 4)), x(rd::<f32>(v, 8)));
    vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz))
}

/// The knock-off force `up * su + vec * sv` of the vehicle matrix `m` (`vec` at +`voff`), summed as the
/// original does (x both in registers, y with `vec.y` through an f32 slot, z with both through f32 slots), applied
/// with `CPhysical::ApplyMoveForce(CVector)`.
fn apply_bike_force(ped: Ped, m: GPtr<u8>, su: f32, voff: isize, sv: f32) {
    let ux = x(rd::<f32>(m, 0x20)).fmul_m(su);
    let uy = x(rd::<f32>(m, 0x24)).fmul_m(su);
    let uz = f32_of(x(rd::<f32>(m, 0x28)).fmul_m(su));
    let vx = x(rd::<f32>(m, voff)).fmul_m(sv);
    let vy = f32_of(x(rd::<f32>(m, voff + 4)).fmul_m(sv));
    let vz = f32_of(x(rd::<f32>(m, voff + 8)).fmul_m(sv));
    let fx = f32_of(vx.fadd(ux)).to_bits();
    let fy = f32_of(x(vy).fadd(uy)).to_bits();
    let fz = f32_of(x(vz).fadd_m(uz)).to_bits();
    physical_apply_move_force_v(ped.into(), sa_math::vector::CVector::new(f32::from_bits(fx), f32::from_bits(fy), f32::from_bits(fz)));
}

/// The ped's move speed (+0x44) as the vehicle's times `s`, each through an f32 slot.
fn scaled_move_speed(ped: Ped, vms: GPtr<u8>, s: f32) {
    for i in 0..3 {
        wr::<f32>(ped.ptr(), 0x44 + 4 * i, f32_of(x(rd::<f32>(vms, 4 * i)).fmul_m(s)));
    }
}

/// `CEventKnockOffBike::CalcForcesAndAnims(CPed*)` (0x4B0020, `ret 4`): returns the fall anim id. The mass ratio
/// is ped mass / vehicle mass. Types 0 / 0x37: the ped takes the event's move speed, damage entity = vehicle, anim
/// 0xBF. 0x36: the event's move speed, a force of `-0.3 * impulse * ratio * scale` with a random 3.0..5.0 up, damage
/// entity, anim by direction (0x1A / 0x17 / 0x6A / 0x16, else 0xF); a vehicle without the bike / car "keep" byte
/// (+0x804 bikes, +0x960 cars) also sets flag 0x80000000 of +0x470. 0x31: the same force at -0.3 (-0.2 for vehicle
/// class 10) without up, plus a random 3.0..5.0 (3.0..6.0) / 70 move speed z, damage entity, anim 0x1A / 0x17 / 0x18
/// / 0x16, flag 0x80000000 (and an unused `IsPlayer`). 0x35: 0.2 of the vehicle's move speed in x/y and z = 0,
/// damage entity, anim 0x78. Other types by direction: front (0) a force of 5 up - 6 forward while the vehicle moves
/// slower than 0.3 (anim 0x6A, damage entity); sides (1, 2) 0.3 of the vehicle's speed with 5 up + 6 right above
/// 0.3 (anim 0x19), else its speed with 4 up + 8 right (0x16); back (3) the same with -6 / -8 right (0x1B / 0x17);
/// other directions anim 0xF without changes.
#[hook(addr = 0x4B0020, conv = thiscall, name = "CEventKnockOffBike::CalcForcesAndAnims", expect = "83 EC 28 53 55 56 57",
       route = "L2", hazards = "heap-writes", recs = "driving,car-ai")]
pub fn knock_off_bike_calc_forces_and_anims(this: GPtr<u8>, ped: Ped) -> u32 {
    let event_knock_off_bike = EventKnockOffBike::from(this);
    let veh = GPtr::<u8>::from(event_knock_off_bike.vehicle().read());
    let ratio = f32_of(x(ped.mass().read()).fdiv_m(Vehicle::from(veh).mass().read()));
    let keep = match Vehicle::from(veh).kind().raw().read() as u32 {
        9 => rd::<u8>(veh, 0x804),
        0 => rd::<u8>(veh, 0x960),
        _ => 0,
    };
    let ty = i32::from(event_knock_off_bike.knock_off_type().read() as i8) as u32;
    let dir = i32::from(event_knock_off_bike.knock_off_direction().read() as i8) as u32;
    let impulse = |kk: X87| {
        let y = f32_of(kk.fmul_m(event_knock_off_bike.collision_impact_velocity().y().read()).fmul_m(ratio).fmul_m(event_knock_off_bike.damage_intensity().read()));
        let xx = f32_of(kk.fmul_m(event_knock_off_bike.collision_impact_velocity().x().read()).fmul_m(ratio).fmul_m(event_knock_off_bike.damage_intensity().read()));
        (xx.to_bits(), y.to_bits())
    };
    match ty {
        0 | 0x37 => {
            copy3(ped.ptr().byte_add(0x44), this.byte_add(0xC));
            ped.entity_ignored_collision().write((GPtr::<u8>::from(event_knock_off_bike.vehicle().read())).into());
            0xBF
        }
        0x36 => {
            copy3(ped.ptr().byte_add(0x44), this.byte_add(0xC));
            let z = f32_of(X87::from_f64_exact(general_random_float_in_range(f32::from_bits(g::<u32>(0x85AB14).read()), f32::from_bits(g::<u32>(0x85AB18).read())).to_f64()));
            let (fx, fy) = impulse(x(MINUS_THREE_TENTHS_AT_85AB10.get()));
            physical_apply_move_force(ped.into(), f32::from_bits(fx), f32::from_bits(fy), f32::from_bits(z.to_bits()));
            ped.entity_ignored_collision().write((GPtr::<u8>::from(event_knock_off_bike.vehicle().read())).into());
            let anim = match dir {
                0 => 0x1A,
                1 => 0x17,
                2 => 0x6A,
                3 => 0x16,
                _ => 0xF,
            };
            if keep == 0 {
                ped.ped_flags2().write(PedFlags2::from_bits_retain(ped.ped_flags2().read().bits() | 0x8000_0000));
            }
            anim
        }
        0x31 => {
            copy3(ped.ptr().byte_add(0x44), this.byte_add(0xC));
            let class10 = event_knock_off_bike.vehicle().get().sub_kind().raw().read() as u32 == 10;
            let kk = if class10 { x(MINUS_ONE_FIFTH_AT_85AB28.get()) } else { x(MINUS_THREE_TENTHS_AT_85AB1C.get()) };
            let (fx, fy) = impulse(kk);
            physical_apply_move_force(ped.into(), f32::from_bits(fx), f32::from_bits(fy), f32::from_bits(0));
            let class10 = event_knock_off_bike.vehicle().get().sub_kind().raw().read() as u32 == 10;
            let lo = g::<u32>(if class10 { 0x85AB2C } else { 0x85AB20 }).read();
            let hi = g::<u32>(if class10 { 0x85AB30 } else { 0x85AB24 }).read();
            let r = X87::from_f64_exact(general_random_float_in_range(f32::from_bits(lo), f32::from_bits(hi)).to_f64());
            ped.move_speed().z().write(f32_of(r.fmul_m(ZERO_POINT_014285714.get()).fadd_m(ped.move_speed().z().read())));
            ped.entity_ignored_collision().write((GPtr::<u8>::from(event_knock_off_bike.vehicle().read())).into());
            let anim = match dir {
                0 => 0x1A,
                1 => 0x17,
                2 => 0x18,
                3 => 0x16,
                _ => 0xF,
            };
            ped.ped_flags2().write(PedFlags2::from_bits_retain(ped.ped_flags2().read().bits() | 0x8000_0000));
            ped_is_player(ped.into());
            anim
        }
        0x35 => {
            let vms = veh.byte_add(0x44);
            let v = [
                f32_of(x(rd::<f32>(vms, 0)).fmul_m(ONE_FIFTH.get())),
                f32_of(x(rd::<f32>(vms, 4)).fmul_m(ONE_FIFTH.get())),
                f32_of(x(rd::<f32>(vms, 8)).fmul_m(ONE_FIFTH.get())),
            ];
            for (i, f) in v.into_iter().enumerate() {
                wr::<f32>(ped.ptr(), 0x44 + 4 * i as isize, f);
            }
            ped.move_speed().z().write(f32::from_bits(0));
            ped.entity_ignored_collision().write((GPtr::<u8>::from(event_knock_off_bike.vehicle().read())).into());
            0x78
        }
        _ => {
            let vms = veh.byte_add(0x44);
            let m = GPtr::<u8>::from(Vehicle::from(veh).matrix().read());
            let fast = || !mag_sq(vms).fcom(x(NINE_HUNDREDTHS.get())).test_any(0x41);
            match dir {
                0 => {
                    if !mag_sq(vms).fcom(x(NINE_HUNDREDTHS.get())).test_parity(0x05) {
                        apply_bike_force(ped, m, FIVE.get(), 0x10, MINUS_SIX_AT_85A5C0.get());
                    }
                    ped.entity_ignored_collision().write((GPtr::<u8>::from(event_knock_off_bike.vehicle().read())).into());
                    0x6A
                }
                1 | 2 => {
                    if fast() {
                        scaled_move_speed(ped, vms, THREE_TENTHS.get());
                        apply_bike_force(ped, GPtr::<u8>::from(event_knock_off_bike.vehicle().get().matrix().read()), FIVE.get(), 0, SIX.get());
                        0x19
                    } else {
                        copy3(ped.ptr().byte_add(0x44), vms);
                        apply_bike_force(ped, GPtr::<u8>::from(event_knock_off_bike.vehicle().get().matrix().read()), FOUR.get(), 0, EIGHT.get());
                        0x16
                    }
                }
                3 => {
                    if fast() {
                        scaled_move_speed(ped, vms, THREE_TENTHS.get());
                        apply_bike_force(ped, GPtr::<u8>::from(event_knock_off_bike.vehicle().get().matrix().read()), FIVE.get(), 0, MINUS_SIX_AT_85A5C0.get());
                        0x1B
                    } else {
                        copy3(ped.ptr().byte_add(0x44), vms);
                        apply_bike_force(ped, GPtr::<u8>::from(event_knock_off_bike.vehicle().get().matrix().read()), FOUR.get(), 0, MINUS_EIGHT_AT_85B320.get());
                        0x17
                    }
                }
                _ => 0xF,
            }
        }
    }
}

/// `ComputeDeathAnim`'s weapon class per weapon type 0..0x36 (its switch byte table at 0x4B3F3C, in `.text`).
const DEATH_ANIM_WEAPON_CLASS: [u8; 0x37] = [
    0, 0, 1, 0, 2, 1, 1, 1, 1, 0, 1, 2, 2, 2, 2, 2, 3, 4, 4, 12, 12, 12, 5, 5,
    6, 7, 7, 7, 5, 5, 8, 8, 5, 5, 5, 3, 3, 4, 7, 3, 12, 4, 4, 12, 12, 12, 0, 12,
    12, 9, 9, 3, 5, 10, 11,
];

#[hook]
impl EventDamage {
    /// `CEventDamage::ComputeDeathAnim(CPed*, bool makeActiveTaskAbortable)` (0x4B3A60, `ret 8`). Defaults: group 0,
    /// anim 0xF, delta 4.0, speed 1.0. A ped in a vehicle, or (with the flag) whose active task refuses an urgent
    /// abort, gets anim 0xBF. Drowning (weapon 0x35) or a ped in water (+0x40 bit 8) that is not standing gets 0x8C.
    /// A ped whose head (bone 5) is below its position - 0.2 while in a getting-up / falling task (0xCF / 0xCD) sets
    /// flag bit 1 of +0x25 and gets 0x27 when an anim with flag 0x800 plays, else 0x24. A front hit by a fighter whose
    /// combo is set (stage >= 4, hit <= 2) uses the combo's group and anim 0xDB + hit at delta 16.0 with force 1.0.
    /// Otherwise by weapon class (table 0x4B3F3C): fall anims 0x18..0x1B by direction (or 0x13 / 0xF when jumped out
    /// of a car), head/torso variants 0x16..0x1A by body piece, 0x11, 0x8C, 0xF, with a force of 0.5 / 1.5 / 1.0 / 2.0
    /// (a player source scales it by its fat-and-muscle modifier, or 5.0 with player data flag 2 of +0x34). With the
    /// cheat byte 0x969173 set, fists, knuckles and the camera (0, 1, 0x2E) multiply it by 20. A positive force
    /// pushes the ped away from the source in the ground plane by `-5.0 * force` with 5.0 up and clears its standing
    /// flags (+0x46C bits 0..1).
    #[hook(addr = 0x4B3A60, conv = thiscall, name = "CEventDamage::ComputeDeathAnim", expect = "83 EC 24 53 55 8B 6C 24 30",
           route = "L2", hazards = "heap-writes", recs = "weapon-combat,police-gang")]
    pub fn compute_death_anim(self, ped: Ped, make_abortable: u8) {
        self.anim_group().write(0);
        self.anim_id().write(0xF);
        self.anim_blend().write(f32::from_bits(0x4080_0000));
        self.anim_speed().write(f32::from_bits(0x3F80_0000));
        let mut force = 0.0f32;
        let tm = || ped.intelligence().read().byte_add(4);
        let refuse = ped.ped_flags().read().bits() & 0x100 != 0
            || (make_abortable != 0
                && !tm_get_active_task(tm()).is_null()
                && v_make_abortable(tm_get_active_task(tm()), ped, 1, self.into()) == 0);
        if refuse {
            self.anim_id().write(0xBF);
            return;
        }
        let weapon = self.weapon_type().read() as u32;
        if weapon == 0x35 || (ped.physical_flags().read().bits() & 0x100 != 0 && !ped.ped_flags().byte_intersects(PedFlags::IS_STANDING)) {
            self.anim_id().write(0x8C);
            return;
        }
        let src = self.source_entity().get();
        let is_ped = |e: GPtr<u8>| !e.is_null() && rd::<u8>(e, 0x36) & 7 == 3;
        let fight = if is_ped(src.into()) { intel_get_task_fighting(rd::<GPtr<u8>>(src.ptr(), 0x47C)) } else { GPtr::NULL };
        let mut head = [0u32; 3];
        ped_get_bone_position(ped.into(), local(&mut head), 5, 0);
        let low = !x(rd::<f32>(pos_of(ped.into()), 8)).fsub_m(ONE_FIFTH.get()).fcom(x(f32::from_bits(head[2]))).test_any(0x41);
        if low && !tm_get_simplest_active_task(tm()).is_null() {
            let t1 = v_task_type(tm_get_simplest_active_task(tm()));
            if t1 == 0xCF || v_task_type(tm_get_simplest_active_task(tm())) == 0xCD {
                self.flags().write(EventDamageFlags::from_bits_retain(self.flags().read().bits() | 2));
                let a = clump_get_first_association(ped.rw_object().read(), 0x800);
                self.anim_id().write(if a.is_null() { 0x24 } else { 0x27 });
                return;
            }
        }
        let dir = self.direction().read();
        let combo = dir == 0
            && !fight.is_null()
            && TaskSimpleFight::from(fight).is_combo_set() != 0
            && rd::<i8>(fight, 0x24) >= 4
            && rd::<i8>(fight, 0x25) <= 2;
        if combo {
            self.anim_group().write(fight_get_combo_anim_group_id(fight));
            self.anim_id().write((i32::from(rd::<i8>(fight, 0x25)) + 0xDB) as u32);
            self.anim_blend().write(f32::from_bits(0x4180_0000));
            force = 1.0;
        } else if weapon <= 0x36 {
            let class = DEATH_ANIM_WEAPON_CLASS[weapon as usize];
            let by_dir = |a: [u32; 4]| if dir <= 3 { Some(a[dir as usize]) } else { None };
            match class {
                0..=2 => {
                    force = match class {
                        0 => 0.5,
                        1 => 1.5,
                        _ => 0.0,
                    };
                    if self.damage_response().force_death().read_raw() != 0 {
                        self.anim_id().write(0x13);
                        force = 0.0;
                    } else if let Some(a) = by_dir([0x18, 0x19, 0x1A, 0x1B]) {
                        self.anim_id().write(a);
                    }
                    let s = self.source_entity().get();
                    if is_ped(s.into()) {
                        let pd = rd::<GPtr<u8>>(s.ptr(), 0x480);
                        if !pd.is_null() {
                            force = if rd::<u8>(pd, 0x34) & 2 != 0 {
                                f32_of(x(force).fmul_m(FIVE.get()))
                            } else {
                                f32_of(X87::from_f64_exact(stats_get_fat_and_muscle_modifier(4)).fmul_m(force))
                            };
                        }
                    }
                }
                3 => {
                    if let Some(a) = by_dir([0x18, 0x19, 0x1A, 0x1B]) {
                        self.anim_id().write(a);
                    }
                }
                4 => self.anim_id().write(0xF),
                5..=8 => {
                    force = match class {
                        6 => 1.0,
                        7 => 2.0,
                        8 => 0.5,
                        _ => 0.0,
                    };
                    if self.damage_response().force_death().read_raw() != 0 {
                        self.anim_id().write(0xF);
                        force = 0.0;
                    } else if x(force).fcom(x(ZERO.get())).test_any(0x41) {
                        self.anim_id().write(0xF);
                    } else if let Some(a) = by_dir([0x18, 0x19, 0x1A, 0x1B]) {
                        self.anim_id().write(a);
                    }
                }
                9 => {
                    let piece = self.ped_piece_type().read() as u32;
                    let a = match dir {
                        0 => Some(if piece == 5 { 0x16 } else if piece == 6 { 0x17 } else { 0x1A }),
                        1 => Some(0x19),
                        2 => Some(if piece == 5 { 0x16 } else if piece == 6 { 0x17 } else { 0x18 }),
                        3 => Some(0x1B),
                        _ => None,
                    };
                    if let Some(a) = a {
                        self.anim_id().write(a);
                    }
                }
                10 => self.anim_id().write(0x8C),
                11 => self.anim_id().write(0x11),
                _ => {}
            }
        }
        if g::<u8>(0x969173).read() != 0 && matches!( self.weapon_type().read() as u32, 0 | 1 | 0x2E) {
            force = f32_of(x(force).fmul_m(TWENTY.get()));
        }
        if x(force).fcom(x(ZERO.get())).test_any(0x41) {
            return;
        }
        let src = self.source_entity().get();
        if src.is_null() {
            return;
        }
        let sp = pos_of(src.into());
        let pp = pos_of(ped.into());
        let mut d = [
            f32_of(x(rd::<f32>(sp, 0)).fsub_m(rd::<f32>(pp, 0))).to_bits(),
            f32_of(x(rd::<f32>(sp, 4)).fsub_m(rd::<f32>(pp, 4))).to_bits(),
        ];
        vector2d_normalise(local(&mut d));
        let f = x(force).fmul_m(MINUS_FIVE_AT_858FC8.get());
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FFFC));
        let fx = f32_of(x(f32::from_bits(d[0])).fmul(f)).to_bits();
        let fy = f32_of(f.fmul_m(f32::from_bits(d[1]))).to_bits();
        physical_apply_move_force_v(ped.into(), sa_math::vector::CVector::new(f32::from_bits(fx), f32::from_bits(fy), f32::from_bits(0x40A0_0000)));
    }
}

/// `CEventKnockOffBike::SetPedSafePosition(CPed*)` (0x4B4AC0, `ret 4`; AL). A bike's rider fields (+0x648,
/// +0x5C8) are cleared and the ped is placed in its seat. The ped takes the vehicle's heading (`atan2(-fwd.x,
/// fwd.y)` or the placement heading; turned by pi through `LimitRadianAngle` when the vehicle is upside down) as
/// its current and aimed rotation. Off a bike (unless flag bit 0 of +0x35) it moves back along its forward axis by
/// `(1 - |bike fwd . ped fwd|) * 0.8`. With the vehicle ignored by the world (0xB7CD68) and as the damage entity,
/// the position is kept if clear (`TestCollision(false)` and a line of sight from the vehicle; type 0x31 first
/// tries 0.5 higher), else 0.6 higher, else 0.6 lower than the saved position, else
/// `PositionPedOutOfCollision(door +0x37, vehicle, bodyless || intensity)`; a failure returns its AL (0) as is.
/// Success sets flag 0x80000000 of +0x470, drops the attach reference +0x568, clears +0x46C bits 0..1 and returns
/// 1. The ignored entity is reset to null.
#[hook(addr = 0x4B4AC0, conv = thiscall, name = "CEventKnockOffBike::SetPedSafePosition", expect = "83 EC 1C 53 56 8B 74 24 28",
       route = "L2", hazards = "ax-al-return,heap-writes,x87-transcendental,uninit-locals",
       recs = "driving,car-ai", note = "the original pushes the whole dword of a stack byte as the bool of PositionPedOutOfCollision")]
pub fn knock_off_bike_set_ped_safe_position(this: GPtr<u8>, ped: Ped) -> u8 {
    let event_knock_off_bike = EventKnockOffBike::from(this);
    let veh = || GPtr::<u8>::from(event_knock_off_bike.vehicle().read());
    if rd::<u32>(veh(), 0x590) == 9 {
        wr::<u32>(veh(), 0x648, 0);
        wr::<u8>(veh(), 0x5C8, 0);
        ped_set_ped_position_in_car(ped.into());
    }
    let v = veh();
    let m = rd::<GPtr<u8>>(v, 0x14);
    let heading = |m: GPtr<u8>| {
        if m.is_null() { x(rd::<f32>(v, 0x10)) } else { x(rd::<f32>(m, 0x10)).fchs().fpatan(x(rd::<f32>(m, 0x14))) }
    };
    let h = if !x(rd::<f32>(m, 0x28)).fcom(x(ZERO.get())).test_parity(0x05) {
        let a = heading(m).fadd_m(PI.get());
        X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(f32_of(a).to_bits())))
    } else {
        heading(m)
    };
    ped.aiming_rotation().write(f32_of(h));
    let r = f32_of(x(ped.aiming_rotation().read()));
    ped.current_rotation().write(r);
    let pm = ped.matrix().get();
    if pm.is_null() {
        ped.placement().heading().write(r);
    } else {
        matrix_set_rotate_z_only(pm.into(), f32::from_bits(r.to_bits()));
    }
    if rd::<u32>(veh(), 0x590) == 9 && !event_knock_off_bike.flags_35().read().contains(EventKnockOffBikeFlags::IS_VICTIM_DRIVER) {
        let pm = ped.matrix().get();
        let vf = rd::<GPtr<u8>>(veh(), 0x14).byte_add(0x10);
        let d = x(rd::<f32>(vf, 8))
            .fmul_m(pm.forward().z().read())
            .fadd(x(rd::<f32>(vf, 4)).fmul_m(pm.forward().y().read()))
            .fadd(x(rd::<f32>(vf, 0)).fmul_m(pm.forward().x().read()));
        let s = d.fabs().fsubr_m(ONE.get()).fmul_m(FOUR_FIFTHS.get());
        let off = [
            f32_of(s.fmul_m(pm.forward().x().read())),
            f32_of(s.fmul_m(pm.forward().y().read())),
            f32_of(s.fmul_m(pm.forward().z().read())),
        ];
        let p = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
        let nx = f32_of(x(rd::<f32>(p, 0)).fsub_m(off[0]));
        let ny = f32_of(x(rd::<f32>(p, 4)).fsub_m(off[1]));
        let nz = f32_of(x(rd::<f32>(p, 8)).fsub_m(off[2]));
        wr::<f32>(p, 0, nx);
        wr::<f32>(p, 4, ny);
        wr::<f32>(p, 8, nz);
    }
    let mut result = 1u8;
    let flag = u32::from(
        !x(ped.health().read()).fcom(x(ZERO.get())).test_parity(0x41) || event_knock_off_bike.ped().is_some(),
    );
    g::<GPtr<u8>>(0xB7CD68).write(veh());
    ped.entity_ignored_collision().write(veh().into());
    let p = pos_of(ped.into());
    let mut saved = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
    let clear = || {
        let v = veh();
        world_los_clear(pos_of(v), pos_of(ped.into()), 1, 0, 0, 1, 0, 0, 0) != 0
    };
    let raise = |d: f32| {
        let m = ped.matrix().get();
        m.pos().z().write(f32_of(x(m.pos().z().read()).fadd_m(d)));
    };
    let mut ok = v_test_collision(ped.into(), 0) == 0 && clear();
    if ok {
        if event_knock_off_bike.knock_off_type().read() as i8 == 0x31 {
            raise(HALF.get());
            if v_test_collision(ped.into(), 0) != 0 || !clear() {
                placeable_set_posn(ped.into(), GPtr::<u8>::cast::<f32>(local(&mut saved)));
            }
        }
    } else {
        raise(THREE_FIFTHS.get());
        ok = v_test_collision(ped.into(), 0) == 0 && clear();
        if !ok {
            let pm = ped.matrix().get();
            let p = if pm.is_null() { ped.ptr().byte_add(4) } else { pm.ptr().byte_add(0x30) };
            for (i, s) in saved.into_iter().enumerate() {
                wr::<u32>(p, 4 * i as isize, s);
            }
            let m = ped.matrix().get();
            m.pos().z().write(f32_of(x(m.pos().z().read()).fsub_m(THREE_FIFTHS.get())));
            ok = v_test_collision(ped.into(), 0) == 0 && clear();
            if !ok {
                result = ped_position_ped_out_of_collision(ped.into(), i32::from(event_knock_off_bike.exit_door().read() as i8) as u32, veh(), flag);
                if result == 0 {
                    g::<u32>(0xB7CD68).write(0);
                    return result;
                }
            }
        }
        ped.entity_ignored_collision().write(veh().into());
    }
    ped.ped_flags2().write(PedFlags2::from_bits_retain(ped.ped_flags2().read().bits() | 0x8000_0000));
    let slot = ped.ptr().byte_add(0x568);
    let e = rd::<GPtr<u8>>(slot, 0);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), slot.cast::<u8>());
        wr::<u32>(slot, 0, 0);
    }
    ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FFFC));
    g::<u32>(0xB7CD68).write(0);
    result
}

pub const HOOKS: &[HookReg] = &[
    HOOK_KNOCK_OFF_BIKE_CALC_FORCES_AND_ANIMS,
    HOOK_EVENT_DAMAGE_COMPUTE_DEATH_ANIM,
    HOOK_KNOCK_OFF_BIKE_SET_PED_SAFE_POSITION,
];

#[cfg(test)]
mod image_constant_tests {
    use super::*;

    #[test]
    fn constants_equal_the_original_bytes() {
        sa_testkit::check_image_bytes(0x4B3F3C, &DEATH_ANIM_WEAPON_CLASS);
    }
}
