//! WRITER-WORLD-2 (batch `world6-1`, SA:MP-executed): `CObject::ObjectDamage`, the damage, break and
//! smash path of every object hit (explosions, bullets, cars). The entry is `nop; jmp 0x40191E`, a
//! protection chunk holding the body's first instruction (`mov eax, fs:[0]`) that jumps back to
//! 0x5A0D96. Ported from the 1.0 US bytes; gta-reversed as a reading aid. Where they differ the bytes
//! win: "set static" is a direct flag write, the effect types are tested in the bytes' order (3 always,
//! 1 only when not destroyed and above 30 damage, 2 only when destroyed), and the offset-effect
//! position is `stack residue + GetPosition()`: the original adds the position to a stack vector it
//! never wrote (the rotated offset it computes is unused). That residue is modelled as zero.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use super::common::{g, rd, wr, x};

use crate::bindings::audio_report_object_destruction as report_object_destruction;
use crate::bindings::can_physical_be_damaged;
use crate::bindings::entity_get_is_static as get_is_static;
use crate::bindings::fx_play_and_kill as play_and_kill;
use crate::bindings::matrix_copy_ctor;
use crate::bindings::multiply3x3 as multiply3x3_mv;
use crate::bindings::remove_from_moving_list;
use crate::bindings::try_to_explode;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::fx_create_mat_from_vec as create_mat_from_vec;
use crate::bindings::matrix_dtor;
use crate::bindings::break_manager_add;
use crate::bindings::create_fx_system_bp as create_fx_system_pos;
use crate::bindings::vector_add_assign as vec_add_assign;
use sa_core::views::PhysicalFlags;
use crate::views::ObjectData;
use crate::views::Object;
use sa_core::views::EntityFlags;
use sa_core::views::Entity;
use crate::views::ObjectFlags;
use sa_core::game::BREAK_MAN;
orig! {
    /// `CEntity::DeleteRwObject()` (vtable +0x20)
    fn v_delete_rw_object(e: GPtr<u8>) = thiscall vslot 0x20 => unported;
    /// `FxManager_c::CreateFxSystem(FxSystemBP_c*, RwMatrix*, RwMatrix*, bool)` (0x4A95C0) on `g_fxMan` (0xA9AE80)
    fn create_fx_system_mat(man: GPtr<u8>, bp: GPtr<u8>, m: GPtr<u8>, parent: u32, local: u32) -> GPtr<u8> = thiscall 0x4A95C0 => unported;
}

/// `MI_IMY_SHASH_WALL` (0x8CD748).
const MI_IMY_SHASH_WALL: usize = 0x8C_D748;
/// `150.0` (0x858A28), `30.0` (0x858CA4), `-500.0` (0x85AB78).
const F_150: f32 = 150.0;
const F_30: f32 = 30.0;
const F_M500: f32 = -500.0;

use sa_core::field::ptr_of as p;

use crate::world::common::entity_pos as ent_pos;

/// The smash sequence of effects 20 / 21 / 200 / 202: no collision, invisible (+0x1C bits 0 and 7
/// cleared), off the moving list unless static, static (+0x1C bit 2), explosion proof (+0x40 bit
/// 23), move and turn speed zeroed, `broken` sets +0x140 bit 10, then `DeleteRwObject`.
fn smash(e: GPtr<u8>, broken: bool) {
    let object = Object::from(e);
    object.flags().write(EntityFlags::from_bits_retain(object.flags().read().bits() & 0xFFFF_FF7E));
    if get_is_static(e) as u8 == 0 {
        remove_from_moving_list(e);
    }
    object.flags().update(|f| f | EntityFlags::IS_STATIC);
    object.physical_flags().update(|f| f | PhysicalFlags::EXPLOSION_PROOF);
    for k in 0..6 {
        wr::<u32>(e, 0x44 + 4 * k, 0);
    }
    if broken {
        object.object_flags().update(|f| f | ObjectFlags::IS_BROKEN);
    }
    v_delete_rw_object(e);
}

/// `CObject::ObjectDamage(float damage, CVector* fxOrigin, CVector* fxDirection, CEntity* damager,
/// eWeaponType weapon)` (0x5A0D90). Objects without collision are ignored. `WEAPON_UNIDENTIFIED` (55)
/// from a vehicle counts as `WEAPON_RUNOVERBYCAR` (50); `CanPhysicalBeDamaged(weapon, null)` must
/// hold. Health -= `damage * info->colDamageMultiplier`, floored at 0. Then, with a damage effect
/// (+0x144): invulnerable objects (+0x40 bit 22) only take damage from the player or the player's
/// vehicle, `MI_IMY_SHASH_WALL` only from a SWAT van (601, driven by a ped in a vehicle or the van
/// itself), the forklift (530) never. +0x148 = weapon. Above 150 effective damage or at 0 health the
/// effect applies: 1 change model (once; destroyed on the first change), 20 smash, 21 change then
/// smash, 200 / 202 break (`BreakManager_c::Add` with the info's break velocity, just faces above
/// `smashMultiplier * 150`) and smash; an object left without collision and invisible gets 0 health.
/// A destroyed object tries to explode and reports its destruction to the audio engine; exploded:
/// done. Finally the info's particle effect (+0x20 type: 3 always, 1 when not destroyed and damage
/// > 30, 2 when destroyed): at `fxOrigin` along `fxDirection` when the offset x < -500 (none without
/// an origin), else at the position (module docs), played and killed.
#[hook(addr = 0x5A0D90, conv = thiscall, name = "CObject::ObjectDamage", this = "CObject",
       expect = "90 E9 88 0B E6 FF",
       route = "L2", hazards = "uninit-locals,heap-writes",
       recs = "weapon-combat,driving",
       note = "entry nop; jmp 0x40191E (chunk = mov eax, fs:[0]; jmp 0x5A0D96), relocated whole; the offset-effect position adds the position to an uninitialised stack vector (zero here)")]
pub fn object_damage(this: GPtr<u8>, damage: f32, origin: GPtr<u8>, dir: GPtr<u8>, damager: GPtr<u8>, weapon: u32) {
    let object = Object::from(this);
    let entity = Entity::from(damager);
    if !object.flags().byte_intersects(EntityFlags::USES_COLLISION) {
        return;
    }
    let mut weapon = weapon;
    if weapon == 0x37 && !damager.is_null() && entity.info().kind().get() == 2 {
        weapon = 0x32;
    }
    if can_physical_be_damaged(this, weapon, GPtr::NULL) == 0 {
        return;
    }
    let info = GPtr::<u8>::from(object.object_info().read());
    let h = x(damage).fmul_m(ObjectData::from(info).col_damage_multiplier().read()).fsubr_m(object.health().read());
    object.health().write(h.to_f32());
    if !h.fcom(x(0.0)).test_parity(0x05) {
        object.health().write(0.0);
    }
    if object.col_damage_effect().read() == 0 {
        return;
    }
    if object.physical_flags().read().contains(PhysicalFlags::INVULNERABLE)
        && damager != find_player_ped(-1)
        && damager != find_player_vehicle(-1, 0)
    {
        return;
    }
    if i32::from(object.model_index().read() as i16) == i32::from(g::<u16>(MI_IMY_SHASH_WALL).read()) {
        if damager.is_null() {
            return;
        }
        let van = match entity.info().kind().get() {
            3 => {
                if rd::<u32>(damager, 0x46C) & 0x100 == 0 {
                    return;
                }
                rd::<GPtr<u8>>(damager, 0x58C)
            }
            2 => damager,
            _ => return,
        };
        if van.is_null() || rd::<u16>(van, 0x22) != 0x259 {
            return;
        }
    }
    if !damager.is_null() && entity.model_index().read() == 0x212 {
        return;
    }
    object.last_weapon_damage().write(weapon as u8);
    let mut destroyed = false;
    let info = object.object_info().get();
    let big = !x(damage).fmul_m(info.col_damage_multiplier().read()).fcom(x(F_150)).test_any(0x41);
    if big || !x(object.health().read()).fcom(x(0.0)).test_parity(0x44) {
        match object.col_damage_effect().read() {
            1 => {
                if !object.flags().read().contains(EntityFlags::RENDER_DAMAGED) {
                    destroyed = true;
                    v_delete_rw_object(this);
                }
                object.flags().update(|f| f | EntityFlags::RENDER_DAMAGED);
            }
            20 => {
                smash(this, false);
                destroyed = true;
            }
            21 => {
                if object.flags().read().contains(EntityFlags::RENDER_DAMAGED) {
                    smash(this, false);
                    destroyed = true;
                } else {
                    v_delete_rw_object(this);
                    object.flags().update(|f| f | EntityFlags::RENDER_DAMAGED);
                }
            }
            200 | 202 => {
                let mut vel = [info.break_velocity().x().bits().read(), info.break_velocity().y().bits().read(), info.break_velocity().z().bits().read()];
                let dm = x(damage).fmul_m(info.col_damage_multiplier().read());
                let sm = x(info.smash_multiplier().read()).fmul_m(F_150);
                let just_faces = u32::from(!sm.fcom(dm).test_parity(0x05));
                break_manager_add(BREAK_MAN.ptr().cast(), this, p(&mut vel), info.break_velocity_rand().bits().read(), just_faces);
                smash(this, true);
                destroyed = true;
            }
            _ => {}
        }
        if !object.flags().byte_intersects(EntityFlags::USES_COLLISION | EntityFlags::IS_VISIBLE) {
            object.health().write(0.0);
        }
    }
    if destroyed {
        let exploded = try_to_explode(this) != 0;
        report_object_destruction(g(0xB6_BC90), this);
        if exploded {
            return;
        }
    }
    let info = object.object_info().get();
    let fx = info.fx_type().read();
    if fx == 0 {
        return;
    }
    let play = if fx == 3 {
        true
    } else if !destroyed {
        fx == 1 && !x(damage).fcom(x(F_30)).test_any(0x41)
    } else {
        fx == 2
    };
    if !play {
        return;
    }
    let sys = if !x(info.fx_offset().x().read()).fcom(x(F_M500)).test_parity(0x05) {
        if origin.is_null() {
            return;
        }
        let mut mat = [0u32; 16];
        create_mat_from_vec(g(0xA9_AE00), p(&mut mat), origin, dir);
        create_fx_system_mat(g(0xA9_AE80), info.fx_system_bp().read(), p(&mut mat), 0, 0)
    } else {
        let mut m = [0u32; 0x12];
        matrix_copy_ctor(p(&mut m), GPtr::<u8>::from(object.matrix().read()));
        let info = object.object_info().get();
        let mut off = [info.fx_offset().x().bits().read(), info.fx_offset().y().bits().read(), info.fx_offset().z().bits().read()];
        let mut out = [0u32; 3];
        multiply3x3_mv(p(&mut out), p(&mut m), p(&mut off));
        // the rotated offset (stored back into `off` by the original) is not used
        let mut v = [0f32; 3]; // uninitialised in the original
        vec_add_assign(p(&mut v), ent_pos(this));
        let s = create_fx_system_pos(g(0xA9_AE80), object.object_info().get().fx_system_bp().read(), p(&mut v), GPtr::NULL, 0);
        matrix_dtor(p(&mut m));
        s
    };
    if !sys.is_null() {
        play_and_kill(sys);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_OBJECT_DAMAGE];

