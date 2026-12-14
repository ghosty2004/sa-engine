//! `CAEWeatherAudioEntity::UpdateParameters` (batch `std9-audio-1`): ported from the 1.0 US bytes (0x505A00..0x5067FF);
//! gta-reversed's `AEWeatherAudioEntity.cpp` is a reading aid (it restructures the two inlined line-of-sight blocks and
//! the wind frequency step; the exe wins). Unverified (docs/verify/HOWTO.md).
//!
//! x87 values through [`X87`] in the original's operation order; floats are rounded where the original stores them.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::{GPtr, X87, ae_resolve_probability, audio_hardware, f32_of, g, rd, sound_manager, wr, x, xi};

use crate::bindings::sound_stop_and_forget;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::vector_magnitude;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::entity_get_is_type_physical as entity_is_physical;
use sa_world::bindings::process_line_of_sight as world_process_line_of_sight;
use crate::bindings::get_piecewise_linear;
use crate::bindings::vector_equal;
use sa_world::bindings::vector_sub;
use sa_world::bindings::get_right_direction as placeable_get_right;
use sa_world::bindings::placeable_get_top_direction as placeable_get_top;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_core::rdata::ZERO;
use sa_core::rdata::THREE_TENTHS;
use sa_core::shared_globals::CAM_VECTOR;
use sa_core::shared_globals::CAM_ENTITY;
use sa_core::rdata::ONE;
use sa_core::rdata::SIX;
use sa_core::rdata::ONE_OVER_200;
use sa_core::rdata::FOUR;
use sa_core::rdata::TWENTY;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::ONE_TWENTIETH;
use sa_core::rdata::THIRTY;
use sa_core::rdata::ONE_OVER_500;
use sa_core::rdata::SEVEN_TWENTIETHS;
use sa_core::rdata::ONE_AND_THREE_TENTHS;
use sa_core::rdata::MINUS_FIFTY;
use sa_core::rdata::ONE_SIXTH;
use sa_render::mvpd_r4::LIGHTNING_DURATION;
use sa_render::water_wake_segment::WIND_CLIPPED;

sa_core::globals! {
    list GLOBALS;
    /// `fCityNoiseVolumeBoostResidueLeft`
    pub(crate) static RESIDUE_LEFT @ 0xB6BC68: f32 = 0.0;
    /// `pLastEntityLeft`
    pub(crate) static LAST_ENTITY_LEFT @ 0xB6BC6C: GPtr<u8> = GPtr::NULL;
    /// `fCityNoiseVolumeBoostResidueRight`
    pub(crate) static RESIDUE_RIGHT @ 0xB6BC70: f32 = 0.0;
    /// `pLastEntityRight`
    pub(crate) static LAST_ENTITY_RIGHT @ 0xB6BC74: GPtr<u8> = GPtr::NULL;
}

const CURR_AREA: usize = 0xB72914;
/// `TheCamera` (its `CPlaceable`), its matrix pointer (+0x14) and placement position (+4)
const THE_CAMERA: usize = 0xB6F028;
/// `CRT _CIpow` (0x822130)
const CI_POW: usize = 0x822130;

use sa_core::field::gf as c;

use sa_world::world::tree_wind::fild_unsigned as fild_u32;

/// `fldlg2; fxch; fyl2x`: log10 of ST0 (64-bit result).
fn log10(v: X87) -> X87 {
    X87::lg2().fyl2x(v)
}

/// The camera position (matrix +0x30, else the placement +4).
fn camera_pos() -> GPtr<u8> {
    let m = CAM_ENTITY.ptr().cast::<u32>().read();
    if m != 0 { g(m as usize + 0x30) } else { CAM_VECTOR.ptr().cast() }
}

/// The default volume byte of an event (`movsx [[0xBD00F8] + off]`).
fn event_volume(off: usize) -> i32 {
    let p = AUDIO_EVENT_VOLUMES.get();
    rd::<i8>(g(p as usize), off as isize) as i32
}

use sa_core::field::ptr_of as vp;

/// Fade-out (0x5067B0): volume `<= -50` or NaN stops the sound (`StopSoundAndForget`); otherwise volume = `max'(volume
/// - 0.6, -50)` (-50 unless the step is above it).
fn fade_out(sound: AeSound) {
    let v = x(sound.volume().read());
    if v.fcom(x(MINUS_FIFTY.get())).test_any(0x41) {
        sound_stop_and_forget(sound.into());
        return;
    }
    let n = v.fsub_m(ZERO_POINT_SIX_8CC2AC.get());
    let r = if n.fcom(x(MINUS_FIFTY.get())).test_any(0x41) { x(MINUS_FIFTY.get()) } else { n };
    sound.volume().write(f32_of(r));
}

/// Event 1 (thunder, 0x505A85): `req = log10(dur * 0.0375 + 0.25) * 20 + default(+0x8D)` (dur = `LightningDuration`
/// as unsigned), `reqPos = 600 - dur / 20 * 500` (uint32 arithmetic). `pos <= reqPos` (unsigned): volume =
/// `log10(pos / reqPos) * 20 + req`; `pos <= reqPos + 200` and `req > 0`: `p = 10^(req * 0.05)`, volume =
/// `log10((pos - reqPos) * (1 - p) * 0.005 + p) * 20`; otherwise `min'(req, 0)`.
fn thunder(sound: GPtr<u8>, pos: i32) {
    let dur = LIGHTNING_DURATION.get();
    let req_pos = 600u32.wrapping_sub((dur / 20).wrapping_mul(500));
    let req = thunder_volume();
    let p = pos as u32;
    let vol = if p <= req_pos {
        let r = xi(pos).fdiv(fild_u32(req_pos));
        log10(r).fmul_m(TWENTY.get()).fadd_m(req)
    } else if p <= req_pos.wrapping_add(0xC8) && !x(req).fcom(x(ZERO.get())).test_any(0x41) {
        let e = x(req).fmul_m(ONE_TWENTIETH.get());
        let pw = X87::from_f64_exact(sa_core::orig::x87_binary(CI_POW, 10.0, e.to_f64()));
        let d = fild_u32(p.wrapping_sub(req_pos));
        let t = d.fmul(X87::one().fsub(pw)).fmul_m(ONE_OVER_200.get()).fadd(pw);
        log10(t).fmul_m(TWENTY.get())
    } else if x(req).fcom(x(ZERO.get())).test_parity(0x05) {
        x(ZERO.get())
    } else {
        x(req)
    };
    wr::<f32>(sound, 0x14, f32_of(vol));
}

/// The thunder volume (inlined in `UpdateParameters` and `AddAudioEvent`): `f32(log10(dur * 0.0375f + 0.25) * 20 +
/// default(+0x8D))`, dur = `LightningDuration` as unsigned, the 0.25 a double.
fn thunder_volume() -> f32 {
    let dur = LIGHTNING_DURATION.get();
    let v = fild_u32(dur).fmul_m(ZERO_POINT_ZERO_THREE_SEVEN_FIVE.get()).fadd(X87::from_f64_exact(0.25));
    f32_of(log10(v).fmul_m(TWENTY.get()).fadd(xi(event_volume(0x8D))))
}

#[hook]
impl AeWeatherAudioEntity {
    /// Thiscall, `ret 4`; FRONTIER-2 lane C turn 4. Only thunder (0x8D) outside interiors (`CGame::currArea
    /// == 0`) when neither `CCullZones::PlayerNoRain` nor `CamNoRain`; bank 0x34 in slot 4 not loaded:
    /// `LoadSoundBank` and nothing else. The volume as [`thunder_volume`]; the variation counter (int8
    /// +0x7C) := `(counter + 1) % 3` (signed `idiv`), `f = THUNDER_FREQUENCIES[counter]` (0x8CC300). One
    /// stack `CAESound` (only +8 cleared by the inlined constructor, destroyed at the end) is `Initialise`d
    /// and requested four times, at `(-+0.906, 0.423, 0)`: sfx 4 at -100 with flags 7 and event 1, then sfx
    /// 1 at `min'(volume, 0)` (0 unless below) with flags 0x407 and event 2; the left one at speed `f32(f *
    /// 0.35636)`, the right one at `f32(f * 0.4)`; max distance 1.0, time scale 1.0.
    ///
    /// A hook since FRONTIER-2 lane C turn 7 (a phase B native before): the sweep-decoded reader 0x14274C2
    /// in the executable `.data` (`fmul qword ptr [ebx + 0x506805]`, catalog/code-data-reads.csv) reads
    /// from 0x506805, past the 5-byte `jmp` sa-hook writes (the rest of the relocated `push 0x83C548` keeps
    /// its bytes).
    #[hook(addr = 0x506800, conv = thiscall, name = "CAEWeatherAudioEntity::AddAudioEvent", expect = "6A FF 68 48 C5 83 00",
           route = "L2", hazards = "heap-writes")]
    pub fn add_audio_event(self, event: i32) {
        let mut local = StackSound::new();
        if event == 0x8D
            && g::<u32>(CURR_AREA).read() == 0
            && player_no_rain() == 0
            && cam_no_rain() == 0
        {
            if audio_hardware().is_sound_bank_loaded(0x34, 4) == 0 {
                audio_hardware().load_sound_bank(0x34, 4);
            } else {
                let vol = thunder_volume();
                let k = (i32::from(self.thunder_frequency_variation_counter().read() as i8) + 1) % 3;
                self.thunder_frequency_variation_counter().write(k as u8);
                let freq = rd::<f32>(g(THUNDER_FREQUENCIES), 4 * k as isize);
                let sp = local.ptr();
                let play = |sfx: u32, px: u32, vol: u32, speed: usize, flags: u32, ev: u32| {
                    let speed = f32_of(x(freq).fmul_m(c(speed)));
                    sound_initialise(sp, 4, sfx, self.ptr().addr() as u32, px, 0x3ED8_9375, 0, vol, 0x3F80_0000, speed.to_bits(),
                        0x3F80_0000, 0, flags, 0, 0);
                    wr::<u32>(sp, 0xC, ev);
                    sm_request_new_sound(sound_manager().ptr().addr() as u32, sp.addr() as u32);
                };
                play(4, 0xBF67_EF9E, 0xC2C8_0000, 0x862E44, 7, 1);
                play(4, 0x3F67_EF9E, 0xC2C8_0000, 0x858EE8, 7, 1);
                let v = if x(vol).fcom(x(ZERO.get())).test_parity(0x05) { 0 } else { vol.to_bits() };
                play(1, 0xBF67_EF9E, v, 0x862E44, 0x407, 2);
                let v = if x(vol).fcom(x(ZERO.get())).test_parity(0x05) { 0 } else { vol.to_bits() };
                play(1, 0x3F67_EF9E, v, 0x858EE8, 0x407, 2);
            }
        }
        sound_dtor(local.ptr());
    }
}

/// `THUNDER_FREQUENCIES` (1.15, 1.0, 0.85; 0x8CC300)
const THUNDER_FREQUENCIES: usize = 0x8CC300;

use crate::bindings::{sm_request_new_sound, sound_initialise};
use crate::port3_ent::StackSound;
use sa_world::bindings::{cam_no_rain, player_no_rain, sound_dtor};
use crate::views::AeWeatherAudioEntity;
use sa_ped::views::AeSound;
use sa_world::views::Ped;
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{AUDIO_EVENT_VOLUMES, ZERO_POINT_ZERO_THREE_SEVEN_FIVE, ZERO_POINT_ZERO_SEVEN_8CC2CC, ONE_TENTH_8CC2B8, ONE_TENTH_8CC2BC, ZERO_POINT_SIX, ZERO_POINT_SIX_8CC2AC, TWENTY_NINETEENTHS, ONE_POINT_TWO_8CC2B4, ONE_POINT_SEVEN_FIVE, TWENTY_ONE, MINUS_THIRTY_THREE, OLD_FREQ_LEFT, WIND_FREQ, WIND_OFFSET, WIND_OFFSET_B6BAFC};

/// One side of the city noise (two inlined copies in the original, 0x505CC1 right and 0x5060D8 left): the line of
/// sight from `origin` to `target` (buildings, vehicles, objects, dummies). A hit entity other than the side's last
/// one, with the camera within 6 of the listener height: `force = |(vel . fwd) fwd - (hitVel . fwd) fwd|` (vel = the
/// player's vehicle move speed when in one, hitVel = the hit physical's; fwd = the camera's normalised top
/// direction); above 0.35: `s = (force - 0.35) * [0x862E30]`, volume add = `log10((1 - |pov + right - hit| / 6) * s) *
/// 20 + 30`, speed = `s * 1.75 + 1.75`. Otherwise add 0, speed 1. Then [`city_noise_volume`].
#[allow(clippy::too_many_arguments)]
fn city_noise_side(
    sound: GPtr<u8>,
    player: Ped,
    pov: [f32; 3],
    right: [f32; 3],
    mut origin: [f32; 3],
    mut target: [f32; 3],
    def: f32,
    residue: usize,
    last_entity: usize,
) {
    let mut cp = [0u32; 11];
    let mut hit: u32 = 0;
    world_process_line_of_sight(
        vp(&mut origin),
        vp(&mut target),
        GPtr::from_raw(cp.as_mut_ptr()).cast(),
        GPtr::from_raw(&raw mut hit).cast(),
        1,
        1,
        0,
        1,
        1,
        0,
        0,
        0,
    );
    // L4 (volume add) starts at 0, Lc (speed) at 1.0
    let mut add = 0f32;
    let mut speed = x(1.0);
    'hit: {
        if hit == 0 || hit == g::<u32>(last_entity).read() {
            break 'hit;
        }
        let cz = rd::<f32>(camera_pos(), 8);
        if x(cz).fsub_m(pov[2]).fabs().fcom(x(SIX.get())).test_parity(0x05) {
            break 'hit;
        }
        let mut vel = [0f32; 3];
        if !player.is_null() && player.ped_flags().read().bits() & 0x100 != 0 {
            let veh = player.vehicle().get();
            if !veh.is_null() {
                vel = [rd(veh.into(), 0x44), rd(veh.into(), 0x48), rd(veh.into(), 0x4C)];
            }
        }
        let he = g::<u8>(hit as usize);
        let mut hvel = [0f32; 3];
        if entity_is_physical(he) as u8 != 0 {
            hvel = [rd(he, 0x44), rd(he, 0x48), rd(he, 0x4C)];
        }
        let mut fwd = [0f32; 3];
        placeable_get_top(g(THE_CAMERA), GPtr::<u8>::cast::<f32>(vp(&mut fwd)));
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut fwd)));
        let d1 = f32_of(x(fwd[2]).fmul_m(vel[2]).fadd(x(fwd[1]).fmul_m(vel[1])).fadd(x(fwd[0]).fmul_m(vel[0])));
        let d2 = f32_of(x(fwd[2]).fmul_m(hvel[2]).fadd(x(fwd[1]).fmul_m(hvel[1])).fadd(x(fwd[0]).fmul_m(hvel[0])));
        let mut a = [0f32; 3];
        let mut b = [0f32; 3];
        let mut diff = [0f32; 3];
        scalar_mul_vector(vp(&mut b), f32::from_bits(d2.to_bits()), vp(&mut fwd));
        scalar_mul_vector(vp(&mut a), f32::from_bits(d1.to_bits()), vp(&mut fwd));
        vector_sub(vp(&mut diff), vp(&mut a), vp(&mut b));
        let force = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(vp(&mut diff))));
        if force.fcom(x(SEVEN_TWENTIETHS.get())).test_any(0x41) {
            break 'hit;
        }
        let s = f32_of(force.fsub_m(SEVEN_TWENTIETHS.get()).fmul_m(TWENTY_NINETEENTHS.get()));
        let px = x(right[0]).fadd_m(pov[0]);
        let py = x(pov[1]).fadd_m(right[1]);
        let pz = f32_of(x(right[2]).fadd_m(pov[2]));
        let mut d = [
            f32_of(px.fsub_m(f32::from_bits(cp[0]))),
            f32_of(py.fsub_m(f32::from_bits(cp[1]))),
            f32_of(x(pz).fsub_m(f32::from_bits(cp[2]))),
        ];
        let m = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(vp(&mut d))));
        let t = m.fmul_m(ONE_SIXTH.get()).fsubr_m(ONE.get()).fmul_m(s);
        add = f32_of(log10(t).fmul_m(TWENTY.get()).fadd_m(THIRTY.get()));
        speed = x(s).fmul_m(ONE_POINT_SEVEN_FIVE.get()).fadd_m(ONE_POINT_SEVEN_FIVE.get());
    }
    city_noise_volume(AeSound::from(sound), def, add, speed, hit, residue, last_entity);
}

/// The city-noise volume step (0x505F2C / 0x50637B): `T = default + add`. volume `< T`: volume = `min'(volume + add +
/// 0.3, T)`, residue = add. volume `> T` with residue `<= 0`: volume = `max'(volume - 0.3, default)`. volume `> T`
/// with a positive residue: `r = min'(1.3, residue)`, volume = `max'(volume - 0.3, default) - r` (the choice compares
/// `default - r` with `volume - 0.3 - r`), residue -= r. Always speed (+0x1C) and the last entity.
fn city_noise_volume(sound: AeSound, def: f32, add: f32, speed: X87, hit: u32, residue: usize, last_entity: usize) {
    let cur = sound.volume().read();
    let t = f32_of(x(def).fadd_m(add));
    let k03 = THREE_TENTHS.get();
    let k13 = ONE_AND_THREE_TENTHS.get();
    if !x(cur).fcom(x(t)).test_parity(0x05) {
        // cur < T
        let n = x(cur).fadd_m(add).fadd_m(k03);
        let v = if n.fcom(x(t)).test_parity(0x05) { x(t) } else { n };
        sound.volume().write(f32_of(v));
        sound.speed().write(f32_of(speed));
        g::<u32>(last_entity).write(hit);
        g::<f32>(residue).write(add);
        return;
    }
    if !x(cur).fcom(x(t)).test_any(0x41) {
        // cur > T
        let res = g::<f32>(residue).read();
        if x(res).fcom(x(ZERO.get())).test_any(0x41) {
            let n = x(cur).fsub_m(k03);
            let v = if n.fcom(x(def)).test_any(0x41) { x(def) } else { n };
            sound.volume().write(f32_of(v));
        } else {
            // r = (1.3 < residue) ? 1.3 : residue
            let r = || if x(k13).fcom(x(res)).test_parity(0x05) { x(res) } else { x(k13) };
            let r1 = r();
            let r2 = r();
            let cm = x(cur).fsub(x(k03));
            let cm_f = f32_of(cm);
            let a = cm.fsub(r1);
            let b = x(def).fsub(r2);
            let v = if !b.fcom(a).test_parity(0x05) {
                // (default - r) < (volume - 0.3 - r)
                r().fsubr_m(cm_f)
            } else {
                r().fsubr_m(def)
            };
            sound.volume().write(f32_of(v));
            let r3 = r();
            g::<f32>(residue).write(f32_of(x(res).fsub(r3)));
        }
    }
    sound.speed().write(f32_of(speed));
    g::<u32>(last_entity).write(hit);
}

/// Event 3 (city noise, 0x505BEB): in an interior the fade-out; otherwise the listener `pov` = the camera position
/// with the player's z (when there is a player), `right` = the camera's normalised right direction. A sound at the
/// default position (-0.906, 0.423, 0) checks the right side (`pov + right` to `pov + right * 4`, statics
/// 0xB6BC70 / 0xB6BC74), any other the left (`pov - right` to `pov - right * 4`, 0xB6BC68 / 0xB6BC6C).
fn city_noise(sound: GPtr<u8>) {
    if g::<u32>(CURR_AREA).read() != 0 {
        fade_out(AeSound::from(sound));
        return;
    }
    let def = f32_of(xi(event_volume(0x90)));
    let cp = Vector::from(camera_pos());
    let mut pov = [cp.x().read(), cp.y().read(), cp.z().read()];
    let player = find_player_ped(-1);
    if !player.is_null() {
        let m = rd::<GPtr<u8>>(player, 0x14);
        let pp = if m.is_null() { player.byte_add(4) } else { m.byte_add(0x30) };
        pov[2] = rd::<f32>(pp, 8);
    }
    let mut right = [0f32; 3];
    placeable_get_right(g(THE_CAMERA), GPtr::<u8>::cast::<f32>(vp(&mut right)));
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut right)));
    let k4 = FOUR.get();
    let r4 = [f32_of(x(right[0]).fmul_m(k4)), f32_of(x(right[1]).fmul_m(k4)), f32_of(x(right[2]).fmul_m(k4))];
    let mut default_pos = [f32::from_bits(0xBF67EF9E), f32::from_bits(0x3ED89375), 0.0];
    if vector_equal(sound.byte_add(0x24), vp(&mut default_pos)) as u8 != 0 {
        let target = [
            f32_of(x(r4[0]).fadd_m(pov[0])),
            f32_of(x(pov[1]).fadd_m(r4[1])),
            f32_of(x(r4[2]).fadd_m(pov[2])),
        ];
        let origin = [
            f32_of(x(right[0]).fadd_m(pov[0])),
            f32_of(x(pov[1]).fadd_m(right[1])),
            f32_of(x(right[2]).fadd_m(pov[2])),
        ];
        city_noise_side(sound, Ped::from(player), pov, right, origin, target, def, RESIDUE_RIGHT.ptr().addr(), LAST_ENTITY_RIGHT.ptr().addr());
    } else {
        let m1 = MINUS_ONE.get();
        let (nx, ny, nz) = (x(right[0]).fmul_m(m1), x(right[1]).fmul_m(m1), f32_of(x(right[2]).fmul_m(m1)));
        let target = [
            f32_of(x(r4[0]).fmul_m(m1).fadd_m(pov[0])),
            f32_of(x(r4[1]).fmul_m(m1).fadd_m(pov[1])),
            f32_of(x(f32_of(x(r4[2]).fmul_m(m1))).fadd_m(pov[2])),
        ];
        let origin = [f32_of(nx.fadd_m(pov[0])), f32_of(ny.fadd_m(pov[1])), f32_of(x(nz).fadd_m(pov[2]))];
        city_noise_side(sound, Ped::from(player), pov, right, origin, target, def, RESIDUE_LEFT.ptr().addr(), LAST_ENTITY_LEFT.ptr().addr());
    }
}

/// Events 4 and 5 (wind, 0x506527): `zf = clamp'(camera z * 0.002, 0, 1)`, `ratio = (pw2 - pw1) * clamp'(WindClipped,
/// 0, 1) + pw1` (the piecewise-linear tables at 0x8CC2D0 / 0x8CC2E8, 3 points); `ResolveProbability([0x8CC2CC])`
/// toggles the wind byte b; offset = `21 * b * ratio`, frequency = `1.2 * b * ratio`. In an interior the fade-out;
/// otherwise the volume steps by 0.6 towards `-33 + offset`, and the old frequency: below the frequency it rises by
/// 0.1 (capped at the frequency); above it, it falls by 0.1 but not below 1.0; the sound's speed (+0x1C) = it.
fn wind(sound: AeSound) {
    let cz = || x(rd::<f32>(camera_pos(), 8)).fmul_m(ONE_OVER_500.get());
    let zf: f32 = if cz().fcom(x(ONE.get())).test_any(0x41) {
        if x(ZERO.get()).fcom(cz()).test_any(0x41) {
            if cz().fcom(x(ONE.get())).test_any(0x41) { f32_of(cz()) } else { 1.0 }
        } else {
            0.0
        }
    } else if cz().fcom(x(ONE.get())).test_any(0x41) {
        f32_of(cz())
    } else {
        1.0
    };
    let pw1 = f32_of(X87::from_f64_exact(get_piecewise_linear(zf.to_bits(), 3, GPtr::from_addr(0x8CC2D0))));
    let pw2 = X87::from_f64_exact(get_piecewise_linear(zf.to_bits(), 3, GPtr::from_addr(0x8CC2E8)));
    let wc = WIND_CLIPPED.get();
    let wcl = if !x(ONE.get()).fcom(x(wc)).test_parity(0x05) {
        x(ONE.get())
    } else if x(ZERO.get()).fcom(x(wc)).test_any(0x41) {
        x(wc)
    } else {
        x(ZERO.get())
    };
    let ratio = f32_of(pw2.fsub_m(pw1).fmul(wcl).fadd_m(pw1));
    if ae_resolve_probability(ZERO_POINT_ZERO_SEVEN_8CC2CC.get()) != 0 {
        let b = WIND_OFFSET.get();
        WIND_OFFSET.set(u8::from(b == 0));
    }
    let b = xi(i32::from(WIND_OFFSET.get()));
    WIND_OFFSET_B6BAFC.set(f32_of(x(TWENTY_ONE.get()).fmul(b).fmul_m(ratio)));
    WIND_FREQ.set(f32_of(b.fmul_m(ONE_POINT_TWO_8CC2B4.get()).fmul_m(ratio)));
    if g::<u32>(CURR_AREA).read() != 0 {
        fade_out(sound);
        return;
    }
    let target = f32_of(x(MINUS_THIRTY_THREE.get()).fadd_m(WIND_OFFSET_B6BAFC.get()));
    let vol = x(sound.volume().read());
    if !vol.fcom(x(target)).test_parity(0x05) {
        let n = vol.fadd_m(ZERO_POINT_SIX.get());
        let v = if n.fcom(x(target)).test_parity(0x05) { x(target) } else { n };
        sound.volume().write(f32_of(v));
    } else if !vol.fcom(x(target)).test_any(0x41) {
        let n = vol.fsub_m(ZERO_POINT_SIX_8CC2AC.get());
        let v = if n.fcom(x(target)).test_any(0x41) { x(target) } else { n };
        sound.volume().write(f32_of(v));
    }
    let old = OLD_FREQ_LEFT.get();
    let freq = WIND_FREQ.get();
    if !x(old).fcom(x(freq)).test_parity(0x05) {
        let n = x(ONE_TENTH_8CC2B8.get()).fadd_m(old);
        if n.fcom(x(freq)).test_parity(0x05) {
            OLD_FREQ_LEFT.ptr().cast::<u32>().write(freq.to_bits());
        } else {
            OLD_FREQ_LEFT.set(f32_of(n));
        }
    } else if !x(old).fcom(x(freq)).test_any(0x41) {
        let n = x(old).fsub_m(ONE_TENTH_8CC2BC.get());
        if n.fcom(x(ONE.get())).test_any(0x41) {
            OLD_FREQ_LEFT.ptr().cast::<u32>().write(0x3F80_0000);
        } else {
            OLD_FREQ_LEFT.set(f32_of(n));
        }
    }
    sound.speed().write(f32::from_bits(OLD_FREQ_LEFT.ptr().cast::<u32>().read()));
}

#[hook]
impl AeWeatherAudioEntity {
    /// Nothing for a play position `<= 0`; by the sound's event (+0xC): 1 thunder, 3 city noise, 4 / 5
    /// wind, anything else nothing.
    #[hook(addr = 0x505A00, conv = thiscall, name = "CAEWeatherAudioEntity::UpdateParameters", expect = "81 EC 94 00 00 00 57",
           route = "L2", hazards = "uninit-locals", recs = "grove-walk",
           note = "the line of sight's CColPoint is an uninitialised stack local in the original (zero here); \
                   _CIpow through orig::x87_binary (libm in phases B/C)")]
    pub fn update_parameters(self, sound: GPtr<u8>, cur_play_pos: u32) {
        let pos = i32::from(cur_play_pos as u16 as i16);
        if pos <= 0 {
            return;
        }
        match rd::<u32>(sound, 0xC) {
            1 => thunder(sound, pos),
            3 => city_noise(sound),
            4 | 5 => wind(AeSound::from(sound)),
            _ => {}
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_AE_WEATHER_AUDIO_ENTITY_UPDATE_PARAMETERS, HOOK_AE_WEATHER_AUDIO_ENTITY_ADD_AUDIO_EVENT];
