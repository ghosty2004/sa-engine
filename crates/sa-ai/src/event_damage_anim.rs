//! The damage event's animation choice (`CEventDamage::ComputeDamageAnim`, user-hit in melee) and the fight combo
//! tests it calls. Ported from the 1.0 US bytes; where gta-reversed differs the bytes are followed (the knock-back
//! force is normalised in 2D, z = 5).

use sa_anim::views::anim_id;
use sa_core::abi::HookReg;
use sa_core::bindings::{
    general_random_int_in_range, get_weapon_info, intel_get_task_use_gun, ped_get_bone_position, vector2d_normalise,
};
use sa_core::crt::rand_at;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::timer::TIME_MS;
use sa_core::view::{OrNull, View};
use sa_core::hook;
use sa_math::fpu::{gt, lt};
use sa_math::vector::CVector;
use sa_world::bindings::{
    clump_get_first_association_4d6a70, physical_apply_move_force_5429f0, stats_get_fat_and_muscle_modifier,
};
use sa_world::views::{Ped, PedFlags, PedFlags4, WeaponInfo};

use crate::be_hit::melee_combos;
use crate::bindings::{fight_get_combo_anim_group_id, history_get_current_event};
use crate::common::*;
use crate::views::{
    event_type, task_type, EventDamage, EventDamageFlags, MeleeInfo, PedIntelligence, TaskSimpleFight,
    TaskSimpleUseGun,
};

sa_core::globals! {
    list GLOBALS;
    pub static KNOCK_DOWN_HEALTH @ 0x85AAF4: f32 = 15.0;
    pub static PLAYER_KNOCK_DOWN_HEALTH_SCALE @ 0x85AAFC: f32 = 10.0;
    pub static PLAYER_KNOCK_DOWN_HEALTH_BASE @ 0x85AAF8: f32 = 10.0;
    pub static HIT_ANIM_DELAY_MS @ 0x85AB00: f32 = 1500.0;
    pub static M4_HIT_ANIM_DELAY_MS @ 0x85AB04: f32 = 2500.0;
}

const KNOCK_BACK_FORCE: Global<f32> = rdata::FIVE;
const HEAVY_HIT_DAMAGE: Global<f32> = rdata::TWENTY;
const ARM_HIT_ANIM_SPREAD: Global<f32> = rdata::MINUS_THREE;

const MELEE_COMBO_UNARMED_1: i8 = 4;
const GUN_COMMAND_PISTOL_WHIP: u8 = 5;
const ENTITY_TYPE_PED: u8 = 3;
const ENTITY_TYPE_OBJECT: u8 = 4;
const PED_PIECE_TORSO: i32 = 3;
const MOVE_STATE_WALK: i32 = 4;
const PED_STATE_DRIVING: i32 = 50;
const ANIM_GROUP_DEFAULT: u32 = 0;
const ANIM_FLAG_FRONT: u32 = 0x800;
const STAT_MOD_FAT_AND_MUSCLE: u32 = 4;
const ABORT_PRIORITY_URGENT: i32 = 1;
const BONE_HEAD: i32 = 5;
const BLEND_FAST: u32 = 0x4180_0000;
const BLEND_PARTIAL: u32 = 0x4100_0000;
const KNOCK_BACK_LIFT: f32 = 5.0;

const WEAPON_UNARMED: i32 = 0;
const WEAPON_BRASS_KNUCKLE: i32 = 1;
const WEAPON_CHAINSAW: i32 = 9;
const WEAPON_PISTOL: i32 = 22;
const WEAPON_DESERT_EAGLE: i32 = 24;
const WEAPON_SHOTGUN: i32 = 25;
const WEAPON_SAWNOFF_SHOTGUN: i32 = 26;
const WEAPON_SPAS12_SHOTGUN: i32 = 27;
const WEAPON_M4: i32 = 31;
const WEAPON_COUNTRY_RIFLE: i32 = 33;
const WEAPON_PARACHUTE: i32 = 46;
const WEAPON_LAST: i32 = 47;
const WEAPON_FALL: i32 = 54;

impl TaskSimpleFight {
    /// The melee combo of the task's combo set; a set below the first unarmed combo reads the first.
    fn combo(self) -> MeleeInfo {
        let i = i32::from(self.combo_set().read()) - i32::from(MELEE_COMBO_UNARMED_1);
        melee_combos().at(if i < 0 { 0 } else { i } as usize)
    }
}

#[hook]
impl TaskSimpleFight {
    /// Bit `4 + move` of the combo's flags.
    #[hook(addr = 0x4ABDC0, conv = thiscall, name = "CTaskSimpleFight::IsComboSet", expect = "0F BE 41 24 8A 49 25",
           route = "L2", hazards = "none")]
    pub fn is_combo_set(self) -> u8 {
        let flags = u32::from(self.combo().flags().read().bits());
        u8::from(flags & 0x10u32.wrapping_shl(u32::from(self.current_move().read() as u8)) != 0)
    }

    /// Moves 0..=2 only (signed): bit `12 + move` of the combo's flags.
    #[hook(addr = 0x4ABDF0, conv = thiscall, name = "CTaskSimpleFight::IsHitComboSet", expect = "8B C1 8A 48 25 80 F9 02",
           route = "L2", hazards = "none")]
    pub fn is_hit_combo_set(self) -> u8 {
        let current_move = self.current_move().read() as u8;
        if current_move as i8 > 2 {
            return 0;
        }
        let flags = u32::from(self.combo().flags().read().bits());
        u8::from(0x1000u32.wrapping_shl(u32::from(current_move)) & flags != 0)
    }
}

/// `float(time) + delay` with MSVC's unsigned-to-float fix-up (`fild`, `+ 2^32` when negative), then `_ftol`.
fn time_plus(time: u32, delay: f32) -> u32 {
    let mut v = xi(time as i32);
    if (time as i32) < 0 {
        v = v.fadd_m(rdata::TWO_TO_THE_32.get());
    }
    ftol32(v.fadd_m(delay)) as u32
}

#[hook]
impl EventDamage {
    /// In a vehicle: fall down for a melee weapon (fire type 0, not unarmed / brass knuckles / parachute) or damage
    /// above 50, no anim. Otherwise as gta-reversed's reading except: the knock-back (fall down without a combo and
    /// a positive force) normalises the source-to-ped vector in 2D only (`CVector2D::Normalise`), clears the
    /// standing bits and applies `(-x f, -y f, 5)`; the torso tests run in the original's order (a melee weapon
    /// with health below the threshold, the fall from an object, the fight-idle move).
    #[hook(addr = 0x4B3FC0, conv = thiscall, name = "CEventDamage::ComputeDamageAnim", expect = "83 EC 34 53 8B 5C 24 3C",
           route = "L2", hazards = "heap-writes",
           note = "rand at_site 0x4B4528; the entry 0x4B4704 jumps through the protection thunk 0x405B96 (EAX = ped +0x47C) and back")]
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    pub fn compute_damage_anim(self, ped: Ped, make_abortable: u32) {
        let weapon = || self.weapon_type().read();
        let direction = || self.direction().read();
        let set_fall_down = || self.flags().update(|f| f | EventDamageFlags::FALL_DOWN);
        if ped.ped_flags().read().contains(PedFlags::IN_VEHICLE) && ped.vehicle().is_some() {
            let info = WeaponInfo::from(get_weapon_info(weapon(), 1));
            let melee = info.weapon_fire().read() == 0
                && !matches!(weapon(), WEAPON_UNARMED | WEAPON_BRASS_KNUCKLE | WEAPON_PARACHUTE);
            if melee || info.damage().read() as i16 > 50 {
                set_fall_down();
            }
            self.anim_id().write(anim_id::NO_ANIMATION_SET);
            return;
        }
        let move_state = ped.move_state().read();
        let mut heavy = matches!(
            weapon(),
            WEAPON_SPAS12_SHOTGUN | WEAPON_SHOTGUN | WEAPON_SAWNOFF_SHOTGUN | WEAPON_DESERT_EAGLE | WEAPON_COUNTRY_RIFLE
        );
        if ped.ped_flags4().byte_intersects(PedFlags4::UPPER_BODY_DAMAGE_ANIMS_ONLY) {
            heavy = false;
        }
        let mut strength = 1.0f32;
        let mut health_threshold = KNOCK_DOWN_HEALTH.get();
        let mut force = 0.0f32;
        let mut use_gun: Option<TaskSimpleUseGun> = None;
        let mut fight: Option<TaskSimpleFight> = None;
        if let Some(source) = self.source_entity().read()
            && source.info().kind().get() == ENTITY_TYPE_PED
        {
            fight = PedIntelligence::of(source.downcast()).get_task_fighting().map(|t| t.downcast());
            if fight.is_none() {
                let attacker: Ped = self.source_entity().get().downcast();
                use_gun = Option::<TaskSimpleUseGun>::from(intel_get_task_use_gun(attacker.intelligence().read()));
            }
            let attacker: Ped = self.source_entity().get().downcast();
            let player_data = attacker.player_data().read();
            if !player_data.is_null() {
                if rd::<u8>(player_data, 0x34) & 2 != 0 {
                    strength = 2.0;
                } else {
                    strength = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(STAT_MOD_FAT_AND_MUSCLE))
                        .fadd_m(rdata::ONE.get())
                        .fmul_m(rdata::HALF.get())
                        .to_f32();
                    health_threshold = x(PLAYER_KNOCK_DOWN_HEALTH_SCALE.get())
                        .fmul_m(rdata::HALF.get())
                        .fadd_m(PLAYER_KNOCK_DOWN_HEALTH_BASE.get())
                        .to_f32();
                }
            }
        }
        let mut head = [0f32; 3];
        ped_get_bone_position(ped.ptr(), GPtr::from_raw(head.as_mut_ptr()).cast(), BONE_HEAD, 0);
        let simplest = PedIntelligence::of(ped).task_manager().get_simplest_active_task();
        let ped_z = ped.position().z().read();
        if lt(x(head[2]), x(ped_z))
            && ped_is_player(ped.ptr()) == 0
            && let Some(simplest) = simplest
            && (simplest.task_type() == task_type::SIMPLE_FALL || simplest.task_type() == task_type::SIMPLE_GET_UP)
        {
            set_fall_down();
            let front = clump_get_first_association_4d6a70(ped.rw_object().read(), ANIM_FLAG_FRONT);
            self.anim_id().write(if front.is_null() { anim_id::FLOOR_HIT } else { anim_id::FLOOR_HIT_F });
        } else if self.ped_piece_type().read() == PED_PIECE_TORSO {
            let mut scale_force = false;
            if let Some(gun) = use_gun
                && gun.last_cmd().read() == GUN_COMMAND_PISTOL_WHIP
            {
                if direction() != 0 {
                    scale_force = true;
                }
                if ped_is_player(ped.ptr()) != 0 {
                    scale_force = false;
                }
            } else if heavy && ped_is_player(ped.ptr()) == 0 {
                scale_force = true;
            }
            if !ped.ped_flags4().byte_intersects(PedFlags4::UPPER_BODY_DAMAGE_ANIMS_ONLY)
                && !ped.ped_flags().read().contains(PedFlags::IS_DUCKING)
                && !ped.attached_to().is_some()
                && scale_force
                && self.source_entity().is_some()
            {
                set_fall_down();
                force = 5.0;
            } else if weapon() < WEAPON_CHAINSAW && lt(x(ped.health().read()), x(health_threshold)) {
                set_fall_down();
                force = x(strength).fmul_m(KNOCK_BACK_FORCE.get()).to_f32();
            } else if (weapon() == WEAPON_FALL
                && self.source_entity().read().is_some_and(|s| s.info().kind().get() == ENTITY_TYPE_OBJECT))
                || (fight.is_some_and(|f| f.current_move().read() == 4)
                    && ped_is_player(ped.ptr()) == 0
                    && ped.move_state().read() > MOVE_STATE_WALK)
            {
                set_fall_down();
            }
        }
        let flags = self.flags().read();
        let mut no_combo = false;
        'anim: {
            if flags.contains(EventDamageFlags::FALL_DOWN)
                && (direction() != 0
                    || fight.is_none_or(|f| f.is_combo_set_port() == 0 && f.is_hit_combo_set() == 0))
            {
                no_combo = true;
                break 'anim;
            }
            self.flags().write(flags - EventDamageFlags::FALL_DOWN);
            if direction() == 0 {
                if let Some(fight) = fight
                    && fight.combo_set().read() >= MELEE_COMBO_UNARMED_1
                    && fight.current_move().read() <= 2
                {
                    self.anim_group().write(fight_get_combo_anim_group_id(fight.ptr()));
                    self.anim_id().write((i32::from(fight.current_move().read()) + anim_id::FIGHT_HIT_1 as i32) as u32);
                    self.anim_blend().write(f32::from_bits(BLEND_FAST));
                    if fight.is_combo_set_port() != 0 {
                        self.flags().write(flags | EventDamageFlags::FALL_DOWN);
                    }
                    break 'anim;
                }
                if let Some(gun) = use_gun
                    && gun.last_cmd().read() == GUN_COMMAND_PISTOL_WHIP
                {
                    self.anim_group().write(melee_combos().at(0).anim_group().read());
                    self.anim_id().write(anim_id::FIGHT_HIT_2);
                    self.anim_blend().write(f32::from_bits(BLEND_FAST));
                    break 'anim;
                }
            }
            let shot = weapon();
            let partial = (WEAPON_PISTOL..=WEAPON_COUNTRY_RIFLE).contains(&shot) && {
                if heavy && ped_is_player(ped.ptr()) == 0 {
                    false
                } else if ped_is_player(ped.ptr()) != 0 && !heavy {
                    true
                } else {
                    move_state > 1
                        || ped.ped_flags().read().contains(PedFlags::IS_DUCKING)
                        || ped.ped_flags4().byte_intersects(PedFlags4::UPPER_BODY_DAMAGE_ANIMS_ONLY)
                }
            };
            if partial {
                self.anim_id().write(u32::from(direction()) + anim_id::SHOT_PARTIAL);
                self.anim_group().write(ANIM_GROUP_DEFAULT);
                self.anim_blend().write(f32::from_bits(BLEND_PARTIAL));
                if ped_is_player(ped.ptr()) != 0 {
                    let player_data = ped.player_data().read();
                    let now = TIME_MS.get();
                    if now <= rd::<u32>(player_data, 0x28) || ped.ped_state().read() == PED_STATE_DRIVING {
                        self.anim_id().write(anim_id::NO_ANIMATION_SET);
                    } else if self.weapon_type().read() == WEAPON_M4 {
                        wr(player_data, 0x28, time_plus(now, M4_HIT_ANIM_DELAY_MS.get()));
                    } else {
                        wr(player_data, 0x28, time_plus(now, HIT_ANIM_DELAY_MS.get()));
                    }
                }
                break 'anim;
            }
            if ped_is_player(ped.ptr()) != 0 && weapon() >= WEAPON_PISTOL {
                let player_data = ped.player_data().read();
                let now = TIME_MS.get();
                if now <= rd::<u32>(player_data, 0x28) || ped.ped_state().read() == PED_STATE_DRIVING {
                    self.anim_id().write(anim_id::NO_ANIMATION_SET);
                    break 'anim;
                }
                wr(player_data, 0x28, time_plus(now, M4_HIT_ANIM_DELAY_MS.get()));
            }
            let shot = weapon();
            if (WEAPON_PISTOL..=WEAPON_LAST).contains(&shot) {
                let mut current: u32 = u32::MAX;
                let event = history_get_current_event(PedIntelligence::of(ped).event_handler().history().ptr());
                if !event.is_null() {
                    let event = crate::views::Event::from(event);
                    if event.event_type() == event_type::DAMAGE {
                        current = event.downcast::<EventDamage>().anim_id().read();
                    }
                }
                let anim = || self.anim_id().read();
                let reroll = |first: u32, count: i32| {
                    while anim() == current {
                        self.anim_id().write((general_random_int_in_range(0, count) as u32).wrapping_add(first));
                    }
                };
                match self.ped_piece_type().read() {
                    5 => {
                        self.anim_id().write(match direction() {
                            2 => anim_id::DAM_ARML_FRMBK,
                            1 => anim_id::DAM_ARML_FRMLT,
                            _ => anim_id::DAM_ARML_FRMFT,
                        });
                        while anim() == current {
                            let r = rand_at(0x4B_4528) & 0xFFFF;
                            let k = ftol32(xi(r).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(ARM_HIT_ANIM_SPREAD.get()));
                            self.anim_id().write(anim_id::DAM_ARML_FRMBK.wrapping_sub(k as u32));
                        }
                    }
                    6 => {
                        self.anim_id().write(match direction() {
                            2 => anim_id::DAM_ARMR_FRMBK,
                            3 => anim_id::DAM_ARMR_FRMRT,
                            _ => anim_id::DAM_ARMR_FRMFT,
                        });
                        reroll(anim_id::DAM_ARMR_FRMBK, 3);
                    }
                    7 => {
                        self.anim_id().write(match direction() {
                            2 => anim_id::DAM_LEGL_FRMBK,
                            1 => anim_id::DAM_LEGL_FRMLT,
                            _ => anim_id::DAM_LEGL_FRMFT,
                        });
                        reroll(anim_id::DAM_LEGL_FRMBK, 3);
                    }
                    8 => {
                        self.anim_id().write(match direction() {
                            2 => anim_id::DAM_LEGR_FRMBK,
                            3 => anim_id::DAM_LEGR_FRMRT,
                            _ => anim_id::DAM_LEGR_FRMFT,
                        });
                        reroll(anim_id::DAM_LEGR_FRMBK, 3);
                    }
                    3 | 4 => {
                        match direction() {
                            0 => self.anim_id().write(anim_id::DAM_STOMACH_FRMFT),
                            1 => self.anim_id().write(anim_id::DAM_STOMACH_FRMLT),
                            2 => self.anim_id().write(anim_id::DAM_STOMACH_FRMBK),
                            3 => self.anim_id().write(anim_id::DAM_STOMACH_FRMRT),
                            _ => {}
                        }
                        reroll(anim_id::DAM_STOMACH_FRMBK, 4);
                    }
                    _ => self.anim_id().write(u32::from(direction()) + anim_id::HIT_FRONT),
                }
            } else {
                let d = direction();
                self.anim_id().write(u32::from(d) + anim_id::HIT_FRONT);
                if d == 0 {
                    let response = self.damage_response();
                    let damage = x(response.damage_armor().read()).fadd_m(response.damage_health().read());
                    if gt(damage, x(HEAVY_HIT_DAMAGE.get())) {
                        self.anim_id().write(anim_id::HIT_WALK);
                    }
                } else if d == 2 && shot <= 0xF {
                    self.anim_id().write(anim_id::HIT_BEHIND);
                }
            }
        }
        if make_abortable as u8 != 0 {
            let tm = PedIntelligence::of(ped).task_manager();
            if tm.get_active_task().is_some() {
                let task = PedIntelligence::of(ped).task_manager().get_active_task().or_null();
                if task.make_abortable(ped, ABORT_PRIORITY_URGENT, Some(self.into())) == 0 {
                    self.flags().update(|f| f - EventDamageFlags::FALL_DOWN);
                    self.anim_group().write(ANIM_GROUP_DEFAULT);
                    self.anim_id().write(anim_id::DOOR_LHINGE_O);
                }
            }
        }
        if self.flags().read().contains(EventDamageFlags::FALL_DOWN) && no_combo {
            self.anim_id().write(u32::from(direction()) + anim_id::KO_SKID_FRONT);
            if gt(x(force), x(rdata::ZERO.get())) {
                let source = self.source_entity().get();
                let source_pos = source.position();
                let ped_pos = ped.position();
                let mut away = [
                    x(source_pos.x().read()).fsub_m(ped_pos.x().read()).to_f32(),
                    x(source_pos.y().read()).fsub_m(ped_pos.y().read()).to_f32(),
                ];
                vector2d_normalise(GPtr::from_raw(away.as_mut_ptr()).cast());
                ped.ped_flags().update(|f| f - (PedFlags::IS_STANDING | PedFlags::WAS_STANDING));
                let fx = x(away[0]).fmul_m(force).fchs().to_f32();
                let fy = x(away[1]).fmul_m(force).fchs().to_f32();
                physical_apply_move_force_5429f0(ped.ptr(), CVector { x: fx, y: fy, z: KNOCK_BACK_LIFT });
            }
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_FIGHT_IS_COMBO_SET,
    HOOK_TASK_SIMPLE_FIGHT_IS_HIT_COMBO_SET,
    HOOK_EVENT_DAMAGE_COMPUTE_DAMAGE_ANIM,
];
