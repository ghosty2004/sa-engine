//! PORT-VEH-3 (batch `world3-3`, SA:MP-executed rows): `CObject::ObjectFireDamage`. Ported from the
//! 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use super::common::{g, rd, wr, x};

use crate::bindings::add_permanent_shadow;
use crate::bindings::audio_report_object_destruction;
use crate::bindings::remove_from_moving_list;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use crate::bindings::break_manager_add;
use crate::views::Object;
use crate::views::ObjectFlags;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_core::views::EntityFlags;
use sa_core::views::PhysicalFlags;
use crate::globals::MI_GRASSHOUSE;
use crate::globals::TEX_HELI;
orig! {
    /// virtual slot +0x20 (`CEntity::DeleteRwObject`)
    fn v_delete_rw_object(e: GPtr<u8>) = thiscall vslot 0x20 => unported;
}

/// `CObject::ObjectFireDamage(float damage, CEntity* damager)` (0x5A1580): only for the two burnable
/// models (0x8CD6F8 / 0x8CD6F4): health (+0x154) loses `damage` (not below 0). With a fire-damage
/// effect (+0x144): invulnerable-to-others objects (+0x40 bit 22) only take it from the player;
/// model 0x8CD6F8 starts burning (+0x174 = now + 3000, +0x178 = 1 - health * 0.0005); at zero
/// health: effect 1 hides the object (+0x1C bit 9, DeleteRwObject) and leaves a permanent scorch
/// shadow, effects 200/202 break it (`BreakManager_c::Add` with the object info's break velocity,
/// the destruction sound unless already reported, static, no speed).
#[hook(addr = 0x5A1580, conv = thiscall, name = "CObject::ObjectFireDamage", this = "CObject",
       expect = "83 EC 0C 56 8B F1",
       route = "L2", hazards = "heap-writes",
       note = "breaks objects into the break manager (heap), adds shadows")]
pub fn object_fire_damage(this: Object, damage: f32, damager: GPtr<u8>) {
    let mi = i32::from(this.model_index().read() as i16);
    let a = i32::from(g::<u16>(0x8C_D6F8).read());
    if mi != a && mi != i32::from(MI_GRASSHOUSE.get()) {
        return;
    }
    let h = x(this.health().read()).fsub_m(damage);
    this.health().write(h.to_f32());
    if !h.fcom(x(0.0)).test_parity(0x05) {
        this.health().write(f32::from_bits(0));
    }
    if this.col_damage_effect().read() == 0 {
        return;
    }
    if this.physical_flags().read().bits() & 0x40_0000 != 0 && damager != find_player_ped(-1) && damager != find_player_vehicle(-1, 0) {
        return;
    }
    if i32::from(this.model_index().read() as i16) == i32::from(g::<u16>(0x8C_D6F8).read()) {
        this.burn_time().write(TIME_MS.get().wrapping_add(3000));
        let v = x(this.health().read()).fmul_m(f32::from_bits(0x3A03_126F)).fsubr_m(1.0);
        this.burn_damage().write(v.to_f32());
    }
    if x(this.health().read()).fcom(x(0.0)).test_parity(0x44) {
        return;
    }
    let effect = this.col_damage_effect().read();
    this.burn_time().write(0);
    match effect {
        1 => {
            let f = this.flags().read().bits();
            if f & 0x200 != 0 {
                return;
            }
            this.flags().write(EntityFlags::from_bits_retain(f | 0x200));
            v_delete_rw_object(this.into());
            let m = this.matrix().get();
            let p = if m.is_null() { this.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            let mut pos = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
            add_permanent_shadow(
                1,
                TEX_HELI.get(),
                GPtr::from_raw(&mut pos as *mut [u32; 3]).cast(),
                f32::from_bits(0x4040_0000),
                f32::from_bits(0),
                f32::from_bits(0),
                f32::from_bits(0xC040_0000),
                200,
                0,
                0,
                0,
                f32::from_bits(0x4120_0000),
                30000,
                f32::from_bits(0x3F80_0000),
            );
        }
        200 | 202 => {
            if this.object_flags().read().bits() & 0x400 == 0 {
                audio_report_object_destruction(GPtr::from_addr(0xB6_BC90), this.into());
            }
            let info = this.object_info().get();
            let mut v = [info.break_velocity().x().read().to_bits(), info.break_velocity().y().read().to_bits(), info.break_velocity().z().read().to_bits()];
            break_manager_add(
                GPtr::from_addr(0xBB_4240),
                this.into(),
                GPtr::from_raw(&mut v as *mut [u32; 3]).cast(),
                info.break_velocity_rand().read().to_bits(),
                1,
            );
            let f = this.flags().read().bits() & 0xFFFF_FF7E;
            this.flags().write(EntityFlags::from_bits_retain(f));
            if f & 4 == 0 && f & 0x4_0000 == 0 {
                remove_from_moving_list(this.into());
            }
            this.flags().write(EntityFlags::from_bits_retain(this.flags().read().bits() | 4));
            this.physical_flags().write(PhysicalFlags::from_bits_retain(this.physical_flags().read().bits() | 0x80_0000));
            for o in [0x44, 0x48, 0x4C, 0x50, 0x54, 0x58] {
                wr::<u32>(this.ptr(), o, 0);
            }
            this.object_flags().write(ObjectFlags::from_bits_retain(this.object_flags().read().bits() | 0x400));
            v_delete_rw_object(this.into());
        }
        _ => {}
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_OBJECT_FIRE_DAMAGE];
