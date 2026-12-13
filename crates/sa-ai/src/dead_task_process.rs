//! `CTaskSimpleDead::ProcessPed`, executed by the original under SA:MP 0.3.7 (`catalog/samp-priority.csv`)
//! (PORT-AI-8). Ported from the 1.0 US bytes (gta-reversed does not reverse it). Every call to another catalogued
//! function goes through `orig!` at the original address; `_CIasin` (0x821E70) through
//! `sa_core::orig::x87_unary`.
//!
//! `CTaskSimpleDead` (0x10 bytes): +8 time of death (ms), +0xC flags (bit 0 first frame, bit 1 drowning, bit 2
//! blood pool done).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_anim::views::PedIkFlags;
use sa_world::views::PedFlags;
use sa_core::views::EntityFlags;

/// -1.0f
const K_MINUS_ONE: usize = 0x858C1C;
/// 1.0f
const K_ONE: usize = 0x858624;
/// `_CIasin`
const CI_ASIN: usize = 0x821E70;
/// `gpBloodPoolTex`
const BLOOD_POOL_TEX: usize = 0xC40400;

use sa_world::bindings::anim_blend_animation;
use crate::bindings::event_dead_ped_ctor;
use crate::bindings::event_dead_ped_dtor;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::accident_manager_get_instance;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::get_water_level_no_waves as water_get_water_level_no_waves;
use crate::bindings::localisation_blood;
use sa_world::bindings::ped_remove_weapon_model;
use sa_world::bindings::ped_set_ped_state;
use sa_core::bindings::ped_remove_weapon_anims;
use sa_world::bindings::compute_target_door_to_exit as car_enter_exit_compute_target_door_to_exit;
use sa_world::bindings::add_permanent_shadow as shadows_add_permanent_shadow;
use sa_world::bindings::store_static_shadow as shadows_store_static_shadow;
orig! {
    /// `CPed::CreateDeadPedWeaponPickups` (0x4591D0)
    fn ped_create_dead_ped_weapon_pickups(p: GPtr<u8>) = thiscall 0x4591D0 => unported;
    /// `CPed::CreateDeadPedMoney` (0x4590F0)
    fn ped_create_dead_ped_money(p: GPtr<u8>) = thiscall 0x4590F0 => unported;
    /// `CAccidentManager::ReportAccident(CPed*)` (0x56CE80, `ret 4`)
    fn accident_manager_report_accident(m: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x56CE80 => unported;
    /// `CPed::DeadPedMakesTyresBloody` (0x6B4200)
    fn ped_dead_ped_makes_tyres_bloody(p: GPtr<u8>) = thiscall 0x6B4200 => unported;
}

use sa_core::field::ptr_of as local;

use sa_core::field::gf as k;

use sa_world::world::common::entity_pos as pos_of;
use crate::views::EventGroup;
use crate::views::{TaskSimpleDead, TaskSimpleDeadFlags};
use sa_core::view::View;
use sa_world::views::Ped;

/// MSVC's u32 → x87: `fild dword` and + 2^32 (0x858C54) when the sign bit is set.
fn x_of_u32(v: u32) -> X87 {
    let r = xi(v as i32);
    if (v as i32) < 0 { r.fadd_m(k(0x858C54)) } else { r }
}

/// Whether player `i` (`FindPlayerPed`) is the ped whose +0x71C is `ped`.
fn player_targets(ped: GPtr<u8>) -> bool {
    if rd::<GPtr<u8>>(find_player_ped(0), 0x71C) == ped {
        return true;
    }
    !find_player_ped(1).is_null() && rd::<GPtr<u8>>(find_player_ped(1), 0x71C) == ped
}

/// `asin` of `v` clamped to [-1, 1] the original's way (`fld -1.0; fcomp`: `-1 > v` gives -1.0; else `fld 1.0;
/// fcomp`: `1 < v` gives 1.0; else `v` through an f32 stack slot), stored as an f32.
fn clamped_asin(v: X87) -> f32 {
    let a = if !x(k(K_MINUS_ONE)).fcom(v).test_any(0x41) {
        -1.0f32
    } else if x(k(K_ONE)).fcom(v).test_parity(0x05) {
        f32_of(v)
    } else {
        1.0
    };
    f32_of(X87::from_f64_exact(sa_core::orig::x87_unary(CI_ASIN, f64::from(a))))
}

#[hook]
impl TaskSimpleDead {
    /// `CTaskSimpleDead::ProcessPed(CPed*)` (0x630600, `ret 4`; always AL = 0).
    ///
    /// First frame (+0xC bit 0): a ped in a vehicle (flag 0x100 of +0x46C) blends the slumped anim 0xBB (exit doors
    /// 10 / 11) or 0xBC at 4.0; ped state 0x37 (dead); the frame flag is cleared; a ped that was standing or ducking
    /// (+0x46C bits 0 / 1) remembers it; collision (+0x1C bit 0) is turned off unless drowning, attached (+0x568) or
    /// targeted by a player (`FindPlayerPed(i)` +0x71C); +0x540 = 0; the current weapon model is removed and slot 0
    /// selected; a non-player loses its weapon anims (-1000.0) and drops weapon pickups and money; a `CEventDeadPed`
    /// (drowning flag, time +8) goes to the global event group and the accident manager is told.
    ///
    /// Then a standing drowning ped is laid down (collision off, drowning flag cleared, anim 0x27 at 8.0 without flag
    /// bit 3 of +0x2E); a standing ped with collision that is not drowning, attached or targeted loses its collision;
    /// either case, or the remembered standing flag, sets the lean angles +0x520 / +0x518 to `asin` of the ped's
    /// +0x578 vector dotted with its matrix right / forward (clamped to [-1, 1]).
    ///
    /// `DeadPedMakesTyresBloody`; with blood on and not drowning: peds in the ped's scanner list (intelligence +0x130,
    /// 16 entries) closer than the pool radius (0 before 2 s, 0.00015 per ms after that, 0.75 after 7 s) get flag
    /// 0x10000000 of +0x46C and +0x750 = 200; after 2 s and before the pool is done (+0xC bit 2), a body in or below
    /// still water during this frame's 2 s mark marks it done; else (blood still on) a growing static shadow (id
    /// `this + 0x11`, blood texture 0xC40400, red 200) for 5 s, then a permanent one (40 s) and the pool is done.
    ///
    /// Finally a drowning ped loses +0x46C bits 0..1; any other ped gets flag 8 of +0x528 and a zero move speed.
    #[hook(addr = 0x630600, conv = thiscall, name = "CTaskSimpleDead::ProcessPed", expect = "6A FF 68 68 04 84 00",
           route = "L2", hazards = "ax-al-return,heap-writes,x87-transcendental",
           recs = "weapon-combat,police-gang", note = "the original keeps the elapsed time and the asin arguments in its CPed* argument slot")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        let mut standing = false;
        let mut targeted = false;
        if self.flags_c().read().bits() & 1 != 0 {
            if ped_view.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
                let door = car_enter_exit_compute_target_door_to_exit(GPtr::from_addr(ped_view.vehicle().bits().read() as usize), ped);
                let anim = if door == 10 || door == 11 { 0xBB } else { 0xBC };
                anim_blend_animation(GPtr::from_addr(ped_view.rw_object().bits().read() as usize), 0, anim, f32::from_bits(0x4080_0000));
            }
            ped_set_ped_state(ped, 0x37);
            self.flags_c().write(TaskSimpleDeadFlags::from_bits_retain(self.flags_c().read().bits() & 0xFE));
            let fl = ped_view.ped_flags().read().bits();
            if fl & 1 != 0 || (fl >> 1) & 1 != 0 {
                standing = true;
            }
            targeted = player_targets(ped);
            if self.flags_c().read().bits() & 2 == 0 && ped_view.standing_on_entity().bits().read() == 0 && !targeted {
                ped_view.flags().update(|f| f - EntityFlags::USES_COLLISION);
            }
            let slot = i32::from(ped_view.active_weapon_slot().read()) as isize * 0x1C;
            ped_view.health().write(0.0);
            let info = weapon_info_get(rd::<u32>(ped, slot + 0x5A0) as i32, 1);
            ped_remove_weapon_model(ped, rd::<u32>(info, 0xC) as i32);
            ped_view.active_weapon_slot().write(0);
            if ped_is_player(ped) == 0 {
                ped_remove_weapon_anims(ped, 0, f32::from_bits(0xC47A_0000));
                ped_create_dead_ped_weapon_pickups(ped);
                ped_create_dead_ped_money(ped);
            }
            let drown = u32::from(self.flags_c().read().bits() >> 1) & 0xFFFF_FF01;
            let mut ev = [0u32; 10];
            event_dead_ped_ctor(local(&mut ev), ped, drown, self.death_time_ms().read());
            EventGroup::from(get_event_global_group()).add(local(&mut ev).into(), 0);
            accident_manager_report_accident(accident_manager_get_instance(), ped);
            event_dead_ped_dtor(local(&mut ev));
        }
        let fl = self.flags_c().read().bits();
        let lean = if fl & 1 == 0 && fl & 2 != 0 && ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING) {
            ped_view.flags().update(|f| f - EntityFlags::USES_COLLISION);
            self.flags_c().write(TaskSimpleDeadFlags::from_bits_retain(self.flags_c().read().bits() & 0xFD));
            let a = anim_blend_animation(GPtr::from_addr(ped_view.rw_object().bits().read() as usize), 0, 0x27, f32::from_bits(0x4100_0000));
            wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xF7);
            true
        } else if ped_view.flags().byte_intersects(EntityFlags::USES_COLLISION)
            && fl & 2 == 0
            && ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING)
            && ped_view.standing_on_entity().bits().read() == 0
            && !player_targets(ped)
            && !targeted
        {
            ped_view.flags().update(|f| f - EntityFlags::USES_COLLISION);
            true
        } else {
            standing
        };
        if lean {
            let m = ped_view.matrix().get();
            let (a, b, c) = (ped_view.field_578().x().read(), ped_view.field_578().y().read(), ped_view.field_578().z().read());
            let fdot = f32_of(
                x(c).fmul_m(m.forward().z().read()).fadd(x(b).fmul_m(m.forward().y().read())).fadd(x(a).fmul_m(m.forward().x().read())),
            );
            let rdot = x(c).fmul_m(m.right().z().read()).fadd(x(b).fmul_m(m.right().y().read())).fadd(x(a).fmul_m(m.right().x().read()));
            ped_view.ped_ik().slope_roll().write(clamped_asin(rdot));
            ped_view.ped_ik().slope_pitch().write(clamped_asin(x(fdot)));
        }
        ped_dead_ped_makes_tyres_bloody(ped);
        if localisation_blood() != 0 && self.flags_c().read().bits() & 2 == 0 {
            self.blood_pool(ped.into());
        }
        if self.flags_c().read().bits() & 2 != 0 {
            ped_view.ped_flags().write(PedFlags::from_bits_retain(ped_view.ped_flags().read().bits() & 0xFFFF_FFFC));
        } else {
            ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
            ped_view.move_speed().x().write(0.0);
            ped_view.move_speed().y().write(0.0);
            ped_view.move_speed().z().write(0.0);
        }
        0
    }
}

impl TaskSimpleDead {
    /// The blood pool part of `CTaskSimpleDead::ProcessPed` (0x630954..0x630EAF).
    fn blood_pool(self, ped: Ped) {
        let t = sa_core::timer::TIME_MS.get().wrapping_sub(self.death_time_ms().read());
        let r = if t < 2000 {
            x(k(0x858B50))
        } else if t > 7000 {
            x(k(0x85B900))
        } else {
            x_of_u32(t - 2000).fmul_m(k(0x86DECC))
        };
        let r2 = r.fmul(r);
        let list = ped.intelligence().read().byte_add(0x130);
        for i in 0..16 {
            let e = rd::<GPtr<u8>>(list, i * 4);
            if e.is_null() {
                continue;
            }
            let pp = pos_of(ped.ptr());
            let ep = pos_of(e);
            let dx = x(rd::<f32>(ep, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(ep, 4)).fsub_m(rd::<f32>(pp, 4));
            let dz = x(rd::<f32>(ep, 8)).fsub_m(rd::<f32>(pp, 8));
            let s = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            if !r2.fcom(s).test_any(0x41) {
                wr::<u32>(e, 0x750, 200);
                wr::<u32>(e, 0x46C, rd::<u32>(e, 0x46C) | 0x1000_0000);
            }
        }
        if t <= 2000 || self.flags_c().read().bits() & 4 != 0 {
            return;
        }
        let p = pos_of(ped.ptr());
        let mut pos = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
        let t2 = t - 2000;
        if t2 <= sa_core::timer::TIME_MS.get().wrapping_sub(sa_core::timer::PREV_TIME_MS.get()) {
            let mut level = [0u32; 1];
            let p = pos_of(ped.ptr());
            if water_get_water_level_no_waves(f32::from_bits(rd::<u32>(p, 0)).to_bits(), f32::from_bits(rd::<u32>(p, 4)).to_bits(), f32::from_bits(rd::<u32>(p, 8)).to_bits(), GPtr::<u8>::cast::<f32>(local(&mut level)), GPtr::NULL, GPtr::NULL) != 0
                && !x(rd::<f32>(pos_of(ped.ptr()), 8)).fcom(x(f32::from_bits(level[0]))).test_parity(0x41)
            {
                self.flags_c().write(TaskSimpleDeadFlags::from_bits_retain(self.flags_c().read().bits() | 4));
            }
        }
        if self.flags_c().read().bits() & 4 != 0 || localisation_blood() == 0 {
            return;
        }
        let tex = g::<u32>(BLOOD_POOL_TEX).read();
        if t2 < 5000 {
            let v = x_of_u32(t2);
            let side_y = f32_of(x(k(0x86DEC8)).fmul(v)).to_bits();
            let front_x = f32_of(v.fmul_m(k(0x86DECC))).to_bits();
            shadows_store_static_shadow((self.ptr().addr() as u32).wrapping_add(0x11), 1, tex, local(&mut pos), f32::from_bits(front_x).to_bits(), f32::from_bits(0).to_bits(), f32::from_bits(0).to_bits(), f32::from_bits(side_y).to_bits(),
                                        0xFF, 200, 0, 0, f32::from_bits(0x4080_0000).to_bits(), f32::from_bits(0x3F80_0000).to_bits(), f32::from_bits(0x4220_0000).to_bits(), 0, f32::from_bits(0).to_bits());
        } else {
            shadows_add_permanent_shadow(1, tex, local(&mut pos), f32::from_bits(0x3F40_0001), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0xBF40_0001), 0xFF, 200, 0, 0,
                                         f32::from_bits(0x4080_0000), 0x9C40, f32::from_bits(0x3F80_0000));
            self.flags_c().write(TaskSimpleDeadFlags::from_bits_retain(self.flags_c().read().bits() | 4));
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_DEAD_PROCESS_PED];
