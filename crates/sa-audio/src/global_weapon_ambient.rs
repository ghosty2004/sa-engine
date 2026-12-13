//! `CAEGlobalWeaponAudioEntity::ServiceAmbientGunFire` (batch `std7-audio-1`): the ambient gun fire of
//! Los Santos, the San Fierro fog horn and the Las Venturas waterfall. Ported from the 1.0 US bytes;
//! unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::{GPtr, X87, audio_engine, audio_hardware, g, rd, sound_manager, wr, x};
use sa_core::rdata::HALF;
use sa_core::shared_globals::CAM_VECTOR;
use sa_core::shared_globals::CAM_ENTITY;
use sa_core::rdata::TWENTY_FOUR;
use crate::data::FOG_HORN;
use sa_core::timer::FRAME_COUNTER;
use sa_stream::globals::WEATHER_REGION;

sa_core::globals! {
    list GLOBALS;
    /// `s_GunShots`
    pub(crate) static GUN_SHOTS @ 0xB61318: u32 = 0;
    /// `s_WeaponType`
    pub(crate) static WEAPON_TYPE @ 0xB6131C: u32 = 0;
    /// `s_Delay`
    pub(crate) static DELAY @ 0xB61320: u32 = 0;
    pub(crate) static LAST_TIME @ 0xB61364: u32 = 0;
}

const STATE: usize = 0xB61324;
const GUARD: usize = 0xB61368;
/// The three waterfall sounds (0xB612F0..0xB612F8) and the fog horn sound (0xB612FC).
const WATERFALL: usize = 0xB612F0;
/// Static positions: fog horn 0 / 1, waterfall 0 / 1 / 2 (each initialised once under `GUARD`).
const FOG_HORN_0: usize = 0xB61358;
const FOG_HORN_1: usize = 0xB6134C;
const WATERFALL_0: usize = 0xB61340;
const WATERFALL_2: usize = 0xB61328;
/// `CTimer::m_snTimeInMilliseconds`, `CTimer::m_FrameCounter`, `CWeather::WeatherRegion`,
/// `CWeather::Foggyness_SF`
const TIME_MS: usize = 0xB7CB84;

use sa_world::bindings::ae_random_int;
use crate::bindings::sm_request_new_sound;
use crate::bindings::sound_stop_sound;
use sa_core::bindings::find_player_coors;
use sa_core::bindings::general_random_int_in_range as random_int;
use sa_core::bindings::random_float_in_range as random_float;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::placeable_set_posn;
use sa_world::bindings::sound_dtor;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::vector_sub;
use crate::bindings::sound_initialise;
use sa_world::bindings::min_f as min_float;
orig! {
    /// `CAEGlobalWeaponAudioEntity::PickAmbientGunFire(int32* shots, eWeaponType*, uint32* delay)` (0x4DEFE0)
    fn pick_ambient_gun_fire(this: GPtr<u8>, shots: GPtr<u8>, weapon: GPtr<u8>, delay: GPtr<u8>) = thiscall 0x4DEFE0 => unported;
}

use sa_core::field::gr32 as r32;

use sa_veh::mvpd_v4::put as w32;
use sa_core::field::pa as gp;

use sa_world::world::common::entity_pos;
use crate::views::AeGlobalWeaponAudioEntity;
use sa_ped::views::{AeSound, AeSoundFlags};
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{THREE_POINT_THREE, WATERFALL_1};
use sa_render::weather::FOGGYNESS_SF;

/// `TheCamera`'s position (matrix +0x30, or the placement position without a matrix).
fn camera_pos() -> GPtr<u8> {
    let m = CAM_ENTITY.ptr().cast::<u32>().read();
    if m == 0 { CAM_VECTOR.ptr().cast() } else { gp(m as usize + 0x30) }
}

/// `Initialise(slot, sfx, this, *pos, volume, 1, 1, 1, 0, 0, 0, 0)`, +0x1C = `s1c`, +0x18 = `s18`, word +0x56
/// = 4, `RequestNewSound`.
#[allow(clippy::too_many_arguments)]
fn play(sound: AeSound, this: GPtr<u8>, slot: u32, sfx: u32, pos: usize, vol: u32, s1c: u32, s18: u32) -> u32 {
    sound_initialise(sound.into(), slot, sfx, this.addr() as u32, r32(pos), r32(pos + 4), r32(pos + 8), vol, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000, 0, 0, 0, 0);
    sound.speed().write(f32::from_bits(s1c));
    sound.roll_off_factor().write(f32::from_bits(s18));
    sound.flags().write(AeSoundFlags::from_bits_retain(4));
    sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32)
}

#[hook]
impl AeGlobalWeaponAudioEntity {
    /// A stack `CAESound` (+8 cleared, destroyed on every path). `now` is the time read at entry; the last
    /// time (0xB61364) is set to `now` once under bit 0 of the guard 0xB61368, and the five static
    /// positions under bits 1..5. Then by state (0xB61324):
    ///
    /// - 0: weather region 1 (LA): every 1024th frame, the physical (+0xA0) is put at the camera, then
    ///   moved by `(cos a * r, sin a * r)` (a = random 0..2pi stored f32, r = random 40..80 kept in ST0;
    ///   each sum rounded to f32), its z = `min(z, 20)`; state 1; `PickAmbientGunFire`. Region 3 (LV):
    ///   within `[0x8AE5DC]` (squared) of waterfall 1, bank 0x27 in slot 2 loaded and no waterfall sound:
    ///   three sounds (slot 2, sfx 3) at waterfall 0 / 1 / 2 with +0x1C = `[0x8AE5D4]`, `[0x8AE5CC] +
    ///   [0x8AE5D4]`, `[0x8AE5D4] - [0x8AE5CC]` (f32) and +0x18 = `[0x8AE5D0]`; state 5. Region 4: nothing.
    ///   Else: with `Foggyness_SF >= [0x858B8C]`, every 1024th frame, within `[0x8AE5EC]` (squared) of fog
    ///   horn 0, bank 0x3B in slot 0 loaded and no fog horn: the fog horn (slot 0x11, sfx 0xD, +0x1C
    ///   `[0x8AE5E4]`, +0x18 `[0x8AE5E0]`); last time = the current time; state 2.
    /// - 1: once `last + delay <= now`: d = player coors - the physical's position (f32); when |d| <=
    ///   `[0x85F114]` (not NaN): state 0, last time = current time. Else the physical's byte +0x36 = (b &
    ///   !1) | 6, `ReportWeaponEvent(0x91, weapon, physical)`; when the shot count drops to 0: a random
    ///   0..100 below 40 picks a new burst (`PickAmbientGunFire`), else state 0; else weapon 0x16 → delay =
    ///   random 500..1200, 0x1E → 90..450; last time = current time.
    /// - 2: after `[0x8AE5C8]` ms the fog horn stops (state 3); else after `[0x8AE5BC]` ms its volume
    ///   (+0x14) drops by `[0x8AE5B8]`.
    /// - 3: after `[0x8AE5C4]` ms, with bank 0x3B loaded and no fog horn: fog horn 1 (+0x1C `[0x8AE5C0]`);
    ///   last time = current time; state 4.
    /// - 4: after `[0x8AE5C8]` ms the fog horn stops, state 0; else as state 2's fade.
    /// - 5: outside LV, or farther than `[0x8AE5DC]` (squared, x87 sum; NaN keeps them) from waterfall 1:
    ///   the three waterfall sounds stop, state 0.
    ///
    /// The stack sound's bytes `Initialise` does not write are stack leftovers in the original (zero here).
    #[hook(addr = 0x4DF210, conv = thiscall, name = "CAEGlobalWeaponAudioEntity::ServiceAmbientGunFire", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "uninit-locals,x87-transcendental", recs = "grove-walk")]
    pub fn service_ambient_gun_fire(self) {
        let now = r32(TIME_MS);
        let mut guard = r32(GUARD);
        let last = if guard & 1 == 0 {
            guard |= 1;
            w32(GUARD, guard);
            LAST_TIME.set(now);
            now
        } else {
            LAST_TIME.get()
        };
        let mut buf = [0u32; 0x74 / 4];
        let sound = GPtr::from_raw(buf.as_mut_ptr().cast::<u8>());
        wr::<u32>(sound, 8, 0);
        let inits: [(u32, usize, [u32; 3]); 5] = [
            (2, FOG_HORN_0, [0xC527B000, 0x44B4A000, 0x42140000]),
            (4, FOG_HORN_1, [0xC527B000, 0x44E18000, 0x428A0000]),
            (8, WATERFALL_0, [0x4501B4CD, 0x44F0BCCD, 0x41500000]),
            (0x10, (WATERFALL_1.addr() as usize), [0x45025CCD, 0x44EE3000, 0x4134CCCD]),
            (0x20, WATERFALL_2, [0x4502B800, 0x44EC1CCD, 0x4131999A]),
        ];
        for (bit, at, v) in inits {
            if guard & bit == 0 {
                guard |= bit;
                w32(GUARD, guard);
                w32(at, v[0]);
                w32(at + 4, v[1]);
                w32(at + 8, v[2]);
            }
        }
        let physical = || self.physical().get();
        match r32(STATE) {
            0 => {
                let region = WEATHER_REGION.ptr().cast::<u16>().read();
                if region == 1 {
                    if FRAME_COUNTER.get() & 0x3FF == 0 {
                        placeable_set_posn(GPtr::from(physical()), GPtr::<u8>::cast::<f32>(camera_pos()));
                        let a = X87::from_f64_exact(random_float(0.0, f32::from_bits(0x40C90FDB)).to_f64()).to_f32();
                        let r = X87::from_f64_exact(random_float(40.0, 80.0).to_f64());
                        let p = Vector::from(entity_pos(GPtr::from(physical())));
                        p.x().write(x(a).fcos().fmul(r).fadd_m(p.x().read()).to_f32());
                        let p = Vector::from(entity_pos(GPtr::from(physical())));
                        p.y().write(x(a).fsin().fmul(r).fadd_m(p.y().read()).to_f32());
                        let src = entity_pos(GPtr::from(physical()));
                        let dst = entity_pos(GPtr::from(physical()));
                        let z = min_float(rd::<u32>(src, 8), 0x41A0_0000).to_f64();
                        wr::<f32>(dst, 8, X87::from_f64_exact(z).to_f32());
                        w32(STATE, 1);
                        pick_ambient_gun_fire(self.into(), GUN_SHOTS.ptr().cast(), WEAPON_TYPE.ptr().cast(), DELAY.ptr().cast());
                    }
                } else if region == 3 {
                    let mut tmp = [0u32; 3];
                    let d = vector_sub(GPtr::from_raw(tmp.as_mut_ptr().cast::<u8>()), camera_pos(), gp(WATERFALL_1.addr() as usize));
                    let m = X87::from_f64_exact(vector_magnitude_sqr(d.cast::<u8>()).to_f64());
                    if !m.fcom(x(f32::from_bits(r32(0x8AE5DC)))).test_parity(5)
                        && audio_hardware().is_sound_bank_loaded(0x27, 2) != 0
                        && r32(WATERFALL) == 0
                        && r32(WATERFALL + 4) == 0
                        && r32(WATERFALL + 8) == 0
                    {
                        let vol = r32(0x8AE5D8);
                        let (base, var, s18) = (r32(0x8AE5D4), r32(0x8AE5CC), r32(0x8AE5D0));
                        let s = play(AeSound::from(sound), self.into(), 2, 3, WATERFALL_0, vol, base, s18);
                        w32(WATERFALL, s);
                        let up = x(f32::from_bits(var)).fadd_m(f32::from_bits(base)).to_f32().to_bits();
                        let s = play(AeSound::from(sound), self.into(), 2, 3, WATERFALL_1.addr() as usize, vol, up, s18);
                        w32(WATERFALL + 4, s);
                        let down = x(f32::from_bits(base)).fsub_m(f32::from_bits(var)).to_f32().to_bits();
                        let s = play(AeSound::from(sound), self.into(), 2, 3, WATERFALL_2, vol, down, s18);
                        w32(WATERFALL + 8, s);
                        w32(STATE, 5);
                    }
                } else if region != 4 {
                    let fog = x(FOGGYNESS_SF.get());
                    if !fog.fcom(x(f32::from_bits(HALF.ptr().cast::<u32>().read()))).test_any(1) && FRAME_COUNTER.get() & 0x3FF == 0 {
                        let mut tmp = [0u32; 3];
                        let d = vector_sub(GPtr::from_raw(tmp.as_mut_ptr().cast::<u8>()), camera_pos(), gp(FOG_HORN_0));
                        let m = X87::from_f64_exact(vector_magnitude_sqr(d.cast::<u8>()).to_f64());
                        if !m.fcom(x(f32::from_bits(r32(0x8AE5EC)))).test_parity(5)
                            && audio_hardware().is_sound_bank_loaded(0x3B, 0) != 0
                            && FOG_HORN.get() == 0
                        {
                            let s = play(AeSound::from(sound), self.into(), 0x11, 0xD, FOG_HORN_0, r32(0x8AE5E8), r32(0x8AE5E4), r32(0x8AE5E0));
                            FOG_HORN.set(s);
                            LAST_TIME.set(r32(TIME_MS));
                            w32(STATE, 2);
                        }
                    }
                }
            }
            1 => {
                if DELAY.get().wrapping_add(last) <= now {
                    let mut tmp = [0u32; 3];
                    let pc = Vector::from(GPtr::<f32>::cast::<u8>(find_player_coors(GPtr::<u8>::cast::<f32>(GPtr::from_raw(tmp.as_mut_ptr().cast::<u8>())), -1)));
                    let mut v = [pc.x().read(), pc.y().read(), pc.z().read()];
                    let ph = physical();
                    let p = Vector::from(entity_pos(ph.into()));
                    v[0] = x(v[0]).fsub_m(p.x().read()).to_f32();
                    v[1] = x(v[1]).fsub_m(p.y().read()).to_f32();
                    v[2] = x(v[2]).fsub_m(p.z().read()).to_f32();
                    let m = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(GPtr::from_raw(v.as_mut_ptr().cast::<u8>()))));
                    let reset = |state: bool| {
                        if state {
                            w32(STATE, 0);
                        }
                        LAST_TIME.set(r32(TIME_MS));
                    };
                    if !m.fcom(x(f32::from_bits(TWENTY_FOUR.ptr().cast::<u32>().read()))).test_parity(0x41)
                        || !sa_core::options::enabled(sa_core::options::Feature::AmbientGunfire)
                    {
                        reset(true);
                    } else {
                        wr::<u8>(ph.into(), 0x36, (rd::<u8>(ph.into(), 0x36) & 0xFE) | 6);
                        audio_engine().report_weapon_event(0x91, WEAPON_TYPE.get(), GPtr::<u8>::addr(GPtr::from_addr((physical().ptr().addr() as u32) as usize)) as u32);
                        let shots = GUN_SHOTS.get().wrapping_sub(1);
                        GUN_SHOTS.set(shots);
                        if shots == 0 {
                            if random_int(0, 100) >= 40 {
                                reset(true);
                            } else {
                                pick_ambient_gun_fire(self.into(), GUN_SHOTS.ptr().cast(), WEAPON_TYPE.ptr().cast(), DELAY.ptr().cast());
                                reset(false);
                            }
                        } else {
                            match WEAPON_TYPE.get() {
                                0x16 => DELAY.set(ae_random_int(500, 1200) as u32),
                                0x1E => DELAY.set(ae_random_int(90, 450) as u32),
                                _ => {}
                            }
                            reset(false);
                        }
                    }
                }
            }
            2 => {
                if now > r32(0x8AE5C8).wrapping_add(last) {
                    let s = FOG_HORN.get();
                    if s != 0 {
                        sound_stop_sound(gp(s as usize));
                    }
                    w32(STATE, 3);
                } else {
                    fog_horn_fade(now, last);
                }
            }
            3 => {
                if now > r32(0x8AE5C4).wrapping_add(last)
                    && audio_hardware().is_sound_bank_loaded(0x3B, 0) != 0
                    && FOG_HORN.get() == 0
                {
                    let s = play(AeSound::from(sound), self.into(), 0x11, 0xD, FOG_HORN_1, r32(0x8AE5E8), r32(0x8AE5C0), r32(0x8AE5E0));
                    FOG_HORN.set(s);
                    LAST_TIME.set(r32(TIME_MS));
                    w32(STATE, 4);
                }
            }
            4 => {
                if now > r32(0x8AE5C8).wrapping_add(last) {
                    let s = FOG_HORN.get();
                    if s != 0 {
                        sound_stop_sound(gp(s as usize));
                    }
                    w32(STATE, 0);
                } else {
                    fog_horn_fade(now, last);
                }
            }
            5 => {
                let c = Vector::from(camera_pos());
                let dz = x(c.z().read()).fsub_m(g::<f32>((WATERFALL_1.addr() as usize) + 8).read());
                let dy = x(c.y().read()).fsub_m(g::<f32>((WATERFALL_1.addr() as usize) + 4).read());
                let dx = x(c.x().read()).fsub_m(WATERFALL_1.get());
                let sum = dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz));
                let stop = WEATHER_REGION.ptr().cast::<u16>().read() != 3
                    || !sum.fcom(x(f32::from_bits(r32(0x8AE5DC)))).test_any(0x41);
                if stop {
                    for i in 0..3 {
                        let s = r32(WATERFALL + i * 4);
                        if s != 0 {
                            sound_stop_sound(gp(s as usize));
                        }
                    }
                    w32(STATE, 0);
                }
            }
            _ => {}
        }
        sound_dtor(sound);
    }
}

/// 0x4DF9A4: after `[0x8AE5BC]` ms the fog horn's volume (+0x14) drops by `[0x8AE5B8]` (f32).
fn fog_horn_fade(now: u32, last: u32) {
    if now > r32(0x8AE5BC).wrapping_add(last) {
        let s = FOG_HORN.get();
        if s != 0 {
            let p = gp(s as usize);
            wr::<f32>(p, 0x14, x(rd::<f32>(p, 0x14)).fsub_m(THREE_POINT_THREE.get()).to_f32());
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AE_GLOBAL_WEAPON_AUDIO_ENTITY_SERVICE_AMBIENT_GUN_FIRE];
