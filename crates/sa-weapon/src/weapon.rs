//! `CWeapon` (PORT-WEAPON-PED): the leaves and mid-size helpers. Ported from the 1.0 US bytes
//! (gta-reversed `Weapon.cpp` and `docs/re/specs/WEAPON/CWeapon*.md` as reading aids).
//!
//! `CWeapon` (0x1C): +0 type, +4 state, +8 ammo in clip, +0xC total ammo, +0x10 time for next shot,
//! +0x14 / +0x15 bytes, +0x18 `FxSystem_c*`.

use sa_core::view::View;
use sa_world::views::WeaponInfo;
use sa_world::views::Weapon;
use sa_world::views::VehicleFlags2;
use sa_world::views::Vehicle;
use sa_core::views::Vector;
use sa_world::views::Ped;
use sa_anim::views::AnimBlendAssociation;
use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_math::x87::X87;

pub const WEAPON_SIZE: usize = 0x1C;
const _: () = assert!(WEAPON_SIZE == sa_core::layouts::size::CWeapon);

/// `CWeapon::ms_PelletTestCol` (`CColModel`)
pub const PELLET_TEST_COL: usize = 0xC8A7DC;

sa_core::globals! {
    list GLOBALS;
    /// `CWeapon::bPhotographHasBeenTaken`
    pub static PHOTOGRAPH_HAS_BEEN_TAKEN @ 0xC8A7C0: u8 = 0;
    /// `CWeapon::ms_bTakePhoto`
    pub static TAKE_PHOTO @ 0xC8A7C1: u8 = 0;
}

pub use crate::bindings::get_weapon_reload_time_call;
pub use sa_world::bindings::entity_get_is_on_screen;
pub use sa_core::bindings::fx_create_mat_from_vec;
pub use sa_core::bindings::intel_get_task_use_gun;
pub use sa_core::bindings::rw_matrix_create;
pub use sa_rwcore::bindings::rw_matrix_destroy;
pub use sa_stream::bindings::col_model_remove_collision_volumes;
pub use sa_stream::bindings::model_info_add_ref as model_add_ref;
pub use sa_stream::bindings::model_info_remove_ref as model_remove_ref;
pub use sa_stream::bindings::ped_is_player;
pub use sa_world::bindings::fx_copy_parent_matrix;
pub use sa_world::bindings::fx_prt_mult_ctor as fx_prt_mult;
pub use sa_world::bindings::fx_system_set_matrix as fx_set_matrix;
pub use sa_world::bindings::get_percentage_progress as stats_get_percentage_progress;
pub use sa_core::bindings::clump_get_association;
pub use crate::bindings::can_be_used_for_2_player as can_be_used_for_2_player_call;
pub use sa_world::bindings::dist_to_line;
pub use sa_world::bindings::fx_add_particle;
pub use sa_world::bindings::fx_create_system as create_fx_system;
pub use sa_world::bindings::fx_set_const_time;
pub use crate::bindings::get_crouch_reload_animation_id_call;
pub use sa_world::bindings::get_weapon_skill_type_call as ped_get_weapon_skill;
pub use sa_world::bindings::ped_weapon_audio_add_audio_event as ped_weapon_audio_add_event;
pub use sa_world::bindings::process_line_of_sight as world_process_line_of_sight;
pub use crate::bindings::weapon_reload as reload_call;
orig! {
    /// `CWeaponInfo::Initialise()` (0x5BF750)
    pub fn weapon_info_initialise() = cdecl 0x5BF750 => crate::weapon_info::initialise;
    /// `CShotInfo::Initialise()` (0x739B60)
    pub fn shot_info_initialise() = cdecl 0x739B60 => crate::views::ShotInfo::initialise_port;
    /// `CExplosion::Initialise()` (0x736A40)
    pub fn explosion_initialise() = cdecl 0x736A40 => crate::views::Explosion::initialise_port;
    /// `CProjectileInfo::Initialise()` (0x737B40)
    pub fn projectile_info_initialise() = cdecl 0x737B40 => crate::views::ProjectileInfo::initialise_port;
    /// `CBulletInfo::Initialise()` (0x735FD0)
    pub fn bullet_info_initialise() = cdecl 0x735FD0 => crate::views::BulletInfo::initialise_port;
    /// `CWeaponInfo::Shutdown()` (0x743C50)
    pub fn weapon_info_shutdown() = cdecl 0x743C50 => unported;
    /// `CShotInfo::Shutdown()` (0x739C20)
    pub fn shot_info_shutdown() = cdecl 0x739C20 => unported;
    /// `CExplosion::Shutdown()` (0x7368F0)
    pub fn explosion_shutdown() = cdecl 0x7368F0 => unported;
    /// `CProjectileInfo::Shutdown()` (0x737BC0)
    pub fn projectile_info_shutdown() = cdecl 0x737BC0 => crate::views::ProjectileInfo::shutdown_port;
    /// `CBulletInfo::Shutdown()` (0x736000)
    pub fn bullet_info_shutdown() = cdecl 0x736000 => unported;
    /// `CShotInfo::Update()` (0x739E60)
    pub fn shot_info_update() = cdecl 0x739E60 => unported;
    /// `CExplosion::Update()` (0x737620)
    pub fn explosion_update() = cdecl 0x737620 => unported;
    /// `CProjectileInfo::Update()` (0x738B20)
    pub fn projectile_info_update() = cdecl 0x738B20 => unported;
    /// `CBulletInfo::Update()` (0x7360D0)
    pub fn bullet_info_update() = cdecl 0x7360D0 => unported;
    /// `CBirds::HandleGunShot(const CVector*, const CVector*)` (0x712E40)
    pub fn birds_handle_gun_shot(a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x712E40 => unported;
    /// `CShadows::GunShotSetsOilOnFire(const CVector*, const CVector*)` (0x707550)
    pub fn shadows_gun_shot_sets_oil_on_fire(a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x707550 => unported;
    /// `FxSystem_c::SetMustCreatePrts(bool)` (0x4AAC70, thiscall)
    pub fn fx_set_must_create_prts(fx: GPtr<u8>, b: u8) = thiscall 0x4AAC70 => unported;
    /// `CWeapon::FireInstantHitFromCar(CVehicle*, bool left, bool right)` (0x73EC40, thiscall)
    pub fn fire_instant_hit_from_car(this: GPtr<u8>, veh: GPtr<u8>, left: u8, right: u8) -> u8 = thiscall 0x73EC40 => crate::weapon_fire::fire_instant_hit_from_car;
    /// `FUN_0073a280` (0x73A280, thiscall): reload loop time A of the info's anim group
    pub fn reload_loop_time_a_call(info: GPtr<u8>, flag: u32) -> u32 = thiscall 0x73A280 => reload_loop_time_a_port;
    /// `FUN_0073a2b0` (0x73A2B0, thiscall): reload loop time B
    pub fn reload_loop_time_b_call(info: GPtr<u8>, flag: u32) -> u32 = thiscall 0x73A2B0 => reload_loop_time_b_port;
    /// `CWeapon::EvaluateTargetForHeatSeekingMissile(...)` (0x73E560, ST0)
    pub fn evaluate_target_call(t: GPtr<u8>, origin: GPtr<u8>, dir: GPtr<u8>, mult: f32, planes: u8, last: GPtr<u8>) -> f64 = cdecl 0x73E560 => evaluate_target_st0;
}

use sa_world::world::hand_object::model_info;
/// `CWeapon::IsTypeMelee()` (0x73B1C0, thiscall): `GetWeaponInfo(type, 1)->fireType == MELEE`.
#[hook(addr = 0x73B1C0, conv = thiscall, name = "CWeapon::IsTypeMelee", expect = "8B 01 6A 01 50", this = "CWeapon")]
pub fn is_type_melee(this: Weapon) -> u8 {
    (get_weapon_info(this.weapon_type().read(), 1).weapon_fire().read() as u32 == 0) as u8
}

/// `CWeapon::IsType2Handed()` (0x73B1E0, thiscall): types 31, 30, 27, 25, 34, 37, 33.
#[hook(addr = 0x73B1E0, conv = thiscall, name = "CWeapon::IsType2Handed", expect = "8B 01 83 F8 1F", this = "CWeapon")]
pub fn is_type_2_handed(this: Weapon) -> u8 {
    matches!(this.weapon_type().read() as u32, 0x1F | 0x1E | 0x1B | 0x19 | 0x22 | 0x25 | 0x21) as u8
}

/// `CWeapon::IsTypeProjectile()` (0x73B210, thiscall): types 16, 39, 17, 18, 21.
#[hook(addr = 0x73B210, conv = thiscall, name = "CWeapon::IsTypeProjectile", expect = "8B 01 83 F8 10", this = "CWeapon")]
pub fn is_type_projectile(this: Weapon) -> u8 {
    matches!(this.weapon_type().read() as u32, 0x10 | 0x27 | 0x11 | 0x12 | 0x15) as u8
}

/// `CWeapon::CanBeUsedFor2Player(eWeaponType)` (0x73B240, cdecl): false for 9, 34, 35, 46 (jump table
/// 0x73B268), true otherwise.
#[hook(addr = 0x73B240, conv = cdecl, name = "CWeapon::CanBeUsedFor2Player-Static", expect = "8B 44 24 04 83 C0 F7")]
pub fn can_be_used_for_2_player(ty: i32) -> u8 {
    !matches!(ty, 9 | 34 | 35 | 46) as u8
}

/// `CWeapon::HasWeaponAmmoToBeUsed()` (0x73B2A0, thiscall): types 0..5, 8..14 and 46 always; else
/// total ammo != 0 (jump table 0x73B2CC).
#[hook(addr = 0x73B2A0, conv = thiscall, name = "CWeapon::HasWeaponAmmoToBeUsed", expect = "8B 01 83 F8 2E", this = "CWeapon")]
pub fn has_weapon_ammo_to_be_used(this: Weapon) -> u8 {
    match this.weapon_type().read() as u32 {
        0..=5 | 8..=14 | 46 => 1,
        _ => (this.total_ammo().read() != 0) as u8,
    }
}

/// `CWeapon::CanBeUsedFor2Player()` (0x73DEF0, thiscall).
#[hook(addr = 0x73DEF0, conv = thiscall, name = "CWeapon::CanBeUsedFor2Player-Method", expect = "8B 01 50 E8 48 D3 FF FF", this = "CWeapon")]
pub fn can_be_used_for_2_player_method(this: Weapon) -> u8 {
    can_be_used_for_2_player_call(this.weapon_type().read())
}

/// `CWeapon::TargetWeaponRangeMultiplier(CEntity* victim, CEntity* owner)` (0x73B380, cdecl, ST0):
/// 3.0 when the victim is (or rides, or is attached to) a vehicle that is not a bike (subclass 9);
/// for a player owner 2.0 in camera mode 0x31, 3.0 in mode 0x2D; else 1.0.
#[hook(addr = 0x73B380, conv = cdecl, name = "CWeapon::TargetWeaponRangeMultiplier", expect = "8B 54 24 04 85 D2")]
pub fn target_weapon_range_multiplier(victim: Ped, owner: GPtr<u8>) -> X87 {
    let one = X87::from_f32(1.0);
    let three = X87::from_f32(3.0);
    if victim.is_null() || owner.is_null() {
        return one;
    }
    let t = etype(victim.ptr());
    if t == 2 && victim.veh_dead_in_front_of().ptr().cast::<u32>().read() != 9 {
        return three;
    }
    if t == 3 {
        let v = victim.vehicle().get();
        if !v.is_null() && v.kind().ptr().cast::<u32>().read() != 9 {
            return three;
        }
        let a = victim.attached_to().get().downcast::<Vehicle>();
        if !a.is_null() && etype(a.ptr()) == 2 && a.kind().ptr().cast::<u32>().read() != 9 {
            return three;
        }
    }
    if etype(owner) != 3 || ped_is_player(owner) == 0 {
        return one;
    }
    let cam = usize::from(CAMERA_ACTIVE_CAM.get());
    let mode = g::<u16>(0xB6F1A8 + cam * 0x238).read();
    match mode {
        0x31 => X87::from_f32(2.0),
        0x2D => three,
        _ => one,
    }
}

/// `CWeapon::CWeapon(eWeaponType, int32 ammo)` (0x73B430, thiscall `ret 8`): total ammo clamped to
/// 99999 (signed); the clip is `min(total, info->clipSize)` (unsigned compare) when ammo != 0.
#[hook(addr = 0x73B430, conv = thiscall, name = "CWeapon::Constructor", expect = "8B 44 24 08 53", this = "CWeapon")]
pub fn constructor(this: Weapon, ty: i32, ammo: i32) -> GPtr<u8> {
    this.weapon_type().write(ty);
    this.state().write(0);
    let a = if ammo > 99_999 { 99_999 } else { ammo };
    this.total_ammo().write(a as u32);
    this.ammo_in_clip().write(0);
    if a != 0 {
        let clip = i32::from(get_weapon_info(ty, 1).ammo_clip().read() as i16) as u32;
        let total = this.total_ammo().read();
        this.ammo_in_clip().write(if total < clip { total } else { clip });
    }
    this.time_for_next_shot_ms().write(0);
    this.is_first_person_weapon_mode_selected().write_raw(0);
    this.fx_system().write(GPtr::NULL);
    this.dont_place_in_hand().write_raw(0);
    this.ptr()
}

/// The clip refill of `Reload` / `Initialise`: `min(total, clipSize)` with the owner's skill.
fn refill(this: GPtr<u8>, owner: GPtr<u8>) {
    let ty = ru(this, 0) as i32;
    let info = if owner.is_null() {
        get_weapon_info(ty, 1)
    } else {
        let s = (ped_get_weapon_skill(owner, ty) as i32) as u8;
        get_weapon_info(ru(this, 0) as i32, s)
    };
    let clip = i32::from(info.ammo_clip().read() as i16) as u32;
    let total = ru(this, 0xC);
    wu(this, 8, if total < clip { total } else { clip });
}

/// `CWeapon::Reload(CPed* owner)` (0x73AEB0, thiscall `ret 4`): with ammo left, refill the clip.
#[hook(addr = 0x73AEB0, conv = thiscall, name = "CWeapon::Reload", expect = "56 8B F1 8B 46 0C", this = "CWeapon")]
pub fn reload(this: Weapon, owner: GPtr<u8>) {
    if this.total_ammo().read() != 0 {
        refill(this.ptr(), owner);
    }
}

/// `CWeapon::StopWeaponEffect()` (0x73B360, thiscall): kills the fx unless the type is 18 (molotov).
#[hook(addr = 0x73B360, conv = thiscall, name = "CWeapon::StopWeaponEffect", expect = "56 8B F1 8B 4E 18", this = "CWeapon")]
pub fn stop_weapon_effect(this: Weapon) {
    let fx = this.fx_system().read();
    if !fx.is_null() && this.weapon_type().read() as u32 != 0x12 {
        fx_kill(fx);
        this.fx_system().write(GPtr::NULL);
    }
}

/// `CWeapon::Initialise(eWeaponType, int32 ammo, CPed* owner)` (0x73B4A0, thiscall `ret 0xC`): as the
/// constructor with the owner's skill, then `AddRef` on both weapon models; +0x14 untouched.
#[hook(addr = 0x73B4A0, conv = thiscall, name = "CWeapon::Initialise", expect = "8B 44 24 08 8B 54 24 04", this = "CWeapon")]
pub fn initialise(this: Weapon, ty: i32, ammo: i32, owner: GPtr<u8>) {
    this.weapon_type().write(ty);
    this.state().write(0);
    let a = if ammo > 99_999 { 99_999 } else { ammo };
    this.total_ammo().write(a as u32);
    this.ammo_in_clip().write(0);
    if a != 0 {
        refill(this.ptr(), owner);
    }
    this.time_for_next_shot_ms().write(0);
    let m1 = get_weapon_info(this.weapon_type().read(), 1).model_id1().read();
    let m2 = get_weapon_info(this.weapon_type().read(), 1).model_id2().read();
    if m1 != -1 {
        model_add_ref(GPtr::<u8>::cast::<sa_stream::shared::CBaseModelInfo>(model_info(m1)));
    }
    if m2 != -1 {
        model_add_ref(GPtr::<u8>::cast::<sa_stream::shared::CBaseModelInfo>(model_info(m2)));
    }
    this.fx_system().write(GPtr::NULL);
    this.dont_place_in_hand().write_raw(0);
}

/// `CWeapon::Shutdown()` (0x73A380, thiscall): `RemoveRef` on both models, then type, state, ammo,
/// clip and shot time 0.
#[hook(addr = 0x73A380, conv = thiscall, name = "CWeapon::Shutdown", expect = "56 8B F1 8B 06", this = "CWeapon")]
pub fn shutdown(this: Weapon) {
    let m1 = get_weapon_info(this.weapon_type().read(), 1).model_id1().read();
    if m1 != -1 {
        model_remove_ref(GPtr::<u8>::cast::<sa_stream::shared::CBaseModelInfo>(model_info(m1)));
    }
    let m2 = get_weapon_info(this.weapon_type().read(), 1).model_id2().read();
    if m2 != -1 {
        model_remove_ref(GPtr::<u8>::cast::<sa_stream::shared::CBaseModelInfo>(model_info(m2)));
    }
    this.weapon_type().write(0);
    this.state().write(0);
    this.total_ammo().write(0);
    this.ammo_in_clip().write(0);
    this.time_for_next_shot_ms().write(0);
}

/// `CWeapon::InitialiseWeapons()` (0x73A300): the five `Initialise`s, then both photo flags 0.
#[hook(addr = 0x73A300, conv = cdecl, name = "CWeapon::InitialiseWeapons", expect = "E8 4B 54 E8 FF")]
pub fn initialise_weapons() {
    weapon_info_initialise();
    shot_info_initialise();
    explosion_initialise();
    projectile_info_initialise();
    bullet_info_initialise();
    PHOTOGRAPH_HAS_BEEN_TAKEN.set(0);
    TAKE_PHOTO.set(0);
}

/// `CWeapon::ShutdownWeapons()` (0x73A330): the five `Shutdown`s, then
/// `ms_PelletTestCol.RemoveCollisionVolumes()` (tail jump).
#[hook(addr = 0x73A330, conv = cdecl, name = "CWeapon::ShutdownWeapons", expect = "E8 1B 99 00 00")]
pub fn shutdown_weapons() {
    weapon_info_shutdown();
    shot_info_shutdown();
    explosion_shutdown();
    projectile_info_shutdown();
    bullet_info_shutdown();
    col_model_remove_collision_volumes(GPtr::<u8>::cast::<sa_world::collision::shared::CColModel>(g(PELLET_TEST_COL)).cast::<u8>());
}

/// `CWeapon::UpdateWeapons()` (0x73A360): shot infos, explosions, projectiles, bullets.
#[hook(addr = 0x73A360, conv = cdecl, name = "CWeapon::UpdateWeapons", expect = "E8 FB FA FF FF")]
pub fn update_weapons() {
    shot_info_update();
    explosion_update();
    projectile_info_update();
    bullet_info_update();
}

/// `CWeapon::ProcessLineOfSight(const CVector& a, const CVector& b, CColPoint&, CEntity*&,
/// eWeaponType, CEntity*, bool buildings, vehicles, peds, objects, dummies, bool, bool camera)`
/// (0x73B300, cdecl, 13 arguments): `CBirds::HandleGunShot`, `CShadows::GunShotSetsOilOnFire`, then
/// `CWorld::ProcessLineOfSight(a, b, cp, e, buildings, vehicles, peds, objects, dummies, false, camera,
/// true)` (argument 11 is ignored; see-through 0 and shoot-through 1 are constants).
#[hook(addr = 0x73B300, conv = cdecl, name = "CWeapon::ProcessLineOfSight", expect = "56 8B 74 24 0C")]
#[allow(clippy::too_many_arguments)]
pub fn process_line_of_sight(a: Vehicle, b: GPtr<u8>, cp: Vector, e: GPtr<u8>, _ty: i32, _shooter: GPtr<u8>, bd: u8, vh: u8, pd: u8, ob: u8, du: u8, _a11: u8, cam: u8) -> u8 {
    birds_handle_gun_shot(a.ptr(), b);
    shadows_gun_shot_sets_oil_on_fire(a.ptr(), b);
    world_process_line_of_sight(a.ptr(), b, cp.ptr(), e, bd, vh, pd, ob, du, 0, cam, 1)
}

/// `CWeapon::EvaluateTargetForHeatSeekingMissile(CEntity* target, const CVector& origin, const
/// CVector& dir, float tolerance, bool planesPriority, CEntity* preferred)` (0x73E560, cdecl, ST0).
/// `d = |targetPos - origin|` (f32), `l = DistToLine(origin, origin + dir*250, targetPos)`; -1.0 unless
/// `l * tolerance < d`; else `sqrt(d)*0.1 + l/d`, quartered for a plane/heli (type 3/4) target with
/// `planesPriority` and again (returning) for the preferred target. The original stores `d` and `l`
/// into its own argument slots 0 and 1 (not reproduced; the callers discard them).
#[hook(addr = 0x73E560, conv = cdecl, name = "CWeapon::EvaluateTargetForHeatSeekingMissile", expect = "83 EC 18 56 8B 74 24 20")]
pub fn evaluate_target_for_heat_seeking_missile(target: Vehicle, origin: GPtr<f32>, dir: GPtr<f32>, tol: f32, planes: u8, last: GPtr<u8>) -> X87 {
    let tp = Vector::from(pos_ptr(target.ptr()));
    let mut f = Fpu::new();
    f.fld(tp.x().read());
    f.fsub_m(origin.read());
    f.fld(tp.y().read());
    f.fsub_m(origin.wrapping_index(1).read());
    f.fld(tp.z().read());
    f.fsub_m(origin.wrapping_index(2).read());
    f.fld_st(0);
    f.fmul_st(1);
    f.fld_st(2);
    f.fmul_st(3);
    f.faddp(1);
    f.fld_st(3);
    f.fmul_st(4);
    f.faddp(1);
    f.fsqrt();
    f.fstp_st(3);
    f.fstp_st(0);
    f.fstp_st(0);
    let d = f.fstp();
    let k = cf(0x437A_0000);
    let ex = x(dir.read()).fmul_m(k);
    let ey = x(dir.wrapping_index(1).read()).fmul_m(k);
    let ez = x(dir.wrapping_index(2).read()).fmul_m(k).to_f32();
    let mut end = [
        ex.fadd_m(origin.read()).to_f32(),
        ey.fadd_m(origin.wrapping_index(1).read()).to_f32(),
        x(ez).fadd_m(origin.wrapping_index(2).read()).to_f32(),
    ];
    let mut tpos = rv_bits(pos_ptr(target.ptr()), 0);
    let l = dist_to_line(origin.cast(), lp(&mut end).cast(), lp(&mut tpos).cast()).to_f32();
    let mut f = Fpu::new();
    f.fld(d);
    f.fsqrt();
    f.fmul_m(cf(0x3DCC_CCCD));
    f.fld(l);
    f.fdiv_m(d);
    f.faddp(1);
    f.fld(l);
    f.fmul_m(tol);
    f.fcomp_m(d);
    if f.jp(5) {
        return X87::from_f32(-1.0);
    }
    let mut r = f.st(0);
    if planes != 0 && etype(target.ptr()) == 2 && matches!(target.sub_kind().ptr().cast::<u32>().read(), 3 | 4) {
        r = r.fmul_m(0.25);
    }
    if !last.is_null() && target == last {
        r = r.fmul_m(0.25);
    }
    r
}

/// Phases B/C path of the `orig!` call (ST0 as f64).
pub fn evaluate_target_st0(t: GPtr<u8>, origin: GPtr<u8>, dir: GPtr<u8>, mult: f32, planes: u8, last: GPtr<u8>) -> f64 {
    evaluate_target_for_heat_seeking_missile(Vehicle::from(t), origin.cast(), dir.cast(), mult, planes, last).to_f64()
}

/// `CWeapon::PickTargetForHeatSeekingMissile(CVector origin, CVector dir, float tolerance, CEntity*
/// ignore, bool planesPriority, CEntity* preferred)` (0x73F910, cdecl): over the vehicle pool from the
/// last slot down, every used vehicle other than `ignore` with flag +0x42D & 0x40 and health > 0 is
/// evaluated from `origin + dir*5` (the original writes that point over its own `origin` argument);
/// the lowest non-negative score below the previous best (starting at 99999.9) wins.
#[hook(addr = 0x73F910, conv = cdecl, name = "CWeapon::PickTargetForHeatSeekingMissile", expect = "83 EC 14 D9 44 24 24")]
#[allow(clippy::too_many_arguments)]
pub fn pick_target_for_heat_seeking_missile(ox: f32, oy: f32, oz: f32, dx: f32, dy: f32, dz: f32, tol: f32, ignore: GPtr<u8>, planes: u8, last: GPtr<u8>) -> GPtr<u8> {
    let k = cf(0x40A0_0000);
    let mx = x(dx).fmul_m(k);
    let my = x(dy).fmul_m(k);
    let mz = x(dz).fmul_m(k).to_f32();
    let mut origin = [mx.fadd_m(ox).to_f32(), x(oy).fadd(my).to_f32(), x(oz).fadd_m(mz).to_f32()];
    let mut dir = [dx, dy, dz];
    let mut best = f32::from_bits(0x47C3_4FF3);
    let mut target = GPtr::NULL;
    let pool = g::<GPtr<u8>>(0xB74494).read();
    let mut i = ru(pool, 8);
    while i != 0 {
        let flags = rp(pool, 4);
        let slot = rb(flags, (i - 1) as isize);
        i -= 1;
        if (slot as i8) < 0 {
            continue;
        }
        let v = Vehicle::from(rp(pool, 0).byte_add((i as usize * 0xA18) as isize));
        if v.is_null() || v == ignore || !v.vehicle_flags2().byte_intersects(VehicleFlags2::VEHICLE_CAN_BE_TARGETTED_BY_HS) {
            continue;
        }
        let mut f = Fpu::new();
        f.fld(v.health().read());
        f.fcomp_m(0.0);
        if f.jne(0x41) {
            continue;
        }
        let r = st0(evaluate_target_call(v.ptr(), lp(&mut origin).cast(), lp(&mut dir).cast(), tol, planes, last));
        let mut f = Fpu::new();
        f.push(r);
        f.fcom_m(0.0);
        if f.jne(1) {
            continue;
        }
        f.fcom_m(best);
        if f.jp(5) {
            continue;
        }
        best = f.fstp();
        target = v.into();
    }
    target
}

/// `CWeapon::AddGunshell(CEntity* creator, CVector* pos, CVector2D* dir, float size)` (0x73A3E0,
/// thiscall `ret 0x10`): for an on-screen creator within 10 m of the camera (`((dz² + dx²) + dy²) <=
/// 100`, NaN passes): velocity `(dir.x*1, dir.y*1, rand()/32767*0.06*20 + 0.4)`, then an extra
/// `GetRandomNumberInRange(-20, 20)` whose result is discarded (original: one more `rand()` per
/// gunshell, CONFIRMED in the spec), a gunshell particle with (0.5, 0.5, 0.5, 1, size, 1, 1) (red
/// (0.6, 0.1, 0.1) for shotgun / spas12).
#[hook(addr = 0x73A3E0, conv = thiscall, name = "CWeapon::AddGunshell", expect = "83 EC 28 56 8B 74 24 30", this = "CWeapon")]
pub fn add_gunshell(this: Weapon, creator: GPtr<u8>, pos: GPtr<u8>, dir: GPtr<f32>, size: f32) {
    if creator.is_null() || entity_get_is_on_screen(creator.into()) == 0 {
        return;
    }
    let cp = Vector::from(pos_ptr(creator));
    let cam = cam_pos();
    let mut f = Fpu::new();
    f.fld(cam.read());
    f.fsub_m(cp.x().read());
    f.fld(cam.wrapping_index(1).read());
    f.fsub_m(cp.y().read());
    f.fld(cam.wrapping_index(2).read());
    f.fsub_m(cp.z().read());
    f.fld_st(0);
    f.fmul_st(1);
    f.fld_st(3);
    f.fmul_st(4);
    f.faddp(1);
    f.fld_st(2);
    f.fmul_st(3);
    f.faddp(1);
    f.fcomp_m(100.0);
    if !f.jne(0x41) {
        return;
    }
    let vx = x(dir.read()).fmul_m(1.0).to_f32();
    let vy = x(dir.wrapping_index(1).read()).fmul_m(1.0).to_f32();
    let r = sa_core::orig::at_site(0x73A47B, rand);
    let vz = xi(r)
        .fmul_m(f32::from_bits(0x3800_0100))
        .fmul_m(f32::from_bits(0x3D75_C28F))
        .fmul_m(20.0)
        .fadd_m(f32::from_bits(0x3ECC_CCCC))
        .to_f32();
    random_int(-20, 20);
    let mut mult = [0u32; 7];
    fx_prt_mult(lp(&mut mult).cast(), 0.5, 0.5, 0.5, 1.0, size, 1.0, 1.0);
    if matches!(this.weapon_type().read() as u32, 0x19 | 0x1B) {
        mult[0] = 0x3F19_999A;
        mult[1] = 0x3DCC_CCCD;
        mult[2] = 0x3DCC_CCCD;
    }
    let mut vel = [vx, vy, vz];
    let shell = g::<GPtr<u8>>(0xA9AE14).read();
    fx_add_particle(shell, pos, lp(&mut vel).cast(), 0.0f32.to_bits(), lp(&mut mult).cast(), (-1.0f32).to_bits(), f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
}

/// `CWeapon::DoWeaponEffect(CVector origin, CVector target)` (0x73E690, thiscall `ret 0x18`): for the
/// flamethrower (37), spray can (41) and extinguisher (42) a matrix from origin to target drives the
/// weapon's fx (created as "flamethrower" / "spraycan" / "extinguisher" at the origin of that matrix,
/// copy-parent, played, must-create, const time 1.0; or the existing one gets the matrix and const
/// time); for other types the fx is killed unless the type is 18. The original passes a stack copy of
/// the name; the port passes the `.rdata` string it copies from (same characters).
#[hook(addr = 0x73E690, conv = thiscall, name = "CWeapon::DoWeaponEffect", expect = "83 EC 2C 56 8B F1", this = "CWeapon")]
#[allow(clippy::too_many_arguments)]
pub fn do_weapon_effect(this: Weapon, ox: f32, oy: f32, oz: f32, tx: f32, ty: f32, tz: f32) {
    let name = match this.weapon_type().read() as u32 {
        0x25 => 0x872C50,
        0x29 => 0x872C44,
        0x2A => 0x872C34,
        t => {
            let fx = this.fx_system().read();
            if !fx.is_null() && t != 0x12 {
                fx_kill(fx);
                this.fx_system().write(GPtr::NULL);
            }
            return;
        }
    };
    let mut origin = [ox, oy, oz];
    let mut target = [tx, ty, tz];
    let m = rw_matrix_create();
    fx_create_mat_from_vec(g(0xA9AE00), m, lp(&mut origin).cast(), lp(&mut target).cast());
    if this.fx_system().read().is_null() {
        let mut zero = [0u32; 3];
        let fx = create_fx_system(g(0xA9AE80), g(name), lp(&mut zero).cast(), m, 0);
        this.fx_system().write(fx);
        if !fx.is_null() {
            fx_copy_parent_matrix(fx);
            fx_play(this.fx_system().read());
            fx_set_must_create_prts(this.fx_system().read(), 1);
            fx_set_const_time(this.fx_system().read(), 1, 1.0);
        }
    } else {
        fx_set_matrix(this.fx_system().read(), m);
        fx_set_const_time(this.fx_system().read(), 1, 1.0);
    }
    rw_matrix_destroy(m);
}

/// `CWeapon::FireFromCar(CVehicle* veh, bool left, bool right)` (0x73FA20, thiscall `ret 0xC`): only
/// in state 0/1 with a loaded clip; after a successful `FireInstantHitFromCar` the driver's weapon
/// audio event 0x91, ammo use (unless the infinite-ammo cheat 0x969178: clip--, and total-- for
/// 0 < total < 25000 when the vehicle is not the player's or the progress is below 100 %), state 1
/// and the next shot time (reload: state 2 and the reload time; else +1000 ms). True unless the
/// state/clip check fails.
#[hook(addr = 0x73FA20, conv = thiscall, name = "CWeapon::FireFromCar", expect = "56 8B F1 8B 46 04", this = "CWeapon")]
pub fn fire_from_car(this: Weapon, veh: Vehicle, left: u8, right: u8) -> u8 {
    let st = this.state().read() as u32;
    if (st != 0 && st != 1) || this.ammo_in_clip().read() as i32 <= 0 {
        return 0;
    }
    if fire_instant_hit_from_car(this.ptr(), veh.ptr(), left, right) == 0 {
        return 1;
    }
    let driver = veh.driver().get().ptr();
    if !driver.is_null() {
        ped_weapon_audio_add_event(driver.byte_add(0x394), 0x91);
    }
    if g::<u8>(0x969178).read() == 0 {
        let clip = this.ammo_in_clip().read() as i32;
        if clip > 0 {
            this.ammo_in_clip().write((clip - 1) as u32);
        }
        let total = this.total_ammo().read() as i32;
        if total < 25_000 && total > 0 {
            let dec = if veh.info().ptr().cast::<u8>().read() & 0xF8 != 0 {
                true
            } else {
                let mut f = Fpu::new();
                f.push(st0(stats_get_percentage_progress().to_f64()));
                f.fcomp_m(100.0);
                !f.jp(5)
            };
            if dec {
                this.total_ammo().write(this.total_ammo().read().wrapping_sub(1));
            }
        }
    }
    this.state().write(1);
    if this.ammo_in_clip().read() != 0 {
        this.time_for_next_shot_ms().write(time_ms().wrapping_add(1000));
        return 1;
    }
    if this.total_ammo().read() == 0 {
        return 1;
    }
    this.state().write(2);
    let now = time_ms();
    let info = get_weapon_info(this.weapon_type().read(), 1);
    this.time_for_next_shot_ms().write(get_weapon_reload_time_call(info.ptr()).wrapping_add(now));
    1
}

/// Phases B/C paths of the reload loop time helpers (the `orig!` calls pass the full pushed dword).
pub fn reload_loop_time_a_port(info: WeaponInfo, flag: u32) -> u32 {
    crate::weapon_info::reload_loop_time_a(info, flag as u8)
}
/// See [`reload_loop_time_a_port`].
pub fn reload_loop_time_b_port(info: WeaponInfo, flag: u32) -> u32 {
    crate::weapon_info::reload_loop_time_b(info, flag as u8)
}

/// `CTimer::m_snPreviousTimeInMilliseconds`
fn prev_time_ms() -> u32 {
    sa_core::timer::PREV_TIME_MS.get()
}

/// The ped flag the reload sound helpers get: bit 26 of `CPed` +0x46C (`and 0xFFFFFF01` keeps it).
fn ped_flag26(ped: Ped) -> u32 {
    (ped.ped_flags().read().bits() >> 26) & 0xFFFF_FF01
}

/// Plays the reload sound `ev` when `base + loop` was crossed in this frame (`loop` = AX != 0).
fn reload_sound_by_time(ped: Ped, base: u32, lp: u32, ev: i32) {
    let w = lp & 0xFFFF;
    if w == 0 {
        return;
    }
    let t = base.wrapping_add(w);
    if prev_time_ms() < t && time_ms() >= t {
        ped_weapon_audio_add_event(ped.weapon_audio().ptr(), ev);
    }
}

/// Plays the reload sound `ev` when the anim's current time passed `loop * 0.001` in this step.
fn reload_sound_by_anim(ped: Ped, assoc: AnimBlendAssociation, lp: u32, ev: i32) {
    let mut f = Fpu::new();
    f.fild((lp & 0xFFFF) as i32);
    f.fmul_m(f32::from_bits(0x3A83_126F));
    f.fcom_m(assoc.current_time().read());
    if f.jp(0x41) {
        return;
    }
    f.fld(assoc.time_step().read());
    f.fsubr_m(assoc.current_time().read());
    f.fcomp_st(1);
    if !f.jp(5) {
        ped_weapon_audio_add_event(ped.weapon_audio().ptr(), ev);
    }
}

/// `CWeapon::Update(CPed* owner)` (0x73DB40, thiscall `ret 4`): the weapon state machine (jump table
/// 0x73DEDC). Firing (1): the shotgun/spas12 pump sounds 0x92/0x93 at the reload loop times after the
/// shot, then (shot time over) state 0, or 3 for a non-melee weapon without ammo. Reloading (2):
/// with the anim flag (bit 12) and no player override the reload anim (0xE2, else the crouch reload
/// anim) drives the sounds and ends the reload at 90 % (or a gun task without anim ends it now);
/// otherwise the sounds follow the reload time; when the shot time is over `Reload(owner)` and state 0.
/// State 4 → 0. The fx is killed (not for the molotov) except on the firing path.
#[hook(addr = 0x73DB40, conv = thiscall, name = "CWeapon::Update", expect = "53 55 56 57 8B 7C 24 14", this = "CWeapon")]
pub fn update(this: Weapon, ped: Ped) {
    let ty = this.weapon_type().read();
    let info = if ped.is_null() {
        get_weapon_info(ty, 1)
    } else {
        let sk = (ped_get_weapon_skill(ped.ptr(), ty) as i32) as u8;
        get_weapon_info(this.weapon_type().read(), sk)
    };
    match this.state().read() as u32 {
        1 => {
            if !ped.is_null() && matches!(this.weapon_type().read() as u32, 0x1B | 0x19) {
                let a = reload_loop_time_a_call(info.ptr(), ped_flag26(ped));
                reload_sound_by_time(ped, this.time_for_next_shot_ms().read(), a, 0x92);
                let b = reload_loop_time_b_call(info.ptr(), ped_flag26(ped));
                reload_sound_by_time(ped, this.time_for_next_shot_ms().read(), b, 0x93);
            }
            if time_ms() <= this.time_for_next_shot_ms().read() {
                return;
            }
            if info.weapon_fire().read() as u32 != 0 && this.total_ammo().read() == 0 {
                this.state().write(3);
            } else {
                this.state().write(0);
            }
            return;
        }
        2 => {
            if !ped.is_null() && (this.weapon_type().read()) < 0x2F {
                update_reload(this.ptr(), ped, info);
            }
            if time_ms() > this.time_for_next_shot_ms().read() {
                reload_call(this, ped.ptr());
                this.state().write(0);
            }
        }
        4 => this.state().write(0),
        _ => {}
    }
    let fx = this.fx_system().read();
    if !fx.is_null() && this.weapon_type().read() as u32 != 0x12 {
        fx_kill(fx);
        this.fx_system().write(GPtr::NULL);
    }
}

/// The reloading branch of [`update`] (0x73DC75..0x73DE9C).
fn update_reload(this: GPtr<u8>, ped: Ped, info: WeaponInfo) {
    let anim_reload = (info.flags().read().bits() >> 12) & 1 != 0;
    let player_override = anim_reload && {
        let focus = usize::from(g::<u8>(0xB7CD74).read());
        g::<u8>(0xB7CEE5 + focus * 0x190).read() != 0 && ped_is_player(ped.ptr()) != 0
    };
    if anim_reload && !player_override {
        let id = if (info.flags().read().bits() >> 12) & 1 != 0 { 0xE2 } else { 0 };
        let mut assoc = AnimBlendAssociation::from(clump_get_association(ped.rw_object().read(), id));
        if assoc.is_null() {
            let crouch = get_crouch_reload_animation_id_call(info);
            assoc = AnimBlendAssociation::from(clump_get_association(ped.rw_object().read(), crouch));
        }
        let has_gun_task = !intel_get_task_use_gun(ped.intelligence().read()).is_null();
        if !assoc.is_null() {
            let a = reload_loop_time_a_call(info.ptr(), ped_flag26(ped));
            reload_sound_by_anim(ped, assoc, a, 0x92);
            let b = reload_loop_time_b_call(info.ptr(), ped_flag26(ped));
            reload_sound_by_anim(ped, assoc, b, 0x93);
            let now = time_ms();
            if now > ru(this, 0x10) {
                let hier = assoc.hierarchy().get();
                let mut f = Fpu::new();
                f.fld(hier.total_time().read());
                f.fdivr_m(assoc.current_time().read());
                f.fcomp_m(f32::from_bits(0x3F66_6666));
                if !f.jp(5) {
                    wu(this, 0x10, now);
                }
            }
            return;
        }
        if has_gun_task {
            let now = time_ms();
            if now > ru(this, 0x10) {
                wu(this, 0x10, now);
            }
            return;
        }
    }
    let rt = crate::weapon::get_weapon_reload_time_call(info.ptr());
    let base = ru(this, 0x10).wrapping_sub(rt);
    let a = reload_loop_time_a_call(info.ptr(), ped_flag26(ped));
    reload_sound_by_time(ped, base, a, 0x92);
    let b = reload_loop_time_b_call(info.ptr(), ped_flag26(ped));
    reload_sound_by_time(ped, base, b, 0x93);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_IS_TYPE_MELEE,
    HOOK_IS_TYPE_2_HANDED,
    HOOK_IS_TYPE_PROJECTILE,
    HOOK_CAN_BE_USED_FOR_2_PLAYER,
    HOOK_HAS_WEAPON_AMMO_TO_BE_USED,
    HOOK_CAN_BE_USED_FOR_2_PLAYER_METHOD,
    HOOK_TARGET_WEAPON_RANGE_MULTIPLIER,
    HOOK_CONSTRUCTOR,
    HOOK_RELOAD,
    HOOK_STOP_WEAPON_EFFECT,
    HOOK_INITIALISE,
    HOOK_SHUTDOWN,
    HOOK_INITIALISE_WEAPONS,
    HOOK_SHUTDOWN_WEAPONS,
    HOOK_UPDATE_WEAPONS,
    HOOK_PROCESS_LINE_OF_SIGHT,
    HOOK_EVALUATE_TARGET_FOR_HEAT_SEEKING_MISSILE,
    HOOK_PICK_TARGET_FOR_HEAT_SEEKING_MISSILE,
    HOOK_ADD_GUNSHELL,
    HOOK_DO_WEAPON_EFFECT,
    HOOK_FIRE_FROM_CAR,
    HOOK_UPDATE,
];
