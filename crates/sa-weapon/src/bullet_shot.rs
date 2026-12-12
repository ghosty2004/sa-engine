//! `CBulletInfo` and `CShotInfo` (PORT-WEAPON-PED). Ported from the 1.0 US bytes (gta-reversed
//! `BulletInfo.cpp`/`ShotInfo.cpp`, `docs/re/specs/WEAPON/C{Bullet,Shot}Info.deviations.md`).
//!
//! `CBulletInfo::aBulletInfos[8]` (0x2C) at 0xC88740: +0 weapon type, +4 creator, +8 destruction time
//! (f32), +0xC active, +0x10 position, +0x1C velocity, +0x28 damage (int16).
//! `CShotInfo::aShotInfos[100]` (0x2C) at 0xC89690: +0 weapon type, +4 origin, +0x10 direction
//! (velocity), +0x1C spread, +0x20 creator, +0x24 destroy time (f32), +0x28 active, +0x29 executed.
//! `CShotInfo::ms_afRandTable[20]` at 0xC89628.

use sa_core::views::Vector;
use sa_anim::views::AnimBlendAssociation;
use sa_core::view::View;
use sa_world::views::WeaponInfoFlags;
use sa_world::views::WeaponInfo;
use crate::views::ShotInfo;
use sa_core::views::PhysicalFlags;
use sa_core::views::Physical;
use sa_world::views::PedFlags;
use sa_world::views::Ped;
use sa_world::views::Object;
use sa_world::views::ColPoint;
use crate::views::BulletInfo;
use sa_anim::views::AnimFlags;
use sa_core::views::Entity;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

pub const BULLET_SIZE: usize = 0x2C;
pub const NUM_BULLETS: usize = 8;
pub const SHOT_SIZE: usize = 0x2C;
pub const NUM_SHOTS: usize = 100;
const _: () = assert!(BULLET_SIZE == sa_core::layouts::size::CBulletInfo);
const _: () = assert!(SHOT_SIZE == sa_core::layouts::size::CShotInfo);

sa_core::globals! {
    list GLOBALS;
    /// `CBulletInfo::aBulletInfos[8]`
    pub static BULLETS @ 0xC88740: [u8; NUM_BULLETS * BULLET_SIZE] = [0; NUM_BULLETS * BULLET_SIZE];
    /// `CShotInfo::ms_afRandTable[20]`
    pub static SHOT_RAND_TABLE @ 0xC89628: [f32; 20] = [0.0; 20];
    /// `CShotInfo::aShotInfos[100]`
    pub static SHOTS @ 0xC89690: [u8; NUM_SHOTS * SHOT_SIZE] = [0; NUM_SHOTS * SHOT_SIZE];
}

pub use crate::bindings::audio_report_bullet_hit;
pub use sa_world::bindings::col_lighting_get_current;
pub use crate::bindings::extinguish_point_with_water;
pub use crate::bindings::fx_add_tyre_burst;
pub use sa_anim::bindings::assoc_set_current_time;
pub use sa_core::bindings::vector_normalise as normalise;
pub use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association;
pub use sa_world::bindings::entity_get_is_static;
pub use sa_world::bindings::fx_add_blood;
pub use crate::bindings::generate_damage_event;
pub use sa_world::bindings::get_local_direction as ped_get_local_direction;
pub use sa_world::bindings::localisation_blood;
pub use sa_world::bindings::ped_is_ped_in_control;
pub use sa_world::bindings::ped_is_pointer_valid;
pub use sa_world::bindings::physical_add_to_moving_list;
pub use sa_world::bindings::report_crime;
pub use sa_world::bindings::vector_scale;
pub use sa_world::bindings::vector_sub;
pub use sa_world::bindings::vehicle_inflict_damage;
pub use crate::bindings::check_for_shooting_vehicle_occupant;
pub use crate::bindings::fx_add_bullet_impact;
pub use crate::bindings::glass_was_hit_by_bullet;
pub use sa_core::bindings::audio_report_frontend_event as report_frontend_audio_event;
pub use sa_world::bindings::anim_blend_animation as blend_animation;
pub use sa_world::bindings::camera_is_sphere_visible;
pub use sa_world::bindings::object_damage;
pub use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
pub use sa_world::bindings::process_line_of_sight;
pub use sa_world::bindings::set_cars_on_fire;
pub use sa_world::bindings::set_world_on_fire;
pub use crate::bindings::start_fire_on as start_fire_target;
pub use sa_core::bindings::find_player_ped;
orig! {
    /// `CWorld::SprayPaintWorld(CVector&, CVector&, float, bool)` (0x565B70)
    pub fn spray_paint_world(pos: GPtr<u8>, out: GPtr<u8>, range: f32, b: u8) -> i32 = cdecl 0x565B70 => unported;
    /// `CVehicle::BurstTyre(uint8 component, bool)` (vtable +0xB0, thiscall; the dword holding the piece byte is pushed)
    pub fn vehicle_burst_tyre(veh: GPtr<u8>, piece: u32, b: u8) = thiscall vslot 0xB0 => unported;
    /// `CEntity::SetIsStatic(bool)` (vtable +0x10, thiscall)
    pub fn entity_set_is_static(e: GPtr<u8>, b: u8) = thiscall vslot 0x10 => unported;
    /// `CHeli::TestSniperCollision(CVector* start, CVector* end)` (0x6C6890)
    pub fn heli_test_sniper_collision(a: GPtr<u8>, b: GPtr<u8>) = cdecl 0x6C6890 => unported;
}

pub fn bullet(i: usize) -> GPtr<u8> {
    BULLETS.ptr().cast::<u8>().byte_add((i * BULLET_SIZE) as isize)
}

pub fn shot(i: usize) -> GPtr<u8> {
    SHOTS.ptr().cast::<u8>().byte_add((i * SHOT_SIZE) as isize)
}

fn rand_table(i: i32) -> f32 {
    SHOT_RAND_TABLE.ptr().cast::<f32>().wrapping_index(i).read()
}

/// The "first free slot" scan of `AddBullet` / `AddShot`: slot 0 if inactive, else the loop
/// `while (p < end) { c = p[next].active; p = next; i++; if (!c) break; }`, which reads the active
/// byte one element past the array when every slot is in use (original out-of-bounds read).
fn first_free(active0: GPtr<u8>, size: usize, n: usize) -> usize {
    if active0.read() == 0 {
        return 0;
    }
    let mut i = 0;
    while i < n {
        let c = active0.byte_add(((i + 1) * size) as isize).read();
        i += 1;
        if c == 0 {
            break;
        }
    }
    i
}

#[hook]
impl BulletInfo {
    /// `CBulletInfo::Initialise()` (0x735FD0): every bullet inactive, type 22, time and creator 0.
    #[hook(addr = 0x735FD0, conv = cdecl, name = "CBulletInfo::Initialise", expect = "B8 40 87 C8 00")]
    pub fn initialise() {
        for i in 0..NUM_BULLETS {
            let b = BulletInfo::from(bullet(i));
            b.exists().write_raw(0);
            b.weapon_type().write(0x16);
            b.destroy_time().write(0.0);
            b.creator().write(None);
        }
    }

    /// `CBulletInfo::AddBullet(CEntity* creator, eWeaponType, CVector pos, CVector velocity)` (0x736010):
    /// false when all 8 are in use; else type, creator, damage (`GetWeaponInfo(type, 1)` +0x22), position,
    /// velocity, time `(float)(now + 1000)`, active.
    #[hook(addr = 0x736010, conv = cdecl, name = "CBulletInfo::AddBullet", expect = "51 A0 4C 87 C8 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_bullet(creator: Entity, ty: i32, px: f32, py: f32, pz: f32, vx: f32, vy: f32, vz: f32) -> u8 {
        let i = first_free(bullet(0).byte_add(0xC), BULLET_SIZE, NUM_BULLETS);
        if i == NUM_BULLETS {
            return 0;
        }
        let b = BulletInfo::from(bullet(i));
        b.creator().set(creator);
        b.weapon_type().write(ty);
        b.damage().write((get_weapon_info(ty, 1).damage().read()) as i16);
        wv(b.ptr(), 0x10, [px, py, pz]);
        wv(b.ptr(), 0x1C, [vx, vy, vz]);
        b.exists().write_raw(1);
        b.destroy_time().write(xi(time_ms().wrapping_add(1000) as i32).to_f32());
        1
    }
}

#[hook]
impl ShotInfo {
    /// `CShotInfo::Initialise()` (0x739B60): every shot: origin and direction 0 (zeroed temporaries),
    /// inactive, type 22, spread 1.0, creator 0, time 0; then `ms_afRandTable[i] = -0.05 + 0.005*i`
    /// accumulated on the x87 stack.
    #[hook(addr = 0x739B60, conv = cdecl, name = "CShotInfo::Initialise", expect = "83 EC 18 53 55")]
    pub fn initialise() {
        for i in 0..NUM_SHOTS {
            let s = ShotInfo::from(shot(i));
            s.origin().x().write(0.0);
            s.origin().y().write(0.0);
            s.origin().z().write(0.0);
            s.target_offset().x().write(0.0);
            s.exist().write_raw(0);
            s.executed().write_raw(0);
            s.weapon_type().write(0x16);
            s.target_offset().y().write(0.0);
            s.range().write(f32::from_bits(0x3F80_0000));
            s.creator().write(None);
            s.destroy_time().write(0.0);
            s.target_offset().z().write(0.0);
        }
        let mut v = X87::from_f32(f32::from_bits(0xBD4C_CCCD));
        let t = SHOT_RAND_TABLE.ptr().cast::<f32>();
        for i in 0..20 {
            t.wrapping_index(i).write(v.to_f32());
            v = v.fadd_m(f32::from_bits(0x3BA3_D70A));
        }
    }

    /// `CShotInfo::AddShot(CEntity* creator, eWeaponType, CVector origin, CVector target)` (0x739C30):
    /// false when all 100 are in use; else type, origin, direction `target - origin` (f32 per axis),
    /// active, not executed, spread = info+0x60; with info+0x68 != 0 (or NaN) the direction is jittered
    /// by `ms_afRandTable[rand() % 20]` (x, y scaled by info+0x68, z unscaled); normalised; times the
    /// speed info+0x5C (+ a table entry with flag 0x20000); creator; destroy time `(float)_ftol(info+0x64
    /// + (float)now)`.
    #[hook(addr = 0x739C30, conv = cdecl, name = "CShotInfo::AddShot", expect = "83 EC 10 53 56")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_shot(creator: Entity, ty: i32, ox: f32, oy: f32, oz: f32, tx: f32, ty_: f32, tz: f32) -> u8 {
        let info = get_weapon_info(ty, 1);
        let i = first_free(shot(0).byte_add(0x28), SHOT_SIZE, NUM_SHOTS);
        if i == NUM_SHOTS {
            return 0;
        }
        let s = ShotInfo::from(shot(i));
        let dx = x(tx).fsub_m(ox).to_f32();
        let dy = x(ty_).fsub_m(oy).to_f32();
        wv(s.ptr(), 4, [ox, oy, oz]);
        s.weapon_type().write(ty);
        let dz = x(tz).fsub_m(oz).to_f32();
        wv(s.ptr(), 0x10, [dx, dy, dz]);
        s.exist().write_raw(1);
        s.executed().write_raw(0);
        s.range().write(info.radius().read());
        let mut f = Fpu::new();
        f.fld(info.spread().read());
        f.fcomp_m(0.0);
        if f.jp(0x44) {
            let r = sa_core::orig::at_site(0x739D06, rand) % 20;
            s.target_offset().x().write(x(rand_table(r)).fmul_m(info.spread().read()).fadd_m(s.target_offset().x().read()).to_f32());
            let r = sa_core::orig::at_site(0x739D21, rand) % 20;
            s.target_offset().y().write(x(rand_table(r)).fmul_m(info.spread().read()).fadd_m(s.target_offset().y().read()).to_f32());
            let r = sa_core::orig::at_site(0x739D44, rand) % 20;
            s.target_offset().z().write(x(rand_table(r)).fadd_m(s.target_offset().z().read()).to_f32());
        }
        normalise(GPtr::<u8>::cast::<[f32;3]>(s.target_offset().ptr()));
        let speed = if info.flags().read().contains(WeaponInfoFlags::RAND_SPEED) {
            let r = sa_core::orig::at_site(0x739D74, rand) % 20;
            x(info.speed().read()).fadd_m(rand_table(r))
        } else {
            x(info.speed().read())
        };
        s.target_offset().x().write(speed.fmul_m(s.target_offset().x().read()).to_f32());
        s.target_offset().y().write(speed.fmul_m(s.target_offset().y().read()).to_f32());
        s.target_offset().z().write(speed.fmul_m(s.target_offset().z().read()).to_f32());
        s.creator().set(creator);
        let now = time_ms();
        let mut t = xi(now as i32);
        if (now as i32) < 0 {
            t = t.fadd_m(4_294_967_296.0);
        }
        let t = x(info.lifespan().read()).fadd(t);
        s.destroy_time().write(xi(ftol32(t)).to_f32());
        1
    }

    /// `CShotInfo::GetFlameThrowerShotPosn(uint8 id, CVector* out)` (0x739DE0): `out` = 0, then the
    /// origin of an active flamethrower (type 37) shot: true.
    #[hook(addr = 0x739DE0, conv = cdecl, name = "CShotInfo::GetFlameThrowerShotPosn", expect = "83 EC 0C 8B 4C 24 14")]
    pub fn get_flame_thrower_shot_posn(id: u8, out: GPtr<u8>) -> u8 {
        wv_bits(out, 0, [0, 0, 0]);
        let s = ShotInfo::from(shot(usize::from(id)));
        if s.exist().read_raw() != 0 && s.weapon_type().read() as u32 == 0x25 {
            wv_bits(out, 0, rv_bits(s.ptr(), 4));
            return 1;
        }
        0
    }

    /// `CShotInfo::Update()` (0x739E60): per shot (counter `i`): an invalid ped creator is cleared; for
    /// active shots: deactivate once `(float)now > destroyTime` (or NaN), slow down by `_CIpow(0.96, ts)`
    /// (flag 0x10000), widen by `ts * 0.075` (flag 0x80000; the original constant, gr has 0.0075), move;
    /// with a creator, the peds of its scanner (entries 16..1, entry 0 never read) within `max(range, 1)`
    /// of the squared distance get set on fire (or, for spray can / extinguisher and once per shot, a
    /// damage event); then the spray can paints the world (direction reflected and doubled as the bytes
    /// do, a frontend sound for the player on result 2), the extinguisher puts out fires, and other types
    /// set cars (every 4th frame by `frame + i`) and the world on fire.
    #[hook(addr = 0x739E60, conv = cdecl, name = "CShotInfo::Update", expect = "55 8B EC 83 E4 F8")]
    pub fn update() {
        for i in 0..NUM_SHOTS {
            let s = ShotInfo::from(shot(i));
            let c = s.creator().get().downcast::<Physical>();
            if !c.is_null() && etype(c.ptr()) == 3 && ped_is_pointer_valid(c.ptr()) == 0 {
                s.creator().write(None);
            }
            if s.exist().read_raw() == 0 {
                continue;
            }
            let info = get_weapon_info(s.weapon_type().read(), 1);
            let flags = info.flags().read().bits();
            let now = time_ms();
            let mut f = Fpu::new();
            f.fild(now as i32);
            if (now as i32) < 0 {
                f.fadd_m(4_294_967_296.0);
            }
            f.fcomp_m(s.destroy_time().read());
            if !f.jne(0x41) {
                s.exist().write_raw(0);
            }
            if flags & 0x10000 != 0 {
                let k = sa_world::physical::shared::ci_pow(X87::from_f64_exact(f64::from(f32::from_bits(0x3F75_C28F))), x(time_step()));
                s.target_offset().x().write(k.fmul_m(s.target_offset().x().read()).to_f32());
                s.target_offset().y().write(k.fmul_m(s.target_offset().y().read()).to_f32());
                s.target_offset().z().write(k.fmul_m(s.target_offset().z().read()).to_f32());
            }
            if flags & 0x80000 != 0 {
                s.range().write(x(time_step()).fmul_m(f32::from_bits(0x3D99_999A)).fadd_m(s.range().read()).to_f32());
            }
            let ts = time_step();
            let mx = x(ts).fmul_m(s.target_offset().x().read());
            let my = x(ts).fmul_m(s.target_offset().y().read());
            let mz = x(ts).fmul_m(s.target_offset().z().read()).to_f32();
            s.origin().x().write(mx.fadd_m(s.origin().x().read()).to_f32());
            s.origin().y().write(my.fadd_m(s.origin().y().read()).to_f32());
            s.origin().z().write(x(mz).fadd_m(s.origin().z().read()).to_f32());
            if s.creator().read().is_some() {
                shot_hit_peds(s, info);
            }
            let ty = s.weapon_type().read() as u32;
            if ty == 0x29 {
                if s.executed().read_raw() != 0 {
                    continue;
                }
                let mut n = [0f32; 3];
                let res = spray_paint_world(s.origin().ptr(), lp(&mut n).cast(), s.range().read(), 1);
                if res == 0 {
                    continue;
                }
                s.executed().write_raw(1);
                let mut f = Fpu::new();
                f.fld(n[1]);
                f.fmul_m(s.target_offset().y().read());
                f.fld(n[2]);
                f.fmul_m(s.target_offset().z().read());
                f.faddp(1);
                f.fld(n[0]);
                f.fmul_m(s.target_offset().x().read());
                f.faddp(1);
                f.fld(n[0]);
                f.fmul_st(1);
                f.fld(n[1]);
                f.fmul_st(2);
                let t44 = f.fstp();
                f.fld(n[2]);
                f.fmul_st(2);
                let t48 = f.fstp();
                f.fld(s.target_offset().x().read());
                f.fsub_st(1);
                s.target_offset().x().write(f.fstp());
                s.target_offset().y().write(x(s.target_offset().y().read()).fsub_m(t44).to_f32());
                s.target_offset().z().write(x(s.target_offset().z().read()).fsub_m(t48).to_f32());
                for off in [0x10, 0x14, 0x18] {
                    let v = x(rf(s.ptr(), off));
                    wf(s.ptr(), off, v.fadd(v).to_f32());
                }
                if res == 2 && s.creator().get().ptr() == find_player_ped(-1) {
                    report_frontend_audio_event(g(0xB6BC90), 0x2B, 0.0, 1.0);
                }
            } else if ty == 0x2A {
                if s.executed().read_raw() != 0 {
                    continue;
                }
                let o = rv(s.ptr(), 4);
                if extinguish_point_with_water(crate::fire::fire_manager().into(), o[0], o[1], o[2], s.range().read(), 2.0) != 0 {
                    s.executed().write_raw(1);
                }
            } else {
                let o = rv(s.ptr(), 4);
                if frame_counter().wrapping_add(i as u32) & 3 == 0 {
                    set_cars_on_fire(o[0], o[1], o[2], 4.0, s.creator().get().ptr());
                }
                let o = rv(s.ptr(), 4);
                set_world_on_fire(o[0], o[1], o[2], f32::from_bits(0x3DCC_CCCD), s.creator().get().ptr());
            }
        }
    }
}

/// The scanner loop of [`shot_update`] for a shot with a creator.
fn shot_hit_peds(s: ShotInfo, info: WeaponInfo) {
    let mut r = s.range().read();
    let mut f = Fpu::new();
    f.fld(r);
    f.fcomp_m(1.0);
    if !f.jp(5) {
        r = 1.0;
    }
    let scan = rp(s.creator().get().ptr(), 0x47C).byte_add(0x130);
    for n in (1..=16isize).rev() {
        let p = Ped::from(rp(scan, n * 4));
        if p.is_null() || ped_is_pointer_valid(p.ptr()) == 0 || p.ped_flags().read().contains(PedFlags::IN_VEHICLE) {
            continue;
        }
        let pp = Vector::from(pos_ptr(p.ptr()));
        let dx = x(pp.x().read()).fsub_m(s.origin().x().read()).to_f32();
        let dy = x(pp.y().read()).fsub_m(s.origin().y().read()).to_f32();
        let dz = x(pp.z().read()).fsub_m(s.origin().z().read()).to_f32();
        if p.physical_flags().read().contains(PhysicalFlags::FIRE_PROOF) || ped_is_ped_in_control(p.ptr()) == 0 {
            continue;
        }
        let mut f = Fpu::new();
        f.fld(dz);
        f.fmul_m(dz);
        f.fld(dy);
        f.fmul_m(dy);
        f.faddp(1);
        f.fld(dx);
        f.fmul_m(dx);
        f.faddp(1);
        f.fcomp_m(r);
        if f.jp(5) {
            continue;
        }
        let ty = s.weapon_type().read() as u32;
        if ty != 0x29 && ty != 0x2A {
            start_fire_target(crate::fire::fire_manager(), Entity::from(p), s.creator().get().ptr(), f32::from_bits(0x3F4C_CCCD), 1, 7000, 100);
            continue;
        }
        if s.executed().read_raw() != 0 {
            continue;
        }
        let pp = Vector::from(pos_ptr(p.ptr()));
        let cp = Vector::from(pos_ptr(s.creator().get().ptr()));
        let mut v = [x(cp.x().read()).fsub_m(pp.x().read()).to_f32(), x(cp.y().read()).fsub_m(pp.y().read()).to_f32()];
        let dir = ped_get_local_direction(p.ptr(), GPtr::<u8>::cast::<f32>(lp(&mut v).cast()));
        let dmg = i32::from(info.damage().read() as i16);
        generate_damage_event(Physical::from(p), s.creator().get().ptr(), s.weapon_type().read(), dmg, 3, dir as u32);
        s.executed().write_raw(1);
    }
}

/// `g_fx` (Fx_c)
const G_FX: usize = 0xA9AE00;
/// `TheCamera`
const THE_CAMERA: usize = 0xB6F028;
/// `AudioEngine`
const AUDIO_ENGINE: usize = 0xB6BC90;
/// `CWorld::pIgnoreEntity`
const IGNORE_ENTITY: usize = 0xB7CD68;
/// `CWorld::bIncludeBikers`, `bIncludeCarTyres`, `bIncludeDeadPeds` (write order of the original)
const INCLUDE_FLAGS: [usize; 3] = [0xB7CD71, 0xB7CD70, 0xB7CD6F];
/// `PlayerSniperBulletStart` / `PlayerSniperBulletEnd`
const SNIPER_START: usize = 0xC888A0;
const SNIPER_END: usize = 0xC888AC;
/// The CRT's `_CIasin` (0x821E70; operand and result in ST0). The bytes compute
/// `fpatan(x, sqrt((1+x)(1-x)))`, i.e. asin (gta-reversed: `asin`). It keeps the caller's precision
/// control (`fldcw (cw & 0x300) | 0x7F`), so under the game's 24-bit precision its result is exact as a
/// double and [`sa_core::orig::x87_unary`] returns it unchanged. Its |x| = 1 path returns the 80-bit
/// constant pi/2, which `x87_unary` rounds to a double; `pi/2 * 57.29578f` rounds to the same f32
/// (89.99999237) from both (checked with exact rationals).
const CI_ASIN: usize = 0x821E70;

#[hook]
impl BulletInfo {
    /// `CBulletInfo::Update()` (0x7360D0), ported from the 1.0 US bytes. Differences from gta-reversed
    /// (the original is kept):
    /// - an expired bullet (`(float)now > destroyTime`) is marked inactive but still moved and tested this
    ///   frame (gr `continue`s);
    /// - the hit entity that `ProcessLineOfSight` fills is ONE local for the whole loop, zeroed once at
    ///   entry, and a bullet is deactivated at the end of its step iff it is non-null (so a later bullet
    ///   sees an earlier bullet's hit whenever `ProcessLineOfSight` leaves the value alone);
    /// - only x and y are bounds-checked (`-3000 < v < 3000`, NaN passes);
    /// - the step `t = timeStep * 0.5f` stays on the x87 stack: x = `t*vx + px` in extended precision,
    ///   y and z round `t*v` to f32 first;
    /// - both `IsSphereVisible` calls take the collision point (gr: the normal);
    /// - the dead-ped hit animation sets the association flags to `(f & 0xFFF7) | 1`;
    /// - the sniper dot product is `(nx*dx + nz*dz) + ny*dy`, compared with 0 in extended precision; its
    ///   f32 copy goes to asin; the angle is `asin(-dot) * 57.29578f`.
    ///
    /// Stack-only differences: `GetCurrentLighting` and the vehicle damage path write their own argument /
    /// scratch slots (not reproduced).
    #[hook(addr = 0x7360D0, conv = cdecl, name = "CBulletInfo::Update", expect = "81 EC 90 00 00 00")]
    pub fn update() {
        let mut hit: GPtr<u8> = GPtr::NULL;
        for i in 0..NUM_BULLETS {
            bullet_step(BulletInfo::from(bullet(i)), &mut hit);
        }
    }
}

fn bullet_step(b: BulletInfo, hit: &mut GPtr<u8>) {
    let c = b.creator().get().downcast::<Physical>();
    if !c.is_null() && etype(c.ptr()) == 3 && ped_is_pointer_valid(c.ptr()) == 0 {
        b.creator().write(None);
    }
    if b.exists().read_raw() == 0 {
        return;
    }
    let now = time_ms();
    let mut f = Fpu::new();
    f.fild(now as i32);
    if (now as i32) < 0 {
        f.fadd_m(cf(0x4F80_0000));
    }
    f.fcomp_m(b.destroy_time().read());
    if !f.jne(0x41) {
        b.exists().write_raw(0);
    }
    let t = x(time_step()).fmul_m(cf(0x3F00_0000));
    let old = rv(b.ptr(), 0x10);
    let mut oldpos: [f32; 3] = old;
    let ty_ = t.fmul_m(b.velocity().y().read()).to_f32();
    let tz = t.fmul_m(b.velocity().z().read()).to_f32();
    let mut newpos: [f32; 3] = [
        t.fmul_m(b.velocity().x().read()).fadd_m(old[0]).to_f32(),
        x(ty_).fadd_m(b.position().y().read()).to_f32(),
        x(tz).fadd_m(b.position().z().read()).to_f32(),
    ];
    // x, then y: out iff `v <= -3000` (`test ah, 0x41; jnp`) or `!(v < 3000)` (`test ah, 1; je`; NaN
    // sets C0 and stays in)
    for v in [newpos[0], newpos[1]] {
        if !x(v).fcom(X87::constant(0xC53B_8000)).test_parity(0x41) || !x(v).fcom(X87::constant(0x453B_8000)).test_any(0x01) {
            b.exists().write_raw(0);
            return;
        }
    }
    let ty = b.weapon_type().read();
    g::<GPtr<u8>>(IGNORE_ENTITY).write(b.creator().get().ptr());
    for a in INCLUDE_FLAGS {
        g::<u8>(a).write(1);
    }
    let mut cp = [0u8; 0x2C];
    let (oldp, newp, cpp) = (lp(&mut oldpos).cast::<u8>(), lp(&mut newpos).cast::<u8>(), lp(&mut cp).cast::<u8>());
    if process_line_of_sight(oldp, newp, cpp, lp(hit).cast(), 1, 1, 1, 1, 1, 0, 0, 1) != 0 {
        bullet_hit(b, ty, hit, ColPoint::from(cpp), oldp, newp);
    }
    for a in INCLUDE_FLAGS {
        g::<u8>(a).write(0);
    }
    g::<GPtr<u8>>(IGNORE_ENTITY).write(GPtr::NULL);
    let np = rv(newp, 0);
    if b.weapon_type().read() as u32 == 0x22 {
        wv(g(SNIPER_START), 0, rv(b.ptr(), 0x10));
        wv(g(SNIPER_END), 0, np);
        heli_test_sniper_collision(g(SNIPER_START), g(SNIPER_END));
    }
    wv(b.ptr(), 0x10, np);
    if !hit.is_null() {
        b.exists().write_raw(0);
    }
}

/// The hit handling of [`bullet_update`] (0x736257..0x736779). `cpp` = the local `CColPoint` (point
/// +0, normal +0x10, surfaceB +0x23, pieceB +0x24, lightingB +0x25); the dwords at +0x23 / +0x24 /
/// +0x25 are pushed whole where the original pushes them.
fn bullet_hit(b: BulletInfo, ty: i32, hit: &mut GPtr<u8>, cpp: ColPoint, oldp: GPtr<u8>, newp: GPtr<u8>) {
    let fx = g::<u8>(G_FX);
    let normal = cpp.normal().ptr();
    check_for_shooting_vehicle_occupant(lp(hit).cast(), cpp.ptr(), ty, oldp, newp);
    let e = Entity::from(*hit);
    let impact = || {
        if camera_is_sphere_visible(g(THE_CAMERA), cpp.ptr(), 1.0) != 0 {
            let l = st0(col_lighting_get_current(ru(cpp.ptr(), 0x25) as u8, 0.5).to_f64()).to_f32();
            fx_add_bullet_impact(fx, cpp.ptr(), normal, u32::from(cpp.surface_type_b().read()), 8, l);
        }
    };
    let set_new_to_point = || wv(newp, 0, rv(cpp.ptr(), 0));
    let attached_to = |e: Entity| {
        let c = b.creator().get().downcast::<Physical>();
        !c.is_null() && etype(c.ptr()) == 3 && e == c.attached_to().get().ptr()
    };
    match etype(e.ptr()) {
        3 => {
            let state = ru(e.ptr(), 0x530);
            if state != 0x36 && state != 0x37 && e != b.creator().get().ptr() {
                let m = e.matrix().get().ptr();
                let pos = if m.is_null() { e.placement().ptr() } else { m.byte_add(0x30) };
                let mut d = [0f32; 3];
                vector_sub(lp(&mut d).cast(), pos, cpp.ptr());
                let mut d2 = [d[0], d[1]];
                let dir = ped_get_local_direction(e.ptr(), GPtr::<u8>::cast::<f32>(lp(&mut d2).cast()));
                let dmg = i32::from(b.damage().read());
                generate_damage_event(e.downcast::<Physical>(), b.creator().get().ptr(), ty, dmg, i32::from(cpp.piece_type_b().read()), i32::from(dir as u8) as u32);
                let crime = if ru(e.ptr(), 0x598) == 6 { 5 } else { 4 };
                report_crime(crime, *hit, b.creator().get().ptr());
                set_new_to_point();
            }
            if localisation_blood() != 0 {
                fx_add_blood(fx, cpp.ptr(), normal, 8, rf(e.ptr(), 0x12C));
                if ru(e.ptr(), 0x530) == 0x37 {
                    let id = if clump_get_first_association(e.rw_object().read(), 0x800).is_null() { 0x24 } else { 0x27 };
                    let assoc = AnimBlendAssociation::from(blend_animation(e.rw_object().read(), 0, id as u32, 8.0));
                    if !assoc.is_null() {
                        assoc_set_current_time(assoc.ptr(), 0.0);
                        assoc.flags().write(AnimFlags::from_bits_retain((assoc.flags().read().bits() & 0xFFF7) | 1));
                    }
                }
                set_new_to_point();
            }
        }
        2 => {
            if !attached_to(e) {
                let piece = cpp.piece_type_b().read();
                if (0xD..=0x10).contains(&piece) {
                    vehicle_burst_tyre(e.ptr(), ru(cpp.ptr(), 0x24), 1);
                    fx_add_tyre_burst(fx, cpp.ptr(), normal);
                } else {
                    let p = rv(cpp.ptr(), 0);
                    let dmg = xi(i32::from(b.damage().read())).to_f32();
                    vehicle_inflict_damage(e.ptr(), b.creator().get().ptr(), b.weapon_type().read(), dmg, p[0], p[1], p[2]);
                    if b.weapon_type().read() as u32 == 0x25 {
                        start_fire_target(crate::fire::fire_manager(), Entity::from(*hit), b.creator().get().ptr(), cf(0x3F4C_CCCD), 1, 7000, 100);
                    } else {
                        impact();
                    }
                }
            }
        }
        _ => {
            impact();
            let e = Entity::from(*hit);
            if !attached_to(e) {
                let creator = b.creator().get().downcast::<Ped>();
                match etype(e.ptr()) {
                    4 => object_hit(b, e.downcast::<Object>(), creator, cpp, normal),
                    1 if !creator.is_null() && etype(creator.ptr()) == 3 => {
                        let pd = creator.player_data().read();
                        if !pd.is_null() {
                            wu(pd, 0x9C, i32::from(e.model_index().read() as i16) as u32);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    let e = *hit;
    if b.weapon_type().read() as u32 == 0x22 {
        let o = rv(oldp, 0);
        let n = rv(newp, 0);
        let mut d = [x(n[0]).fsub_m(o[0]).to_f32(), x(n[1]).fsub_m(o[1]).to_f32(), x(n[2]).fsub_m(o[2]).to_f32()];
        normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut d).cast()));
        let nv = rv(normal, 0);
        let dot = x(nv[0]).fmul_m(d[0]).fadd(x(nv[2]).fmul_m(d[2])).fadd(x(nv[1]).fmul_m(d[1]));
        let dot32 = dot.to_f32();
        // `fcomp 0.0; test ah, 5; jp` skips unless C0 alone (dot < 0)
        if !dot.fcom(X87::zero()).test_parity(0x05) {
            let a = st0(sa_core::orig::x87_unary(CI_ASIN, x(dot32).fchs().to_f64()));
            let angle = a.fmul_m(cf(0x4265_2EE0)).to_f32();
            audio_report_bullet_hit(g(AUDIO_ENGINE), e, ru(cpp.ptr(), 0x23), cpp.ptr(), angle);
        }
    }
    let p = rv(cpp.ptr(), 0);
    glass_was_hit_by_bullet(e, p[0], p[1], p[2]);
}

/// The object branch of the hit handling (0x736576..0x736697).
fn object_hit(b: BulletInfo, o: Object, creator: Ped, cpp: ColPoint, normal: GPtr<u8>) {
    let ty = b.weapon_type().read();
    if o.col_damage_effect().read() >= 200 {
        let info = o.object_info().get();
        match info.gun_break_mode().read() {
            1 => object_damage(o.ptr(), 151.0, cpp.ptr(), normal, creator.ptr(), ty as u32),
            2 => object_damage(o.ptr(), x(info.smash_multiplier().read()).fmul_m(cf(0x4317_0000)).to_f32(), cpp.ptr(), normal, creator.ptr(), ty as u32),
            _ => {}
        }
        object_damage(o.ptr(), 50.0, cpp.ptr(), normal, b.creator().get().ptr(), (b.weapon_type().read()) as u32);
        return;
    }
    if !o.physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE) {
        let info = o.object_info().get();
        // `fcomp 99.9f; test ah, 5; jp`: only `< 99.9` continues
        if !x(info.col_damage_multiplier().read()).fcom(X87::constant(0x42C7_CCCD)).test_parity(0x05) {
            if entity_get_is_static(o.ptr()) as u8 != 0 {
                // `fcomp 0.0; test ah, 0x41; jp`: `<= 0` continues
                if !x(info.uproot_limit().read()).fcom(X87::zero()).test_parity(0x41) {
                    entity_set_is_static(o.ptr(), 0);
                    physical_add_to_moving_list(o.ptr());
                }
            }
            if entity_get_is_static(o.ptr()) as u8 == 0 {
                let mut f = [0f32; 3];
                vector_scale(lp(&mut f).cast(), cf(0xC0F0_0000), normal);
                physical_apply_move_force(o.ptr(), sa_math::vector::CVector::new(f[0], f[1], f[2]));
            }
            object_damage(o.ptr(), 50.0, cpp.ptr(), normal, b.creator().get().ptr(), (b.weapon_type().read()) as u32);
            return;
        }
    }
    object_damage(o.ptr(), 50.0, cpp.ptr(), normal, creator.ptr(), ty as u32);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_BULLET_INFO_INITIALISE,
    HOOK_BULLET_INFO_ADD_BULLET,
    HOOK_SHOT_INFO_INITIALISE,
    HOOK_SHOT_INFO_ADD_SHOT,
    HOOK_SHOT_INFO_GET_FLAME_THROWER_SHOT_POSN,
    HOOK_SHOT_INFO_UPDATE,
    HOOK_BULLET_INFO_UPDATE,
];
