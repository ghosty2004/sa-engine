//! The four unnamed `CTaskSimpleFight` helpers `CTaskSimpleFight::ProcessPed` (0x629920, `fight.rs`) calls
//! (PORT-AI-5, helper B): the anim starter 0x623B10, the strike / hit test 0x6240B0 (also called by the
//! pistol whip of `CTaskSimpleUseGun::ProcessPed`), and the two attack choosers 0x624710 (player) and
//! 0x624A40 (AI). Ported from the 1.0 US bytes (the exe wins over the specs in
//! `docs/re/specs/AI/_unattributed-J4.md`; gta-reversed only declares them). Every call to another
//! catalogued function goes through `orig!` at the original address.
//!
//! `CTaskSimpleFight`: +8 finished, +0xA anim block referenced, +0xC anim group, +0x14 byte, +0x15 chain
//! count, +0x18 target, +0x1C `m_pAnim`, +0x20 `m_pIdleAnim`, +0x24 combo set, +0x25 current move, +0x26
//! next command, +0x27 last command. Combo data `CTaskSimpleFight::m_aComboData[set - 4]` at 0xC170D0
//! (stride 0x88): +0 anim group, +0x30 f32 radius[5], +0x44 f32 ground-loop time, +0x50 u8 hit level[5],
//! +0x84 u8 flags (low byte), +0x85 u8 flags (high byte) (the `CMeleeInfo` layout of PORT-AI-2).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::be_hit::melee_combos;
use crate::common::*;
use sa_core::view::View;
use sa_anim::manager::assoc_group;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::rdata::FOUR_FIFTHS;
use sa_core::rdata::PI;
use sa_core::rdata::TWO_PI;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::ONE;
use sa_core::rdata::TWENTY;
use sa_core::rdata::MINUS_PI;
use sa_core::rdata::MINUS_TEN;
use crate::views::TaskSimpleFight;
use sa_core::views::Entity;
use sa_anim::views::AnimFlags;
use sa_anim::views::AnimBlendAssociation;

sa_core::globals! {
    list GLOBALS;
    pub(crate) static MAX_CHAIN @ 0x8D2E48: i32 = 2;
    pub(crate) static FACE_RANGE @ 0x8D2E8C: f32 = 2.0;
}

/// The fight anim callback (`FUN_0061dae0`), passed as the original address.
const FIGHT_ANIM_CB: u32 = 0x61DAE0;
/// `CDefaultAnimCallback::DefaultAnimCB`.
const DEFAULT_ANIM_CB: u32 = 0x4D1390;
/// `CModelInfo::ms_modelInfoPtrs`.
const MODEL_INFO_PTRS: u32 = 0xA9B0C8;
/// `CWorld::m_aTempColPts` (CColPoint[], +0 position, +0x10 normal, +0x23 / +0x24 surface bytes).
const TEMP_COL_PTS: u32 = 0xB9ACD0;
/// The `CColModel` the fight collision is set up in (`FightSetUpCol` 0x61D5F0).
const FIGHT_COL_MODEL: u32 = 0xC17824;

use sa_math::fpu::fabs;

/// Address of `m_aComboData[set - 4] + off` (`movsx; sub 4; imul 0x88`, 32-bit wrapping).
fn combo(set: i8, off: u32) -> usize {
    melee_combos().at((i32::from(set) - 4) as usize).ptr().byte_add(off as isize).addr()
}

/// Anim group of a combo set (`m_aComboData[set - 4]` +0).
fn combo_group(set: i8) -> u32 {
    melee_combos().at((i32::from(set) - 4) as usize).anim_group().read()
}

/// The combo flags of the current set (+0x84), masked with the ped's style flags (+0x72E) for sets 5..7.
fn combo_flags(this: GPtr<u8>, ped: Ped) -> u8 {
    let set = rd::<i8>(this, 0x24);
    let mut f = g::<u8>(combo(set, 0x84)).read();
    if set > 4 && set <= 7 {
        f &= ped.allowed_attack_moves().read() as u8;
    }
    f
}

use sa_world::world::common::entity_pos as ent_pos;

use sa_core::field::ptr_of as buf;

use sa_world::bindings::anim_blend_animation;
use sa_world::bindings::anim_get_anim_block_name;
use sa_anim::bindings::anim_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use sa_core::bindings::clump_get_association as clump_get_association_id;
use crate::bindings::fight_61c9b0;
use sa_world::bindings::ped_set_move_state;
use sa_core::bindings::find_player_ped as world_find_player_ped;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_translate_only;
use sa_core::bindings::ped_is_alive;
use sa_stream::bindings::streaming_request_model;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::placeable_allocate_matrix;
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::entity_get_bound_centre;
use crate::bindings::event_sound_quiet_dtor;
use sa_world::bindings::find_objects_in_range as world_find_objects_in_range;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::intel_get_task_duck;
use sa_world::bindings::matrix_copy_ctor;
use sa_world::bindings::player_get_wanted_level;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use sa_anim::bindings::assoc_set_current_time as anim_set_current_time;
use sa_anim::bindings::get_animation_block as anim_get_animation_block;
use sa_stream::bindings::animate_ped_col_model_skinned_world as ped_mi_animate_col_model_skinned_world;
use sa_world::bindings::entity_get_col_model;
use sa_world::bindings::event_sound_quiet_ctor;
use sa_world::bindings::process_col_models as collision_process_col_models;
use crate::views::EventGroup;
use sa_world::views::Ped;
orig! {
    // ---- CTaskSimpleFight (unnamed) ----
    /// `FUN_0061d6f0(CPed*)` (0x61D6F0, `ret 4`; target on the ground test)
    fn fight_61d6f0(t: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x61D6F0 => unported;
    /// `FUN_0061d5f0(float radius)` (0x61D5F0, `ret 4`; sets up the fight col model)
    pub(crate) fn fight_set_up_col(t: GPtr<u8>, radius: u32) = thiscall 0x61D5F0 => unported;
    /// `FUN_0061cba0(CPed*, CPed* victim, CVector* pos, CVector* dir, int32)` (0x61CBA0, `ret 0x14`; hit a ped)
    fn fight_hit_ped(t: GPtr<u8>, ped: GPtr<u8>, victim: GPtr<u8>, pos: GPtr<u8>, dir: GPtr<u8>, a: i32) -> GPtr<u8> = thiscall 0x61CBA0 => unported;
    /// `FUN_0061d0b0(CPed*, CVehicle*, CVector* pos, CVector* normal, int16, uint8)` (0x61D0B0, `ret 0x18`; hit a car)
    pub(crate) fn fight_hit_car(t: GPtr<u8>, ped: GPtr<u8>, v: GPtr<u8>, pos: u32, normal: u32, a: u32, b: u32) = thiscall 0x61D0B0 => unported;
    /// `FUN_0061d400(CPed*, CObject*, CVector* pos, CVector* normal, int16, uint8)` (0x61D400, `ret 0x18`; hit an object)
    fn fight_hit_obj(t: GPtr<u8>, ped: GPtr<u8>, o: GPtr<u8>, pos: u32, normal: u32, a: u32, b: u32) = thiscall 0x61D400 => unported;
    /// `CGlass::BreakGlassPhysically(CVector pos (by value), float radius)` (0x71CF50)
    fn glass_break_glass_physically(x: u32, y: u32, z: u32, r: u32) = cdecl 0x71CF50 => unported;
}

/// Common tail of 0x623B10: the last command (+0x27) becomes the next one (+0x26), which is cleared.
fn start_anim_end(this: GPtr<u8>) {
    wr::<u8>(this, 0x27, rd::<u8>(this, 0x26));
    wr::<u8>(this, 0x26, 0);
}

/// `FUN_00623b10(CPed*, int32 move)` (0x623B10, `ret 8`; `CTaskSimpleFight::StartAnim` in the spec). A negative
/// `move` only clears +0x26. Otherwise the current anim gets the default delete callback and is dropped, then the
/// next command (+0x26, signed, unsigned compare against 0x12; byte table 0x624098 -> jump table 0x624084)
/// selects: 0 idle, 1 / 15..18 move, 2 block, 3..10 plain (non-player) attack, 11..14 combo attack; the tail copies
/// +0x26 to +0x27 and clears +0x26 (idle also clears +0x24 first; move sets +0x26 = 0x10 before the tail).
#[hook(addr = 0x623B10, conv = thiscall, name = "FUN_00623b10", expect = "8B 44 24 08 85 C0")]
pub fn fight_start_anim(this: GPtr<u8>, ped: Ped, mv: i32) {
    let task_simple_fight = TaskSimpleFight::from(this);
    if mv < 0 {
        task_simple_fight.next_command().write(0);
        return;
    }
    let a = GPtr::<u8>::from(task_simple_fight.anim().read());
    if !a.is_null() {
        anim_set_delete_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        task_simple_fight.anim().clear();
    }
    let cmd = task_simple_fight.next_command().read() as i8;
    if i32::from(cmd) as u32 > 0x12 {
        start_anim_end(this);
        return;
    }
    let clump = || ped.rw_object().bits().read();
    match cmd {
        0 => start_anim_idle(this, ped),
        2 => {
            // BLOCK (0x623EF7)
            let flags_hi = g::<u8>(combo(task_simple_fight.combo_set().read(), 0x85)).read();
            task_simple_fight.current_move().write(0);
            task_simple_fight.continue_strike().write(0);
            if flags_hi & 2 == 0 {
                task_simple_fight.combo_set().write(4);
            }
            let a = anim_blend_animation(GPtr::from_addr(clump() as usize), combo_group(task_simple_fight.combo_set().read()), 0xDE, f32::from_bits(0x4100_0000));
            task_simple_fight.anim().set_raw(a);
            anim_set_finish_callback(a, FIGHT_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
            start_anim_end(this);
        }
        3..=10 => {
            // PLAIN (0x623E21)
            let pl = ped_is_player(ped.ptr());
            if pl != 0 {
                start_anim_end(this);
                return;
            }
            task_simple_fight.continue_strike().write(pl as i8);
            let c = task_simple_fight.next_command().read();
            task_simple_fight.combo_set().write(1);
            let id = match c {
                7 => {
                    task_simple_fight.current_move().write(0);
                    0x2D
                }
                9 => {
                    task_simple_fight.current_move().write(2);
                    0x2E
                }
                _ => {
                    let m = match c {
                        8 => 1,
                        10 => 2,
                        _ => c.wrapping_sub(3),
                    };
                    task_simple_fight.current_move().write(m as i8);
                    (i32::from(task_simple_fight.current_move().read()) + 0x29) as u32
                }
            };
            let a = anim_blend_animation(GPtr::from_addr(clump() as usize), 0, id, f32::from_bits(0x4100_0000));
            task_simple_fight.anim().set_raw(a);
            if task_simple_fight.next_command().read() == 3 {
                anim_set_delete_callback(GPtr::<u8>::from(task_simple_fight.anim().read()), FIGHT_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
                let a = task_simple_fight.anim().get();
                a.flags().byte_insert(AnimFlags::IS_BLEND_AUTO_REMOVE);
            } else {
                let a = task_simple_fight.anim().get();
                a.flags().byte_remove(AnimFlags::IS_LOOPED);
                let a = task_simple_fight.anim().get();
                a.flags().byte_remove(AnimFlags::IS_SYNCRONISED);
                let a = task_simple_fight.anim().get();
                a.flags().byte_insert(AnimFlags::IS_FINISH_AUTO_REMOVE);
                anim_set_finish_callback(GPtr::<u8>::from(task_simple_fight.anim().read()), FIGHT_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
            }
            start_anim_end(this);
        }
        11..=14 => {
            // ATTACK (0x623B59)
            let group = combo_group(task_simple_fight.combo_set().read());
            let m = mv as u8;
            task_simple_fight.current_move().write(m as i8);
            task_simple_fight.continue_strike().write(1);
            let id = (i32::from(m as i8) + 0xD6) as u32;
            let a = anim_blend_animation(GPtr::from_addr(clump() as usize), group, id, f32::from_bits(0x4100_0000));
            task_simple_fight.anim().set_raw(a);
            anim_set_finish_callback(a, FIGHT_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
            if task_simple_fight.current_move().read() as u8 == 3 {
                let a = GPtr::<u8>::from(task_simple_fight.anim().read());
                // fcomp [0.0]; test ah, 0x44; jnp: skipped only when the time equals 0
                if x(AnimBlendAssociation::from(a).current_time().read()).fcom(x(ZERO.get())).test_parity(0x44) {
                    let t = g::<u32>(combo(task_simple_fight.combo_set().read(), 0x44)).read();
                    anim_set_current_time(a, f32::from_bits(t));
                }
            }
            if !ped.player_data().read().is_null() {
                let v = stats_get_fat_and_muscle_modifier(3);
                task_simple_fight.anim().get().speed().write(X87::from_f64_exact(v).to_f32());
                if task_simple_fight.current_move().read() < 4 {
                    ped_set_move_state(ped.ptr(), 1);
                }
            }
            start_anim_end(this);
        }
        _ => start_anim_move(this, ped, cmd as u8),
    }
}

/// IDLE case of 0x623B10 (0x623C1C).
fn start_anim_idle(this: GPtr<u8>, ped: Ped) {
    wr::<u8>(this, 0x24, 0);
    wr::<u8>(this, 0x25, 0);
    wr::<u8>(this, 0x14, 0);
    if ped.move_state().read() >= 4 && ped_is_player(ped.ptr()) != 0 {
        let c26 = rd::<u8>(this, 0x26);
        wr::<u8>(this, 8, 1);
        wr::<u8>(this, 0x27, c26);
        wr::<u8>(this, 0x26, 0);
        return;
    }
    let slot = i32::from(ped.active_weapon_slot().read()).wrapping_mul(0x1C);
    let ty = rd::<u32>(ped.ptr(), (slot + 0x5A0) as isize);
    let mut k = rd::<i8>(weapon_info_get(ty as i32, 1), 0x6E);
    if k == 4 {
        k = ped.fighting_style().read() as i8;
    }
    let set: i8;
    if g::<u8>(combo(k, 0x85)).read() & 4 == 0 {
        set = 4;
    } else {
        let grp = combo_group(k);
        let load = if grp == 0x21 {
            false
        } else {
            let cur = rd::<u32>(this, 0xC);
            if grp != cur {
                if rd::<u8>(this, 0xA) != 0 {
                    let blk = assoc_group(cur as i32).anim_block().get();
                    anim_remove_block_ref(blk.index() as u32);
                    wr::<u8>(this, 0xA, 0);
                }
                wr::<u32>(this, 0xC, combo_group(k));
                true
            } else {
                rd::<u8>(this, 0xA) == 0
            }
        };
        if load {
            // LOAD (0x623CEC)
            let grp = rd::<u32>(this, 0xC);
            let b = assoc_group(grp as i32).anim_block().read();
            let b = b.unwrap_or_else(|| anim_get_animation_block(anim_get_anim_block_name(grp)).into());
            let loaded = b.is_loaded().read_raw();
            let idx = b.index();
            if loaded != 0 {
                anim_add_block_ref(idx);
                wr::<u8>(this, 0xA, 1);
                set = k;
            } else {
                streaming_request_model(idx.wrapping_add(0x63E7), 8);
                let c26 = rd::<i8>(this, 0x26);
                if (11..=14).contains(&c26) {
                    wr::<u8>(this, 0x26, 11);
                }
                set = 4;
            }
        } else {
            set = k;
        }
    }
    // 0x623D2E
    let idle = rd::<GPtr<u8>>(this, 0x20);
    wr::<i8>(this, 0x24, set);
    if idle.is_null() {
        let clump = ped.rw_object().bits().read();
        let a = anim_blend_animation(GPtr::from_addr(clump as usize), combo_group(set), 0xDF, f32::from_bits(0x4100_0000));
        wr::<GPtr<u8>>(this, 0x20, a);
        anim_set_delete_callback(a, FIGHT_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
    } else if !x(rd::<f32>(idle, 0x18)).fcom(x(ONE.get())).test_parity(5)
        && !x(rd::<f32>(idle, 0x1C)).fcom(x(ZERO.get())).test_parity(0x41)
    {
        // blend amount < 1.0 and blend delta <= 0.0 (each `jp` leaves on NaN)
        let clump = ped.rw_object().bits().read();
        let a = anim_blend_animation(GPtr::from_addr(clump as usize), combo_group(set), 0xDF, f32::from_bits(0x4100_0000));
        wr::<GPtr<u8>>(this, 0x20, a);
    }
    if ped_is_player(ped.ptr()) != 0 {
        let pd = ped.player_data().read().byte_add(0xC);
        wr::<u32>(pd, 0, 0);
        wr::<u32>(pd, 4, 0);
        fight_61c9b0(this, ped.ptr());
    }
    let c26 = rd::<u8>(this, 0x26);
    wr::<u8>(this, 0x24, 0);
    wr::<u8>(this, 0x27, c26);
    wr::<u8>(this, 0x26, 0);
}

/// MOVE case of 0x623B10 (0x623F68): commands 1 and 15..18 (`cmd`).
fn start_anim_move(this: GPtr<u8>, ped: Ped, cmd: u8) {
    let pd = ped.player_data().read();
    if !pd.is_null() {
        wr::<u32>(pd, 0xC, 0);
        wr::<u32>(pd, 0x10, 0);
        fight_61c9b0(this, ped.ptr());
        if cmd == 0x11 {
            wr::<u32>(ped.player_data().read(), 0x14, 0x4000_0000);
        } else if cmd == 0x10 {
            wr::<u32>(ped.player_data().read(), 0x14, 0x3F80_0000);
        }
    } else {
        let st = match cmd {
            0x11 => 6,
            0x10 => 4,
            _ => 1,
        };
        ped_set_move_state(ped.ptr(), st);
        ped.swimming_move_state().write((ped.move_state().read() as u32) as i32);
    }
    let group = || ped.anim_group().read();
    let clump = || ped.rw_object().bits().read();
    match cmd {
        0x11 => {
            let g_ = group();
            anim_blend_animation(GPtr::from_addr(clump() as usize), g_, 1, f32::from_bits(0x4100_0000));
        }
        0x10 => {
            let g_ = group();
            anim_blend_animation(GPtr::from_addr(clump() as usize), g_, 0, f32::from_bits(0x4100_0000));
        }
        0x0F => {
            anim_blend_animation(GPtr::from_addr(clump() as usize), group(), 3, f32::from_bits(0x4080_0000));
        }
        _ => {
            if cmd == 0x12
                && ped.ped_flags().read().bits() & 0x0400_0000 != 0
                && !intel_get_task_duck(ped.intelligence().read(), 1).is_null()
            {
                anim_blend_animation(GPtr::from_addr(clump() as usize), 0, 0x37, f32::from_bits(0x4080_0000));
            } else {
                anim_blend_animation(GPtr::from_addr(clump() as usize), group(), 3, f32::from_bits(0x4000_0000));
            }
        }
    }
    let idle = rd::<GPtr<u8>>(this, 0x20);
    if !idle.is_null() {
        wr::<u8>(idle, 0x2E, rd::<u8>(idle, 0x2E) & 0xFE);
    } else {
        wr::<u8>(this, 8, 1);
    }
    wr::<u8>(this, 0x26, 0x10);
    start_anim_end(this);
}

/// `FUN_006240b0(CPed*, CVector* pos)` (0x6240B0, `ret 8`; `CTaskSimpleFight::FightStrike` in the spec). Returns
/// AL = 0. Hit test of the current move (radius `fR = m_aComboData[+0x24 - 4].radius[(i8)+0x25]`): glass, then the
/// 16 scanned peds, the 16 scanned vehicles and (player only) up to 16 objects in 5 units of `pos`; peds are
/// tested sphere by sphere (pushing `pos` forward by 1.5 * fR along the ped's forward axis up to twice for hit
/// levels >= 4), vehicles and objects with `CCollision::ProcessColModels` against the fight col model. A miss by
/// the player raises a quiet sound event; the result position is stored at ped +0x720.
///
/// Stack objects are Rust locals: the `CMatrix` copy (0x48), the second `CMatrix` whose attach fields the
/// original zeroes and only destroys (0x48, all zero), the object list, the bound-centre outputs, the hit
/// direction vector (zeroed and reused as the sound event position, as the original reuses the slot), and the
/// `CEventSoundQuiet` (the original's slot is 0x2C bytes; the buffer is 0x40). The two `int16` arguments of the
/// car / object hit handlers are pushed with stale upper halves (the callee-clobbered ECX / EDX after
/// `ProcessColModels`); the port passes them zero-extended.
#[hook(addr = 0x6240B0, conv = thiscall, name = "FUN_006240b0", expect = "6A FF 68 11 FD 83 00")]
pub fn fight_strike(this: GPtr<u8>, ped: Ped, pos: GPtr<u8>) -> u8 {
    let task_simple_fight = TaskSimpleFight::from(this);
    let slot_off = || (i32::from(ped.active_weapon_slot().read()).wrapping_mul(0x1C) + 0x5A0) as isize;
    weapon_info_get(rd::<u32>(ped.ptr(), slot_off()) as i32, 1);
    let set = task_simple_fight.combo_set().read();
    let cd = combo(set, 0);
    let radius_addr = || cd.wrapping_add((i32::from(task_simple_fight.current_move().read()) * 4 + 0x30) as usize);
    let mut missed = true;
    // the second CMatrix: +0x40 / +0x44 zeroed by the original, never otherwise written
    let mut m2 = [0u32; 0x12];
    if world_find_player_ped(-1) == ped.ptr() && rd::<u32>(ped.ptr(), slot_off()) != 0 {
        let fr = g::<u32>(radius_addr()).read();
        glass_break_glass_physically(rd::<u32>(pos, 0), rd::<u32>(pos, 4), rd::<u32>(pos, 8), fr);
    }
    let intel = ped.intelligence().read();
    let mut n_obj = [0u32; 1];
    let mut hit_ped = GPtr::<u8>::NULL;
    let mut objs = [0u32; 16];
    if ped_is_player(ped.ptr()) != 0 {
        world_find_objects_in_range(
            pos,
            f32::from_bits(0x40A0_0000),
            1,
            buf(&mut n_obj),
            0x10,
            buf(&mut objs),
            0,
            0,
            0,
            1,
            0,
        );
    }
    fight_set_up_col(this, g::<u32>(radius_addr()).read());
    let mut m = [0u32; 0x12];
    matrix_copy_ctor(buf(&mut m), ped.matrix().get().ptr());
    matrix_set_translate_only(
        buf(&mut m),
        f32::from_bits(rd::<u32>(pos, 0)),
        f32::from_bits(rd::<u32>(pos, 4)),
        f32::from_bits(rd::<u32>(pos, 8)),
    );
    let mut d = [0u32; 3];
    let count = |n: &[u32; 1]| i32::from(n[0] as u16 as i16) + 0x20;
    let mut i: i32 = 0;
    while i < count(&n_obj) {
        let (p, v, o) = if i < 16 {
            (
                rd::<GPtr<u8>>(intel, (0x130 + i * 4) as isize),
                GPtr::NULL,
                GPtr::NULL,
            )
        } else if i < 32 {
            (
                GPtr::NULL,
                rd::<GPtr<u8>>(intel, (0xA0 + i * 4) as isize),
                GPtr::NULL,
            )
        } else {
            // objs[i - 32]; FindObjectsInRange writes at most 16 entries
            let e = objs.get((i - 32) as usize).copied().unwrap_or(0);
            (GPtr::NULL, GPtr::NULL, GPtr::from_addr(e as usize))
        };
        let e = if !p.is_null() {
            p
        } else if !v.is_null() {
            v
        } else {
            o
        };
        i += 1;
        if e.is_null() {
            continue;
        }
        strike_entity(
            this,
            ped,
            pos,
            cd,
            e,
            p,
            v,
            o,
            &mut m,
            &mut d,
            &mut missed,
            &mut hit_ped,
        );
    }
    if missed && ped_is_player(ped.ptr()) != 0 {
        d = [0; 3];
        let mut ev = [0u32; 16];
        event_sound_quiet_ctor(buf(&mut ev), ped.ptr(), f32::from_bits(0x4220_0000), -1i32 as u32, buf(&mut d));
        let grp = get_event_global_group();
        EventGroup::from(grp).add(buf(&mut ev).into(), 0);
        event_sound_quiet_dtor(buf(&mut ev));
    }
    if task_simple_fight.combo_set().read() as u8 == 7
        && task_simple_fight.current_move().read() as u8 == 1
        && !GPtr::<u8>::from(task_simple_fight.anim().read()).is_null()
        && (hit_ped.is_null() || clump_get_association_id(GPtr::from_addr(rd::<u32>(hit_ped, 0x18) as usize), 0xDC).is_null())
    {
        task_simple_fight.anim().get().blend_delta().write(-4.0);
        let a = task_simple_fight.anim().get();
        a.flags().byte_remove(AnimFlags::IS_PLAYING);
        let a = task_simple_fight.anim().get();
        a.flags().byte_insert(AnimFlags::IS_BLEND_AUTO_REMOVE);
    }
    ped.field_720().write((rd::<u32>(pos, 0)) as i32);
    ped.field_724().write((rd::<u32>(pos, 4)) as i32);
    ped.field_728().write((rd::<u32>(pos, 8)) as i32);
    matrix_dtor(buf(&mut m));
    matrix_dtor(buf(&mut m2));
    0
}

/// One entity of the 0x6240B0 loop (0x62427D-0x6245B4). `p` / `v` / `o` are the ped / vehicle / object slot
/// values of this iteration (only one is non-null, `e`).
#[allow(clippy::too_many_arguments)]
fn strike_entity(
    this: GPtr<u8>,
    ped: Ped,
    pos: GPtr<u8>,
    cd: usize,
    e: GPtr<u8>,
    p: GPtr<u8>,
    v: GPtr<u8>,
    o: GPtr<u8>,
    m: &mut [u32; 0x12],
    d: &mut [u32; 3],
    missed: &mut bool,
    hit_ped: &mut GPtr<u8>,
) {
    let mv = || i32::from(rd::<i8>(this, 0x25));
    let radius = |k: i32| g::<f32>(cd.wrapping_add((k * 4 + 0x30) as usize)).read();
    let hit_level = |k: i32| g::<u8>(cd.wrapping_add((k + 0x50) as usize)).read();
    let model_info = |e: GPtr<u8>| {
        let idx = i32::from(rd::<i16>(e, 0x22));
        g::<GPtr<u8>>(MODEL_INFO_PTRS.wrapping_add((idx * 4) as u32) as usize).read()
    };
    let col = rd::<GPtr<u8>>(model_info(e), 0x14);
    let k = mv();
    let mut r = f32_of(x(rd::<f32>(col, 0x24)).fadd_m(radius(k)));
    let eligible = if !p.is_null() {
        if hit_level(k) >= 4 {
            r = f32_of(x(radius(k)).fmul_m(HALF.get()).fadd_m(r));
        }
        rd::<u8>(p, 0x1C) & 1 != 0
            || ped_is_alive(p) as u8 == 0
            || (rd::<u32>(p, 0x46C) & 0x100 != 0 && {
                let veh = rd::<GPtr<u8>>(p, 0x58C);
                !veh.is_null() && rd::<i32>(veh, 0x590) == 9
            })
    } else {
        false
    };
    let eligible = eligible
        || (!v.is_null() && rd::<i32>(v, 0x590) == 0)
        || (!o.is_null() && rd::<u8>(o, 0x1C) & 1 != 0);
    if !eligible {
        return;
    }
    let mut centre = [0u32; 3];
    let sum = if !p.is_null() {
        let cp = entity_get_bound_centre(e, buf(&mut centre));
        let dy = x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pos, 4));
        let dx = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pos, 0));
        dx.fmul(dx).fadd(dy.fmul(dy))
    } else {
        let cp = entity_get_bound_centre(e, buf(&mut centre));
        let dz = x(rd::<f32>(cp, 8)).fsub_m(rd::<f32>(pos, 8));
        let dy = x(rd::<f32>(cp, 4)).fsub_m(rd::<f32>(pos, 4));
        let dx = x(rd::<f32>(cp, 0)).fsub_m(rd::<f32>(pos, 0));
        dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz))
    };
    // fld r; fmul r; fxch; fcompp; test ah, 5; jp: next unless sum < r*r
    if sum.fcom(x(r).fmul_m(r)).test_parity(5) {
        return;
    }
    if !p.is_null() {
        let mi = model_info(p);
        let clump = rd::<u32>(p, 0x18);
        let mut tries = 0i32;
        let cdata = rd::<GPtr<u8>>(ped_mi_animate_col_model_skinned_world(mi, GPtr::from_addr(clump as usize)), 0x2C);
        loop {
            let n = i32::from(rd::<i16>(cdata, 0));
            if n > 0 {
                let fr_k = mv();
                let mut s = rd::<GPtr<u8>>(cdata, 8);
                for _ in 0..n {
                    let dz = x(rd::<f32>(s, 8)).fsub_m(rd::<f32>(pos, 8));
                    let dy = x(rd::<f32>(s, 4)).fsub_m(rd::<f32>(pos, 4));
                    let dx = x(rd::<f32>(s, 0)).fsub_m(rd::<f32>(pos, 0));
                    let dx32 = f32_of(dx);
                    d[0] = dx32.to_bits();
                    d[1] = f32_of(dy).to_bits();
                    d[2] = f32_of(dz).to_bits();
                    let sum = x(dx32).fmul_m(dx32).fadd(dy.fmul(dy)).fadd(dz.fmul(dz));
                    let t = x(rd::<f32>(s, 0xC)).fadd_m(radius(fr_k));
                    // fcomp; test ah, 5; jnp HIT: sum < t*t
                    if !sum.fcom(t.fmul(t)).test_parity(5) {
                        let h = fight_hit_ped(this, ped.ptr(), p, pos, buf(d), 3);
                        if !h.is_null() {
                            *hit_ped = h;
                        }
                        *missed = false;
                        return;
                    }
                    s = s.byte_add(0x14);
                }
            }
            let k = mv();
            if hit_level(k) < 4 {
                return;
            }
            let mat = ped.matrix().get();
            let f15 = ONE_AND_A_HALF.get();
            let z15 = x(mat.forward().z().read()).fmul_m(f15);
            let y15 = x(mat.forward().y().read()).fmul_m(f15);
            let x15 = x(mat.forward().x().read()).fmul_m(f15);
            tries += 1;
            let x15 = f32_of(x15);
            let fr = radius(k);
            let zv = f32_of(z15.fmul_m(fr));
            let yv = y15.fmul_m(fr);
            let xv = x(x15).fmul_m(fr);
            wr::<f32>(pos, 0, f32_of(xv.fadd_m(rd::<f32>(pos, 0))));
            wr::<f32>(pos, 4, f32_of(yv.fadd_m(rd::<f32>(pos, 4))));
            wr::<f32>(pos, 8, f32_of(x(zv).fadd_m(rd::<f32>(pos, 8))));
            if tries >= 2 {
                return;
            }
        }
    }
    // vehicle / object (0x6244FC)
    if rd::<GPtr<u8>>(e, 0x14).is_null() {
        placeable_allocate_matrix(e.into());
        simple_transform_update_matrix(e.byte_add(4), rd::<GPtr<u8>>(e, 0x14));
    }
    let em = rd::<GPtr<u8>>(e, 0x14);
    let ecol = GPtr::<u8>::addr(entity_get_col_model(e)) as u32;
    let n = collision_process_col_models(buf(m), GPtr::from_addr(FIGHT_COL_MODEL as usize), em, GPtr::from_addr(ecol as usize), GPtr::from_addr(TEMP_COL_PTS as usize), GPtr::NULL, GPtr::NULL, 0);
    if n <= 0 {
        return;
    }
    let surf_b = u32::from(g::<u8>(0xB9ACF4).read());
    let surf_a = u32::from(g::<u8>(0xB9ACF3).read());
    if !v.is_null() {
        fight_hit_car(this, ped.ptr(), v, TEMP_COL_PTS, 0xB9ACE0, surf_b, surf_a);
    } else if !o.is_null() {
        fight_hit_obj(this, ped.ptr(), o, TEMP_COL_PTS, 0xB9ACE0, surf_b, surf_a);
    }
}

/// `FUN_00624710(CPed*)` (0x624710, `ret 4`; `CTaskSimpleFight::ChooseAttackPlayer` in the spec; the entry
/// continues through the island 0x40377E that sets the no-target flag). Returns the next move in AX (callers read
/// AX only; the normal path leaves the upper half of EAX stale, the port zero-extends; the two early returns set
/// EAX = -1 / 3). Without a target (+0x18) the ped turns towards the nearest living scanned ped within
/// [0x8D2E8C] (by heading difference; `ped +0x55C` written when one was found).
///
/// Ported, not registered (PORT-AI-5): split weapon-combat (ai5v4) 13 of 19 pairs differ in the upper half of EAX
/// (orig 0x2106xxxx, rust 0): the original returns `mov ax, bp` over a stale EAX (the ped pointer loaded at
/// 0x6249A4 on the loop path). Hook attribute was `addr = 0x624710, conv = thiscall, expect = "83 EC 0C 53 55"`.
pub fn fight_choose_attack_player(this: GPtr<u8>, ped: Ped) -> u32 {
    let task_simple_fight = TaskSimpleFight::from(this);
    let no_target = !task_simple_fight.target_entity().is_some();
    let mut r: i16 = -1;
    let c26 = task_simple_fight.next_command().read() as i8;
    if !((11..=14).contains(&c26) && task_simple_fight.combo_set().read() >= 4) {
        r = 1;
    }
    let f = combo_flags(this, ped);
    if r < 0 {
        let anim = GPtr::<u8>::from(task_simple_fight.anim().read());
        let cur = if anim.is_null() { 0 } else { task_simple_fight.current_move().read() as u8 };
        if !anim.is_null() && cur != 3 && cur != 4 {
            ped_set_move_state(ped.ptr(), 1);
            let max: i16 = if f & 2 != 0 {
                2
            } else if f & 1 != 0 {
                1
            } else {
                0
            };
            if fight_61d6f0(this, ped.ptr()) != 0 {
                r = -1;
            } else {
                let cn = task_simple_fight.next_command().read() as i8;
                let cl = task_simple_fight.last_command().read() as i8;
                let mut same = cn == cl;
                if !same {
                    let chain = task_simple_fight.chain_counter().read();
                    if i32::from(chain) > MAX_CHAIN.get() {
                        same = true;
                    } else {
                        task_simple_fight.chain_counter().write(chain.wrapping_add(1));
                        let t = (i32::from(task_simple_fight.current_move().read()) - i32::from(cl) + i32::from(cn)) as u8;
                        r = if t & 1 != 0 {
                            0
                        } else if t & 2 != 0 {
                            1
                        } else {
                            2
                        };
                        if r > max {
                            r = 0;
                        }
                    }
                }
                if same {
                    r = i16::from(task_simple_fight.current_move().read()).wrapping_add(1);
                    if r > max {
                        r = -1;
                    }
                }
            }
        } else if ped.move_state().read() > 4 {
            if f & 8 == 0 {
                task_simple_fight.combo_set().write(4);
            }
            r = 4;
        } else if fight_61d6f0(this, ped.ptr()) != 0 {
            if !GPtr::<u8>::from(task_simple_fight.anim().read()).is_null() && task_simple_fight.next_command().read() != task_simple_fight.last_command().read() {
                return 0xFFFF_FFFF;
            }
            if f & 4 == 0 {
                task_simple_fight.combo_set().write(4);
            } else {
                let t = GPtr::<u8>::from(task_simple_fight.target_entity().read());
                if !t.is_null() && Entity::from(t).info().kind().get() == 3 && rd::<u32>(t, 0x46C) & 0x0400_0000 != 0 {
                    task_simple_fight.combo_set().write(4);
                }
            }
            return 3;
        } else {
            task_simple_fight.chain_counter().write(0);
            r = 0;
        }
    }
    // FACE (0x6248B4)
    if no_target {
        let list = ped.intelligence().read().byte_add(0x130);
        let mut best = -1000.0f32;
        let mut best_abs = 1000.0f32;
        for i in 0..16isize {
            let q = rd::<GPtr<u8>>(list, i * 4);
            if q.is_null() || ped_is_alive(q) as u8 == 0 {
                continue;
            }
            let pp = ent_pos(ped.ptr());
            let qp = ent_pos(rd::<GPtr<u8>>(list, i * 4));
            let dx = x(rd::<f32>(qp, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(qp, 4)).fsub_m(rd::<f32>(pp, 4));
            let dz = x(rd::<f32>(qp, 8)).fsub_m(rd::<f32>(pp, 8));
            let sum = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            let range = FACE_RANGE.get();
            let rr = x(range).fmul_m(FACE_RANGE.get());
            // fcompp (ST0 = R*R); test ah, 0x41; jne: next unless R*R > sum
            if rr.fcom(sum).test_any(0x41) {
                continue;
            }
            let pp = ent_pos(ped.ptr());
            let qp = ent_pos(q);
            let dy = x(rd::<f32>(qp, 4)).fsub_m(rd::<f32>(pp, 4));
            let ndx = x(rd::<f32>(qp, 0)).fsub_m(rd::<f32>(pp, 0)).fchs();
            let a = ndx.fpatan(dy);
            let mut diff = a.fsub_m(ped.current_rotation().read());
            if !diff.fcom(x(PI.get())).test_any(0x41) {
                diff = diff.fsub_m(TWO_PI.get());
            } else if !diff.fcom(x(MINUS_PI.get())).test_parity(5) {
                diff = diff.fadd_m(TWO_PI.get());
            }
            let ad = fabs(diff);
            if !ad.fcom(x(best_abs)).test_parity(5) {
                best_abs = f32_of(ad);
                best = f32_of(a);
            }
        }
        if !x(best).fcom(x(MINUS_TEN.get())).test_any(0x41) {
            ped.aiming_rotation().write(best);
        }
    }
    u32::from(r as u16)
}

/// `FUN_00624a40(CPed*)` (0x624A40, `ret 4`; `CTaskSimpleFight::ChooseAttackAI` in the spec). Returns the move
/// in AX (callers read AX only; the original leaves the upper half of EAX stale, the port zero-extends): one
/// `rand()` (return address 0x624A71) scaled to [0, 1]; > 0.8 with flag 2 -> 2 (unless flag 0x40 and the target
/// is a wanted player ped with health > 20, which falls to the 0.5 test); otherwise target on the ground with
/// flag 4 -> 3; then > 0.5 with flag 1 -> 1; else 0.
///
/// Ported, not registered (PORT-AI-5): split weapon-combat (ai5v4) 16 of 21 pairs differ in the upper half of EAX
/// (orig 0x2106xxxx, rust 0): the original returns AX over a stale EAX. Hook attribute was `addr = 0x624A40, conv =
/// thiscall, expect = "53 56 8B F1 8A 46 24"`.
pub fn fight_choose_attack_ai(this: GPtr<u8>, ped: GPtr<u8>) -> u32 {
    let task_simple_fight = TaskSimpleFight::from(this);
    let f = combo_flags(this, ped.into());
    let rv = at_site(0x624A71, rand);
    let r = xi(rv).fmul_m(ONE_OVER_32767.get());
    let r32 = f32_of(r);
    if !r.fcom(x(FOUR_FIFTHS.get())).test_any(0x41) && f & 2 != 0 {
        let t = GPtr::<u8>::from(task_simple_fight.target_entity().read());
        let wanted_target = f & 0x40 != 0
            && !t.is_null()
            && Entity::from(t).info().kind().get() == 3
            && rd::<u32>(t, 0x480) != 0
            && player_get_wanted_level(t) > 0
            && !x(rd::<f32>(t, 0x540)).fcom(x(TWENTY.get())).test_any(0x41);
        if !wanted_target {
            return 2;
        }
    } else if fight_61d6f0(this, ped) != 0 && f & 4 != 0 {
        return 3;
    }
    if !x(r32).fcom(x(HALF.get())).test_any(0x41) && f & 1 != 0 {
        return 1;
    }
    0
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_FIGHT_START_ANIM,
    HOOK_FIGHT_STRIKE,
];
