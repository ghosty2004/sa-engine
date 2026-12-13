//! `CWeapon::FireProjectile` (0x741360, batch `samp2-weapon-1`): rockets, heat-seekers and thrown weapons.
//! Ported from the 1.0 US bytes (gta-reversed's version copies the origin, keeps a heat-seeker target that
//! has not been locked for 1.5 s, and checks `projType == ROCKET && target && targetPos` for the aimed
//! rocket; the bytes differ on all three). Unverified (docs/verify/HOWTO.md).

use sa_core::views::Matrix;
use sa_core::views::Physical;
use sa_core::view::View;
use sa_world::views::Weapon;
use sa_core::views::Vector;
use sa_world::views::Ped;
use sa_core::views::Entity;
use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::weapon::ped_is_player;
use crate::weapon_fire::{
    allocate_matrix, event_group_add, event_gun_shot_ctor, event_gun_shot_dtor, get_event_global_group,
    interesting_events_add, normalise, report_crime, simple_transform_update_matrix,
};

use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::weapon_effects_is_locked_on;
use sa_core::bindings::world_get_is_line_of_sight_clear as world_line_of_sight_clear;
use crate::bindings::add_projectile;
use sa_world::bindings::pick_target_for_heat_seeking_missile;
use sa_world::bindings::world_test_sphere_against_world as world_test_sphere;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::mvpb_app::INTERESTING_EVENTS;
orig! {
    /// `CProjectileInfo::RemoveNotAdd(CEntity* creator, eWeaponType, CVector pos)` (0x737C00)
    fn remove_not_add(creator: GPtr<u8>, ty: u32, x: f32, y: f32, z: f32) = cdecl 0x737C00 => unported;
}

/// `CWorld::pIgnoreEntity` (0xB7CD68).
const IGNORE_ENTITY: usize = 0xB7_CD68;

fn ensure_matrix(e: Entity) {
    if e.matrix().read().is_none() {
        allocate_matrix(e.into());
        simple_transform_update_matrix(e.placement().ptr(), e.matrix().get().ptr());
    }
}

/// `m ? m + 0x30 : e + 4`.
fn pos_of(e: Entity) -> GPtr<u8> {
    let m = e.matrix().get();
    if m.is_null() { e.placement().ptr() } else { m.pos().ptr() }
}

fn v3(p: Vector) -> [f32; 3] {
    [p.x().read(), p.y().read(), p.z().read()]
}

fn fp(v: &mut [f32; 3]) -> GPtr<u8> {
    lp(v).cast()
}

/// `CWeapon::FireProjectile(CEntity* firer, CVector* origin, CEntity* targetEnt, CVector* targetPos, float
/// force)` (0x741360, thiscall `ret 0x14`; entry `push -1; jmp` into the protection chunk 0x403C19, which
/// pushes the SEH handler).
///
/// **The original writes through `origin`** (the caller's vector moves).
/// * Rocket launchers (35, 36): the projectile type is 19 (+1 for the heat-seeker), the line start L =
///   `*origin` before it moves. A player ped fires only in active camera modes 0x22, 7, 8, 0x33, 0x2A, 0x27,
///   0x28, 0x34 (else false) and `origin += camera front`; others `origin += forward`. A player: for the
///   heat-seeker locked on (`IsLockedOn(0)`) with a press time (`pd+0x94`), `PickTargetForHeatSeekingMissile(
///   pos, forward, 1.2, firer, false, pd+0x98)`; only a target equal to `pd+0x98` held longer than 1500 ms is
///   kept (crosshair 0xC8A84C..: red, rotation 1, deactivate 0), anything else fires a plain rocket (19) at
///   nothing. A non-player ped with a target entity / position: false unless the 8 m line from L towards it
///   (`normalise(T - L) * 8`, buildings only, ignoring the firer) is clear. The end of the main line is the
///   moved origin.
/// * Others: `t = (origin - pos) . forward`; below 0.3 the origin moves forward by `0.3 - t`; the end E =
///   origin (+ forward * 0.6 when above the firer); L = `origin - forward * ((origin - pos) . forward)`.
///
/// `GetIsLineOfSightClear(L, E, buildings, vehicles, objects)` ignoring the firer: clear: an aimed rocket
/// (type 19 with a target entity or position) `AddProjectile(firer, 19, origin, force, normalise(T - L),
/// target)`, else `AddProjectile(firer, type, origin, force, null, target)`. Blocked: grenades / satchels
/// (16, 39) of a ped test a 0.3 sphere (peds only) at `pos - forward - (0, 0, 0.4)`; free: `AddProjectile(
/// firer, type, that point, 0.0, null, target)`, else `RemoveNotAdd(firer, type, origin)`; other types
/// `RemoveNotAdd`, other firers nothing. Then the ignore entity is cleared, crime 17 (ped) / 1 (vehicle with
/// a driver, by the driver), `g_InterestingEvents.Add(22, ped / driver)`, a `CEventGunShot(firer, origin, T
/// or targetPos or origin, silenced for 23 / 17)` to the global group; true. The original also stores
/// temporaries over its `firer` / `origin` argument slots (stack only).
#[hook(addr = 0x741360, conv = thiscall, name = "CWeapon::FireProjectile", this = "CWeapon",
       expect = "6A FF E9 B2 28 CC FF",
       unverified = "samp2-weapon-1", route = "L2", hazards = "heap-writes,stack-residue",
       recs = "weapon-combat",
       note = "entry jmps to the protection chunk 0x403C19 (SEH handler push); writes *origin")]
pub fn fire_projectile(this: Weapon, firer: Entity, origin: Vector, target_ent: GPtr<u8>, target_pos: GPtr<u8>,
    force: f32) -> u8 {
    let wt = this.weapon_type().read() as u32;
    let mut ty = wt;
    let mut target = target_ent;
    let mut lo;
    let mut lt;
    if wt != 0x23 && wt != 0x24 {
        ensure_matrix(firer);
        let m = firer.matrix().get();
        let p = Vector::from(pos_of(firer));
        let dz = x(origin.z().read()).fsub_m(p.z().read());
        let dy = x(origin.y().read()).fsub_m(p.y().read());
        let dx = x(origin.x().read()).fsub_m(p.x().read());
        let t = dy.fmul_m(m.forward().y().read()).fadd(dz.fmul_m(m.forward().z().read())).fadd(dx.fmul_m(m.forward().x().read())).to_f32();
        if !x(t).fcom(x(cf(0x3E99_999A))).test_parity(5) {
            ensure_matrix(firer);
            let m = firer.matrix().get();
            let k = x(cf(0x3E99_999A)).fsub_m(t);
            let kz = k.fmul_m(m.forward().z().read());
            let ky = k.fmul_m(m.forward().y().read());
            origin.x().write(k.fmul_m(m.forward().x().read()).fadd_m(origin.x().read()).to_f32());
            origin.y().write(ky.fadd_m(origin.y().read()).to_f32());
            origin.z().write(kz.fadd_m(origin.z().read()).to_f32());
        }
        lt = v3(Vector::from(origin.ptr()));
        let m = firer.matrix().get();
        let p = Vector::from(pos_of(firer));
        if !x(origin.z().read()).fsub_m(p.z().read()).fcom(x(0.0)).test_any(0x41) {
            ensure_matrix(firer);
            let m = firer.matrix().get();
            let fz = x(m.forward().z().read()).fmul_m(cf(0x3F19_999A));
            let fy = x(m.forward().y().read()).fmul_m(cf(0x3F19_999A));
            let fx = x(m.forward().x().read()).fmul_m(cf(0x3F19_999A));
            lt[0] = fx.fadd_m(lt[0]).to_f32();
            lt[1] = x(lt[1]).fadd(fy).to_f32();
            lt[2] = x(lt[2]).fadd(fz).to_f32();
        }
        let p = Vector::from(if m.is_null() { firer.placement().ptr() } else { m.pos().ptr() });
        let d = [
            x(origin.x().read()).fsub_m(p.x().read()).to_f32(),
            x(origin.y().read()).fsub_m(p.y().read()).to_f32(),
            x(origin.z().read()).fsub_m(p.z().read()).to_f32(),
        ];
        ensure_matrix(firer);
        let m = firer.matrix().get();
        let proj = x(d[2]).fmul_m(m.forward().z().read()).fadd(x(d[1]).fmul_m(m.forward().y().read())).fadd(x(d[0]).fmul_m(m.forward().x().read())).to_f32();
        ensure_matrix(firer);
        let m = firer.matrix().get();
        let pz = x(proj).fmul_m(m.forward().z().read());
        let py = x(proj).fmul_m(m.forward().y().read()).to_f32();
        let px = x(proj).fmul_m(m.forward().x().read()).to_f32();
        let lz = pz.fsubr_m(origin.z().read());
        let ly = x(origin.y().read()).fsub_m(py);
        lo = [x(origin.x().read()).fsub_m(px).to_f32(), ly.to_f32(), lz.to_f32()];
    } else {
        lo = v3(Vector::from(origin.ptr()));
        ty = 0x13 + u32::from(wt == 0x24);
        let is_ped = etype(firer.ptr()) == 3;
        let player = is_ped && ped_is_player(firer.ptr()) != 0;
        if player {
            let off = usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238;
            let mode = g::<u16>(0xB6_F1A8 + off).read();
            if !matches!(mode, 0x22 | 7 | 8 | 0x33 | 0x2A | 0x27 | 0x28 | 0x34) {
                return 0;
            }
            let f = 0xB6_F32C + off;
            origin.x().write(x(origin.x().read()).fadd_m(g::<f32>(f).read()).to_f32());
            origin.y().write(x(g::<f32>(f + 4).read()).fadd_m(origin.y().read()).to_f32());
            origin.z().write(x(g::<f32>(f + 8).read()).fadd_m(origin.z().read()).to_f32());
        } else {
            ensure_matrix(firer);
            let m = firer.matrix().get();
            origin.x().write(x(origin.x().read()).fadd_m(m.forward().x().read()).to_f32());
            origin.y().write(x(m.forward().y().read()).fadd_m(origin.y().read()).to_f32());
            origin.z().write(x(m.forward().z().read()).fadd_m(origin.z().read()).to_f32());
        }
        if is_ped && ped_is_player(firer.ptr()) != 0 {
            let pd = firer.downcast::<Ped>().player_data().read();
            let mut picked = GPtr::<u8>::NULL;
            let mut keep = false;
            if wt == 0x24 && weapon_effects_is_locked_on(0) != 0 && ru(pd, 0x94) != 0 {
                let m = Matrix::from(placeable_get_matrix(firer.ptr()));
                let p = pos_of(firer);
                let fwd = v3(Vector::from(m.forward().ptr()));
                let pp = v3(Vector::from(p));
                picked = pick_target_for_heat_seeking_missile(pp[0], pp[1], pp[2], fwd[0], fwd[1], fwd[2],
                    cf(0x3F99_999A), firer.ptr(), 0, rp(pd, 0x98));
                let held = sa_core::timer::TIME_MS.get().wrapping_sub(ru(pd, 0x94));
                if !picked.is_null() && picked == rp(pd, 0x98) && held > 0x5DC {
                    g::<u8>(0xC8_A84C).write(0xFF);
                    g::<u8>(0xC8_A84D).write(0);
                    g::<u8>(0xC8_A84E).write(0);
                    g::<f32>(0xC8_A85C).write(1.0);
                    g::<u32>(0xC8_A83C).write(0);
                    keep = true;
                }
            }
            if keep {
                target = picked;
            } else {
                ty = 0x13;
                target = GPtr::NULL;
            }
        } else if is_ped {
            target = target_ent;
            let t = Vector::from(if !target.is_null() { pos_of(Entity::from(target)) } else { target_pos });
            if !t.is_null() {
                let mut d = [
                    x(t.x().read()).fsub_m(lo[0]).to_f32(),
                    x(t.y().read()).fsub_m(lo[1]).to_f32(),
                    x(t.z().read()).fsub_m(lo[2]).to_f32(),
                ];
                normalise(GPtr::<u8>::cast::<[f32;3]>(fp(&mut d)));
                let dx8 = x(d[0]).fmul_m(8.0);
                let dy8 = x(d[1]).fmul_m(8.0);
                let dz8 = x(d[2]).fmul_m(8.0).to_f32();
                let mut end = [x(lo[0]).fadd(dx8).to_f32(), dy8.fadd_m(lo[1]).to_f32(), x(dz8).fadd_m(lo[2]).to_f32()];
                g::<GPtr<u8>>(IGNORE_ENTITY).write(firer.ptr());
                let clear = world_line_of_sight_clear(fp(&mut lo), fp(&mut end), 1, 0, 0, 0, 0, 0, 0);
                g::<GPtr<u8>>(IGNORE_ENTITY).write(GPtr::NULL);
                if clear == 0 {
                    return 0;
                }
            }
        } else {
            target = target_ent;
        }
        lt = v3(Vector::from(origin.ptr()));
    }

    g::<GPtr<u8>>(IGNORE_ENTITY).write(firer.ptr());
    if world_line_of_sight_clear(fp(&mut lo), fp(&mut lt), 1, 1, 0, 1, 0, 0, 0) != 0 {
        let o = v3(Vector::from(origin.ptr()));
        let aimed = if ty == 0x13 {
            if !target.is_null() { Some(pos_of(Entity::from(target))) } else if !target_pos.is_null() { Some(target_pos) } else { None }
        } else {
            None
        };
        if let Some(t) = aimed {
            let mut d = [
                x(Vector::from(t).x().read()).fsub_m(lo[0]).to_f32(),
                x(Vector::from(t).y().read()).fsub_m(lo[1]).to_f32(),
                x(Vector::from(t).z().read()).fsub_m(lo[2]).to_f32(),
            ];
            normalise(GPtr::<u8>::cast::<[f32;3]>(fp(&mut d)));
            add_projectile(firer.downcast::<Physical>(), 0x13, o[0], o[1], o[2], force, fp(&mut d), target);
        } else {
            add_projectile(firer.downcast::<Physical>(), (ty as i32) as u32, o[0], o[1], o[2], force, GPtr::NULL, target);
        }
    } else if ty == 0x10 || ty == 0x27 {
        if etype(firer.ptr()) == 3 {
            ensure_matrix(firer);
            let m = firer.matrix().get();
            let p = Vector::from(pos_of(firer));
            let z = x(p.z().read()).fsub_m(m.forward().z().read());
            let py = x(p.y().read()).fsub_m(m.forward().y().read()).to_f32();
            let px = x(p.x().read()).fsub_m(m.forward().x().read()).to_f32();
            let pz = z.fsub_m(cf(0x3ECC_CCCD)).to_f32();
            if world_test_sphere(sa_math::vector::CVector::new(px, py, pz), cf(0x3E99_999A), GPtr::<u8>::addr(GPtr::NULL) as u32, 0, 0, 1, 0, 0, 0).is_null() {
                add_projectile(firer.downcast::<Physical>(), (ty as i32) as u32, px, py, pz, 0.0, GPtr::NULL, target);
            } else {
                let o = v3(Vector::from(origin.ptr()));
                remove_not_add(firer.ptr(), ty, o[0], o[1], o[2]);
            }
        }
    } else {
        let o = v3(Vector::from(origin.ptr()));
        remove_not_add(firer.ptr(), ty, o[0], o[1], o[2]);
    }
    g::<GPtr<u8>>(IGNORE_ENTITY).write(GPtr::NULL);
    match etype(firer.ptr()) {
        3 => {
            report_crime(0x11, firer.ptr(), firer.ptr());
            interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 0x16, firer.ptr());
        }
        2 => {
            let drv = firer.downcast::<Ped>().road_rage_with().get().ptr();
            if !drv.is_null() {
                report_crime(1, firer.ptr(), drv);
                interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 0x16, firer.downcast::<Ped>().road_rage_with().get().ptr());
            }
        }
        _ => {}
    }
    let end = if !target.is_null() {
        v3(Vector::from(pos_of(Entity::from(target))))
    } else if !target_pos.is_null() {
        v3(Vector::from(target_pos))
    } else {
        v3(Vector::from(origin.ptr()))
    };
    let silenced = u32::from(matches!(this.weapon_type().read() as u32, 0x17 | 0x11));
    let o = v3(Vector::from(origin.ptr()));
    let mut ev = [0u32; 0x34 / 4];
    let evp: GPtr<u8> = lp(&mut ev).cast();
    event_gun_shot_ctor(evp, firer.ptr(), o[0], o[1], o[2], end[0], end[1], end[2], silenced);
    event_group_add(get_event_global_group(), evp, 0);
    event_gun_shot_dtor(evp);
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_FIRE_PROJECTILE];
