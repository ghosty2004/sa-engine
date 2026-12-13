//! The vehicles' guns, `CVehicle::FireFixedMachineGuns`
//! (0x73DF00), the heat-seeking missile `CVehicle::FireHeatSeakingMissile` (0x6E05C0) and its target, `CVehicle::ScanAndMarkTargetForHeatSeekingMissile` (0x6E0400).
//! Ported from the 1.0 US bytes with docs/re/specs/VEH/CVehicle.md as reading aid (gta-reversed has no
//! body).

use sa_core::rdata::{ONE, ZERO};
use crate::views::{Plane, PlaneFlags};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use sa_core::views::{Entity, EntityFlags};
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::bindings::matrix_mul_vec;
use sa_core::field::{gf, gr32, ptr_of as vp};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, g, rand_at, rd, wr, x, xi};
use crate::mvpd_v1::read_vec;

use crate::bindings::weapon_do_tank_doom_aiming as do_tank_doom_aiming;
use crate::bindings::weapon_fire_one_instant_hit_round;
use crate::bindings::get_plane_num_guns;
use crate::frontier_b2_veh2::{get_plane_ordnance_position, get_plane_ordnance_rate_of_fire, gun_dummy_position, player_driver_pad, shake_and_stamp};
use sa_core::bindings::{crt_new_821195 as operator_new, fx_play, get_pad};
use sa_core::bindings::fire_instant_hit;
use sa_world::bindings::{add_gunshell, add_light, fx_create_system, fx_set_offset_pos, get_modelling_matrix, pad_start_shake};
use sa_math::fpu::lt;
use sa_world::bindings::add_projectile;
use sa_world::bindings::{weapon_ctor, weapon_fire_projectile};
use sa_core::bindings::world_get_is_line_of_sight_clear;
use sa_pop::bindings::clear_cross_hair_immediately;
use sa_world::bindings::pick_target_for_heat_seeking_missile;
use sa_world::bindings::report_weapon_event;
use sa_world::bindings::weapon_effects_mark_target;
use sa_world::world::common::entity_pos;
use sa_core::rdata::SIXTY;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::ZERO_POINT_015;
use sa_stream::modelinfo::weapon::STR_GUNFLASH;

const TIME_MS: usize = 0xB7_CB84;
const AUDIO_ENGINE: usize = 0xB6_BC90;
const FX_MAN: usize = 0xA9_AE80;

fn spread(site: u32) -> X87 {
    xi((rand_at(site) & 0xFF) - 0x80)
}

/// One fixed gun: `start = matrix * offset`, `end = start + (dx, dy, 0)` (the caller's sum), the
/// rand() spread (x from the second call, y from the first, z from the third; x / y f32 offsets, z
/// unrounded), the aim correction and the shot.
fn fire_gun(this: Vehicle, offset: [f32; 3], end_xy: impl Fn(CVector) -> (f32, f32), sites: [u32; 3]) {
    let mut v = CVector::new(offset[0], offset[1], offset[2]);
    let mut out = CVector::default();
    let mut start = read_vec(matrix_mul_vec(vp(&mut out), this.matrix().get().ptr(), vp(&mut v)));
    let (ex, ey) = end_xy(start);
    let r1 = rand_at(sites[0]);
    let r2 = rand_at(sites[1]);
    let k = ZERO_POINT_015.get();
    let ox = f32_of(xi((r2 & 0xFF) - 0x80).fmul_m(k));
    let oy = f32_of(xi((r1 & 0xFF) - 0x80).fmul_m(k));
    let oz = spread(sites[2]).fmul_m(ONE_FIFTIETH.get());
    let mut end = CVector::new(f32_of(x(ox).fadd_m(ex)), f32_of(x(ey).fadd_m(oy)), f32_of(x(start.z).fadd(oz)));
    do_tank_doom_aiming(this.into(), this.driver().get().ptr(), vp(&mut start), vp(&mut end));
    weapon_fire_one_instant_hit_round(vp(&mut start).cast(), vp(&mut end).cast(), 15);
}

/// The 2D forward direction `(fx, fy) / max(|(fx, fy)|, 0.1)` (stored f32) times 60 is the reach:
/// the right gun (2.0, 2.5, 1.0) adds the unrounded products, the left gun (-2.0, 2.5, 1.0) their
/// f32 stores.
#[hook(addr = 0x73DF00, conv = thiscall, name = "CVehicle::FireFixedMachineGuns", this = "CVehicle",
       expect = "8B 15 84 CB B7 00", route = "L2", hazards = "none",
       note = "consumes six rand() values")]
pub fn fire_fixed_machine_guns(this: Vehicle) {
    let now = gr32(TIME_MS);
    if now <= this.gun_firing_time().read().wrapping_add(0x96) {
        return;
    }
    let m: MatrixLink = this.matrix().get();
    let (fx, fy) = (x(m.forward().x().read()), x(m.forward().y().read()));
    let mut len = fy.fmul(fy).fadd(fx.fmul(fx)).fsqrt();
    let tenth = x(gf(0x85_8B1C));
    // fld 0.1; fcomp st(1); `test ah, 0x41; jne` keeps the length when 0.1 <= it (or NaN)
    if !tenth.fcom(len).test_any(0x41) {
        len = tenth;
    }
    let inv = len.fdivr_m(ONE.get());
    this.gun_firing_time().write(now);
    let dx = f32_of(inv.fmul(fx));
    let dy = f32_of(inv.fmul(fy));
    let sixty = SIXTY.get();
    let dx60 = x(dx).fmul_m(sixty);
    let dy60 = x(dy).fmul_m(sixty);
    let (dx60f, dy60f) = (f32_of(dx60), f32_of(dy60));
    fire_gun(
        this,
        [2.0, 2.5, 1.0],
        |s| (f32_of(dx60.fadd_m(s.x)), f32_of(x(s.y).fadd(dy60))),
        [0x73_E015, 0x73_E01C, 0x73_E05B],
    );
    fire_gun(
        this,
        [-2.0, 2.5, 1.0],
        |s| (f32_of(x(dx60f).fadd_m(s.x)), f32_of(x(dy60f).fadd_m(s.y))),
        [0x73_E153, 0x73_E15A, 0x73_E199],
    );
    report_weapon_event(GPtr::from_addr(AUDIO_ENGINE), 0x95, 0x1F, this.ptr().addr() as u32);
    let clip = this.ammo_in_clip().read().wrapping_sub(1);
    this.ammo_in_clip().write(clip);
    if clip == 0 {
        this.ammo_in_clip().write(0x14);
        this.gun_firing_time().write(gr32(TIME_MS).wrapping_add(0x578));
    }
}

/// A plane (sub-type 4) keeps a bit field at +0x9E4: bits 0..30 the "checked" mark, bit 31 the line
/// of sight. Otherwise a plane takes bit 31, any other vehicle a clear line. A blocked line, no
/// target or a vehicle not driven by the player (status +0x36 & 0xF8 not 0) clears crosshair 0 and
/// returns null (gta-reversed returns the target for a non-player); else
/// `CWeaponEffects::MarkTarget(0, target position, 255, 255, 255, 100, 1.3, true)` and the target.
#[hook(addr = 0x6E0400, conv = thiscall, name = "CVehicle::ScanAndMarkTargetForHeatSeekingMissile", this = "CVehicle",
       expect = "53 55 56 8B F1", route = "L2", hazards = "heap-writes",
       note = "the crosshair statics of CWeaponEffects 0")]
pub fn scan_and_mark_target_for_heat_seeking_missile(this: Vehicle, preferred: GPtr<u8>) -> GPtr<u8> {
    let p = read_vec(entity_pos(this.into()));
    let f = read_vec(GPtr::<u8>::from(this.matrix().read()).byte_add(0x10));
    let target = pick_target_for_heat_seeking_missile(p.x, p.y, p.z, f.x, f.y, f.z, f32::from_bits(0x3F99_999A), this.into(), 1, preferred);
    let plane = (this.sub_kind().read().into_raw() as u32) == 4;
    let last = if plane { u32::from(Plane::from(this.ptr()).last_hs_missile_los_time().get() == 0) } else { 0 };
    let clear = if !target.is_null() && gr32(TIME_MS).wrapping_sub(last) > 1000 {
        let own = rd::<u8>(this.ptr(), 0x1C) & 1;
        let theirs = rd::<u8>(target, 0x1C) & 1;
        Entity::from(this).flags().update(|f| f.difference(EntityFlags::USES_COLLISION));
        Entity::from(target).flags().write(EntityFlags::from_bits_retain(Entity::from(target).flags().read().bits() & !1));
        let los = world_get_is_line_of_sight_clear(entity_pos(this.into()), entity_pos(target), 1, 1, 0, 1, 0, 1, 0);
        Entity::from(this).flags().write(EntityFlags::from_bits_retain((Entity::from(this).flags().read().bits() & !1) | u32::from(own)));
        Entity::from(target).flags().write(EntityFlags::from_bits_retain((Entity::from(target).flags().read().bits() & !1) | u32::from(theirs)));
        if plane {
            let mark = u32::from(gr32(TIME_MS) > 1);
            Plane::from(this.ptr()).last_hs_missile_struct().write(PlaneFlags::from_bits_retain(mark | (u32::from(los) << 31)));
        }
        los != 0
    } else if plane {
        Plane::from(this.ptr()).last_hs_missile_struct().read().contains(PlaneFlags::LAST_HS_MISSILE_LOS)
    } else {
        true
    };
    if !clear || target.is_null() || this.info().status().get() != 0 {
        clear_cross_hair_immediately(0);
        return GPtr::NULL;
    }
    let t = read_vec(entity_pos(target));
    weapon_effects_mark_target(0, t.x.to_bits(), t.y.to_bits(), t.z.to_bits(), 0xFF, 0xFF, 0xFF, 0x64, 0x3FA6_6666, 1);
    target
}

/// The ordnance offset (`GetPlaneOrdnancePosition`, x negated while the side bits 2..3 of +0x4A9
/// are set; the bits become 1 when they were 0, else 0) is added to the position (not transformed),
/// plus this frame's forward travel `max(0, moveSpeed . forward) * forward * timeStep` (x and y of
/// the product stored as f32 before the time step, the sums kept in x87 as the bytes order them);
/// `AddProjectile(this, WEAPON_ROCKET_HS, position, 0, &forward, target)`; then the pad shake and
/// the shot time as for the free-fall bomb.
#[hook(addr = 0x6E05C0, conv = thiscall, name = "CVehicle::FireHeatSeakingMissile", this = "CVehicle",
       expect = "83 EC 24 53 8B 5C 24 30", route = "L2", hazards = "heap-writes",
       note = "AddProjectile (projectile pool)")]
pub fn fire_heat_seaking_missile(this: Vehicle, target: GPtr<u8>, ty: u32, use_rate: u32) {
    let last = if ty == 1 { this.projectile_weapon_firing_time().read() } else { this.additional_projectile_weapon_firing_time().read() };
    if use_rate as u8 != 0 && gr32(TIME_MS) <= (get_plane_ordnance_rate_of_fire(this.into(), ty) as u32).wrapping_add(last) {
        return;
    }
    let m: MatrixLink = this.matrix().get();
    let p = read_vec(entity_pos(this.into()));
    let mut o = CVector::default();
    get_plane_ordnance_position(this.into(), vp(&mut o), ty);
    let flags = rd::<u8>(this.ptr(), 0x4A9);
    let side = (flags >> 2) & 3;
    let ox = if side != 0 { x(o.x).fchs() } else { x(o.x) };
    wr::<u8>(this.ptr(), 0x4A9, (((u8::from(side == 0) << 2) ^ flags) & 0xC) ^ flags);
    let f = read_vec(m.ptr().byte_add(0x10));
    let dot = || {
        x(this.move_speed().z().read()).fmul_m(f.z).fadd(x(this.move_speed().y().read()).fmul_m(f.y)).fadd(x(this.move_speed().x().read()).fmul_m(f.x))
    };
    let k = if lt(dot(), x(ZERO.get())) { x(ZERO.get()) } else { dot() };
    let ts = gf(0xB7_CB5C);
    let kfy = f32_of(k.fmul_m(f.y));
    let kfz = f32_of(k.fmul_m(f.z));
    let a = k.fmul_m(f.x).fmul_m(ts);
    let b = x(kfy).fmul_m(ts);
    let cz = f32_of(x(kfz).fmul_m(ts));
    let ax = f32_of(a.fadd(ox));
    let yy = x(o.y).fadd(b);
    let zz = x(o.z).fadd_m(cz);
    let px = f32_of(x(p.x).fadd_m(ax));
    let py = f32_of(x(p.y).fadd(yy));
    let pz = f32_of(x(p.z).fadd(zz));
    let mut fwd = f;
    add_projectile(this.into(), 0x14, px, py, pz, 0.0, vp(&mut fwd), target);
    shake_and_stamp(this, ty);
}

/// This frame's forward travel as FireUnguidedMissile stores it: `k = max(0, moveSpeed . forward)`
/// (x87; NaN keeps the dot), `(f32(k * f.x * timeStep), f32(f32(k * f.y) * timeStep), f32(f32(k *
/// f.z) * timeStep))`.
fn forward_travel(this: GPtr<u8>, f: CVector) -> CVector {
    let vehicle = Vehicle::from(this);
    let dot = || x(vehicle.move_speed().z().read()).fmul_m(f.z).fadd(x(vehicle.move_speed().y().read()).fmul_m(f.y)).fadd(x(f.x).fmul_m(vehicle.move_speed().x().read()));
    let k = if lt(dot(), x(ZERO.get())) { x(ZERO.get()) } else { dot() };
    let ts = gf(0xB7_CB5C);
    let kfy = f32_of(k.fmul_m(f.y));
    let kfz = f32_of(k.fmul_m(f.z));
    CVector::new(f32_of(k.fmul_m(f.x).fmul_m(ts)), f32_of(x(kfy).fmul_m(ts)), f32_of(x(kfz).fmul_m(ts)))
}

/// One rocket of FireUnguidedMissile: `shell = matrix * pos + travel` (f32 per component) into the
/// ordnance position's slot, then `weapon.FireProjectile(this, &shell, null, null, 0.0)`.
fn fire_rocket(this: Vehicle, weapon: GPtr<u8>, pos: &mut CVector) {
    let m = this.matrix().get();
    let v = forward_travel(this.into(), read_vec(m.ptr().byte_add(0x10)));
    let mut out = CVector::default();
    let t = read_vec(matrix_mul_vec(vp(&mut out), m.into(), vp(pos)));
    *pos = CVector::new(f32_of(x(v.x).fadd_m(t.x)), f32_of(x(v.y).fadd_m(t.y)), f32_of(x(v.z).fadd_m(t.z)));
    weapon_fire_projectile(weapon, this.into(), vp(pos), GPtr::NULL, GPtr::NULL, 0.0);
}

/// Only the Hunter (425), Hydra (520) and Tornado (576): a `CWeapon(WEAPON_ROCKET, 5000)` fires a
/// rocket from the ordnance position and one from its x mirror (the position recomputed), each
/// moved by the matrix and this frame's forward travel ([`forward_travel`], computed for each).
#[hook(addr = 0x6D5110, conv = thiscall, name = "CVehicle::FireUnguidedMissile", this = "CVehicle",
       expect = "83 EC 4C 53 8B 5C 24 54", route = "L2", hazards = "heap-writes",
       note = "FireProjectile (projectile pool)")]
pub fn fire_unguided_missile(this: Vehicle, ty: u32, use_rate: u32) {
    let last = if ty == 1 { this.projectile_weapon_firing_time().read() } else { this.additional_projectile_weapon_firing_time().read() };
    if use_rate as u8 != 0 && gr32(TIME_MS) <= (get_plane_ordnance_rate_of_fire(this.into(), ty) as u32).wrapping_add(last) {
        return;
    }
    if !matches!( this.model_index().read() as i16, 425 | 520 | 576) {
        return;
    }
    let mut weapon = [0u32; 7];
    let w = GPtr::from_raw(weapon.as_mut_ptr()).cast::<u8>();
    weapon_ctor(w, 0x23, 5000);
    let mut pos = CVector::default();
    get_plane_ordnance_position(this.into(), vp(&mut pos), ty);
    fire_rocket(this, w, &mut pos);
    let mut p2 = CVector::default();
    let r = read_vec(get_plane_ordnance_position(this.into(), vp(&mut p2), ty));
    pos = CVector::new(f32_of(x(r.x).fchs()), r.y, r.z);
    fire_rocket(this, w, &mut pos);
    shake_and_stamp(this, ty);
}

orig! {
    fn get_plane_guns_rate_of_fire(v: GPtr<u8>) -> i32 = thiscall 0x6D40E0 => crate::vehicle_fire_rates_upgrades::vehicle_get_plane_guns_rate_of_fire;
    fn get_plane_guns_position_call(v: GPtr<u8>, out: GPtr<u8>, gun: i32) -> GPtr<u8> = thiscall 0x6D4290 => get_plane_guns_position;
    fn do_plane_gun_fire_fx_call(v: GPtr<u8>, weapon: GPtr<u8>, particle: GPtr<u8>, shell: GPtr<u8>, idx: i32) = thiscall 0x6D4AD0 => do_plane_gun_fire_fx;
}

#[hook(addr = 0x6D4290, conv = thiscall, name = "CVehicle::GetPlaneGunsPosition", this = "CVehicle",
       expect = "83 EC 18 66 8B 51 22", route = "L2", hazards = "none")]
pub fn get_plane_guns_position(this: Vehicle, out: GPtr<u8>, gun: i32) -> GPtr<u8> {
    let model = this.model_index().read() as i16;
    let (mut v, set) = gun_dummy_position(this);
    if !set {
        let src = match model {
            425 => 0x8D_35D4,
            447 => 0x8D_35F8,
            464 => 0x8D_3634,
            476 => 0x8D_3610,
            487 => 0x8D_35E0,
            497 => 0x8D_35EC,
            520 => 0x8D_3628,
            548 => 0x8D_3604,
            576 => 0xC1_CC2C,
            _ => 0,
        };
        v = if src == 0 { [0; 3] } else { [gr32(src), gr32(src + 4), gr32(src + 8)] };
    }
    if model == 476 {
        let n = xi(gun.wrapping_sub(1));
        let k = |a: usize| n.fmul_m(gf(a));
        let fy = f32_of(k(0x8D_3620));
        let fz = f32_of(k(0x8D_3624));
        let f = |b: u32| f32::from_bits(b);
        v = [
            f32_of(k(0x8D_361C).fadd_m(f(v[0]))).to_bits(),
            f32_of(x(fy).fadd_m(f(v[1]))).to_bits(),
            f32_of(x(fz).fadd_m(f(v[2]))).to_bits(),
        ];
    }
    for (i, b) in v.iter().enumerate() {
        wr::<u32>(out, 4 * i as isize, *b);
    }
    out
}

/// The array (`new FxSystem_c*[GetPlaneNumGuns()]`, zeroed with the count re-read per entry) is
/// made on first use; a missing entry gets `CreateFxSystem("gunflash", (0, 0, 0), modelling matrix,
/// false)`; an entry then gets `SetOffsetPos(particlePos)` and `Play()`.
#[hook(addr = 0x6D4AD0, conv = thiscall, name = "CVehicle::DoPlaneGunFireFX", this = "CVehicle",
       expect = "83 EC 18 56 8B F1", route = "L2", hazards = "heap-writes",
       note = "the gun flash fx systems (fx manager pool)")]
pub fn do_plane_gun_fire_fx(this: Vehicle, weapon: GPtr<u8>, particle: GPtr<u8>, shell: GPtr<u8>, idx: i32) {
    let slot = match this.sub_kind().read().into_raw() as u32 {
        4 => 0x9D4,
        3 => 0xA0C,
        _ => return,
    };
    if rd::<GPtr<u8>>(this.into(), slot).is_null() {
        let n = get_plane_num_guns(this.into());
        wr::<GPtr<u8>>(this.into(), slot, operator_new(n.wrapping_shl(2)));
        let mut i = 0i32;
        while i < get_plane_num_guns(this.into()) as i32 {
            wr::<u32>(rd::<GPtr<u8>>(this.into(), slot), 4 * i as isize, 0);
            i += 1;
        }
    }
    if !rd::<GPtr<u8>>(this.into(), slot).is_null() {
        let e = |this: Vehicle| rd::<GPtr<u8>>(this.into(), slot).byte_add(4 * idx as isize);
        if rd::<GPtr<u8>>(e(this), 0).is_null() {
            let mut zero = CVector::default();
            let fx = fx_create_system(GPtr::from_addr(FX_MAN), STR_GUNFLASH.ptr().cast(), vp(&mut zero), get_modelling_matrix(this.into()), 0);
            wr::<GPtr<u8>>(e(this), 0, fx);
        }
        if !rd::<GPtr<u8>>(e(this), 0).is_null() {
            fx_set_offset_pos(rd::<GPtr<u8>>(e(this), 0), particle);
            fx_play(rd::<GPtr<u8>>(e(this), 0));
        }
    }
    if g::<u8>(0xC1_CC19).read() != 0 {
        let mut dir = [0.0f32, f32::from_bits(0x3DCC_CCCD)];
        add_gunshell(weapon, this.into(), shell, GPtr::from_raw(dir.as_mut_ptr()), 0.5);
    }
    let p = read_vec(shell);
    add_light(0, p.x, p.y, p.z, 0.0, 0.0, 0.0, 3.0, 0.5, f32::from_bits(0x3ECC_CCCD), 0.0, 0, 0, GPtr::NULL);
}

/// The shell position of a plane gun: `f32(f32(timeStep * moveSpeed) + matrix * pos)` per
/// component.
fn gun_shell(this: GPtr<u8>, pos: &mut CVector) -> CVector {
    let vehicle = Vehicle::from(this);
    let ts = gf(0xB7_CB5C);
    let v = |o: isize| f32_of(x(ts).fmul_m(rd::<f32>(this, o)));
    let (vx, vy, vz) = (v(0x44), v(0x48), v(0x4C));
    let mut out = CVector::default();
    let t = read_vec(matrix_mul_vec(vp(&mut out), GPtr::<u8>::from(vehicle.matrix().read()), vp(pos)));
    CVector::new(f32_of(x(vx).fadd_m(t.x)), f32_of(x(vy).fadd_m(t.y)), f32_of(x(vz).fadd_m(t.z)))
}

/// A `CWeapon(type, 5000)` (not destroyed) fires `FireInstantHit(this, &shell, &shell)` from the
/// gun position (`GetPlaneGunsPosition(cycle)`) moved by the matrix and this frame's travel; one
/// gun gets `DoPlaneGunFireFX(cycle)`, two guns `DoPlaneGunFireFX(2 * cycle)`, then the position
/// re-read with x negated, its own shot and `DoPlaneGunFireFX(2 * cycle + 1)` (gta-reversed reuses
/// the first position). A remote-controlled vehicle (status 8) shakes pad 0, else a player driver's
/// pad (0 / 1) shakes (240, frequency, 0).
#[hook(addr = 0x6D4D30, conv = thiscall, name = "CVehicle::FirePlaneGuns", this = "CVehicle",
       expect = "83 EC 5C 56 8B F1", route = "L2", hazards = "heap-writes",
       note = "FireInstantHit (bullets, damage), the gun flash fx systems")]
pub fn fire_plane_guns(this: Vehicle) {
    if get_plane_num_guns(this.into()) == 0 {
        return;
    }
    let rate = get_plane_guns_rate_of_fire(this.into()) as u32;
    if gr32(TIME_MS) <= rate.wrapping_add(this.gun_firing_time().read()) {
        return;
    }
    let (double, freq, mut ty) = match this.model_index().read() as i16 {
        425 | 548 => (false, 0xA0, 0x26),
        447 | 464 | 487 | 497 => (false, 0x5C, 0x1F),
        476 => {
            let c = rd::<u8>(this.ptr(), 0x4A9);
            let mut a = (c.wrapping_add(1) ^ c) & 3 ^ c;
            wr::<u8>(this.ptr(), 0x4A9, a);
            if a & 3 > 2 {
                a &= 0xFC;
                wr::<u8>(this.ptr(), 0x4A9, a);
            }
            (true, 0xE0, 0x1F)
        }
        520 | 576 => (true, 0x80, 0x26),
        _ => return,
    };
    let mut weapon = [0u32; 7];
    let w = GPtr::from_raw(weapon.as_mut_ptr()).cast::<u8>();
    weapon_ctor(w, ty, 5000);
    let cycle = || i32::from(this.guns_cycle_index().get());
    let mut pos = CVector::default();
    get_plane_guns_position_call(this.into(), vp(&mut pos), cycle());
    let mut shell = gun_shell(this.into(), &mut pos);
    fire_instant_hit(w, this.into(), vp(&mut shell), vp(&mut shell), GPtr::NULL, GPtr::NULL, GPtr::NULL, 0, 0);
    if double {
        do_plane_gun_fire_fx_call(this.into(), w, vp(&mut pos), vp(&mut shell), cycle() * 2);
        let mut r = CVector::default();
        let r = read_vec(get_plane_guns_position_call(this.into(), vp(&mut r), cycle()));
        pos = CVector::new(f32_of(x(r.x).fchs()), r.y, r.z);
        shell = gun_shell(this.into(), &mut pos);
        fire_instant_hit(w, this.into(), vp(&mut shell), vp(&mut shell), GPtr::NULL, GPtr::NULL, GPtr::NULL, 0, 0);
        do_plane_gun_fire_fx_call(this.into(), w, vp(&mut pos), vp(&mut shell), cycle() * 2 + 1);
    } else {
        do_plane_gun_fire_fx_call(this.into(), w, vp(&mut pos), vp(&mut shell), cycle());
    }
    let pad = if this.info().status().get() == 8 { Some(0) } else { player_driver_pad(this) };
    if let Some(n) = pad {
        pad_start_shake(get_pad(n), 0xF0, freq, 0);
    }
    if ty == 0x26 {
        ty = 0x1F;
    }
    report_weapon_event(GPtr::from_addr(AUDIO_ENGINE), 0x95, ty, this.ptr().addr() as u32);
    this.gun_firing_time().write(gr32(TIME_MS));
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_GET_PLANE_GUNS_POSITION,
    HOOK_DO_PLANE_GUN_FIRE_FX,
    HOOK_FIRE_PLANE_GUNS,
    HOOK_FIRE_UNGUIDED_MISSILE,
    HOOK_FIRE_FIXED_MACHINE_GUNS,
    HOOK_SCAN_AND_MARK_TARGET_FOR_HEAT_SEEKING_MISSILE,
    HOOK_FIRE_HEAT_SEAKING_MISSILE,
];
