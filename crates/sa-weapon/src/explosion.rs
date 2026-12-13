//! `CExplosion` (PORT-WEAPON-PED): the array helpers. Ported from the 1.0 US bytes (gta-reversed
//! `Explosion.cpp`, `docs/re/specs/WEAPON/CExplosion.deviations.md`).
//!
//! `CExplosion::aExplosions[16]` (0x7C each) at 0xC88950: +0 type, +4 position, +0x10 radius,
//! +0x14 expansion rate, +0x18 victim / +0x1C creator (entities), +0x20 time to live, +0x24 ...,
//! +0x28 active (counter), +0x29 active counter, +0x2A makes sound, +0x2C created time, +0x30 ...,
//! +0x34 ..., +0x38 visibility / damage, +0x3C ... (the fields written below are as the bytes do).

use sa_core::views::{Entity, Vector};
use sa_core::view::View;
use sa_core::views::Physical;
use sa_world::views::Ped;
use crate::views::Explosion;
use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use crate::bindings::explosion_clear_all;

use crate::common::*;
use sa_core::shared_globals::FIRE_MANAGER;
use sa_core::mvpb_app::INTERESTING_EVENTS;
use sa_world::globals::TEX_HELI;

pub const EXPLOSION_SIZE: usize = 0x7C;
pub const NUM_EXPLOSIONS: usize = 16;
const _: () = assert!(EXPLOSION_SIZE == sa_core::layouts::size::CExplosion);

sa_core::globals! {
    list GLOBALS;
    /// `CExplosion::aExplosions[16]`
    pub static EXPLOSIONS @ 0xC88950: [u8; NUM_EXPLOSIONS * EXPLOSION_SIZE] = [0; NUM_EXPLOSIONS * EXPLOSION_SIZE];
}

pub use sa_core::bindings::vector_normalise as normalise;
pub use sa_world::bindings::vec_mul_assign;
pub use sa_world::bindings::vector_add_assign as vec_add_assign;
pub use crate::bindings::try_to_start_fire_at_coors;
pub use crate::bindings::add_explosion as add_explosion_call;
pub use sa_world::bindings::fx_create_system as create_fx_system;
pub use sa_world::bindings::set_cars_on_fire;
pub use sa_world::bindings::set_world_on_fire;
pub use sa_world::bindings::world_process_vertical_line as process_vertical_line;
pub use sa_world::bindings::add_light;
orig! {
    /// `CWorld::TriggerExplosion(const CVector&, float radius, float visibleDistance, CEntity* victim,
    /// CEntity* creator, bool processVehicleBombTimer, float damage)` (0x56B790); raw words as pushed
    pub fn trigger_explosion(pos: GPtr<u8>, radius: u32, vis: u32, victim: GPtr<u8>, creator: GPtr<u8>, b: u32, dmg: u32) = cdecl 0x56B790 => unported;
    /// `CWorld::SetPedsOnFire(float x, y, z, float radius, CEntity*)` (0x565610)
    pub fn set_peds_on_fire(x: u32, y: u32, z: u32, r: f32, e: GPtr<u8>) = cdecl 0x565610 => unported;
}

/// `aExplosions[i]`.
pub fn explosion(i: usize) -> Explosion {
    Explosion::from(EXPLOSIONS.ptr()).offset(i as isize)
}

/// `aExplosions[(uint8)i]` (the byte index of the accessors).
fn by_id(i: u8) -> Explosion {
    explosion(usize::from(i))
}

/// The absolute address `a` inside the array (the inner loop of `ClearAllExplosions` writes fixed
/// addresses).
fn at_addr(a: usize) -> GPtr<u8> {
    EXPLOSIONS.ptr().cast::<u8>().byte_add(a as isize - 0xC88950)
}

#[hook]
impl Explosion {
    /// `CExplosion::ClearAllExplosions()` (0x736840): per explosion: position 0 (zeroed temporaries),
    /// type 0, +0x10 1.0, +0x34/+0x14/+0x38/+0x18/+0x1C/+0x20/+0x2C/+0x3C 0, +0x28 byte 0, +0x2A byte 1;
    /// then an inner loop that does not depend on the explosion (original bug: it writes the same three
    /// pairs of fixed addresses 0xC88990.. / 0xC889B4.. every time).
    #[hook(addr = 0x736840, conv = cdecl, name = "CExplosion::ClearAllExplosions", expect = "83 EC 0C 53 55")]
    pub fn clear_all_explosions() {
        for i in 0..NUM_EXPLOSIONS {
            let e = explosion(i);
            e.position().x().write(0.0);
            e.position().y().write(0.0);
            e.position().z().write(0.0);
            e.type_().write(0);
            e.radius().write(f32::from_bits(0x3F80_0000));
            e.visible_distance().write(0.0);
            e.propagation_rate().write(0.0);
            e.ground_z().write(0.0);
            e.creator().write(None);
            e.victim().write(None);
            e.expire_time().write(0.0);
            e.active_counter().write(0);
            e.created_time().write(0.0);
            wb(e.ptr(), 0x2A, 1);
            e.fuel_timer().write(0);
            for k in 0..3usize {
                let edx = 0xC88994 + k * 0x88;
                let esi = 0xC889C0 + k * 0x80;
                wu(at_addr(edx - 4), 0, 0);
                wu(at_addr(edx), 0, 0);
                wu(at_addr(edx + 4), 0, 0);
                wu(at_addr(esi - 0xC), 0, 0);
                wu(at_addr(esi), 0, 0);
            }
        }
    }

    /// `CExplosion::Initialise()` (0x736A40): `jmp ClearAllExplosions`.
    #[hook(addr = 0x736A40, conv = cdecl, name = "CExplosion::Initialise", expect = "E9 FB FD FF FF 90")]
    pub fn initialise() {
        explosion_clear_all();
    }

    /// `CExplosion::GetExplosionActiveCounter(uint8 id)` (0x736900): byte +0x29.
    #[hook(addr = 0x736900, conv = cdecl, name = "CExplosion::GetExplosionActiveCounter", expect = "0F B6 44 24 04")]
    pub fn get_explosion_active_counter(id: u8) -> u32 {
        (u32::from(id) * EXPLOSION_SIZE as u32) & 0xFFFF_FF00 | u32::from(by_id(id).make_sound().read_raw())
    }

    /// `CExplosion::ResetExplosionActiveCounter(uint8 id)` (0x736910).
    #[hook(addr = 0x736910, conv = cdecl, name = "CExplosion::ResetExplosionActiveCounter", expect = "0F B6 44 24 04")]
    pub fn reset_explosion_active_counter(id: u8) {
        by_id(id).make_sound().write_raw(0);
    }

    /// `CExplosion::DoesExplosionMakeSound(uint8 id)` (0x736920): byte +0x2A.
    #[hook(addr = 0x736920, conv = cdecl, name = "CExplosion::DoesExplosionMakeSound", expect = "0F B6 44 24 04")]
    pub fn does_explosion_make_sound(id: u8) -> u32 {
        (u32::from(id) * EXPLOSION_SIZE as u32) & 0xFFFF_FF00 | u32::from(rb(by_id(id).ptr(), 0x2A))
    }

    /// `CExplosion::GetExplosionType(uint8 id)` (0x736930).
    #[hook(addr = 0x736930, conv = cdecl, name = "CExplosion::GetExplosionType", expect = "0F B6 44 24 04")]
    pub fn get_explosion_type(id: u8) -> u32 {
        by_id(id).type_().read() as u32
    }

    /// `CExplosion::GetExplosionPosition(uint8 id)` (0x736940): `&aExplosions[id].pos`.
    #[hook(addr = 0x736940, conv = cdecl, name = "CExplosion::GetExplosionPosition", expect = "0F B6 44 24 04")]
    pub fn get_explosion_position(id: u8) -> GPtr<u8> {
        by_id(id).ptr().byte_add(4)
    }

    /// `CExplosion::TestForExplosionInArea(type, minX, maxX, minY, maxY, minZ, maxZ)` (0x736950): an
    /// active explosion (+0x28) of `type` (or any for -1) with `min <= pos <= max` per axis.
    #[hook(addr = 0x736950, conv = cdecl, name = "CExplosion::TestForExplosionInArea", expect = "8B 54 24 04 B9 54 89 C8 00")]
    pub fn test_for_explosion_in_area(ty: i32, x1: f32, x2: f32, y1: f32, y2: f32, z1: f32, z2: f32) -> u8 {
        for i in 0..NUM_EXPLOSIONS {
            let e = explosion(i);
            if e.active_counter().read() == 0 {
                continue;
            }
            if e.type_().read() != ty && ty != -1 {
                continue;
            }
            if crate::fire::in_range(e.position().x().read(), x1, x2)
                && crate::fire::in_range(e.position().y().read(), y1, y2)
                && crate::fire::in_range(e.position().z().read(), z1, z2)
            {
                return 1;
            }
        }
        0
    }

    /// `CExplosion::RemoveAllExplosionsInArea(CVector pos, float radius)` (0x7369E0): active explosions
    /// with `radius*radius > (dx² + dz²) + dy²` are deactivated.
    #[hook(addr = 0x7369E0, conv = cdecl, name = "CExplosion::RemoveAllExplosionsInArea", expect = "B9 58 89 C8 00")]
    pub fn remove_all_explosions_in_area(px: f32, py: f32, pz: f32, r: f32) {
        for i in 0..NUM_EXPLOSIONS {
            let e = explosion(i);
            if e.active_counter().read() == 0 {
                continue;
            }
            let mut f = Fpu::new();
            f.fld(pz);
            f.fsub_m(e.position().z().read());
            f.fld(py);
            f.fsub_m(e.position().y().read());
            f.fld(px);
            f.fsub_m(e.position().x().read());
            f.fld_st(0);
            f.fmul_st(1);
            f.fld_st(3);
            f.fmul_st(4);
            f.faddp(1);
            f.fld_st(2);
            f.fmul_st(3);
            f.faddp(1);
            f.fld(r);
            f.fmul_m(r);
            f.fcompp();
            if !f.jne(0x41) {
                e.active_counter().write(0);
            }
        }
    }
}

use sa_world::world::stats::u32_as_x87 as u32_x87;
#[hook]
impl Explosion {
    /// `CExplosion::Update()` (0x737620): per active explosion (fields relative to the entry):
    /// - a pending trigger (+0x30): after its time it is cleared and, with +0x34 != 0 (or NaN),
    ///   `CWorld::TriggerExplosion(pos, radius, +0x34, victim, creator, type in {2,5,8,9,10}, +0x24)` (the
    ///   false flag is the type dword with AL cleared, as the bytes push it);
    /// - else: radius += ts * rate; remaining = `_ftol(endTime - (float)now)`; by type (jump table
    ///   0x737B18): cars/heli/boat (4..6): with a victim and `(rand() & 31) == 0` a creeping fire near
    ///   the VICTIM (`v = normalise(b, a, 0) * GRN(1, 2) + victimPos`, z + 2; the first random value goes
    ///   to y), and every other frame a light (15, 1, 0.7, 0.5); types 0,2,3,7,8,9: every other frame a
    ///   light (20, 1, 1, 0.5), and for type 7 `GRN(0, 100) < 5` with a victim another explosion (type 2)
    ///   at the victim; molotov (1): peds/cars on fire (6.0) and the world (0.1), and on the first
    ///   counter value the ground height below `pos + 5` (else `pos.z`) into +0x38;
    /// - the counter (+0x28) goes up while time remains, else 0 (inactive); the fuel timer (+0x3C) drops by
    ///   `_ftol(ts * 0.02 * -1000)`; for types 4..7 with the timer <= 200 each of the three fuel jets with a
    ///   positive speed emits "explosion_fuel_car" at `pos + dir * (timer * 0.001 * k + speed)`.
    #[hook(addr = 0x737620, conv = cdecl, name = "CExplosion::Update", expect = "81 EC 8C 00 00 00")]
    pub fn update() {
        for i in 0..NUM_EXPLOSIONS {
            let e = explosion(i);
            if e.active_counter().read() == 0 {
                continue;
            }
            let trig = e.particles_expire_time().read();
            if trig != 0 {
                if time_ms() <= trig {
                    continue;
                }
                e.particles_expire_time().write(0);
                let mut f = Fpu::new();
                f.fld(e.visible_distance().read());
                f.fcomp_m(0.0);
                if !f.jp(0x44) {
                    continue;
                }
                let ty = e.type_().read() as u32;
                let flag = if matches!(ty, 2 | 5 | 8 | 9 | 10) { 1 } else { ty & 0xFFFF_FF00 };
                trigger_explosion(e.position().ptr(), e.radius().read().to_bits(), e.visible_distance().read().to_bits(), e.victim().get().ptr(), e.creator().get().ptr(), flag, e.damage_percentage().read().to_bits());
                continue;
            }
            e.radius().write(x(time_step()).fmul_m(e.propagation_rate().read()).fadd_m(e.radius().read()).to_f32());
            let p0 = rv(e.ptr(), 4);
            let remaining = ftol32(u32_x87(time_ms()).fsubr_m(e.expire_time().read()));
            let ty = e.type_().read() as u32;
            match ty {
                4..=6 => {
                    let victim = e.victim().get().downcast::<Physical>();
                    if !victim.is_null() && sa_core::orig::at_site(0x737717 + 5, rand) & 0x1F == 0 {
                        let a = st0(random_float(-0.5, 0.5).to_f64()).to_f32();
                        let b = st0(random_float(-0.5, 0.5).to_f64()).to_f32();
                        let mut v = [b, a, 0.0];
                        normalise(GPtr::<u8>::cast::<[f32;3]>(lp(&mut v).cast()));
                        let k = st0(random_float(1.0, 2.0).to_f64()).to_f32();
                        vec_mul_assign(lp(&mut v).cast(), k);
                        vec_add_assign(lp(&mut v).cast(), pos_ptr(e.victim().get().ptr()));
                        let z = x(v[2]).fadd_m(2.0).to_f32();
                        v[2] = z;
                        try_to_start_fire_at_coors(v[0], v[1], z, 0, 1, 0, 10.0);
                    }
                    if frame_counter() & 1 != 0 {
                        add_light(0, p0[0], p0[1], p0[2], f32::from_bits(0), f32::from_bits(0), f32::from_bits(0), 15.0, 1.0, f32::from_bits(0x3F33_3333), 0.5, 0, 1, GPtr::NULL);
                    }
                }
                0 | 2 | 3 | 7 | 8 | 9 => {
                    if frame_counter() & 1 != 0 {
                        let p = rv(e.ptr(), 4);
                        add_light(0, p[0], p[1], p[2], f32::from_bits(0), f32::from_bits(0), f32::from_bits(0), 20.0, 1.0, 1.0, 0.5, 0, 1, GPtr::NULL);
                    }
                    if ty == 7 && random_int(0, 100) < 5 {
                        let victim = e.victim().get().downcast::<Physical>();
                        if !victim.is_null() {
                            let vp = rv(pos_ptr(victim.ptr()), 0);
                            add_explosion_call(victim.downcast::<Entity>(), e.creator().get(), 2, vp[0], vp[1], vp[2], 0, 1, -1.0, 0);
                        }
                    }
                }
                1 => {
                    let p = rv_bits(e.ptr(), 4);
                    set_peds_on_fire(p[0], p[1], p[2], 6.0, e.creator().get().ptr());
                    set_cars_on_fire(f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]), 6.0, e.creator().get().ptr());
                    set_world_on_fire(f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]), f32::from_bits(0x3DCC_CCCD), e.creator().get().ptr());
                    if e.active_counter().read() == 1 {
                        let p = rv(e.ptr(), 4);
                        let mut v = [p[0], p[1], x(p[2]).fadd_m(5.0).to_f32()];
                        let mut cp = [0u8; 0x2C];
                        let mut ent = GPtr::NULL;
                        if process_vertical_line(lp(&mut v).cast(), -1000.0, lp(&mut cp).cast(), GPtr::<GPtr<u8>>::cast::<u8>(lp(&mut ent)), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
                            e.ground_z().write(f32::from_bits(u32::from_le_bytes([cp[8], cp[9], cp[10], cp[11]])));
                        } else {
                            e.ground_z().write(f32::from_bits(e.position().z().read().to_bits()));
                        }
                    }
                }
                _ => {}
            }
            if remaining > 0 {
                e.active_counter().write(e.active_counter().read().wrapping_add(1));
            } else {
                e.active_counter().write(0);
            }
            let d = ftol32(x(time_step()).fmul_m(f32::from_bits(0x3CA3_D70A)).fmul_m(-1000.0));
            let timer = (e.fuel_timer().read() as u32).wrapping_sub(d as u32);
            e.fuel_timer().write(timer as i32);
            if !matches!(ty, 4..=7) || timer > 200 {
                continue;
            }
            for k in 0..3isize {
                let speed = rf(e.ptr(), 0x64 + 4 * k);
                let mut f = Fpu::new();
                f.fld(speed);
                f.fcomp_m(0.0);
                if f.jne(0x41) {
                    continue;
                }
                let s = u32_x87(e.fuel_timer().read() as u32)
                    .fmul_m(f32::from_bits(0x3A83_126F))
                    .fmul_m(rf(e.ptr(), 0x70 + 4 * k))
                    .fadd_m(rf(e.ptr(), 0x64 + 4 * k));
                let dir = Vector::from(e.ptr().byte_add(0x40 + 0xC * k));
                let sx = s.fmul_m(dir.x().read());
                let sy = s.fmul_m(dir.y().read()).to_f32();
                let sz = s.fmul_m(dir.z().read()).to_f32();
                let p = rv(e.ptr(), 4);
                let mut pos = [sx.fadd_m(p[0]).to_f32(), x(p[1]).fadd_m(sy).to_f32(), x(p[2]).fadd_m(sz).to_f32()];
                let fx = create_fx_system(g(0xA9AE80), g(0x872BC8), lp(&mut pos).cast(), GPtr::NULL, 0);
                if !fx.is_null() {
                    fx_play_and_kill(fx);
                }
            }
        }
    }
}

pub use crate::bindings::pad_start_shake_distance;
pub use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
pub use sa_world::bindings::entity_register_reference as register_reference;
pub use sa_input::bindings::get_pad as pad_get_pad;
pub use sa_world::bindings::stats_increment_stat;
pub use sa_world::bindings::cam_shake;
pub use sa_world::bindings::find_ground_z_for_3d_coord;
pub use sa_world::bindings::is_coop_game_going_on;
pub use sa_world::bindings::report_crime;
pub use sa_world::bindings::vector_sub;
pub use sa_world::bindings::get_water_level_no_waves;
pub use sa_world::bindings::interesting_events_add;
pub use sa_core::bindings::find_player_ped;
pub use sa_world::bindings::add_permanent_shadow;
pub use sa_world::bindings::explosion_audio_add_event;

/// `g_fxMan`
const FX_MAN: usize = 0xA9AE80;
/// `CAEExplosionAudioEntity` of `CExplosion` (0xC888D0)
const EXPLOSION_AUDIO: usize = 0xC888D0;
/// `TheCamera`
const THE_CAMERA: usize = 0xB6F028;
/// `CModelInfo::ms_modelInfoPtrs`
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
/// fx names in `.rdata`
const FX_SMALL: usize = 0x872BB8;
const FX_MOLOTOV: usize = 0x872BA4;
const FX_MEDIUM: usize = 0x872B90;
const FX_LARGE: usize = 0x872B80;
const FX_TINY: usize = 0x872B70;
/// `1 / 32767` (0x858C7C)
const RAND_K: u32 = 0x3800_0100;

/// The free-slot scan of `AddExplosion`: slot 0 when its active byte (+0x28) is 0, else `while (p <
/// &a[16].active) { c = p[next]; p = next; i++; if (!c) break; }`, which reads the active byte one element
/// past the array (0xC89138) when every slot is in use (original out-of-bounds read).
fn first_free() -> usize {
    let a0 = explosion(0).ptr().byte_add(0x28);
    if a0.read() == 0 {
        return 0;
    }
    let mut i = 0;
    while i < NUM_EXPLOSIONS {
        let c = a0.byte_add(((i + 1) * EXPLOSION_SIZE) as isize).read();
        i += 1;
        if c == 0 {
            break;
        }
    }
    i
}

/// `rand() * (1/32767)` as the x87 value (`fild; fmul [0x858C7C]`).
fn rand_unit(site: u32) -> X87 {
    xi(sa_core::orig::at_site(site, rand)).fmul_m(cf(RAND_K))
}

/// The fx matrix of `victim` (`RwFrame` modelling matrix: `[[victim+0x18]+4] + 0x10`), or null when the
/// entity has no RW object or frame (the original then skips the fx).
fn victim_matrix(victim: Physical) -> GPtr<u8> {
    let rw = victim.rw_object().read();
    if rw.is_null() {
        return GPtr::NULL;
    }
    let m = rp(rw, 4).byte_add(0x10);
    if m.is_null() { GPtr::NULL } else { m }
}

#[hook]
impl Explosion {
    /// `CExplosion::AddExplosion(CEntity* victim, CEntity* creator, eExplosionType type, CVector pos, uint32
    /// lifetime, bool makeSound, float camShake, bool invisible)` (0x736A50, cdecl, AL result). Follows the
    /// bytes (gta-reversed `Explosion.cpp` and `CExplosion.deviations.md` as reading aids):
    ///
    /// - created by player 0's ped: the focused player's info +0x140 += 5 and +0x148 += 7.0 (through the
    ///   protection chunk 0x40A13B, which loads `PlayerInFocus`);
    /// - the first free slot (see [`first_free`]); none: false;
    /// - type, pos, radius 1.0, +0x34 0, +0x38 0, +0x24 1.0; creator into +0x18 and victim into +0x1C with
    ///   `CleanUpOldReference` / `RegisterReference`; active 1, counter 1, sound, fuel timer 0;
    /// - three fuel jets: jet 0 always, jets 1, 2 only when `rand() < 0x3FFF` (else speed 0): direction
    ///   `(2r-1, 2r-1, r*0.8+0.2)`, speed `r*1.5+0.5`, offset `r*10+20` (r = `rand()/32767`, five calls in
    ///   that order, x87 then stored as f32);
    /// - trigger time `now + lifetime` (0 for no lifetime);
    /// - by type: radius / +0x34 (0 / 0 when invisible), end time `(float)(uint32)(now + lifetime + d)`,
    ///   rate 0.5, fx: grenade, rocket (weak rocket: +0x34 200, +0x24 0.2 even when invisible), small
    ///   "explosion_small"; molotov: ground z under `z + 3` replaces z when found, below the water level the
    ///   explosion is marked (no fx, deactivated at the end), "explosion_molotov" with sound volume -36;
    ///   car / quick car: created time, crime 0x11 for the victim, "explosion_medium" at the vehicle model's
    ///   dummy +0x54 (needs a victim); boat / aircraft / tank fire: "explosion_large" (boat/aircraft also the
    ///   created time); mine: ground z under `z + 4` computed and discarded, sound only; object: sound only;
    ///   tiny "explosion_tiny". With a victim the fx is placed at `pos - victimPos` in the victim's frame
    ///   matrix and skipped when the victim has no RW object/frame; the sound (`AddAudioEvent(0x81)`) plays
    ///   only with `makeSound` and a created fx (mine/object: without fx);
    /// - interesting event 0x1B for the victim; in water: inactive, false;
    /// - fires: molotov `(rand() - 2) & 3`, rocket / weak rocket / object `(rand() + 1) & 3` fires around
    ///   the position (fires after the first moved by `r*8 - 4` in x then y), each where the ground (under
    ///   `z + 3`) is found within 10.0 of the explosion z: `StartFire(pos, 0.8, i != 0, creator,
    ///   _ftol(r*0.4*7000 + 5600), 3, 1)`; with any fire a player-0 ped creator increments stat 0xD8;
    /// - permanent shadow at `pos + (0, 0, 5)`; with +0x34 != 0 (or NaN) and no trigger time
    ///   `CWorld::TriggerExplosion` now; camera shake `camShake` (-1.0: 0.2 for molotov, 0.6 else), and
    ///   except for molotov pad shakes for pad 0 and, in a coop game, pad 1; true.
    ///
    /// Kept original: the out-of-bounds active-byte read when full; the weak-rocket fields set even for
    /// invisible explosions; the mine's discarded ground probe; positions written back into the `pos`
    /// argument (molotov ground z) are used by everything after. Not reproduced: the `StartFire` bool word's
    /// upper bytes (ECX left by `_ftol`; the callee reads the byte).
    #[hook(addr = 0x736A50, conv = cdecl, name = "CExplosion::AddExplosion", expect = "83 EC 1C 53 55 56 57")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_explosion(victim: Entity, creator: Entity, ty: i32, px: f32, py: f32, pz: f32, life: u32, sound: u8, shake: f32, invisible: u8) -> u8 {
        let mut in_water: u8 = 0;
        let mut pos = [px, py, pz];
        let posp: GPtr<u8> = lp(&mut pos).cast();
        let mut shake = shake;
        if creator == find_player_ped(-1) {
            let n = usize::from(g::<u8>(0xB7CD74).read()) * 0x190;
            let c = g::<u32>(0xB7CED8 + n);
            c.write(c.read().wrapping_add(5));
            let f = g::<f32>(0xB7CEE0 + n);
            f.write(x(f.read()).fadd_m(7.0).to_f32());
        }
        let slot = first_free();
        if slot == NUM_EXPLOSIONS {
            return 0;
        }
        let e = explosion(slot);
        e.type_().write(ty);
        wv_bits(e.ptr(), 4, [px.to_bits(), py.to_bits(), pz.to_bits()]);
        e.radius().write(f32::from_bits(0x3F80_0000));
        e.visible_distance().write(0.0);
        e.ground_z().write(0.0);
        e.damage_percentage().write(f32::from_bits(0x3F80_0000));
        for (off, ent) in [(0x18isize, creator), (0x1C, victim)] {
            let old = rp(e.ptr(), off);
            if !old.is_null() {
                clean_up_old_reference(old.into(), e.ptr().byte_add(off));
            }
            wp(e.ptr(), off, ent.ptr());
            if !ent.is_null() {
                register_reference(ent, e.ptr().byte_add(off));
            }
        }
        e.active_counter().write(1);
        e.make_sound().write_raw(1);
        wb(e.ptr(), 0x2A, sound);
        e.fuel_timer().write(0);
        for i in 0..3isize {
            let speed = 0x64 + 4 * i;
            let dir = 0x40 + 0xC * i;
            if i != 0 && sa_core::orig::at_site(0x736B59, rand) >= 0x3FFF {
                wu(e.ptr(), speed, 0);
                continue;
            }
            let r = rand_unit(0x736B71);
            wf(e.ptr(), dir, r.fadd(r).fsub_m(1.0).to_f32());
            let r = rand_unit(0x736B8F);
            wf(e.ptr(), dir + 4, r.fadd(r).fsub_m(1.0).to_f32());
            wf(e.ptr(), dir + 8, rand_unit(0x736BAC).fmul_m(cf(0x3F4C_CCCD)).fadd_m(cf(0x3E4C_CCCD)).to_f32());
            wf(e.ptr(), speed, rand_unit(0x736BCE).fmul_m(1.5).fadd_m(0.5).to_f32());
            wf(e.ptr(), speed + 0xC, rand_unit(0x736BF0).fmul_m(10.0).fadd_m(20.0).to_f32());
        }
        let now = time_ms();
        e.particles_expire_time().write(if life != 0 { now.wrapping_add(life) } else { 0 });

        let set_size = |r10: u32, r34: u32| {
            if invisible != 0 {
                e.radius().write(0.0);
                e.visible_distance().write(0.0);
            } else {
                e.radius().write(f32::from_bits(r10));
                e.visible_distance().write(f32::from_bits(r34));
            }
        };
        let end_time = |d: u32| e.expire_time().write(u32_x87(now.wrapping_add(life).wrapping_add(d)).to_f32());
        let created = || e.created_time().write(xi(time_ms() as i32).to_f32());
        // (fx name, volume, at the vehicle dummy) or no fx
        let mut fx: Option<(usize, f32)> = None;
        let mut dummy = false;
        let mut sound_only = false;
        match ty {
            0 | 11 | 12 => {
                if ty == 0 {
                    set_size(0x4110_0000, 0x4396_0000);
                } else {
                    set_size(0x4040_0000, 0x42B4_0000);
                }
                end_time(0x2EE);
                e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                fx = Some((if ty == 12 { FX_TINY } else { FX_SMALL }, 0.0));
            }
            1 => {
                e.visible_distance().write(0.0);
                e.radius().write(f32::from_bits(if invisible != 0 { 0 } else { 0x40C0_0000 }));
                end_time(0xBB8);
                e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                let mut found = [0u8; 1];
                let gz = st0(find_ground_z_for_3d_coord(pos[0], pos[1], x(pos[2]).fadd_m(3.0).to_f32(), lp(&mut found).cast(), GPtr::NULL));
                if found[0] != 0 {
                    pos[2] = gz.to_f32();
                }
                let mut level = [0f32; 1];
                if get_water_level_no_waves((pos[0]).to_bits(), (pos[1]).to_bits(), (pos[2]).to_bits(), GPtr::<u8>::cast::<f32>(lp(&mut level).cast()), GPtr::<u8>::cast::<f32>(GPtr::NULL), GPtr::<u8>::cast::<f32>(GPtr::NULL)) != 0 && {
                    let mut f = Fpu::new();
                    f.fld(pos[2]);
                    f.fcomp_m(level[0]);
                    !f.jp(5)
                } {
                    in_water = 1;
                } else {
                    fx = Some((FX_MOLOTOV, -36.0));
                }
            }
            2 | 3 => {
                set_size(0x4120_0000, 0x4396_0000);
                end_time(0x2EE);
                e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                if ty == 3 {
                    e.visible_distance().write(f32::from_bits(0x4348_0000));
                    e.damage_percentage().write(f32::from_bits(0x3E4C_CCCD));
                }
                fx = Some((FX_SMALL, 0.0));
            }
            4 | 5 => {
                set_size(0x4110_0000, 0x4396_0000);
                end_time(0x109A);
                created();
                e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                let v = e.victim().get().ptr();
                if !v.is_null() {
                    report_crime(0x11, v, GPtr::NULL);
                }
                if e.victim().read().is_some() {
                    fx = Some((FX_MEDIUM, 0.0));
                    dummy = true;
                }
            }
            6 | 7 | 10 => {
                if ty == 10 {
                    set_size(0x4120_0000, 0x4316_0000);
                    end_time(0x2EE);
                } else {
                    set_size(0x41C8_0000, 0x4416_0000);
                    end_time(0xBB8);
                    created();
                }
                e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                fx = Some((FX_LARGE, 0.0));
            }
            8 | 9 => {
                set_size(0x4120_0000, 0x4316_0000);
                end_time(0x2EE);
                if ty == 8 {
                    e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                    find_ground_z_for_3d_coord(pos[0], pos[1], x(pos[2]).fadd_m(4.0).to_f32(), GPtr::NULL, GPtr::NULL);
                } else {
                    e.propagation_rate().write(f32::from_bits(0x3F00_0000));
                }
                sound_only = true;
            }
            _ => {}
        }
        if sound_only && rb(e.ptr(), 0x2A) != 0 {
            explosion_audio_add_event(g(EXPLOSION_AUDIO), 0x81, e.position().ptr(), 0.0);
        }
        if let Some((name, vol)) = fx {
            let mut rel = [0u32; 3];
            let relp: GPtr<u8> = lp(&mut rel).cast();
            let sys = if dummy {
                // the vehicle model's dummy position, then the RW checks of the victim argument
                let mi = g::<GPtr<u8>>(MODEL_INFO_PTRS + (i32::from(rh(e.victim().get().ptr(), 0x22) as i16) as usize).wrapping_mul(4)).read();
                wv_bits(relp, 0, rv_bits(rp(mi, 0x5C), 0x54));
                let m = victim_matrix(victim.downcast::<Physical>());
                if m.is_null() { GPtr::NULL } else { create_fx_system(g(FX_MAN), g(FX_MEDIUM), relp, m, 0) }
            } else if !victim.is_null() {
                let m = victim_matrix(victim.downcast::<Physical>());
                if m.is_null() {
                    GPtr::NULL
                } else {
                    vector_sub(relp, posp, pos_ptr(victim.ptr()));
                    create_fx_system(g(FX_MAN), g(name), relp, m, 0)
                }
            } else {
                create_fx_system(g(FX_MAN), g(name), posp, GPtr::NULL, 0)
            };
            if !sys.is_null() {
                if rb(e.ptr(), 0x2A) != 0 {
                    explosion_audio_add_event(g(EXPLOSION_AUDIO), 0x81, e.position().ptr(), vol);
                }
                fx_play_and_kill(sys);
            }
        }
        if !victim.is_null() {
            interesting_events_add(INTERESTING_EVENTS.ptr().cast(), 0x1B, victim.ptr());
        }
        if in_water != 0 {
            e.active_counter().write(0);
            return 0;
        }
        let fires = match ty {
            1 => Some(sa_core::orig::at_site(0x7372B0, rand).wrapping_sub(2) & 3),
            2 | 3 | 9 => Some(sa_core::orig::at_site(0x7372BA, rand).wrapping_add(1) & 3),
            _ => None,
        };
        if let Some(n) = fires.filter(|&n| n != 0) {
            for i in 0..n {
                let mut t = rv(e.ptr(), 4);
                if i != 0 {
                    t[0] = rand_unit(0x7372F4).fmul_m(8.0).fadd_m(t[0]).fsub_m(4.0).to_f32();
                    t[1] = rand_unit(0x73731B).fmul_m(8.0).fadd_m(t[1]).fsub_m(4.0).to_f32();
                }
                let mut found = [0u8; 1];
                t[2] = st0(find_ground_z_for_3d_coord(t[0], t[1], x(t[2]).fadd_m(3.0).to_f32(), lp(&mut found).cast(), GPtr::NULL)).to_f32();
                if found[0] == 0 {
                    continue;
                }
                let mut f = Fpu::new();
                f.fld(t[2]);
                f.fsub_m(e.position().z().read());
                f.fabs();
                f.fcomp_m(10.0);
                if f.jp(5) {
                    continue;
                }
                let s = rand_unit(0x73738B).fmul_m(cf(0x3ECC_CCCE)).fmul_m(7000.0).fadd_m(5600.0);
                let time = ftol32(s) as u32;
                crate::fire::start_fire_no_target_call(FIRE_MANAGER.ptr().cast(), sa_math::vector::CVector::new(t[0], t[1], t[2]), cf(0x3F4C_CCCD), u32::from(i != 0), e.creator().get().ptr().addr() as u32, time, 3, 1);
            }
            if !creator.is_null() && etype(creator.ptr()) == 3 && creator.downcast::<Ped>().ped_type().read() as u32 == 0 {
                stats_increment_stat(0xD8, 1.0);
            }
        }
        let mut sp = [pos[0], pos[1], x(pos[2]).fadd_m(5.0).to_f32()];
        add_permanent_shadow(1, TEX_HELI.get(), lp(&mut sp).cast(), 8.0, 0.0, 0.0, -8.0, 0xC8, 0, 0, 0, 10.0, 0x7530, 1.0);
        let mut f = Fpu::new();
        f.fld(e.visible_distance().read());
        f.fcomp_m(0.0);
        if f.jp(0x44) && e.particles_expire_time().read() == 0 {
            let flag = u32::from(matches!(ty, 2 | 5 | 8 | 9 | 10));
            trigger_explosion(posp, e.radius().read().to_bits(), e.visible_distance().read().to_bits(), victim.ptr(), creator.ptr(), flag, e.damage_percentage().read().to_bits());
        }
        let mut f = Fpu::new();
        f.fld(-1.0);
        f.fcomp_m(shake);
        let p = rv_bits(posp, 0);
        if ty == 1 {
            if !f.jp(0x44) {
                shake = cf(0x3E4C_CCCD);
            }
            cam_shake(g(THE_CAMERA), shake, f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]));
            return 1;
        }
        if !f.jp(0x44) {
            shake = cf(0x3F19_999A);
        }
        cam_shake(g(THE_CAMERA), shake, f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]));
        pad_start_shake_distance(pad_get_pad(0), 0x12C, 0x80, f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]));
        if is_coop_game_going_on() != 0 {
            pad_start_shake_distance(pad_get_pad(1), 0x12C, 0x80, f32::from_bits(p[0]), f32::from_bits(p[1]), f32::from_bits(p[2]));
        }
        1
    }
}

pub const HOOKS: &[HookReg] = &[

    HOOK_EXPLOSION_CLEAR_ALL_EXPLOSIONS,
    HOOK_EXPLOSION_INITIALISE,
    HOOK_EXPLOSION_GET_EXPLOSION_ACTIVE_COUNTER,
    HOOK_EXPLOSION_RESET_EXPLOSION_ACTIVE_COUNTER,
    HOOK_EXPLOSION_DOES_EXPLOSION_MAKE_SOUND,
    HOOK_EXPLOSION_GET_EXPLOSION_TYPE,
    HOOK_EXPLOSION_GET_EXPLOSION_POSITION,
    HOOK_EXPLOSION_TEST_FOR_EXPLOSION_IN_AREA,
    HOOK_EXPLOSION_REMOVE_ALL_EXPLOSIONS_IN_AREA,
    HOOK_EXPLOSION_UPDATE,
    HOOK_EXPLOSION_ADD_EXPLOSION,
];
