//! `CTaskSimpleSwim::ProcessPed` and the per-frame helpers it calls (`ProcessControlInput`, `ProcessSwimAnims`,
//! `ProcessSwimmingResistance`, `ProcessEffects`, `ApplyRollAndPitch`), executed by the original under SA:MP
//! 0.3.7 (`catalog/samp-priority.csv`) (PORT-AI-8). Ported from the 1.0 US bytes (the exe wins over
//! gta-reversed). Every call to another catalogued function goes through `orig!` at the original address; the
//! CRT intrinsics `_CIasin` (0x821E70) and `_CIpow` (0x822130) go through `sa_core::orig::x87_unary` /
//! `x87_binary`.
//!
//! Layout used (`CTaskSimpleSwim`, 0x64 bytes): +8 finished blending, +9 anim block ref added, +0xA swim state
//! (u16), +0xC anim id, +0x10 anim speed, +0x14 position, +0x20 ped, +0x24 rotation x (pitch), +0x28 turning
//! rotation y (roll), +0x2C upper torso rotation x, +0x30 aiming rotation, +0x34 state changer, +0x38 climb
//! entity, +0x3C climb position, +0x48 angle, +0x4C surface type, +0x50 random move blend ratio, +0x54 swim stop
//! time, +0x58 time step, +0x5C fx system, +0x60 water splash triggered.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::timer::{TIME_MS, TIME_STEP};
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_math::x87::Cmp;
use sa_core::rdata::MINUS_TWO;
use sa_core::rdata::PI_OVER_180;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::rdata::HUNDRED;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::ONE_OVER_128;
use sa_core::rdata::ONE_TWENTIETH;
use sa_core::rdata::THOUSAND;
use sa_core::rdata::SEVEN_HUNDREDTHS;
use sa_core::rdata::ONE_THOUSANDTH;
use sa_core::rdata::TWO_FIFTHS;
use sa_core::rdata::NINETEEN_TWENTIETHS;
use sa_core::rdata::MINUS_ONE_TENTH;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::ONE_THIRD;
use sa_core::rdata::QUARTER_PI;
use sa_core::rdata::ONE_HUNDRED_EIGHTY;
use sa_core::rdata::ZERO_POINT_99;
use sa_core::rdata::ONE_OVER_125;
use sa_core::rdata::HALF_AT_870878;
use sa_core::rdata::MINUS_THREE_HUNDREDTHS;
use sa_core::rdata::FOUR_FIFTIETHS;
use sa_core::rdata::ONE_FIFTIETH_AT_870884;
use sa_core::rdata::TWO_FIFTIETHS;
use sa_core::rdata::FOUR_FIFTIETHS_AT_87088C;
use sa_core::rdata::MINUS_FOUR_FIFTIETHS;
use sa_core::rdata::TWO_FIFTIETHS_AT_870894;
use sa_core::rdata::FOUR_FIFTIETHS_AT_870898;
use sa_core::rdata::TWO_FIFTIETHS_AT_87089C;
use sa_core::rdata::ONE_AT_8708A0;
use sa_core::rdata::HALF_AT_8708A4;
use sa_core::rdata::ZERO_POINT_95;
use sa_core::rdata::ZERO_POINT_92;
use sa_core::rdata::ZERO_POINT_95_AT_8708B0;
use sa_core::rdata::ONE_THOUSANDTH_AT_8708B4;
use sa_core::rdata::EIGHT_AT_8708B8;
use sa_core::rdata::QUARTER_AT_8708BC;
use sa_core::rdata::ZERO_POINT_55;
use sa_core::rdata::TWO_FIFTHS_AT_8708C4;
use sa_core::rdata::ONE_FIFTH_AT_8708C8;
use sa_core::rdata::ONE_HUNDREDTH_AT_8708CC;
use sa_core::rdata::NINE_TENTHS_AT_8708D0;
use sa_core::rdata::ONE_TENTH_AT_8708D4;
use sa_core::rdata::ONE_FIFTIETH_AT_8708D8;
use sa_core::rdata::THREE_TENTHS_AT_8708DC;
use sa_core::rdata::TWO_THOUSANDTHS;
use sa_core::rdata::ONE_TWENTIETH_AT_8708E4;
use sa_core::rdata::ZERO_POINT_65;
use sa_core::rdata::MINUS_ONE_POINT_3962635;
use sa_core::rdata::ONE_POINT_3962635;
use sa_core::rdata::MINUS_SIXTY_NINE;
use sa_core::rdata::ONE_POINT_2732395;
use sa_anim::manager::ANIM_ASSOC_GROUPS;
use sa_pop::globals::CAM_ORIENTATION;

sa_core::globals! {
    list GLOBALS;
    /// `SWIM_STOP_TIME`
    pub(crate) static SWIM_STOP_TIME @ 0x8D2FC0: f32 = 15.0;
    /// `SWIM_DIVE_UNDER_ANGLE`
    pub(crate) static SWIM_DIVE_UNDER_ANGLE @ 0x8D2FC4: f32 = -35.0;
}

pub const SWIM_DECAY_DEAD_ZONE_LOW: Global<f32> = sa_core::rdata::MINUS_ONE_HUNDREDTH;

const TURN_INPUT_SCALE: Global<f32> = rdata::TEN;
const SWIM_DECAY_DEAD_ZONE_HIGH: Global<f32> = rdata::ONE_HUNDREDTH;
/// `_CIasin`
const CI_ASIN: usize = 0x821E70;
/// `_CIpow`
const CI_POW: usize = 0x822130;
/// `TheCamera`
const THE_CAMERA: usize = 0xB6F028;
/// `g_fxMan`
const FX_MAN: usize = 0xA9AE80;
/// `g_fx` (`Fx_c`)
const G_FX: usize = 0xA9AE00;

use sa_world::bindings::anim_blend_animation;
use sa_world::bindings::anim_get_anim_block_name;
use sa_anim::bindings::assoc_start;
use crate::bindings::climb_test_for_climb;
use sa_core::bindings::clump_get_association;
use crate::bindings::pad_jump_just_down;
use sa_world::bindings::ped_set_move_state;
use sa_world::bindings::player_control_button_sprint;
use sa_world::bindings::entity_register_reference;
use sa_world::bindings::entity_update_rw_frame;
use sa_core::bindings::general_angle_between_points;
use sa_core::bindings::general_get_radian_angle_between_points as general_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::general_random_int_in_range as general_random_in_range;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_translate;
use sa_core::bindings::matrix_update_rw;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as hanim_get_matrix_array;
use sa_core::bindings::rw_matrix_create;
use sa_core::bindings::rw_matrix_update;
use sa_anim::bindings::anim_add_block_ref as anim_add_anim_block_ref;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::camera_get_look_direction;
use sa_world::bindings::damage_calc_compute_damage_response as calc_compute_damage_response;
use sa_world::bindings::damage_calc_dtor as calc_dtor;
use sa_world::bindings::event_damage_affects_ped as damage_affects_ped;
use sa_world::bindings::event_damage_dtor as damage_dtor;
use sa_world::bindings::fx_add_particle as fx_system_add_particle;
use sa_world::bindings::fx_kill as fx_system_kill;
use sa_world::bindings::fx_play_and_kill as fx_system_play_and_kill;
use sa_world::bindings::fx_set_local_particles as fx_system_set_local_particles;
use sa_world::bindings::fx_system_set_matrix;
use sa_world::bindings::fx_trigger_water_splash;
use sa_world::bindings::game_logic_allowed_direction;
use sa_world::bindings::game_logic_is_player_use_2player_controls as game_logic_use_2player_controls;
use sa_world::bindings::get_pad_from_player as player_get_pad;
use sa_world::bindings::get_water_level as water_get_water_level;
use sa_core::bindings::matrix_ctor_rw;
use sa_world::bindings::pad_get_ped_walk_left_right as pad_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down as pad_walk_up_down;
use sa_world::bindings::pad_weapon_just_down;
use sa_world::bindings::ped_audio_add_audio_event;
use sa_world::bindings::ped_restore_heading_rate;
use sa_world::bindings::physical_apply_move_force;
use sa_world::bindings::player_handle_breath as player_handle_player_breath;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_sub;
use sa_core::bindings::general_limit_angle;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump;
use sa_anim::bindings::get_animation_block as anim_get_animation_block;
use sa_core::bindings::matrix_mul_assign;
use sa_core::bindings::matrix_rotate_x;
use sa_core::bindings::matrix_rotate_y;
use sa_core::bindings::rp_hanim_id_get_index as hanim_id_get_index;
use sa_rwcore::bindings::rw_matrix_destroy;
use sa_stream::bindings::streaming_request_model;
use sa_world::bindings::damage_calc_ctor as calc_ctor;
use sa_world::bindings::event_damage_ctor as damage_ctor;
use sa_world::bindings::fx_create_system as fx_manager_create_fx_system;
use sa_world::bindings::fx_prt_mult_ctor;
use sa_world::bindings::get_button_sprint_results as player_get_button_sprint_results;
use sa_world::bindings::handle_sprint_energy as player_handle_sprint_energy;
use sa_world::bindings::ped_say;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
orig! {
    /// `RpAnimBlendClumpSetBlendDeltas(RpClump*, uint32 flags, float delta)` (0x4D67E0, cdecl)
    fn clump_set_blend_deltas(clump: u32, flags: u32, delta: u32) = cdecl 0x4D67E0 => unported;
    /// `CStats::UpdateStatsWhenSwimming(bool underWater, bool sprinting)` (0x55C990, cdecl)
    fn stats_update_stats_when_swimming(under: u32, sprint: u32) = cdecl 0x55C990 => unported;
    impl TaskSimpleSwim {
    }
}

use sa_core::field::ptr_of as local;

use sa_core::field::gf as k;

/// The f32 bits of an x87 value as `fstp dword` stores them.
fn bits(v: X87) -> u32 {
    f32_of(v).to_bits()
}

use sa_world::world::common::entity_pos as pos_of;
use crate::views::EventGroup;
use crate::views::TaskSimpleSwim;
use sa_anim::views::PedIk;
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;

/// MSVC's clamp of a register value: `fld hi; fcomp st(1)` taken (`hi < v`) gives `hi`, else `fld lo; fcomp
/// st(1)` with `lo > v` gives `lo`, else `v` (a NaN stays).
fn clamp_reg(v: X87, lo: f32, hi: f32) -> X87 {
    if x(hi).fcom(v) == Cmp::Less {
        x(hi)
    } else if !x(lo).fcom(v).test_any(0x41) {
        x(lo)
    } else {
        v
    }
}

/// The angle wrap after `fcom pi`: above pi (`test ah, 0x41; je`) subtracts 2 pi; else below -pi (`test ah, 5;
/// jp` not taken) adds 2 pi. `None` when unchanged (the original pops it then).
fn wrap_pi(v: X87) -> Option<X87> {
    if !v.fcom(x(rdata::PI.get())).test_any(0x41) {
        Some(v.fsub_m(rdata::TWO_PI.get()))
    } else if !v.fcom(x(rdata::MINUS_PI.get())).test_parity(0x05) {
        Some(v.fadd_m(rdata::TWO_PI.get()))
    } else {
        None
    }
}

/// `fst [m]` of `v` to the f32 at `ped + off`, then the [`wrap_pi`] correction stored over it.
fn store_wrapped(p: GPtr<u8>, off: isize, v: X87) {
    wr::<f32>(p, off, f32_of(v));
    if let Some(w) = wrap_pi(v) {
        wr::<f32>(p, off, f32_of(w));
    }
}

/// `-(rot - cur)` wrapped into [-pi, pi], times 10.0, clamped by `FUN_00420800(-1.0, .)` then
/// `FUN_00404330(1.0, .)` (both through the stack as f32).
fn turn_input(rot: f32, cur: f32) -> X87 {
    let d = x(rot).fsub_m(cur).fchs();
    let d = wrap_pi(d).unwrap_or(d).fmul_m(TURN_INPUT_SCALE.get());
    let r1 = X87::from_f64_exact(max_f(f32::from_bits(0xBF80_0000), f32::from_bits(bits(d))).to_f64());
    X87::from_f64_exact(min_f(0x3F80_0000, bits(r1)).to_f64())
}

/// `this +0x24 / +0x28 / +0x30 / +0x2C` decay of the tail of `ProcessControlInput`: a value inside
/// [-0.01, 0.01] (`> 0.01` and `< -0.01` both fail; a NaN too) is zeroed, else multiplied by `pw`.
fn outside_small(v: f32) -> bool {
    x(v).fcom(x(SWIM_DECAY_DEAD_ZONE_HIGH.get())) == Cmp::Greater || x(v).fcom(x(SWIM_DECAY_DEAD_ZONE_LOW.get())) == Cmp::Less
}

#[hook]
impl TaskSimpleSwim {
    /// `CTaskSimpleSwim::ProcessPed(CPed*)` (0x68B1C0, `ret 4`). With a climb entity (+0x38): blends the ped's anim 3
    /// of its group (+0x4D4) at 8.0, move states +0x534/+0x538 = 1, kills the fx system, AL = 1. Ends the swim (blends
    /// out the swim anim +0xC unless 0xBF: anim 0x80 gets flag byte +0x2E bit 3, others delta -4.0; anim 0x137 / 0x138
    /// pick move states 4 / 6 and anim 0 / 1, else anim 3; blend at 4.0; heading rate restored; fx killed; AL = 1) when
    /// the stop time +0x54 is above 15.0 or the ped's flag bit 0x100 of +0x46C is set. Otherwise clears flag 0x200 of
    /// +0x46C and: a player with a time step (+0x58) outside state 4 runs `ProcessControlAI` and counts the time step
    /// down by `ftol(step * 0.02 * 1000.0)` (unsigned, floored at 0); with the distance to +0x14 below 0.5 (stored in
    /// the player data's +0x14) it zeroes it, blends anim 3 at 4.0, restores the heading rate, destroys the fx and
    /// returns AL = 1 (no fx kill); above 1.0 it is clamped to 1.0. Without a time step it runs `ProcessControlInput`
    /// and zeroes +0x58. Then `HandlePlayerBreath(state == 4, rate)` with rate 1.0, or `0x13A`'s speed * blend + 1.0
    /// under water (the original writes the rate over its own argument slot and pushes the whole dword of the bool's
    /// stack byte); `Say(0x164)` when blended in, not under water and `GetFatAndMuscleModifier(8) * 0.5 > breath
    /// (+0x44)`; `SetMoveState(0)`. A non-player runs `ProcessControlAI` and, under water (state 4), adds a drowning
    /// `CEventDamage` (weapon 0x35, piece 3, `(+0x46C >> 8) & 0xFFFFFF01` as the in-vehicle flag; the response is
    /// computed when it affects the ped, else byte +0x42 = 1) to its event group (+0x47C +0x68). Finally the anims,
    /// resistance and effects are processed and AL = 0.
    #[hook(addr = 0x68B1C0, conv = thiscall, name = "CTaskSimpleSwim::ProcessPed", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "ax-al-return,heap-writes,uninit-locals",
           recs = "air-water", note = "the original overwrites its own CPed* argument slot with the breath rate")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.entity().is_some() {
            anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(0x4100_0000));
            ped.move_state().write(1);
            ped.swimming_move_state().write(1);
            self.kill_fx();
            return 1;
        }
        let ended = !x(self.swim_stop_time().read()).fcom(x(SWIM_STOP_TIME.get())).test_any(0x41);
        let fl = ped.ped_flags().read().bits();
        if ended || fl & 0x100 != 0 {
            let anim = self.anim_id().read() as u32;
            let a = if anim == 0xBF { GPtr::NULL } else { clump_get_association(ped.rw_object().read(), anim) };
            ped.swimming_move_state().write(1);
            ped.move_state().write(1);
            let mut id = 3;
            if !a.is_null() {
                if rd::<u16>(a, 0x2C) == 0x80 {
                    wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 8);
                } else {
                    wr::<u32>(a, 0x1C, 0xC080_0000);
                }
                let anim = self.anim_id().read() as u32;
                if anim == 0x137 {
                    ped.swimming_move_state().write(4);
                    ped.move_state().write(4);
                    id = 0;
                } else if anim == 0x138 {
                    ped.swimming_move_state().write(6);
                    ped.move_state().write(6);
                    id = 1;
                }
            }
            anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), id, f32::from_bits(0x4080_0000));
            ped_restore_heading_rate(ped.into());
            self.kill_fx();
            return 1;
        }
        ped.ped_flags().write(PedFlags::from_bits_retain(fl & 0xFFFF_FDFF));
        if ped_is_player(ped.into()) != 0 {
            if self.time_step().read() != 0 && self.swim_state().read() != 4 {
                self.process_control_ai(ped);
                let st = ftol32(x(TIME_STEP.get()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
                let t = self.time_step().read();
                self.time_step().write(t.saturating_sub(st as u32));
                let mut d = [0u32; 3];
                let r = vector_sub(local(&mut d), self.ptr().byte_add(0x14), pos_of(ped.into()));
                let (dx, dy) = (x(rd::<f32>(r, 0)), x(rd::<f32>(r, 4)));
                let len = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
                let pd = ped.player_data().read();
                wr::<f32>(pd, 0x14, f32_of(len));
                let pd = ped.player_data().read();
                if !x(rd::<f32>(pd, 0x14)).fcom(x(HALF_AT_870878.get())).test_parity(0x05) {
                    wr::<u32>(pd, 0x14, 0);
                    anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, f32::from_bits(0x4080_0000));
                    ped_restore_heading_rate(ped.into());
                    self.destroy_fx_system();
                    return 1;
                }
                if !x(rd::<f32>(pd, 0x14)).fcom(X87::from_f64_exact(g::<f64>(0x85A310).read())).test_any(0x41) {
                    wr::<u32>(pd, 0x14, 0x3F80_0000);
                }
            } else {
                self.process_control_input(ped);
                self.time_step().write(0);
            }
            let mut under = 0u32;
            let mut rate = 1.0f32;
            if self.swim_state().read() == 4 {
                under = 1;
                let a = clump_get_association(ped.rw_object().read(), 0x13A);
                if !a.is_null() {
                    rate = f32_of(x(rd::<f32>(a, 0x24)).fmul_m(rd::<f32>(a, 0x18)).fadd_m(rdata::ONE.get()));
                }
            }
            player_handle_player_breath(ped.into(), under, rate.to_bits());
            if self.finished_blending().read_raw() != 0 && self.swim_state().read() != 4 {
                let pd = ped.player_data().read();
                let m = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(8)).fmul_m(rdata::HALF.get());
                if !m.fcom(x(rd::<f32>(pd, 0x44))).test_any(0x41) {
                    ped_say(ped.into(), 0x164, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
                }
            }
            ped_set_move_state(ped.into(), 0);
        } else {
            self.process_control_ai(ped);
            if self.swim_state().read() == 4 {
                let mut calc = [0u32; 5];
                calc_ctor(local(&mut calc), GPtr::<u8>::addr(GPtr::NULL) as u32, f32::from_bits(TIME_STEP.get().to_bits()).to_bits(), 0x35, 3, 0);
                let in_veh = (ped.ped_flags().read().bits() >> 8) & 0xFFFF_FF01;
                let mut ev = [0u32; 0x11];
                damage_ctor(local(&mut ev), GPtr::NULL, TIME_MS.get(), 0x35, 3, 0, 0, in_veh);
                if damage_affects_ped(local(&mut ev), ped.into()) != 0 {
                    calc_compute_damage_response(local(&mut calc), ped.into(), local(&mut ev).byte_add(0x38), 1);
                } else {
                    wr::<u8>(local(&mut ev), 0x42, 1);
                }
                EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(local(&mut ev).into(), 0);
                damage_dtor(local(&mut ev));
                calc_dtor(local(&mut calc));
            }
        }
        self.process_swim_anims(ped);
        self.process_swimming_resistance(ped);
        self.process_effects(ped);
        0
    }

    /// Kills and clears the fx system at +0x5C when there is one.
    fn kill_fx(self) {
        let fx = self.fx_system().read();
        if !fx.is_null() {
            fx_system_kill(fx);
            self.fx_system().clear();
        }
    }

    /// `CTaskSimpleSwim::ProcessControlInput(CPlayerPed*)` (0x688A90, `ret 4`). Before the blend and the anim block
    /// (+8, +9) the player data's move speed +0x14 is zeroed. Otherwise reads the pad (walk up/down and left/right
    /// times 1/128; their length), switches to state 5 on jump or 3 (move speed 0) on fire below state 2, then by
    /// state: 3 zeroes a positive +0x34; 4 steers under water (with the 3rd-person mouse flag 0xB6EC2E from the active
    /// camera's front vector: aim heading +0x55C, roll input clamped to [-1, 1] from the heading error, pitch input
    /// from `asin(front.z)` (0 unless looking forward) minus +0x24; else from the stick), adding to +0x28 / +0x30 /
    /// +0x24 / +0x2C, then clamps +0x24 + step * 0.001 to [-1.396, 1.396], sets a non-positive breath rate +0x18 to
    /// 0.1 and calls `ControlButtonSprint(3)`; 0..2 steer on the surface (2-player controls: the stick's camera-
    /// relative heading with `IsPlayerAllowedToGoInThisDirection`), accelerate the move speed by at most step * 0.07
    /// (decelerate by step * 0.05 without input), turn +0x30 / +0x28 / +0x2C, sprint (state 2) pitches +0x24 by the
    /// water slope 1 unit ahead and behind, and the sprint button picks state 2, else 1 above move speed 0.5, else 0.
    /// The tail decays +0x28 (and +0x24 outside states 2 / 4) by `pow(0.95, step)`, +0x30 / +0x2C by `pow(0.95 |
    /// 0.92, step)` (values inside +-0.01 are zeroed) and calls `HandleSprintEnergy(0, 0.5)` in state 1, `(0, 1.0)`
    /// outside state 2. The original keeps its locals in its argument slot and the left/right slot (overwritten with
    /// the clamped turn input); the port keeps them in Rust locals.
    #[hook(addr = 0x688A90, conv = thiscall, name = "CTaskSimpleSwim::ProcessControlInput", expect = "83 EC 1C 53 55 56",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "air-water")]
    pub fn process_control_input(self, ped: Ped) {
        if self.finished_blending().read_raw() == 0 || self.anim_block_ref_added().read_raw() == 0 {
            wr::<u32>(ped.player_data().read(), 0x14, 0);
            return;
        }
        let ts = || TIME_STEP.get();
        let pad = player_get_pad(ped.into());
        let ud_raw = f32_of(xi(i32::from(pad_walk_up_down(pad))));
        let mut lr = f32_of(xi(i32::from(pad_walk_left_right(pad))).fmul_m(ONE_OVER_128.get()));
        let mut ud = f32_of(x(ud_raw).fmul_m(ONE_OVER_128.get()));
        let mut mag = f32_of(x(ud).fmul_m(ud).fadd(x(lr).fmul_m(lr)).fsqrt());
        let state = self.swim_state().read() as i16;
        if state < 2 {
            if pad_jump_just_down(pad) != 0 {
                self.swim_state().write(5);
            } else if pad_weapon_just_down(pad, ped.into()) as u8 != 0 {
                self.swim_state().write(3);
                wr::<u32>(ped.player_data().read(), 0x14, 0);
            }
        }
        let st = (self.swim_state().read() as i16) as i32;
        match st {
            3 => {
                if !x(self.state_changer().read()).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                    self.state_changer().write(f32::from_bits(0));
                }
            }
            4 => {
                let p = if USE_MOUSE_3RD_PERSON.get() != 0 {
                    let cam = cam_front();
                    let (fx, fy) = (cam[0], cam[1]);
                    let mut fz = cam[2];
                    let (sx, sy) = if camera_get_look_direction(g(THE_CAMERA)) != 3 {
                        fz = 0.0;
                        (x(fx).fmul_m(rdata::MINUS_ONE.get()), x(fy).fmul_m(rdata::MINUS_ONE.get()))
                    } else {
                        (x(fx), x(fy))
                    };
                    let aim = sx.fchs().fpatan(sy);
                    ped.aiming_rotation().write(f32_of(aim));
                    let d = aim.fsub_m(ped.current_rotation().read()).fchs();
                    let d = wrap_pi(d).unwrap_or(d).fmul_m(TURN_INPUT_SCALE.get());
                    let r1 = X87::from_f64_exact(max_f(f32::from_bits(0xBF80_0000), f32::from_bits(bits(d))).to_f64());
                    lr = f32_of(X87::from_f64_exact(min_f(0x3F80_0000, bits(r1)).to_f64()));
                    add_f(self.into(), 0x28, x(ts()).fmul_m(TWO_FIFTIETHS.get()).fmul_m(lr));
                    add_f(self.into(), 0x30, x(ts()).fmul_m(FOUR_FIFTIETHS_AT_87088C.get()).fmul_m(lr));
                    let a = X87::from_f64_exact(sa_core::orig::x87_unary(CI_ASIN, f64::from(fz)));
                    let v = a.fsub_m(self.rotation_x().read()).fmul_m(TURN_INPUT_SCALE.get());
                    let r1 = X87::from_f64_exact(max_f(f32::from_bits(0xBF80_0000), f32::from_bits(bits(v))).to_f64());
                    X87::from_f64_exact(min_f(0x3F80_0000, bits(r1)).to_f64())
                } else {
                    if x(mag).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                        self.swim_pitch_tail(ped);
                        return self.swim_control_tail(ped);
                    }
                    let inv = x(rdata::ONE.get()).fdiv_m(mag);
                    lr = f32_of(x(lr).fmul(inv));
                    let u = inv.fmul_m(ud);
                    let rot = x(ts()).fmul_m(MINUS_THREE_HUNDREDTHS.get()).fmul_m(lr).fadd_m(ped.aiming_rotation().read());
                    store_wrapped(ped.into(), 0x55C, rot);
                    add_f(self.into(), 0x28, x(ts()).fmul_m(TWO_FIFTIETHS.get()).fmul_m(lr));
                    add_f(self.into(), 0x30, x(ts()).fmul_m(FOUR_FIFTIETHS_AT_87088C.get()).fmul_m(lr));
                    u
                };
                if x(self.state_changer().read()).fcom(x(rdata::ZERO.get())) == Cmp::Equal || !p.fcom(x(rdata::ZERO.get())).test_any(0x41) {
                    add_f(self.into(), 0x24, x(ts()).fmul_m(ONE_FIFTIETH_AT_870884.get()).fmul(p));
                }
                let t = clamp_reg(x(self.turning_rotation_y().read()).fdiv_m(HALF_AT_8708A4.get()), rdata::MINUS_ONE.get(), rdata::ONE.get());
                let q = clamp_reg(p.fadd(t.fmul_m(MINUS_FOUR_FIFTIETHS.get()).fmul_m(lr)), rdata::MINUS_ONE.get(), rdata::ONE.get());
                add_f(self.into(), 0x2C, x(ts()).fmul_m(MINUS_FOUR_FIFTIETHS.get()).fmul(q));
                self.swim_pitch_tail(ped);
            }
            0..=2 => self.swim_surface_input(ped, &mut lr, &mut ud, &mut mag),
            _ => {}
        }
        self.swim_control_tail(ped)
    }
}

/// `TheCamera.Cams[ActiveCam].Front` (0xB6F32C + 0x238 * [0xB6F081]).
fn cam_front() -> [f32; 3] {
    let c = GPtr::<u8>::from_addr(usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238 + 0xB6F32C);
    [rd::<f32>(c, 0), rd::<f32>(c, 4), rd::<f32>(c, 8)]
}

/// `fadd [this + off]; fstp [this + off]` of `v`.
fn add_f(p: GPtr<u8>, off: isize, v: X87) {
    wr::<f32>(p, off, f32_of(v.fadd_m(rd::<f32>(p, off))));
}

impl TaskSimpleSwim {
    /// State 4's end (0x688EE0): +0x24 + step * 0.001 clamped to [-1.396, 1.396]; a breath rate (player data +0x18)
    /// at or below 0.0 becomes 0.1; `ControlButtonSprint(3)` (its ST0 result dropped).
    fn swim_pitch_tail(self, ped: Ped) {
        let r = x(TIME_STEP.get()).fmul_m(ONE_THOUSANDTH_AT_8708B4.get()).fadd_m(self.rotation_x().read());
        self.rotation_x().write(f32_of(r));
        self.rotation_x().write(f32_of(clamp_reg(r, MINUS_ONE_POINT_3962635.get(), ONE_POINT_3962635.get())));
        let pd = ped.player_data().read();
        if !x(rd::<f32>(pd, 0x18)).fcom(x(rdata::ZERO.get())).test_parity(0x41) {
            wr::<u32>(pd, 0x18, 0x3DCC_CCCD);
        }
        player_control_button_sprint(ped.into(), 3);
    }

    /// States 0..2 of `ProcessControlInput` (0x688F65..0x689497).
    fn swim_surface_input(self, ped: Ped, lr: &mut f32, ud: &mut f32, mag: &mut f32) {
        let ts = || TIME_STEP.get();
        let two = game_logic_use_2player_controls(ped.into()) != 0;
        let mut s;
        if two {
            s = x(*lr);
            if !x(*mag).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                let a0 = X87::from_f64_exact(general_radian_angle_between_points(f32::from_bits(0), f32::from_bits(0), f32::from_bits(bits(x(*lr).fchs())), f32::from_bits(ud.to_bits())).to_f64());
                let a1 = f32_of(a0.fsub_m(CAM_ORIENTATION.get()));
                let ang = X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(a1.to_bits())));
                let dir = [f32_of(ang.fsin().fchs()), f32_of(ang.fcos()), 0.0f32];
                let cur = ped.current_rotation().read();
                let mut a = ang;
                if !a.fcom(x(cur).fadd_m(rdata::PI.get())).test_any(0x41) {
                    a = a.fsub_m(rdata::TWO_PI.get());
                } else if !a.fcom(x(cur).fsub_m(rdata::PI.get())).test_parity(0x05) {
                    a = a.fadd_m(rdata::TWO_PI.get());
                }
                let mut d = a.fsub_m(ped.current_rotation().read());
                if !d.fcom(x(rdata::ONE.get())).test_any(0x41) {
                    d = x(rdata::ONE.get());
                } else if !d.fcom(x(rdata::MINUS_ONE.get())).test_parity(0x05) {
                    d = x(rdata::MINUS_ONE.get());
                }
                let rot = d.fmul(x(ts()).fmul_m(FOUR_FIFTIETHS.get())).fadd_m(ped.current_rotation().read());
                store_wrapped(ped.into(), 0x55C, rot);
                if game_logic_allowed_direction(ped.into(), f32::from_bits(dir[0].to_bits()), f32::from_bits(dir[1].to_bits()), f32::from_bits(dir[2].to_bits()), f32::from_bits(0)) != 0 {
                    let m = ped.matrix().get();
                    let a1 = x(dir[1])
                        .fmul_m(m.right().y().read())
                        .fadd(x(dir[0]).fmul_m(m.right().x().read()))
                        .fadd(x(m.right().z().read()).fmul_m(rdata::ZERO.get()))
                        .fmul_m(*mag);
                    let b = x(dir[1])
                        .fmul_m(m.forward().y().read())
                        .fadd(x(m.forward().z().read()).fmul_m(rdata::ZERO.get()))
                        .fadd(x(dir[0]).fmul_m(m.forward().x().read()))
                        .fmul_m(*mag)
                        .fchs();
                    *ud = f32_of(b);
                    s = a1;
                } else {
                    s = x(rdata::ZERO.get());
                    *mag = 0.0;
                    *ud = 0.0;
                }
            }
        } else {
            s = x(*lr);
        }
        let pd = || ped.player_data().read();
        if USE_MOUSE_3RD_PERSON.get() != 0 {
            let c = cam_front();
            let aim = x(c[0]).fchs().fpatan(x(c[1]));
            ped.aiming_rotation().write(f32_of(aim));
            if camera_get_look_direction(g(THE_CAMERA)) != 3 {
                let r = x(ped.aiming_rotation().read()).fadd_m(rdata::PI.get());
                ped.aiming_rotation().write(f32_of(r));
                if !r.fcom(x(rdata::PI.get())).test_any(0x41) {
                    ped.aiming_rotation().write(f32_of(r.fsub_m(rdata::TWO_PI.get())));
                }
            }
            let w = x(*ud).fchs();
            let lim = f32_of(x(ts()).fmul_m(SEVEN_HUNDREDTHS.get()));
            *mag = lim;
            let p = pd();
            let w = if !w.fsub_m(rd::<f32>(p, 0x14)).fcom(x(lim)).test_any(0x41) { x(lim).fadd_m(rd::<f32>(p, 0x14)) } else { w };
            wr::<f32>(p, 0x14, f32_of(w));
            s = turn_input(ped.aiming_rotation().read(), ped.current_rotation().read());
        } else if !x(*mag).fcom(x(rdata::ZERO.get())).test_any(0x41) {
            if !two {
                let rot = x(ts()).fmul_m(MINUS_THREE_HUNDREDTHS.get()).fmul(s).fadd_m(ped.aiming_rotation().read());
                store_wrapped(ped.into(), 0x55C, rot);
                if self.swim_state().read() == 0 {
                    *mag = f32_of(x(*ud).fchs());
                } else if !x(*ud).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                    *mag = f32_of(x(*mag).fsub_m(*ud));
                }
                if !x(*mag).fcom(x(rdata::ZERO.get())).test_parity(0x05) {
                    *mag = 0.0;
                }
            }
            let lim = x(ts()).fmul_m(SEVEN_HUNDREDTHS.get());
            let p = pd();
            if !x(*mag).fsub_m(rd::<f32>(p, 0x14)).fcom(lim).test_any(0x41) {
                wr::<f32>(p, 0x14, f32_of(lim.fadd_m(rd::<f32>(p, 0x14))));
            } else {
                wr::<f32>(p, 0x14, *mag);
            }
        } else {
            let p = pd();
            if !x(rd::<f32>(p, 0x14)).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                let v = x(ts()).fmul_m(ONE_TWENTIETH.get()).fsubr_m(rd::<f32>(p, 0x14));
                let v = if !x(rdata::ZERO.get()).fcom(v).test_any(0x41) { x(rdata::ZERO.get()) } else { v };
                wr::<f32>(p, 0x14, f32_of(v));
            }
        }
        let st = self.swim_state().read();
        add_f(self.into(), 0x30, x(ts()).fmul_m(FOUR_FIFTIETHS_AT_870898.get()).fmul(s));
        if st == 2 {
            add_f(self.into(), 0x28, x(ts()).fmul_m(TWO_FIFTIETHS_AT_870894.get()).fmul(s));
        } else if st == 1 {
            add_f(self.into(), 0x2C, s.fabs().fmul_m(ts()).fmul_m(TWO_FIFTIETHS_AT_87089C.get()));
        }
        if st == 2 {
            let m = ped.matrix().get();
            let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            let fwd = m.ptr().byte_add(0x10);
            let mut ahead = [0u32; 3];
            vector_add(local(&mut ahead), pos, fwd);
            let pos = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            let mut behind = [0u32; 3];
            vector_sub(local(&mut behind), pos, fwd);
            let mut w1 = [0u32; 1];
            let mut w2 = [0u32; 1];
            if water_get_water_level(f32::from_bits(ahead[0]), f32::from_bits(ahead[1]), f32::from_bits(ahead[2]), local(&mut w1), 1, GPtr::NULL) != 0
                && water_get_water_level(f32::from_bits(behind[0]), f32::from_bits(behind[1]), f32::from_bits(behind[2]), local(&mut w2), 1, GPtr::NULL) != 0
            {
                let dz = x(f32::from_bits(w1[0])).fsub_m(f32::from_bits(w2[0]));
                let a = dz.fpatan(X87::from_f64_exact(g::<f64>(0x86F990).read())).fmul_m(ONE_AT_8708A0.get());
                self.rotation_x().write(f32_of(a));
            }
        }
        let sp = X87::from_f64_exact(player_control_button_sprint(ped.into(), 2));
        if !sp.fcom(x(rdata::ONE.get())).test_any(0x01) {
            self.swim_state().write(2);
        } else if !x(rd::<f32>(pd(), 0x14)).fcom(x(rdata::HALF.get())).test_any(0x41) {
            self.swim_state().write(1);
        } else {
            self.swim_state().write(0);
        }
    }

    /// The common end of `ProcessControlInput` (0x6894A0): the decays and the sprint energy.
    fn swim_control_tail(self, ped: Ped) {
        let st = self.swim_state().read();
        let ts = f64::from(TIME_STEP.get());
        let f1 = if st == 4 || st == 2 { ZERO_POINT_95.get() } else { ZERO_POINT_95_AT_8708B0.get() };
        let pw = |f: f32| X87::from_f64_exact(sa_core::orig::x87_binary(CI_POW, f64::from(f), ts));
        if outside_small(self.turning_rotation_y().read()) {
            self.turning_rotation_y().write(f32_of(pw(f1).fmul_m(self.turning_rotation_y().read())));
        } else {
            self.turning_rotation_y().write(f32::from_bits(0));
        }
        if st != 4 && st != 2 {
            if outside_small(self.rotation_x().read()) {
                self.rotation_x().write(f32_of(pw(f1).fmul_m(self.rotation_x().read())));
            } else {
                self.rotation_x().write(f32::from_bits(0));
            }
        }
        let f2 = if st == 3 || st == 5 { ZERO_POINT_95_AT_8708B0.get() } else { ZERO_POINT_92.get() };
        if outside_small(self.aiming_rotation().read()) || outside_small(self.upper_torso_rotation_x().read()) {
            let p = pw(f2);
            self.aiming_rotation().write(f32_of(p.fmul_m(self.aiming_rotation().read())));
            self.upper_torso_rotation_x().write(f32_of(p.fmul_m(self.upper_torso_rotation_x().read())));
        } else {
            self.aiming_rotation().write(f32::from_bits(0));
            self.upper_torso_rotation_x().write(f32::from_bits(0));
        }
        if st == 1 {
            player_handle_sprint_energy(ped.into(), 0, f32::from_bits(0x3F00_0000));
        } else if st != 2 {
            player_handle_sprint_energy(ped.into(), 0, f32::from_bits(0x3F80_0000));
        }
    }
}

#[hook]
impl TaskSimpleSwim {
    /// `CTaskSimpleSwim::ProcessSwimAnims(CPed*)` (0x6899F0, `ret 4`; its tail lives in a fragment at 0x401DEF).
    /// Until blended in (+8): blends the idle anim 0xE (group 0) at 8.0 when missing, marks +8 once its blend amount
    /// reaches 1.0, sets the blend deltas of the anims with flag 0x10 to -8.0, kills the current weapon's fx system
    /// (+0x5B8 + 0x1C * weapon slot +0x718) and, for a player treading water, switches to state 4 when the water level
    /// (in the ped's argument slot in the original) minus 2.0 is above the ped. Blended in: re-blends 0xE at 8.0 when
    /// it fades out (blend below 1.0, delta <= 0). Requests (model 0x63E7 + block index, flags 8) or references the
    /// swim anim block (group 0x47; the player's block pointer [0xB4EA34] +0x58C, else by name) and marks +9. With both
    /// flags: per state 5 (climb out: 0x13C then 0x80 once a quarter through, flag 8; back to state 0 at the end or
    /// with the water above the ped + 0.5; else start 0x13C with move speed z = 8.0 / mass and `TestForClimb` into
    /// +0x38 (referenced)), 3 (dive 0x139, state 4 at its end), 4 (under water 0x13A / 0x13B, sprint start/speed),
    /// 1 (0x137 at the player's move speed or +0x10 in (0, 1]), 2 (0x138 at max(1.0, sprint results) or min(1.5, +0x10
    /// - 1.0)), 0 (blend out 0x137..0x13C, 0x80 at -1 / -4 / -2 and anim 0xE). A player with move speed above 0.5 or
    /// in state 4 updates the swimming stats (`UpdateStatsWhenSwimming(state == 4, state == 2)`).
    #[hook(addr = 0x6899F0, conv = thiscall, name = "CTaskSimpleSwim::ProcessSwimAnims", expect = "53 55 56 8B 74 24 10",
           route = "L2", hazards = "heap-writes", recs = "air-water",
           note = "the original passes the sete results with the upper EAX/ECX bytes of fnstsw/earlier values")]
    pub fn process_swim_anims(self, ped: Ped) {
        let clump = || ped.rw_object().bits().read();
        let mut a = clump_get_association(GPtr::from_addr(clump() as usize), 0xE);
        if self.finished_blending().read_raw() == 0 {
            if a.is_null() {
                a = anim_blend_animation(GPtr::from_addr(clump() as usize), 0, 0xE, f32::from_bits(0x4100_0000));
            }
            if !a.is_null() && !x(rd::<f32>(a, 0x18)).fcom(x(rdata::ONE.get())).test_any(0x01) {
                self.finished_blending().write_raw(1);
            }
            clump_set_blend_deltas(clump(), 0x10, 0xC100_0000);
            let slot = |p: GPtr<u8>| p.byte_add(i32::from(rd::<i8>(p, 0x718)) as isize * 0x1C + 0x5B8);
            let fx = rd::<GPtr<u8>>(slot(ped.into()), 0);
            if !fx.is_null() {
                fx_system_kill(fx);
                wr::<u32>(slot(ped.into()), 0, 0);
            }
            if ped_is_player(ped.into()) != 0 && self.swim_state().read() == 0 {
                let mut w = [0u32; 1];
                let p = pos_of(ped.into());
                if water_get_water_level(f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)), local(&mut w), 1, GPtr::NULL) != 0
                    && !x(f32::from_bits(w[0])).fsub_m(k(0x858CA0)).fcom(x(rd::<f32>(pos_of(ped.into()), 8))).test_any(0x41)
                {
                    self.swim_state().write(4);
                }
            }
        } else if !a.is_null()
            && !x(rd::<f32>(a, 0x18)).fcom(x(rdata::ONE.get())).test_parity(0x05)
            && !x(rd::<f32>(a, 0x1C)).fcom(x(rdata::ZERO.get())).test_parity(0x41)
        {
            anim_blend_animation(GPtr::from_addr(clump() as usize), 0, 0xE, f32::from_bits(0x4100_0000));
        }
        if self.anim_block_ref_added().read_raw() == 0 {
            let mut blk = rd::<GPtr<u8>>(ANIM_ASSOC_GROUPS.get(), 0x58C);
            if blk.is_null() {
                blk = anim_get_animation_block(GPtr::from_addr((GPtr::<u8>::addr(anim_get_anim_block_name(0x47)) as u32) as usize));
            }
            let idx = (blk.addr() as u32).wrapping_sub(0xB5D4A0) as i32 >> 5;
            if rd::<u8>(blk, 0x10) != 1 {
                streaming_request_model(idx.wrapping_add(0x63E7), 8);
            } else {
                anim_add_anim_block_ref(idx);
                self.anim_block_ref_added().write_raw(1);
            }
        }
        if self.finished_blending().read_raw() == 0 || self.anim_block_ref_added().read_raw() == 0 {
            return;
        }
        let total = |a: GPtr<u8>| rd::<f32>(rd::<GPtr<u8>>(a, 0x14), 0x10);
        match self.swim_state().read() as i16 {
            5 => {
                let anim = self.anim_id().read() as u32;
                if anim == 0x13C {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x13C);
                    if a.is_null() {
                        self.swim_state().write(0);
                    } else {
                        let t = x(rd::<f32>(a, 0x28)).fadd_m(rd::<f32>(a, 0x20));
                        if !x(total(a)).fmul_m(QUARTER_AT_8708BC.get()).fcom(t).test_parity(0x41) {
                            let n = anim_blend_animation(GPtr::from_addr(clump() as usize), 0, 0x80, f32::from_bits(0x4100_0000));
                            wr::<u8>(n, 0x2E, rd::<u8>(n, 0x2E) | 8);
                            self.anim_id().write(0x80);
                        }
                    }
                } else if anim == 0x80 {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x80);
                    if a.is_null() {
                        self.swim_state().write(0);
                    } else {
                        let mut w = [0u32; 1];
                        let p = pos_of(ped.into());
                        if water_get_water_level(f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)), local(&mut w), 1, GPtr::NULL) != 0
                            && !x(rd::<f32>(pos_of(ped.into()), 8)).fadd_m(rdata::HALF.get()).fcom(x(f32::from_bits(w[0]))).test_parity(0x05)
                        {
                            self.swim_state().write(0);
                        }
                    }
                } else {
                    anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x13C, f32::from_bits(0x4100_0000));
                    self.anim_id().write(0x13c);
                    ped.move_speed().z().write(f32_of(x(EIGHT_AT_8708B8.get()).fdiv_m(ped.mass().read())));
                    let e = climb_test_for_climb(ped.into(), self.ptr().byte_add(0x3C), self.ptr().byte_add(0x48), self.ptr().byte_add(0x4C), 1);
                    self.entity().write(e.into());
                    if !e.is_null() {
                        entity_register_reference(e.into(), self.ptr().byte_add(0x38));
                    }
                }
            }
            3 => {
                if self.anim_id().read() as u32 != 0x139 {
                    anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x139, f32::from_bits(0x4100_0000));
                    self.anim_id().write(0x139);
                } else {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x139);
                    if a.is_null() {
                        self.swim_state().write(0);
                    } else if !x(total(a)).fcom(x(rd::<f32>(a, 0x20))).test_parity(0x44) {
                        self.swim_state().write(4);
                    }
                }
            }
            4 => self.swim_anims_under_water(ped),
            1 => {
                if self.anim_id().read() as u32 != 0x137 {
                    anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x137, f32::from_bits(0x4000_0000));
                    self.anim_id().write(0x137);
                } else {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x137);
                    if a.is_null() {
                        self.swim_state().write(0);
                    } else if ped_is_player(ped.into()) != 0 {
                        wr::<f32>(a, 0x24, f32_of(x(rd::<f32>(ped.player_data().read(), 0x14))));
                    } else if !x(self.anim_speed().read()).fcom(x(rdata::ZERO.get())).test_any(0x41)
                        && !x(self.anim_speed().read()).fcom(x(rdata::ONE.get())).test_parity(0x41)
                    {
                        wr::<u32>(a, 0x24, self.anim_speed().read().to_bits());
                    }
                }
            }
            2 => {
                if self.anim_id().read() as u32 != 0x138 {
                    anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x138, f32::from_bits(0x4000_0000));
                    self.anim_id().write(0x138);
                } else {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x138);
                    if a.is_null() {
                        self.swim_state().write(0);
                    } else if !ped.player_data().read().is_null() {
                        let r = X87::from_f64_exact(player_get_button_sprint_results(ped.into(), 2));
                        wr::<f32>(a, 0x24, f32_of(X87::from_f64_exact(max_f(f32::from_bits(0x3F80_0000), f32::from_bits(bits(r))).to_f64())));
                    } else if !x(self.anim_speed().read()).fcom(x(rdata::ONE.get())).test_any(0x41) {
                        let v = x(self.anim_speed().read()).fsub_m(rdata::ONE.get());
                        wr::<f32>(a, 0x24, f32_of(X87::from_f64_exact(min_f(0x3FC0_0000, bits(v)).to_f64())));
                    }
                }
            }
            0 if self.anim_id().read() as u32 != 0xE => {
                for (id, d) in [
                    (0x137, 0xBF80_0000u32),
                    (0x138, 0xBF80_0000),
                    (0x139, 0xC080_0000),
                    (0x13A, 0xC000_0000),
                    (0x13B, 0xC000_0000),
                    (0x13C, 0xC080_0000),
                    (0x80, 0xC080_0000),
                ] {
                    let a = clump_get_association(GPtr::from_addr(clump() as usize), id);
                    if !a.is_null() {
                        wr::<u32>(a, 0x1C, d);
                    }
                }
                self.anim_id().write(0xe);
            }
            _ => {}
        }
        let pd = ped.player_data().read();
        if pd.is_null() {
            return;
        }
        let st = self.swim_state().read();
        if !x(rd::<f32>(pd, 0x14)).fcom(x(rdata::HALF.get())).test_any(0x41) || st == 4 {
            stats_update_stats_when_swimming(u32::from(st == 4), u32::from(st == 2));
        }
    }

    /// State 4 of `ProcessSwimAnims` (0x689D8E): under water.
    fn swim_anims_under_water(self, ped: Ped) {
        let clump = || ped.rw_object().bits().read();
        let total = |a: GPtr<u8>| rd::<f32>(rd::<GPtr<u8>>(a, 0x14), 0x10);
        let anim = self.anim_id().read() as u32;
        let sprint = (anim == 0x13A || anim == 0x13B)
            && x(self.state_changer().read()).fcom(x(rdata::ZERO.get())).test_parity(0x05);
        if !sprint {
            let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x13A);
            if a.is_null() {
                anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x13A, f32::from_bits(0x447A_0000));
                let cur = self.anim_id().read() as u32;
                self.state_changer().write(f32::from_bits(if cur == 0xE || cur == 0xBF { 0xC000_0000 } else { 0xBF80_0000 }));
                self.anim_id().write(0x13a);
                return;
            }
            if x(self.state_changer().read()).fcom(x(rdata::ZERO.get())).test_parity(0x05)
                || x(rd::<f32>(a, 0x18)).fcom(x(ZERO_POINT_99.get())).test_any(0x01)
            {
                return;
            }
            if x(self.state_changer().read()).fcom(x(MINUS_TWO.get())).test_parity(0x41) {
                self.rotation_x().write(f32_of(x(SWIM_DIVE_UNDER_ANGLE.get()).fmul_m(PI_OVER_180.get())));
            } else {
                self.rotation_x().write(f32::from_bits(0x3FB2_B8C3));
            }
            self.state_changer().write(f32::from_bits(0));
            return;
        }
        let faded = |a: GPtr<u8>| {
            a.is_null()
                || !x(rd::<f32>(a, 0x1C)).fcom(x(rdata::ZERO.get())).test_parity(0x05)
                || !x(rd::<f32>(a, 0x18)).fcom(x(rdata::ZERO.get())).test_parity(0x44)
        };
        if !ped.player_data().read().is_null()
            && !X87::from_f64_exact(player_get_button_sprint_results(ped.into(), 3)).fcom(x(rdata::ONE.get())).test_any(0x01)
        {
            let mut a = clump_get_association(GPtr::from_addr(clump() as usize), 0x13A);
            if faded(a) {
                a = anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x13A, f32::from_bits(0x4080_0000));
            }
            if !x(total(a)).fcom(x(rd::<f32>(a, 0x20))).test_parity(0x44) {
                assoc_start(a, f32::from_bits(0));
                let r = X87::from_f64_exact(player_get_button_sprint_results(ped.into(), 3));
                wr::<f32>(a, 0x24, f32_of(X87::from_f64_exact(max_f(f32::from_bits(0x3F33_3333), f32::from_bits(bits(r))).to_f64())));
            }
            self.anim_id().write(0x13a);
        } else {
            let a = clump_get_association(GPtr::from_addr(clump() as usize), 0x13B);
            if faded(a) {
                anim_blend_animation(GPtr::from_addr(clump() as usize), 0x47, 0x13B, f32::from_bits(0x4080_0000));
            }
            self.anim_id().write(0x13b);
        }
    }

    /// `CTaskSimpleSwim::ProcessSwimmingResistance(CPed*)` (0x68A1D0, `ret 4`). The wanted speed is the ped's anim
    /// move shift (+0x4D8 along the matrix right, +0x4DC along forward; under water forward is pitched by +0x24 with
    /// `fcos` / `fsin` and z gets + 0.01; diving (state 3) takes z from the dive anim 0x139's progress * -0.1). On the
    /// surface (states 0..2) the buoyancy is 0.55 * max(0, 1 - blend(0x137) - blend(0x138)) + 0.4 * blend(0x137) +
    /// 0.2 * blend(0x138). State 5 (climbing out) only applies an up force `step * mass * 0.3 * 0.008` while 0x80 /
    /// 0x13C plays (and returns). The move speed blends toward the wanted speed by `1 - pow(0.9, step)`. With the water
    /// level at the next position: under water rising to the surface (+0x24 > 0.785 near it ends state 4), the pitch
    /// rate +0x34 and pitch +0x24 are steered, and a positive buoyancy pulls the move speed z toward `level -
    /// (buoyancy + z)` per step, each limited to step * 0.1 and step * 0.02. Below z = -69.0 the ped is put back at
    /// -69.0 with a non-negative move speed z.
    #[hook(addr = 0x68A1D0, conv = thiscall, name = "CTaskSimpleSwim::ProcessSwimmingResistance", expect = "83 EC 2C 56 8B 74 24 34",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "air-water")]
    pub fn process_swimming_resistance(self, ped: Ped) {
        let ts = || TIME_STEP.get();
        let mut res = [0f32; 3];
        let mut buoy = -1.0f32;
        let st = self.swim_state().read() as i16;
        // res = f * right + g * forward (`f` = +0x4D8, `g` = +0x4DC or `cos(pitch) * g`), as the original orders it
        let shift = |res: &mut [f32; 3], fwd_scale: Option<X87>| {
            let m = ped.matrix().get();
            let f = ped.anim_moving_shift_local().x().read();
            let rx = f32_of(x(f).fmul_m(m.right().x().read()));
            let ry = x(f).fmul_m(m.right().y().read());
            let rz = x(f32_of(x(f).fmul_m(m.right().z().read())));
            let gg = ped.anim_moving_shift_local().y().read();
            match fwd_scale {
                None => {
                    let gx = x(gg).fmul_m(m.forward().x().read());
                    let gy = f32_of(x(gg).fmul_m(m.forward().y().read()));
                    let gz = f32_of(x(gg).fmul_m(m.forward().z().read()));
                    res[0] = f32_of(gx.fadd_m(rx));
                    res[1] = f32_of(x(gy).fadd(ry));
                    (rz, x(gz))
                }
                Some(c) => {
                    let cx = c.fmul_m(m.forward().x().read());
                    let cy = f32_of(c.fmul_m(m.forward().y().read()));
                    let cz = f32_of(c.fmul_m(m.forward().z().read()));
                    let cxg = cx.fmul_m(gg);
                    let cyg = x(cy).fmul_m(gg);
                    let czg = f32_of(x(cz).fmul_m(gg));
                    res[0] = f32_of(cxg.fadd_m(rx));
                    res[1] = f32_of(cyg.fadd(ry));
                    (rz, x(czg))
                }
            }
        };
        match st {
            0..=2 => {
                let a1 = clump_get_association(ped.rw_object().read(), 0x137);
                let a2 = clump_get_association(ped.rw_object().read(), 0x138);
                let (mut s0, mut s1) = if a1.is_null() {
                    (x(1.0), x(rdata::ZERO.get()))
                } else {
                    (x(rdata::ONE.get()).fsub_m(rd::<f32>(a1, 0x18)), x(TWO_FIFTHS_AT_8708C4.get()).fmul_m(rd::<f32>(a1, 0x18)))
                };
                if !a2.is_null() {
                    s1 = s1.fadd(x(ONE_FIFTH_AT_8708C8.get()).fmul_m(rd::<f32>(a2, 0x18)));
                    s0 = s0.fsub_m(rd::<f32>(a2, 0x18));
                }
                if !x(rdata::ZERO.get()).fcom(s0).test_any(0x41) {
                    s0 = x(rdata::ZERO.get());
                }
                buoy = f32_of(s0.fmul_m(ZERO_POINT_55.get()).fadd(s1));
                let (rz, gz) = shift(&mut res, None);
                res[2] = f32_of(gz.fadd(rz));
            }
            5 => {
                let mut a = clump_get_association(ped.rw_object().read(), 0x80);
                if a.is_null() {
                    a = clump_get_association(ped.rw_object().read(), 0x13C);
                    if a.is_null() {
                        return;
                    }
                }
                let total = rd::<f32>(rd::<GPtr<u8>>(a, 0x14), 0x10);
                if x(total).fcom(x(rd::<f32>(a, 0x20))).test_any(0x41) {
                    return;
                }
                if x(rd::<f32>(a, 0x18)).fcom(x(rdata::ONE.get())).test_any(0x01)
                    && x(rd::<f32>(a, 0x1C)).fcom(x(rdata::ZERO.get())).test_any(0x41)
                {
                    return;
                }
                let z = x(ts()).fmul_m(ped.mass().read()).fmul_m(THREE_TENTHS_AT_8708DC.get()).fmul_m(ONE_OVER_125.get());
                physical_apply_move_force(ped.into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(bits(z)));
                return;
            }
            3 => {
                let (rz, gz) = shift(&mut res, None);
                res[2] = f32_of(gz.fadd(rz));
                let a = clump_get_association(ped.rw_object().read(), 0x139);
                if !a.is_null() {
                    let p = x(rd::<f32>(a, 0x20)).fdiv_m(rd::<f32>(rd::<GPtr<u8>>(a, 0x14), 0x10));
                    res[2] = f32_of(p.fmul_m(MINUS_ONE_TENTH.get()));
                }
            }
            4 => {
                let c = x(self.rotation_x().read()).fcos();
                let (rz, czg) = shift(&mut res, Some(c));
                let sg = x(self.rotation_x().read()).fsin().fmul_m(ped.anim_moving_shift_local().y().read());
                res[2] = f32_of(sg.fadd(czg.fadd(rz)).fadd_m(ONE_HUNDREDTH_AT_8708CC.get()));
            }
            _ => {}
        }
        let p = X87::from_f64_exact(sa_core::orig::x87_binary(CI_POW, f64::from(NINE_TENTHS_AT_8708D0.get()), f64::from(ts())));
        let q = x(rdata::ONE.get()).fsub(p);
        let qx = f32_of(x(res[0]).fmul(q));
        let qy = f32_of(x(res[1]).fmul(q));
        let qz = q.fmul_m(res[2]);
        let pmx = p.fmul_m(ped.move_speed().x().read());
        let pmy = p.fmul_m(ped.move_speed().y().read());
        let pmz = f32_of(p.fmul_m(ped.move_speed().z().read()));
        ped.move_speed().x().write(f32_of(pmx.fadd_m(qx)));
        ped.move_speed().y().write(f32_of(pmy.fadd_m(qy)));
        ped.move_speed().z().write(f32_of(x(pmz).fadd(qz)));
        let nx = x(ts()).fmul_m(ped.move_speed().x().read());
        let ny = x(ts()).fmul_m(ped.move_speed().y().read());
        let p0 = pos_of(ped.into());
        let nx = f32_of(nx.fadd_m(rd::<f32>(p0, 0)));
        let ny = f32_of(ny.fadd_m(rd::<f32>(p0, 4)));
        let mut w = [0u32; 1];
        if water_get_water_level(f32::from_bits(nx.to_bits()), f32::from_bits(ny.to_bits()), f32::from_bits(rd::<u32>(pos_of(ped.into()), 8)), local(&mut w), 1, GPtr::NULL) != 0 {
            let level = f32::from_bits(w[0]);
            if self.swim_state().read() == 4 && x(self.state_changer().read()).fcom(x(rdata::ZERO.get())).test_parity(0x05) {
                buoy = self.swim_under_water_pitch(ped, level, buoy);
            }
            if !x(buoy).fcom(x(rdata::ZERO.get())).test_any(0x41) {
                let d = x(level).fsub(x(buoy).fadd_m(rd::<f32>(pos_of(ped.into()), 8)));
                let v = d.fdiv_m(ts());
                let lim = f32_of(x(ts()).fmul_m(ONE_TENTH_AT_8708D4.get()));
                let v = clamp_fcom(v, lim);
                let v = v.fsub_m(ped.move_speed().z().read());
                let lim2 = f32_of(x(ts()).fmul_m(ONE_FIFTIETH_AT_8708D8.get()));
                let v = clamp_fcom(v, lim2);
                ped.move_speed().z().write(f32_of(v.fadd_m(ped.move_speed().z().read())));
            }
        }
        let p = pos_of(ped.into());
        if !x(rd::<f32>(p, 8)).fcom(x(MINUS_SIXTY_NINE.get())).test_parity(0x05) {
            wr::<u32>(pos_of(ped.into()), 8, 0xC28A_0000);
            let mz = x(ped.move_speed().z().read());
            let mz = if !x(rdata::ZERO.get()).fcom(mz).test_any(0x41) { x(rdata::ZERO.get()) } else { mz };
            ped.move_speed().z().write(f32_of(mz));
        }
    }
}

/// `fcom lim` (above `lim` gives `lim`), then `-lim` (`fld; fchs; fcomp st(1)`: `-lim > v` gives `-lim`).
fn clamp_fcom(v: X87, lim: f32) -> X87 {
    let v = if !v.fcom(x(lim)).test_any(0x41) { x(lim) } else { v };
    let n = f32_of(x(lim).fchs());
    if !x(n).fcom(v).test_any(0x41) { x(n) } else { v }
}

impl TaskSimpleSwim {
    /// Under water with a non-negative pitch rate (`ProcessSwimmingResistance` 0x68A5D1..0x68A7C9): steers the pitch
    /// rate +0x34 and the pitch +0x24 by the water level; may end the dive (state 0) or return a new buoyancy.
    fn swim_under_water_pitch(self, ped: Ped, level: f32, buoy: f32) -> f32 {
        let ts = || TIME_STEP.get();
        let z = || rd::<f32>(pos_of(ped.into()), 8);
        let above = |v: X87| !v.fcom(x(level)).test_any(0x41);
        let step_pitch = |task: TaskSimpleSwim| {
            let r = x(ts()).fmul_m(rd::<f32>(task.into(), 0x34)).fadd_m(rd::<f32>(task.into(), 0x24));
            wr::<f32>(task.into(), 0x24, f32_of(r));
            r
        };
        if above(x(ZERO_POINT_65.get()).fadd_m(z())) && !x(self.rotation_x().read()).fcom(x(QUARTER_PI.get())).test_any(0x41) {
            self.swim_state().write(0);
            self.state_changer().write(f32::from_bits(0));
            return buoy;
        }
        if !x(self.rotation_x().read()).fcom(x(rdata::ZERO.get())).test_parity(0x05) {
            // pitched down
            let tip = x(self.rotation_x().read()).fsin().fsubr_m(z()).fadd_m(ZERO_POINT_65.get());
            if above(tip) {
                let r = x(ts()).fmul_m(TWO_THOUSANDTHS.get()).fadd_m(self.state_changer().read());
                self.state_changer().write(f32_of(r));
                if !r.fcom(x(ONE_TWENTIETH_AT_8708E4.get())).test_any(0x41) {
                    self.state_changer().write(f32::from_bits(ONE_TWENTIETH_AT_8708E4.ptr().cast::<u32>().read()));
                }
            } else if !x(self.state_changer().read()).fcom(x(ONE_THOUSANDTH.get())).test_any(0x41) {
                self.state_changer().write(f32_of(x(self.state_changer().read()).fmul_m(NINETEEN_TWENTIETHS.get())));
            } else {
                self.state_changer().write(f32::from_bits(0));
            }
            step_pitch(self);
            return buoy;
        }
        if above(x(ZERO_POINT_65.get()).fadd_m(z())) {
            let h = f32_of(x(ONE_TWENTIETH_AT_8708E4.get()).fmul_m(rdata::HALF.get()));
            if !x(self.state_changer().read()).fcom(x(h)).test_any(0x41) {
                self.state_changer().write(f32_of(x(self.state_changer().read()).fmul_m(NINETEEN_TWENTIETHS.get())));
            }
            if !x(self.state_changer().read()).fcom(x(h)).test_parity(0x05) {
                let b = x(ts()).fmul_m(TWO_THOUSANDTHS.get()).fadd_m(self.state_changer().read());
                self.state_changer().write(f32_of(X87::from_f64_exact(min_f(h.to_bits(), bits(b)).to_f64())));
            }
            let r = step_pitch(self);
            let d = x(ZERO_POINT_55.get()).fsub_m(ONE_FIFTH_AT_8708C8.get());
            return f32_of(d.fmul(r.fmul_m(ONE_POINT_2732395.get())).fmul_m(THREE_QUARTERS.get()).fadd_m(ONE_FIFTH_AT_8708C8.get()));
        }
        if !x(self.state_changer().read()).fcom(x(ONE_THOUSANDTH.get())).test_any(0x41) {
            self.state_changer().write(f32_of(x(self.state_changer().read()).fmul_m(NINETEEN_TWENTIETHS.get())));
        } else {
            self.state_changer().write(f32::from_bits(0));
        }
        buoy
    }
}

#[hook]
impl TaskSimpleSwim {
    /// `CTaskSimpleSwim::ProcessEffects(CPed*)` (0x68AA70, `ret 4`). The effect position is 0.4 ahead of the ped
    /// (its matrix forward, or `(-sin, cos, 0)` of the heading +0x10 without a matrix) at the water level (player data
    /// +0x90) or 0.5 above the ped. Treading water (state 0) keeps the ripples fx (created on demand) on a temporary
    /// RwMatrix at that position with local particles; other states kill it. Diving (state 3) splashes once (+0x60)
    /// with audio event 0x4B; under water (state 4) adds a breath bubble at bone 3 (static `FxPrtMult_c` 0xC19668)
    /// with chance `(100 - breath / mod * 100) / 3` % (5 % for others); swimming (1, 2) adds a wake particle rotated by
    /// the ped's heading + 180 with audio event 0x4C, and sprinting (2) plays a `water_swim` splash with audio event
    /// 0x4A at each of bones 0x18, 0x22, 0x35, 0x2B within 0.05 of the ped's z.
    #[hook(addr = 0x68AA70, conv = thiscall, name = "CTaskSimpleSwim::ProcessEffects", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "air-water")]
    pub fn process_effects(self, ped: Ped) {
        let m = ped.matrix().get();
        let (fx, fy, fz) = if !m.is_null() {
            (m.forward().x().read(), m.forward().y().read(), x(m.forward().z().read()))
        } else {
            let h = x(ped.placement().heading().read());
            let s = f32_of(h.fsin());
            (f32_of(x(s).fchs()), f32_of(h.fcos()), x(rdata::ZERO.get()))
        };
        let z = fz.fmul_m(TWO_FIFTHS.get());
        let sy = f32_of(x(fy).fmul_m(TWO_FIFTHS.get()));
        let sx = f32_of(x(fx).fmul_m(TWO_FIFTHS.get()));
        let p = pos_of(ped.into());
        let z = z.fadd_m(rd::<f32>(p, 8));
        let py = f32_of(x(sy).fadd_m(rd::<f32>(p, 4)));
        let px = f32_of(x(sx).fadd_m(rd::<f32>(p, 0)));
        let pd = ped.player_data().read();
        let pz = if !pd.is_null() { rd::<f32>(pd, 0x90) } else { f32_of(z.fadd_m(rdata::HALF.get())) };
        let mut pos = [px.to_bits(), py.to_bits(), pz.to_bits()];
        if self.swim_state().read() == 0 {
            let rm = rw_matrix_create();
            wr::<u32>(rm, 0x30, pos[0]);
            wr::<u32>(rm, 0x34, pos[1]);
            wr::<u32>(rm, 0x38, pos[2]);
            rw_matrix_update(rm);
            if self.fx_system().bits().read() == 0 {
                self.create_fx_system(ped.ptr(), rm.addr() as u32);
            }
            let f = self.fx_system().read();
            if !f.is_null() {
                fx_system_set_matrix(f, rm);
                fx_system_set_local_particles(self.fx_system().read(), 1);
            }
            rw_matrix_destroy(rm);
        } else {
            self.kill_fx();
        }
        let st = self.swim_state().read();
        if st != 3 {
            self.trigger_water_splash().write_raw(0);
        }
        let audio = ped.ptr().byte_add(0x138);
        match st {
            1 | 2 => {
                let fm = ped.matrix().get().ptr().byte_add(0x10);
                let a = general_angle_between_points(f32::from_bits(rd::<u32>(fm, 0)), f32::from_bits(rd::<u32>(fm, 4)), f32::from_bits(0), f32::from_bits(0));
                let a = f32_of(X87::from_f64_exact(a));
                let rot = f32_of(X87::from_f64_exact(general_limit_angle(f32::from_bits(a.to_bits()))).fadd_m(ONE_HUNDRED_EIGHTY.get()));
                let mut mult = [0u32; 8];
                fx_prt_mult_ctor(local(&mut mult), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3E4C_CCCD), f32::from_bits(0x3ECC_CCCD), f32::from_bits(0), f32::from_bits(0x3F00_0000));
                let mut vel = [0u32; 3];
                fx_system_add_particle(g::<GPtr<u8>>(0xA9AE34).read(), local(&mut pos), local(&mut vel), f32::from_bits(0).to_bits(), local(&mut mult),
                                       f32::from_bits(rot.to_bits()).to_bits(), f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
                ped_audio_add_audio_event(audio, 0x4C, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, 0, 0);
                if self.swim_state().read() == 2 {
                    swim_sprint_splashes(ped, audio);
                }
            }
            3 => {
                if self.trigger_water_splash().read_raw() == 0 {
                    let mut v = pos;
                    fx_trigger_water_splash(g(G_FX), local(&mut v));
                    self.trigger_water_splash().write_raw(1);
                    ped_audio_add_audio_event(audio, 0x4B, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, 0, 0);
                }
            }
            4 => {
                let mut chance = 5;
                if ped_is_player(ped.into()) != 0 {
                    let pd = ped.player_data().read();
                    let m = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(8));
                    let v = m.fdivr_m(rd::<f32>(pd, 0x44)).fmul_m(HUNDRED.get()).fsubr_m(HUNDRED.get()).fmul_m(ONE_THIRD.get());
                    chance = ftol32(v);
                }
                if general_random_in_range(0, 100) >= chance {
                    return;
                }
                let h = get_anim_hierarchy_from_skin_clump(ped.rw_object().read());
                let b = hanim_get_matrix_array(h).byte_add(0xF0);
                let mut bp = [rd::<u32>(b, 0), rd::<u32>(b, 4), rd::<u32>(b, 8)];
                if g::<u32>(0xC19684).read() & 1 == 0 {
                    g::<u32>(0xC19684).write(g::<u32>(0xC19684).read() | 1);
                    fx_prt_mult_ctor(g(0xC19668), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3E80_0000), f32::from_bits(0x3E99_999A), f32::from_bits(0), f32::from_bits(0x3F00_0000));
                }
                let mut vel = [0u32, 0, 0x4000_0000];
                fx_system_add_particle(g::<GPtr<u8>>(0xA9AE08).read(), local(&mut bp), local(&mut vel), f32::from_bits(0).to_bits(), g(0xC19668),
                                       f32::from_bits(0xBF80_0000).to_bits(), f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
            }
            _ => {}
        }
    }
}

/// The sprint splashes of `ProcessEffects` (0x68AE0D..0x68AFD6): bones 0x18, 0x22, 0x35, 0x2B (their matrix
/// positions, index * 0x40 + 0x30), each within 0.05 (strictly, `test ah, 5; jp`) of the ped's z.
fn swim_sprint_splashes(ped: Ped, audio: GPtr<u8>) {
    let h = get_anim_hierarchy_from_skin_clump(ped.rw_object().read());
    let mut bones = [GPtr::<u8>::NULL; 4];
    for (i, id) in [0x18u32, 0x22, 0x35, 0x2B].into_iter().enumerate() {
        let idx = hanim_id_get_index(h, id);
        bones[i] = hanim_get_matrix_array(h).byte_add((idx << 6) as isize + 0x30);
    }
    let pz = rd::<f32>(pos_of(ped.into()), 8);
    for b in bones {
        if !x(rd::<f32>(b, 8)).fsub_m(pz).fabs().fcom(x(ONE_TWENTIETH.get())).test_parity(0x05) {
            let f = fx_manager_create_fx_system(g(FX_MAN), GPtr::from_addr(0x870964), b, GPtr::NULL, 0);
            if !f.is_null() {
                fx_system_play_and_kill(f);
                ped_audio_add_audio_event(audio, 0x4A, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, 0, 0);
            }
        }
    }
}

#[hook]
impl TaskSimpleSwim {
    /// `CTaskSimpleSwim::ApplyRollAndPitch(CPed*)` (0x68A8E0, `ret 4`): rotates the torso (`CPedIK::RotateTorso` on
    /// the ped's IK +0x50C with the frame data +0x48C and the orientation (+0x30, +0x2C), no forced flag), then
    /// multiplies the ped's frame matrix (a stack `CMatrix` attached to the RwFrame's modelling matrix, or to null
    /// without an RwObject) by a stack rotation (`SetTranslate(0, 0, 0)`, `RotateY(+0x28)`, `RotateX(+0x24)`; only
    /// its attach fields are initialised before, the rest is written by `SetTranslate`), updates the RW matrix and
    /// the ped's RwFrame, and destroys both matrices.
    #[hook(addr = 0x68A8E0, conv = thiscall, name = "CTaskSimpleSwim::ApplyRollAndPitch", expect = "6A FF 68 53 6C 84 00",
           route = "L2", hazards = "heap-writes", recs = "air-water")]
    pub fn apply_roll_and_pitch(self, ped: Ped) {
        let mut orient = [self.aiming_rotation().read().to_bits(), self.upper_torso_rotation_x().read().to_bits()];
        PedIk::from(ped.ptr().byte_add(0x50C)).rotate_torso(GPtr::<u8>::from(ped.bones().at(1).read()), local(&mut orient).cast(), 0);
        let rw = ped.rw_object().read();
        let frame_m = if rw.is_null() { GPtr::NULL } else { rd::<GPtr<u8>>(rw, 4).byte_add(0x10) };
        let mut mat = [0u32; 0x12];
        matrix_ctor_rw(local(&mut mat), frame_m, 0);
        let mut rot = [0u32; 0x12];
        matrix_set_translate(local(&mut rot), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0));
        matrix_rotate_y(local(&mut rot), self.turning_rotation_y().read());
        matrix_rotate_x(local(&mut rot), self.rotation_x().read());
        matrix_mul_assign(local(&mut mat), local(&mut rot));
        matrix_update_rw(local(&mut mat));
        entity_update_rw_frame(ped.into());
        matrix_dtor(local(&mut rot));
        matrix_dtor(local(&mut mat));
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_SWIM_PROCESS_PED,
    HOOK_TASK_SIMPLE_SWIM_PROCESS_CONTROL_INPUT,
    HOOK_TASK_SIMPLE_SWIM_PROCESS_SWIM_ANIMS,
    HOOK_TASK_SIMPLE_SWIM_PROCESS_SWIMMING_RESISTANCE,
    HOOK_TASK_SIMPLE_SWIM_PROCESS_EFFECTS,
    HOOK_TASK_SIMPLE_SWIM_APPLY_ROLL_AND_PITCH,
];
