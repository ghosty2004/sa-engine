//! PORT-WEAPON-2 module `weapon_impact` (see `docs/arch/weapon-ped-port.md`, pass 2): `CWeapon`'s damage
//! event and bullet impact. Ported from the 1.0 US bytes (gta-reversed `Weapon.cpp` and
//! `docs/re/specs/WEAPON/CWeapon.deviations.md` as reading aids; the EXE wins).
//!
//! Event and calculator objects the original builds on its stack are built in Rust locals through the
//! original constructors/destructors (`orig!`), in the original order. The SEH frames (`fs:[0]`, the
//! state byte) are not reproduced (stack-only).

use sa_world::views::ObjectData;
use sa_anim::views::AnimBlendAssociation;
use sa_core::view::View;
use sa_world::views::Weapon;
use sa_core::views::Vector;
use sa_core::views::PhysicalFlags;
use sa_core::views::Physical;
use sa_world::views::Ped;
use sa_world::views::ColPoint;
use sa_anim::views::AnimFlags;
use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::mem::GlobalDesc;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::input::CAMERA_ACTIVE_CAM;

/// No module globals of its own (the WEAPON arrays are declared by their owning modules).
pub const GLOBALS: &[GlobalDesc] = &[];

/// `CPed::m_fHealth`
const PED_HEALTH: isize = 0x540;
/// `CPed::m_pIntelligence`
const PED_INTEL: isize = 0x47C;
/// `CPed` flag dword 0x46C (bit 8 = `bInVehicle`)
const PED_FLAGS: isize = 0x46C;
/// `CEntity::m_pRwClump`
const CLUMP: isize = 0x18;

/// `sizeof(CPedDamageResponseCalculator)`
const CALC_SIZE: usize = 0x14;
/// `sizeof(CEventDamage)`
const EVENT_DAMAGE_SIZE: usize = 0x44;

pub use crate::bindings::audio_report_bullet_hit;
pub use sa_world::bindings::col_lighting_get_current as get_current_lighting;
pub use crate::bindings::fx_add_tyre_burst;
pub use crate::bindings::pad_start_shake_distance;
pub use sa_anim::bindings::assoc_set_current_time;
pub use sa_input::bindings::get_pad as pad_get_pad;
pub use sa_core::bindings::ped_is_alive;
pub use sa_world::bindings::stats_increment_stat;
pub use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
pub use sa_core::bindings::tm_get_simplest_active_task as task_manager_get_simplest_active_task;
pub use sa_core::bindings::vector_magnitude as magnitude;
pub use sa_core::bindings::vector_normalise as normalise;
pub use sa_stream::bindings::ped_is_player;
pub use sa_world::bindings::add_animation;
pub use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association_flags;
pub use sa_world::bindings::damage_calc_dtor as calc_dtor;
pub use sa_world::bindings::entity_get_is_static;
pub use sa_world::bindings::event_damage_affects_ped;
pub use sa_world::bindings::event_damage_dtor;
pub use sa_world::bindings::event_vehicle_damage_dtor;
pub use sa_world::bindings::get_stat_value as stats_get_stat_value;
pub use sa_world::bindings::localisation_blood;
pub use sa_world::bindings::localisation_kicking_when_down;
pub use sa_world::bindings::min_f as min_f32;
pub use sa_world::bindings::ped_groups_are_in_same_group as are_in_same_group;
pub use sa_world::bindings::physical_add_to_moving_list;
pub use sa_world::bindings::report_crime;
pub use sa_world::bindings::vector_scale;
pub use sa_world::bindings::vector_sub;
pub use crate::bindings::fx_add_bullet_impact;
pub use crate::bindings::glass_was_hit_by_bullet;
pub use sa_core::bindings::clump_get_association;
pub use sa_world::bindings::anim_blend_animation as blend_animation;
pub use sa_world::bindings::apply_force as physical_apply_force;
pub use sa_world::bindings::camera_is_sphere_visible;
pub use sa_world::bindings::damage_calc_compute_damage_response as calc_compute_damage_response;
pub use sa_world::bindings::damage_calc_ctor as calc_ctor;
pub use sa_world::bindings::damage_compute_damage_anim as event_damage_compute_damage_anim;
pub use sa_world::bindings::damage_compute_death_anim as event_damage_compute_death_anim;
pub use sa_world::bindings::event_damage_ctor;
pub use sa_world::bindings::event_group_add;
pub use sa_world::bindings::fx_add_blood;
pub use crate::bindings::generate_damage_event as generate_damage_event_call;
pub use sa_world::bindings::get_local_direction as ped_get_local_direction;
pub use sa_world::bindings::object_damage;
pub use sa_world::bindings::ped_get_weapon_skill as ped_get_weapon_skill_current;
pub use sa_world::bindings::vehicle_inflict_damage;
pub use sa_core::bindings::find_player_ped;
pub use sa_world::bindings::event_vehicle_damage_weapon_ctor;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10, thiscall)
    pub fn task_get_type(task: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CBulletTraces::AddTrace(const CVector* from, const CVector* to, eWeaponType, CEntity*)` (0x726AF0)
    pub fn bullet_traces_add_trace(from: GPtr<u8>, to: GPtr<u8>, ty: i32, e: GPtr<u8>) = cdecl 0x726AF0 => unported;
    /// `CStats::UpdateStatsWhenWeaponHit(eWeaponType)` (0x55CEB0)
    pub fn stats_update_when_weapon_hit(ty: i32) = cdecl 0x55CEB0 => unported;
    /// `CVehicle::BurstTyre(uint8 component, bool)` (vtable slot 0xB0, thiscall); the component dword is
    /// pushed with the stale upper bytes of the stack slot it was stored in
    pub fn vehicle_burst_tyre(veh: GPtr<u8>, component: u32, b: u8) -> u8 = thiscall vslot 0xB0 => unported;
    /// `CEntity::SetIsStatic(bool)` (vtable slot 0x10, thiscall)
    pub fn entity_set_is_static(e: GPtr<u8>, b: u8) = thiscall vslot 0x10 => unported;
}

/// CRT `_CIasin` (0x821E70): ST0 in, ST0 out (`sa_core::orig::x87_unary`; unported in phases B/C).
pub(crate) fn ci_asin(v: X87) -> X87 {
    st0(sa_core::orig::x87_unary(0x821E70, v.to_f64()))
}

/// `Fx_c g_fx`
const G_FX: usize = 0xA9AE00;
/// `CAudioEngine AudioEngine`
const AUDIO_ENGINE: usize = 0xB6BC90;
/// `CCamera TheCamera`
const THE_CAMERA: usize = 0xB6F028;
/// `CVehicle` passengers (`CPed* [8]`), driver at 0x460, count byte at 0x488
const VEH_DRIVER: isize = 0x460;
const VEH_PASSENGERS: isize = 0x464;
const VEH_NUM_PASSENGERS: isize = 0x488;

/// `ped->m_fHealth` compared with 0.0 (`fld; fcomp [0x858B50]; fnstsw ax`).
fn health_cmp(ped: GPtr<u8>) -> Fpu {
    let mut f = Fpu::new();
    f.fld(rf(ped, PED_HEALTH));
    f.fcomp_m(0.0);
    f
}

/// `CWeapon::GenerateDamageEvent(CPed* victim, CEntity* creator, eWeaponType type, int32 damage,
/// ePedPieceTypes piece, uint8 direction)` (0x73A530, cdecl, AL result).
///
/// Builds a `CPedDamageResponseCalculator(creator, (float)damage, type, piece, false)` and a
/// `CEventDamage(creator, now, type, piece, direction, false, victim.bInVehicle)` on the stack, then:
/// - a victim with `health <= 0` (C0 or C3 alone), `Blood() && KickingWhenDown()` and a simplest active
///   task of type 0xDA: blend anim 0x27 (when an association with flag 0x800 exists) or 0x24 (group 0,
///   delta 8.0); on success `SetCurrentTime(0)` and `flags = (flags & 0xFFF7) | 1`; result true;
/// - a dead victim (`!IsAlive`): result true, nothing else;
/// - `!AffectsPed(victim)`: result false;
/// - else: `ReportCrime(2, victim, creator)` when the creator is player 0's ped; `ComputeDamageResponse(victim,
///   event.response, true)`; for melee (see below) and a victim not in a vehicle the death (`health <= 0`)
///   or damage anim; anim ids 0x1C..0x1F: the association (added when missing) gets blend 0, delta and
///   speed and time 0; 0xBF nothing; 0xC0 result false; others `BlendAnimation(group, id, delta)` (its
///   result used without a null check) gets the speed; ids other than 0xBF/0xC0 set event bit 0x400.
///   Event bit 0x1000 = creator is a ped whose active task is 0x403, or the type is 0x17. The event
///   goes to the victim's event group unless the victim is in a vehicle, alive (`health > 0`) and its
///   active task is 0x3FE.
///
/// Kept original (CWeapon.deviations.md): `GetWeaponInfo(type, 1)->m_nWeaponFire` is read for every
/// type (gr with fix-bugs skips it for non-weapon types); melee = `fire == 0 || (type == 0x36 && creator
/// is an object)`, then `!bInVehicle`. The upper EAX bits of the result are the calculator destructor's
/// (callers read AL); here they are 0.
#[hook(addr = 0x73A530, conv = cdecl, name = "CWeapon::GenerateDamageEvent", expect = "6A FF 68 10 8E 84 00")]
pub fn generate_damage_event(victim: Physical, creator: GPtr<u8>, ty: i32, damage: i32, piece: i32, dir: u32) -> u8 {
    let mut result: u8 = 1;
    let mut calc = [0u32; CALC_SIZE / 4];
    let mut ev = [0u32; EVENT_DAMAGE_SIZE / 4];
    let calc_p: GPtr<u8> = lp(&mut calc).cast();
    let ev_p: GPtr<u8> = lp(&mut ev).cast();
    calc_ctor(calc_p, creator.addr() as u32, (xi(damage).to_f32()).to_bits(), ty as u32, piece as u32, 0);
    let in_veh = (ru(victim.ptr(), PED_FLAGS) >> 8) & 0xFFFF_FF01;
    event_damage_ctor(ev_p, creator, time_ms(), ty as u32, piece as u32, dir, 0, in_veh);

    let tm = |ped: GPtr<u8>| rp(ped, PED_INTEL).byte_add(4);
    'body: {
        if !health_cmp(victim.ptr()).jp(0x41)
            && localisation_blood() != 0
            && localisation_kicking_when_down() != 0
            && !task_manager_get_simplest_active_task(tm(victim.ptr())).is_null()
            && task_get_type(task_manager_get_simplest_active_task(tm(victim.ptr()))) == 0xDA
        {
            let id = if clump_get_first_association_flags(rp(victim.ptr(), CLUMP), 0x800).is_null() { 0x24 } else { 0x27 };
            let a = AnimBlendAssociation::from(blend_animation(rp(victim.ptr(), CLUMP), 0, id, f32::from_bits(0x4100_0000)));
            if !a.is_null() {
                assoc_set_current_time(a.ptr(), 0.0);
                a.flags().write(AnimFlags::from_bits_retain((a.flags().read().bits() & 0xFFF7) | 1));
            }
            break 'body;
        }
        if ped_is_alive(victim.ptr()) as u8 == 0 {
            break 'body;
        }
        if event_damage_affects_ped(ev_p, victim.ptr()) == 0 {
            event_damage_dtor(ev_p);
            calc_dtor(calc_p);
            return 0;
        }
        if creator == find_player_ped(-1) {
            report_crime(2, victim.ptr(), creator);
        }
        calc_compute_damage_response(calc_p, victim.ptr(), ev_p.byte_add(0x38), 1);
        let fire = get_weapon_info(ty, 1).weapon_fire().read() as u32;
        let melee = fire == 0 || (ty == 0x36 && !creator.is_null() && etype(creator) == 4);
        if melee && ru(victim.ptr(), PED_FLAGS) & 0x100 == 0 {
            if health_cmp(victim.ptr()).jp(0x41) {
                event_damage_compute_damage_anim(ev_p, victim.ptr(), 1);
            } else {
                event_damage_compute_death_anim(ev_p, victim.ptr(), 1);
            }
            let id = ru(ev_p, 0x2C);
            if (0x1C..=0x1F).contains(&(id as i32)) {
                let mut a = AnimBlendAssociation::from(clump_get_association(rp(victim.ptr(), CLUMP), id));
                if a.is_null() {
                    a = AnimBlendAssociation::from(add_animation(rp(victim.ptr(), CLUMP), ru(ev_p, 0x28), ru(ev_p, 0x2C)));
                }
                a.blend_amount().write(0.0);
                a.blend_delta().write(f32::from_bits(ru(ev_p, 0x30)));
                a.speed().write(f32::from_bits(ru(ev_p, 0x34)));
                assoc_set_current_time(a.ptr(), 0.0);
                wb(ev_p, 0x25, rb(ev_p, 0x25) | 4);
            } else if id == 0xBF {
            } else if id == 0xC0 {
                result = 0;
            } else {
                let a = AnimBlendAssociation::from(blend_animation(rp(victim.ptr(), CLUMP), ru(ev_p, 0x28), id, f32::from_bits(ru(ev_p, 0x30))));
                a.speed().write(f32::from_bits(ru(ev_p, 0x34)));
                wb(ev_p, 0x25, rb(ev_p, 0x25) | 4);
            }
        }
        let mut bl = false;
        if !creator.is_null() && etype(creator) == 3 {
            let t = task_manager_get_active_task(tm(creator));
            bl = (!t.is_null() && task_get_type(t) == 0x403) || ty == 0x17;
        }
        let al = rb(ev_p, 0x25);
        wb(ev_p, 0x25, (al & !0x10) | (u8::from(bl) << 4));
        if ru(victim.ptr(), PED_FLAGS) & 0x100 != 0
            && !health_cmp(victim.ptr()).jne(0x41)
            && !task_manager_get_active_task(tm(victim.ptr())).is_null()
            && task_get_type(task_manager_get_active_task(tm(victim.ptr()))) == 0x3FE
        {
            break 'body;
        }
        event_group_add(rp(victim.ptr(), PED_INTEL).byte_add(0x68), ev_p, 0);
    }
    event_damage_dtor(ev_p);
    calc_dtor(calc_p);
    result
}

/// `(dir . normal)` of the bullet against the hit normal and, when negative, the audio report: `dir =
/// normalise(end - start)` (each component stored as f32), `dot = (dir.z*n.z + dir.y*n.y) + dir.x*n.x`
/// in x87, compared unrounded with 0 (C0 alone), the angle `asin(-(float)dot) * 57.295776f`.
fn report_hit_angle(victim: Physical, cp: ColPoint, start: Vector, end: Vector) {
    let mut dir = [
        x(end.x().read()).fsub_m(start.x().read()).to_f32(),
        x(end.y().read()).fsub_m(start.y().read()).to_f32(),
        x(end.z().read()).fsub_m(start.z().read()).to_f32(),
    ];
    normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut dir).cast()));
    let dot = x(dir[2])
        .fmul_m(cp.normal().z().read())
        .fadd(x(dir[1]).fmul_m(cp.normal().y().read()))
        .fadd(x(dir[0]).fmul_m(cp.normal().x().read()));
    let mut f = Fpu::new();
    f.push(dot);
    f.fcomp_m(0.0);
    if f.jp(5) {
        return;
    }
    let angle = ci_asin(x(dot.to_f32()).fchs()).fmul_m(cf(0x4265_2EE0)).to_f32();
    audio_report_bullet_hit(g(AUDIO_ENGINE), victim.ptr(), u32::from(cp.surface_type_b().read()), cp.ptr(), angle);
}

/// `if (TheCamera.IsSphereVisible(cp.pos, 1.0)) g_fx.AddBulletImpact(cp.pos, cp.normal, cp.surfaceB,
/// amount, GetCurrentLighting(cp.lightingB, 0.5))`.
fn bullet_impact_fx(cp: ColPoint, amount: u8) {
    if camera_is_sphere_visible(g(THE_CAMERA), cp.ptr(), 1.0) == 0 {
        return;
    }
    let l = st0(get_current_lighting(u32::from(cp.lighting_b().ptr().cast::<u8>().read()) as u8, 0.5).to_f64()).to_f32();
    fx_add_bullet_impact(g(G_FX), cp.ptr(), cp.normal().ptr(), u32::from(cp.surface_type_b().read()), u32::from(amount), l);
}

/// `ApplyForce(normal * f, cp.pos - victim.pos, true)` through the original vector helpers (0x40FE60,
/// 0x40FE90) in the original call order.
fn push_at_hit(victim: Physical, cp: ColPoint, f: f32) {
    let mut pt = [0f32; 3];
    let ptp = vector_sub(lp(&mut pt).cast(), cp.ptr(), pos_ptr(victim.ptr()));
    let mut fv = [0f32; 3];
    let fvp = vector_scale(lp(&mut fv).cast(), f, cp.normal().ptr());
    let a = rv_bits(ptp, 0);
    let b = rv_bits(fvp, 0);
    physical_apply_force(victim.ptr(), sa_math::vector::CVector::new(f32::from_bits(b[0]), f32::from_bits(b[1]), f32::from_bits(b[2])), sa_math::vector::CVector::new(f32::from_bits(a[0]), f32::from_bits(a[1]), f32::from_bits(a[2])), 1);
}

/// A `CEventVehicleDamageWeapon(veh, firedBy, type)` on the stack, added to `ped`'s event group, then
/// destroyed as the original does (vtable 0x86D640 stored, base destructor 0x4B1990).
fn vehicle_damage_event(ped: GPtr<u8>, veh: GPtr<u8>, fired_by: Ped, ty: i32) {
    let mut ev = [0u32; 8];
    let evp: GPtr<u8> = lp(&mut ev).cast();
    event_vehicle_damage_weapon_ctor(evp, veh, fired_by.ptr(), ty);
    event_group_add(rp(ped, PED_INTEL).byte_add(0x68), evp, 0);
    wu(evp, 0, 0x86D640);
    event_vehicle_damage_dtor(evp);
}

/// Replaces the low byte of a stack word (`mov byte ptr [slot], r8`).
fn set_low(slot: &mut u32, b: u8) {
    *slot = (*slot & 0xFFFF_FF00) | u32::from(b);
}

/// `x87 compare of [p+off] with 0.0; test ah, 0x41; jne` not taken: the value is > 0.
fn gt0(p: GPtr<u8>, off: isize) -> bool {
    let mut f = Fpu::new();
    f.fld(rf(p, off));
    f.fcomp_m(0.0);
    !f.jne(0x41)
}

/// `CWeapon::DoBulletImpact(CEntity* firedBy, CEntity* victim, const CVector* start, const CVector* end,
/// const CColPoint* cp, int32 incrementalHit)` (0x73B550, thiscall, `ret 0x18`). Follows the bytes:
///
/// - info = `GetWeaponInfo(type, 1)`, or with the ped's current skill for a ped shooter; a player shooter
///   (`firedByPlayer`) reports crime 1 (before the victim null test);
/// - no victim: `AddTrace(start, end, type, firedBy)`, then the shake;
/// - else `AddTrace(incrementalHit ? start + (cp.pos - start)*0.4f : start, cp.pos, type, firedBy)`
///   (x87: dz, dy unrounded and dx rounded before the products, each product stored as f32);
/// - stats (kept original, the `#else` form of gr's FIX_BUGS block): entered iff `(firedByPlayer &&
///   victim != firedBy) || (firedBy->status bits 0xF8) == 0` (firedBy read without a null check); victim
///   type 3/2/4: `IncrementStat(0x80, 1)` unless `GetStatValue(0x7E) < GetStatValue(0x80)`; types
///   0x16..0x20 with a ped shooter: target = `firedBy->+0x71C` or the victim; hit counts when (ped)
///   health > 0, (vehicle) health > 0 and status != 5, (object) health > 0, damage effect != 0 and
///   info->colDamageMultiplier >= 0.5; vehicles then need `bCanBeDamaged` and not `bBulletProof`, and
///   on wheel pieces 13..16 a successful `BurstTyre(piece, true)` (called during the test, as gr); a ped
///   target in the shooter's group never counts; then `UpdateStatsWhenWeaponHit(type)`;
/// - ped victim: firedBy dereferenced without a null check; same ped type (not 4/5) and a non-player
///   shooter, or `victim == firedBy`: return at once (no shake). Else for `incrementalHit <= 0`: the hit
///   angle report, damage `info->damage` (times `-incrementalHit` when negative), 150 for a player
///   within 1.0 of the victim without `bNoCriticalHits` and not types 0x19/0x1B, then
///   `GenerateDamageEvent(victim, firedBy, type, damage, cp.pieceB, GetLocalDirection(start - pos))`
///   decides the blood (else blood = true); player crime 4; with `Blood()` and blood:
///   `AddBlood(cp.pos, cp.normal, piece 9 ? (health < 0 ? 0x20 : 0x10) : (incrementalHit ? 4 : 8),
///   victim->+0x12C)`;
/// - other victims: `WasGlassHitByBullet(victim, cp.pos)`; impact amount `incrementalHit ? 2 : 8`;
///   objects: fx; damage effect >= 200: `ObjectDamage(gunBreakMode 1: 151, 2: 151*smashMult, else 50)`;
///   else (no `bDisableCollisionForce`, colDamageMultiplier < 99.9): un-static (uproot <= 0), push
///   with `normal * f` (f = -2, or -0.2 with flags 0xA0, times 0.2 when incremental) at `cp.pos - pos`,
///   and then ALSO `ObjectDamage(50)` (original; gr calls ObjectDamage only for effect >= 200);
///   vehicles: wheel pieces 13..16 burst the tyre, tyre-burst fx, and with a ped shooter a
///   `CEventVehicleDamageWeapon` to the driver and every passenger slot below the count; else
///   `InflictDamage(firedBy, type, damage (doubled for a player in camera mode 0x31), cp.pos)`, fx and,
///   unless the load monitor level >= 2, `ApplyForce(normal * (min(1, mass*0.001) * f), cp.pos - pos)`
///   (f = -20 for 24/38, -4 for 25/27, else -10); buildings: fx and the player's last building model;
///   then for `incrementalHit <= 0` the hit angle report;
/// - shake: a ped shooter of ped type 0/1 shakes its pad by the distance to player 0
///   (`StartShake_Distance(240, 128, p3.x, p2.y, p1.z)` over three `FindPlayerPed` calls).
///
/// Stack-only, not reproduced: the original keeps temporaries in its own argument slots (firedBy, victim,
/// start, end, incrementalHit) and the `CVector2D` for `GetLocalDirection` over its `firedByPlayer`
/// local (not read afterwards on that path). The words pushed from argument slots (the `BurstTyre`
/// component) are reproduced with their stale upper bytes. The SEH frame is not built.
#[hook(addr = 0x73B550, conv = thiscall, name = "CWeapon::DoBulletImpact", expect = "6A FF 68 50 8E 84 00", this = "CWeapon")]
pub fn do_bullet_impact(this: Weapon, fired_by: Ped, victim: Physical, start: Vector, end: Vector, cp: ColPoint, inc_hit: i32) {
    // the firedBy / victim argument slots, reused by the original as temporaries
    let mut s4 = fired_by.ptr().addr() as u32;
    let mut s8 = victim.ptr().addr() as u32;
    let ty = || this.weapon_type().read();
    let mut wi = get_weapon_info(ty(), 1);
    if !fired_by.is_null() && etype(fired_by.ptr()) == 3 {
        let skill = (ped_get_weapon_skill_current(fired_by.ptr()) as u32) as u8;
        wi = get_weapon_info(ty(), skill);
    }
    let mut fired_by_player = GPtr::<u8>::NULL;
    if !fired_by.is_null() && etype(fired_by.ptr()) == 3 && ped_is_player(fired_by.ptr()) != 0 {
        fired_by_player = fired_by.ptr();
        report_crime(1, victim.ptr(), fired_by.ptr());
    }
    'shake: {
        if victim.is_null() {
            bullet_traces_add_trace(start.ptr(), end.ptr(), ty(), fired_by.ptr());
            break 'shake;
        }
        let mut from = rv(start.ptr(), 0);
        if inc_hit != 0 {
            let k = cf(0x3ECC_CCCD);
            let mut f = Fpu::new();
            f.fld(cp.point().z().read());
            f.fsub_m(start.z().read());
            f.fld(cp.point().y().read());
            f.fsub_m(start.y().read());
            f.fld(cp.point().x().read());
            f.fsub_m(start.x().read());
            let dx = f.fstp();
            f.fxch(1);
            f.fmul_m(k);
            let pz = f.fstp();
            s4 = pz.to_bits();
            f.fmul_m(k);
            let py = f.fstp();
            s8 = py.to_bits();
            let px = x(dx).fmul_m(k).to_f32();
            let z = x(pz).fadd_m(start.z().read()).to_f32();
            let y = x(py).fadd_m(start.y().read()).to_f32();
            let xx = x(px).fadd_m(start.x().read()).to_f32();
            from = [xx, y, z];
        }
        bullet_traces_add_trace(lp(&mut from).cast(), cp.ptr(), ty(), fired_by.ptr());

        if (!fired_by_player.is_null() && victim != fired_by.ptr()) || fired_by.info().ptr().cast::<u8>().read() & 0xF8 == 0 {
            if matches!(etype(victim.ptr()), 2..=4) {
                let a = st0(stats_get_stat_value(0x80)).to_f32();
                s4 = a.to_bits();
                let mut f = Fpu::new();
                f.push(st0(stats_get_stat_value(0x7E)));
                f.fcomp_m(a);
                if f.ah() & 1 == 0 {
                    stats_increment_stat(0x80, 1.0);
                }
            }
            'stats: {
                if !(0x16..=0x20).contains(&ty()) {
                    break 'stats;
                }
                set_low(&mut s4, 0);
                if etype(fired_by.ptr()) != 3 {
                    break 'stats;
                }
                let mut t = fired_by.targeted_object().get().downcast::<Physical>();
                if t.is_null() {
                    t = victim;
                }
                let cl = t.info().ptr().cast::<u8>().read();
                let dl = cl & 7;
                let counts = (dl == 3 && gt0(t.ptr(), PED_HEALTH))
                    || (dl == 2 && gt0(t.ptr(), 0x4C0) && cl & 0xF8 != 0x28)
                    || (dl == 4 && gt0(t.ptr(), 0x154) && rb(t.ptr(), 0x144) != 0 && {
                        let mut f = Fpu::new();
                        f.fld(rf(rp(t.ptr(), 0x160), 0x18));
                        f.fcomp_m(0.5);
                        f.ah() & 1 == 0
                    });
                if counts {
                    set_low(&mut s4, 1);
                }
                if dl == 2 {
                    if rb(t.ptr(), 0x42A) & 0x20 == 0 || t.physical_flags().read().contains(PhysicalFlags::BULLET_PROOF) {
                        set_low(&mut s4, 0);
                    }
                    let piece = cp.piece_type_b().read();
                    if (0xD..=0x10).contains(&piece) {
                        set_low(&mut s8, piece);
                        if vehicle_burst_tyre(t.ptr(), s8, 1) == 0 {
                            set_low(&mut s4, 0);
                        }
                    }
                }
                if etype(t.ptr()) == 3 && are_in_same_group(t.ptr(), fired_by.ptr()) != 0 {
                    break 'stats;
                }
                if s4 as u8 != 0 {
                    stats_update_when_weapon_hit(ty());
                }
            }
        }

        if etype(victim.ptr()) == 3 {
            let mut same = GPtr::<u8>::NULL;
            if etype(fired_by.ptr()) == 3 {
                same = fired_by.ptr();
                let pt = fired_by.ped_type().read() as u32;
                if pt == ru(victim.ptr(), 0x598) && pt != 4 && pt != 5 && ped_is_player(fired_by.ptr()) == 0 {
                    return;
                }
            }
            if victim == same {
                return;
            }
            set_low(&mut s4, 1);
            if inc_hit <= 0 {
                report_hit_angle(victim, cp, start, end);
                let p = rv(pos_ptr(victim.ptr()), 0);
                let mut v2 = [x(start.x().read()).fsub_m(p[0]).to_f32(), x(start.y().read()).fsub_m(p[1]).to_f32()];
                let dir = ped_get_local_direction(victim.ptr(), GPtr::<u8>::cast::<f32>(lp(&mut v2).cast())) as u32;
                let mut dmg = i32::from(wi.damage().read() as i16);
                if inc_hit < 0 {
                    dmg = dmg.wrapping_mul(inc_hit).wrapping_neg();
                }
                if etype(fired_by.ptr()) == 3 && ped_is_player(fired_by.ptr()) != 0 {
                    let mut d = [0f32; 3];
                    let dp = vector_sub(lp(&mut d).cast(), pos_ptr(victim.ptr()), start.ptr());
                    let mut f = Fpu::new();
                    f.push(st0(magnitude(dp.cast::<u32>())));
                    f.fcomp_m(1.0);
                    if !f.jp(5) && ru(victim.ptr(), 0x470) & 0x1000 == 0 && ty() != 0x19 && ty() != 0x1B {
                        dmg = 0x96;
                    }
                }
                let r = generate_damage_event_call(victim, fired_by.ptr(), ty(), dmg, i32::from(cp.piece_type_b().read()), dir);
                set_low(&mut s4, r);
            }
            if etype(fired_by.ptr()) == 3 && ped_is_player(fired_by.ptr()) != 0 {
                report_crime(4, victim.ptr(), fired_by.ptr());
            }
            if localisation_blood() != 0 && s4 as u8 != 0 {
                let mut amount: u8 = if inc_hit == 0 { 8 } else { 4 };
                if cp.piece_type_b().read() == 9 {
                    amount = 0x10;
                    let mut f = Fpu::new();
                    f.fld(rf(victim.ptr(), PED_HEALTH));
                    f.fcomp_m(0.0);
                    if !f.jp(5) {
                        amount = 0x20;
                    }
                }
                fx_add_blood(g(G_FX), cp.ptr(), cp.normal().ptr(), u32::from(amount) as i32, f32::from_bits(victim.contact_surface_brightness().read().to_bits()));
            }
            break 'shake;
        }

        let c = rv_bits(cp.ptr(), 0);
        glass_was_hit_by_bullet(victim.ptr(), f32::from_bits(c[0]), f32::from_bits(c[1]), f32::from_bits(c[2]));
        set_low(&mut s4, if inc_hit != 0 { 2 } else { 8 });
        match etype(victim.ptr()) {
            4 => {
                bullet_impact_fx(cp, s4 as u8);
                if rb(victim.ptr(), 0x144) >= 0xC8 {
                    let oi = ObjectData::from(rp(victim.ptr(), 0x160));
                    let dmg = match oi.gun_break_mode().read() {
                        1 => 151.0,
                        2 => x(oi.smash_multiplier().read()).fmul_m(151.0).to_f32(),
                        _ => 50.0,
                    };
                    object_damage(victim.ptr(), dmg, cp.ptr(), cp.normal().ptr(), fired_by.ptr(), ty() as u32);
                } else {
                    'force: {
                        if victim.physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE) {
                            break 'force;
                        }
                        let oi = ObjectData::from(rp(victim.ptr(), 0x160));
                        let mut f = Fpu::new();
                        f.fld(oi.col_damage_multiplier().read());
                        f.fcomp_m(cf(0x42C7_CCCD));
                        if f.jp(5) {
                            break 'force;
                        }
                        if entity_get_is_static(victim.ptr()) as u8 != 0 {
                            let mut f = Fpu::new();
                            f.fld(oi.uproot_limit().read());
                            f.fcomp_m(0.0);
                            if !f.jp(0x41) {
                                entity_set_is_static(victim.ptr(), 0);
                                physical_add_to_moving_list(victim.ptr());
                            }
                        }
                        if entity_get_is_static(victim.ptr()) as u8 != 0 {
                            break 'force;
                        }
                        s4 = if victim.physical_flags().byte_intersects(PhysicalFlags::DISABLE_MOVE_FORCE | PhysicalFlags::DISABLE_Z) { 0xBE4C_CCCD } else { 0xC000_0000 };
                        if inc_hit != 0 {
                            s4 = x(f32::from_bits(s4)).fmul_m(cf(0x3E4C_CCCD)).to_f32().to_bits();
                        }
                        push_at_hit(victim, cp, f32::from_bits(s4));
                    }
                    object_damage(victim.ptr(), 50.0, cp.ptr(), cp.normal().ptr(), fired_by.ptr(), ty() as u32);
                }
            }
            2 => {
                let piece = cp.piece_type_b().read();
                if (0xD..=0x10).contains(&piece) {
                    set_low(&mut s4, piece);
                    vehicle_burst_tyre(victim.ptr(), s4, 1);
                    fx_add_tyre_burst(g(G_FX), cp.ptr(), cp.normal().ptr());
                    if !fired_by.is_null() && etype(fired_by.ptr()) == 3 {
                        let driver = rp(victim.ptr(), VEH_DRIVER);
                        if !driver.is_null() {
                            vehicle_damage_event(driver, victim.ptr(), fired_by, ty());
                        }
                        s4 = 0;
                        if rb(victim.ptr(), VEH_NUM_PASSENGERS) != 0 {
                            let mut slot = victim.ptr().byte_add(VEH_PASSENGERS);
                            loop {
                                let p = rp(slot, 0);
                                if !p.is_null() {
                                    vehicle_damage_event(p, victim.ptr(), fired_by, ty());
                                }
                                s4 = s4.wrapping_add(1);
                                slot = slot.byte_add(4);
                                if (s4 as i32) >= i32::from(rb(victim.ptr(), VEH_NUM_PASSENGERS)) {
                                    break;
                                }
                            }
                        }
                    }
                } else {
                    s8 = xi(i32::from(wi.damage().read() as i16)).to_f32().to_bits();
                    if !fired_by_player.is_null() {
                        let cam = usize::from(CAMERA_ACTIVE_CAM.get());
                        if g::<u16>(0xB6F1A8 + cam * 0x238).read() == 0x31 {
                            let d = x(f32::from_bits(s8));
                            s8 = d.fadd(d).to_f32().to_bits();
                        }
                    }
                    vehicle_inflict_damage(victim.ptr(), fired_by.ptr(), ty(), f32::from_bits(s8), f32::from_bits(c[0]), f32::from_bits(c[1]), f32::from_bits(c[2]));
                    bullet_impact_fx(cp, s4 as u8);
                    // jump table 0x73C1D0 / 0x73C1DC over type - 0x18
                    s4 = match ty() {
                        24 | 38 => 0xC1A0_0000,
                        25 | 27 => 0xC080_0000,
                        _ => 0xC120_0000,
                    };
                    if g::<i32>(0xB7298C).read() < 2 {
                        let m = x(victim.mass().read()).fmul_m(cf(0x3A83_126F)).to_f32();
                        s4 = st0(min_f32(1.0f32.to_bits(), m.to_bits()).to_f64()).fmul_m(f32::from_bits(s4)).to_f32().to_bits();
                        push_at_hit(victim, cp, f32::from_bits(s4));
                    }
                }
            }
            1 => {
                bullet_impact_fx(cp, s4 as u8);
                if !fired_by_player.is_null() {
                    let pd = rp(fired_by_player, 0x480);
                    if !pd.is_null() {
                        wu(pd, 0x9C, i32::from(victim.model_index().read() as i16) as u32);
                    }
                }
            }
            _ => {}
        }
        // 0x73C06C: the protection chunk 0x401705 reloads incrementalHit and jumps back to 0x73C073
        if inc_hit <= 0 {
            report_hit_angle(victim, cp, start, end);
        }
    }
    let pt = if fired_by.is_null() || etype(fired_by.ptr()) != 3 { 2 } else { fired_by.ped_type().read() as u32 };
    if pt != 0 && pt != 1 {
        return;
    }
    let p1 = pos_ptr(find_player_ped(-1));
    let p2 = pos_ptr(find_player_ped(-1));
    let p3 = pos_ptr(find_player_ped(-1));
    let (z, y, xx) = (ru(p1, 8), ru(p2, 4), ru(p3, 0));
    let pad = pad_get_pad(((pt as i32) as u32) as i32);
    pad_start_shake_distance(pad, 0xF0, 0x80, f32::from_bits(xx), f32::from_bits(y), f32::from_bits(z));
}

pub const HOOKS: &[HookReg] = &[HOOK_GENERATE_DAMAGE_EVENT, HOOK_DO_BULLET_IMPACT];
