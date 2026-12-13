//! `CAEVehicleAudioEntity` (PORT-AUDIO).
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids.
//!
//! `cVehicleParams` (the `params` argument): +0x10 vehicle, +0x1C speed, +0x22 int16, +0x39 byte,
//! +0x40 float, +0x46 byte. The `s_Config` tuning values (0x8CBC24.., `.data`) are read from memory.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{ae_random_int, audio_engine, audio_hardware, ftol32, g, rd, sound_manager, wr, x, xi};
use crate::utility::call_audio_log10;
use sa_core::timer::TIME_MS;
use crate::views::AeVehicleAudioEntity;
use sa_core::view::View;
use crate::data::{AC_INHIBIT_FOR_LOW_SPEED_LIMIT, AC_LOOP_INTERVAL, AUDIO_EVENT_VOLUMES, BOAT_FREQ_MULT, BOAT_UNDERWATER_FREQ, BOAT_UNDERWATER_VOL, DRIVE_SKID_ENABLED, DRIVE_SKID_GAS_MULT, DUMMY_FREQ_FLAG_MULT, DUMMY_IDLE_FREQ_BASE, DUMMY_IDLE_FREQ_RANGE, DUMMY_IDLE_RATIO_DIV, DUMMY_IDLE_VOL_BASE, DUMMY_IDLE_VOL_RANGE, DUMMY_REV_FREQ_BASE, DUMMY_REV_FREQ_RANGE, DUMMY_REV_RATIO_OFFSET, DUMMY_REV_VOL_BASE, DUMMY_REV_VOL_RANGE, DUMMY_VOL_FLAG_OFFSET, DUMMY_VOL_TRAILER_OFFSET, EVENT_VOLUME_OFFSET, FLYING_METAL_MAX_SPEED_SQ, FLYING_METAL_MIN, GAS_PEDAL_STEP_DOWN, GAS_PEDAL_STEP_UP, NON_DRIVE_SKID_ENABLED, NON_DRIVE_SKID_SLIDE_MULT, NON_DRIVE_SKID_SPIN_MULT, PE_VOL_BASE_1, PE_VOL_BASE_2, PE_VOL_BASE_3, PE_VOL_BASE_4, PE_VOL_EXTRA_MULT, PE_VOL_RANGE_1, PE_VOL_RANGE_2, PE_VOL_RANGE_3, PE_VOL_RANGE_4, PE_VOL_SINGLE_GEAR, REVERSE_SPEED_BASE, REVERSE_SPEED_MULT, REVERSE_VOL_OFFSET};
use sa_core::rdata::{ONE_AND_TWO_THIRDS};
use sa_world::views::Vehicle;

sa_core::globals! {
    list GLOBALS;
    /// `CAEVehicleAudioEntity::s_pPlayerAttachedForRadio` (`CPed*`)
    pub static PLAYER_ATTACHED_FOR_RADIO @ 0xB6B98C: u32 = 0;
    /// `CAEVehicleAudioEntity::s_pVehicleAudioSettingsForRadio` (`tVehicleAudioSettings*`)
    pub static VEHICLE_AUDIO_SETTINGS_FOR_RADIO @ 0xB6B99C: u32 = 0;
    /// `CAEVehicleAudioEntity::s_pPlayerDriver` (`CPed*`)
    pub static PLAYER_DRIVER @ 0xB6B990: u32 = 0;
    /// `CAEVehicleAudioEntity::s_HelicoptorsDisabled`
    pub static HELICOPTORS_DISABLED @ 0xB6B994: u8 = 0;
    /// `CAEVehicleAudioEntity::s_NextDummyEngineSlot`
    pub static NEXT_DUMMY_ENGINE_SLOT @ 0xB6B998: u16 = 0;
    /// `CAEVehicleAudioEntity::s_DummyEngineSlots[10]` (`{ int16 bankSlot; int16 refCount; }`)
    pub static DUMMY_ENGINE_SLOTS @ 0xB6B9A0: [u16; 20] = [0; 20];
}
/// `s_Config.PlayerEngine.AC.LoopFrameCnt` (int16, `.data`)
const AC_LOOP_FRAME_CNT: usize = 0x8CBCC0;
/// `GetFreqForIdle` curve: five (x, y) float pairs (`.data`)
const IDLE_FREQ_CURVE: usize = 0x8CC164;
/// `GetBaseVolumeForBicycleTyre` curve: five (x, y) float pairs (`.data`)
const BICYCLE_TYRE_VOLUME_CURVE: usize = 0x8CC18C;
/// 1.0 (double, `.rdata`)
const DBL_1: usize = 0x85A310;
/// 0.0f (`.rdata`)
const FLT_0: usize = 0x858B50;
/// Horn pattern table: 0x2C-byte rows of on/off bytes, indexed `pattern * 0x2C - counter`
const HORN_PATTERNS: usize = 0x862B9C;
const FLYING_METAL_SCALE: usize = 0x862CE4;
/// -100.0f, 10.0f, 1.0f, 0.04f, 0.75f, 0.2f (`.rdata`)
const FLT_M100: usize = 0x859014;
const FLT_10: usize = 0x85862C;
const FLT_1: usize = 0x858624;
const FLT_0_04: usize = 0x858CEC;
const FLT_0_75: usize = 0x858F34;
const FLT_0_2: usize = 0x858CC4;
/// Five-point curves (`.data`) used for audio type 2 (`GetPiecewiseLinear(fwd, 5, ..)`)
const DUMMY_IDLE_FWD_CURVE: usize = 0x8CC0EC;
const DUMMY_REV_FWD_CURVE: usize = 0x8CC13C;
/// Five-point curves (`.data`) for audio type 2 volumes
const DUMMY_IDLE_VOL_CURVE: usize = 0x8CC0C4;
const DUMMY_REV_VOL_CURVE: usize = 0x8CC114;
/// `.rdata` floats used by the dummy volumes: model-0x1C9 offset, log factor (type 2), fwd threshold
const FLT_8CA4: usize = 0x858CA4;
const FLT_8BA4: usize = 0x858BA4;
const FLT_2CD0: usize = 0x862CD0;
/// 0.4f, 1.666..f (`.rdata`)
const FLT_0_4: usize = 0x858EE8;
/// `CReplay::Mode` (byte)
const REPLAY_MODE: usize = 0xA43088;
/// 255.0f (`.rdata`)
const FLT_255: usize = 0x859AAC;
/// `CWeather::UnderWaterness`
const WEATHER_UNDERWATERNESS: usize = 0xC8132C;
/// Boat-over-water constants: `.rdata` 1.333 (speed scale), 1e-5 (silence threshold), 0.2 / 0.8
/// (speed curve), 0.5 (underwater threshold); `.data` volume offsets (type 6 / others) and the
/// underwater factors
const BOAT_SPEED_SCALE: usize = 0x85F09C;
const BOAT_MIN_SPEED: usize = 0x858C14;
const BOAT_FREQ_BASE: usize = 0x858C98;
const FLT_0_5: usize = 0x858B8C;
const BOAT_VOL_TYPE6: usize = 0x8CBEDC;
const BOAT_VOL_OTHER: usize = 0x8CBED8;
const DBL_0: usize = 0x859EF8;
/// 100.0f (`.rdata`)
const FLT_100: usize = 0x858628;
/// 0.99 (double, `.rdata`)
const DBL_0_99: usize = 0x862CD8;
/// 5.0f (`.rdata`)
const FLT_5: usize = 0x858C80;

pub use crate::bindings::ae_find_vehicle_of_player as find_vehicle_of_player;
pub use crate::bindings::sound_set_flags;
pub use sa_ped::bindings::ped_is_alive;
pub use sa_ped::bindings::ped_is_player;
pub use sa_ped::bindings::get_pad_from_player as player_get_pad_from_player;
pub use sa_world::bindings::vehicle_audio_player_about_to_exit_as_driver as player_about_to_exit_vehicle_as_driver;
pub use crate::bindings::get_piecewise_linear;
pub use crate::bindings::sound_stop_sound;
pub use sa_world::bindings::pad_get_accelerate;
pub use sa_world::bindings::pad_get_brake;
orig! {
    /// `CAudioEngine::StartRadio(tVehicleAudioSettings*)` (0x507DF0)
    pub fn engine_start_radio(engine: GPtr<u8>, settings: GPtr<u8>) = thiscall 0x507DF0 => unported;
}

/// Radio types 0, 2, 3 (`+0x9B`, signed) have a radio the player hears.
fn has_radio(this: GPtr<u8>) -> bool {
    let ae_vehicle_audio_entity = AeVehicleAudioEntity::from(this);
    matches!(ae_vehicle_audio_entity.au_settings().radio_type().read() as i8, 0 | 2 | 3)
}

/// The inlined five-point curve of `GetFreqForIdle` / `GetBaseVolumeForBicycleTyre`: `i` = first point
/// with `x > v` (5 if none, NaN included); `v > 1.0` or `i == 5` gives the last y, `v < 0.0` or `i == 0`
/// the first y, else the x87 interpolation `(v - x0) / (x1 - x0) * (y1 - y0) + y0`.
fn five_point_curve(curve: usize, v: f32) -> X87 {
    let px = |i: usize| g::<f32>(curve + i * 8).read();
    let py = |i: usize| g::<f32>(curve + i * 8 + 4).read();
    let mut i = 0usize;
    while i < 5 {
        if !x(px(i)).fcom(x(v)).test_any(0x41) {
            break;
        }
        i += 1;
    }
    let one = X87::from_f64_exact(f64::from_bits(g::<u64>(DBL_1).read()));
    if !x(v).fcom(one).test_any(0x41) || i == 5 {
        return x(py(4));
    }
    if !x(v).fcom(x(g::<f32>(FLT_0).read())).test_parity(0x05) || i == 0 {
        return x(py(0));
    }
    let num = x(v).fsub_m(px(i - 1));
    let den = x(px(i)).fsub_m(px(i - 1));
    let dy = x(py(i)).fsub_m(py(i - 1));
    num.fdiv(den).fmul(dy).fadd_m(py(i - 1))
}

/// `CAEVehicleAudioEntity::GetFreqForIdle(float)` (0x4F5C60, static): the idle frequency curve.
/// Not hooked: its own loop branches back to entry +2 (0x4F5C7C -> 0x4F5C62), inside the patch.
pub fn get_freq_for_idle(v: f32) -> X87 {
    five_point_curve(IDLE_FREQ_CURVE, v)
}

/// `CAEVehicleAudioEntity::GetBaseVolumeForBicycleTyre(float)` (0x4F60B0, static): the tyre volume curve.
/// Not hooked: its own loop branches back to entry +2 (0x4F60CC -> 0x4F60B2), inside the patch.
pub fn get_base_volume_for_bicycle_tyre(v: f32) -> X87 {
    five_point_curve(BICYCLE_TYRE_VOLUME_CURVE, v)
}

#[hook]
impl AeVehicleAudioEntity {
    /// Vtable 0x862CEC, the embedded twin-loop entity (+0x184, vtable 0x85F438, entity +0x194) and a few
    /// fields cleared; returns `this`.
    #[hook(addr = 0x4F63E0, conv = thiscall, name = "CAEVehicleAudioEntity::Constructor", expect = "8B C1 33 C9 89 48 10")]
    pub fn constructor(self) -> GPtr<u8> {
        self.temp_sound().physical_entity().clear();
        self.vtable().write(0x862CEC);
        self.skid_sound().temp_sound().physical_entity().clear();
        self.skid_sound().vtable().write(0x85F438);
        self.skid_sound().is_in_use().write(0);
        self.skid_sound().sounds().at(0).write(None);
        self.skid_sound().sounds().at(1).write(None);
        self.is_initialized().write(false);
        self.entity().write(None);
        self.into()
    }

    /// The engine sound of `type` (+0xE8 + 8 * type) gets volume `volume + m_EventVolume` (+0xD8) and the
    /// speed. Returns EAX = the sign-extended type, as the exe (it never sets a bool).
    #[hook(addr = 0x4F56D0, conv = thiscall, name = "CAEVehicleAudioEntity::UpdateVehicleEngineSound", expect = "0F BF 44 24 04")]
    pub fn update_vehicle_engine_sound(self, ty: u32, speed: u32, volume: f32) -> u32 {
        let idx = ty as u16 as i16 as i32;
        let vol = x(volume).fadd_m(self.event_volume().read());
        let s = rd::<u32>(self.into(), 0xE8 + idx as isize * 8);
        if s != 0 {
            let s: GPtr<u8> = g(s as usize);
            wr::<f32>(s, 0x14, vol.to_f32());
            wr::<u32>(s, 0x1C, speed);
        }
        idx as u32
    }
}

/// `CAEVehicleAudioEntity::IsAccInhibitedForLowSpeed(cVehicleParams&)` (0x4F4FF0): not single-gear
/// (+0xB0) and speed below the config limit.
/// Not hooked: callers 0x4FBDE9 / 0x4FBF55 / 0x4FC29B / 0x4FC7F8 reuse ECX (`this`) for the next call.
pub fn is_acc_inhibited_for_low_speed(this: GPtr<u8>, params: GPtr<u8>) -> u8 {
    if rd::<u8>(this, 0xB0) != 0 {
        return 0;
    }
    let c = x(rd::<f32>(params, 0x1C)).fcom(x(AC_INHIBIT_FOR_LOW_SPEED_LIMIT.get()));
    // fcomp; test ah, 5; jp -> false
    (!c.test_parity(0x05)) as u8
}

#[hook]
impl AeVehicleAudioEntity {
    /// True unless the engine bank (+0xDE) is loaded in slot 0x28, params +0x22 <= 0, +0x39 clear, +0x40 <=
    /// 5.0 (or unordered) and +0x46 set.
    #[hook(addr = 0x4F4F70, conv = thiscall, name = "CAEVehicleAudioEntity::IsAccInhibited", expect = "33 C0 66 8B 81 DE 00 00 00")]
    pub fn is_acc_inhibited(self, params: GPtr<u8>) -> u8 {
        if audio_hardware().is_sound_bank_loaded(self.player_engine_bank().read() as u32, 0x28) == 0 {
            return 1;
        }
        if rd::<i16>(params, 0x22) > 0 || rd::<u8>(params, 0x39) != 0 {
            return 1;
        }
        let c = x(rd::<f32>(params, 0x40)).fcom(x(g::<f32>(FLT_5).read()));
        if !c.test_any(0x41) {
            return 1;
        }
        if rd::<u8>(params, 0x46) == 0 {
            return 1;
        }
        0
    }

    /// Counts frames since the AC loop (+0x14C) up to the config count; then true (and resets the counter)
    /// when both play positions (+0x148, +0x14A) are valid, the AC sound (+0x108) exists and `pos > length
    /// - LoopInterval`.
    #[hook(addr = 0x4F5E50, conv = thiscall, name = "CAEVehicleAudioEntity::JustFinishedAccelerationLoop", expect = "33 C0 66 8B 81 4C 01 00 00")]
    pub fn just_finished_acceleration_loop(self) -> u8 {
        let frames = self.frames_ago_ac_looped().read();
        if frames < g::<i16>(AC_LOOP_FRAME_CNT).read() {
            self.frames_ago_ac_looped().write(frames.wrapping_add(1));
            return 0;
        }
        let pos = self.ac_play_position_this_frame().read();
        if pos < 0 || self.ac_play_position_last_frame().read() < 0 {
            return 0;
        }
        let s = self.engine_sounds().at(4).sound().bits().read();
        if s == 0 {
            return 0;
        }
        let len = rd::<i16>(g::<u8>(s as usize), 0x70) as i32;
        let limit = len.wrapping_sub(AC_LOOP_INTERVAL.get() as i32);
        if pos as i32 <= limit {
            return 0;
        }
        self.frames_ago_ac_looped().write(0);
        1
    }

    /// `siren` = has siren (+0xC8), not wrecked (+0xA8), the vehicle's siren flag (+0x42D bit 7) and status
    /// not abandoned; `fastSiren` (written only when `siren` ends up set) = horn counter (+0x514) set and
    /// model != 0x1A7.
    #[hook(addr = 0x4F62A0, conv = thiscall, name = "CAEVehicleAudioEntity::GetSirenState", expect = "8A 81 A8 00 00 00")]
    pub fn get_siren_state(self, siren: GPtr<u8>, fast: GPtr<u8>, params: GPtr<u8>) {
        if self.is_wrecked_vehicle().read() || !self.has_siren().read() {
            siren.write(0);
            return;
        }
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        if (rd::<u8>(veh, 0x42D) as i8) >= 0 {
            siren.write(0);
            return;
        }
        siren.write(1);
        if rd::<u8>(veh, 0x36) & 0xF8 == 0x20 {
            siren.write(0);
            return;
        }
        let on = rd::<u32>(veh, 0x514) != 0 && rd::<u16>(veh, 0x22) != 0x1A7;
        fast.write(on as u8);
    }

    /// 0.0 unless enabled; spinning (3): `min(|v| * 5, 1) * spin mult` above |v| = 0.04 (else 0 * mult);
    /// sliding (2): `min(|v|, 1) * 0.75 * slide mult`, * 0.2 more for vehicle audio type 2 (+0x80); other
    /// states 0.0. The caller at 0x4F9062 / 0x4F907D keeps EDX across the call: hooked with `preserve =
    /// "edx"` (STD-12; the function was reached in every real-time Grove Street run with traffic and
    /// blocked phase B while unregistered).
    #[hook(addr = 0x4F6000, conv = thiscall, name = "CAEVehicleAudioEntity::GetVehicleNonDriveWheelSkidValue", expect = "A0 81 BD 8C 00 D9 05 50 8B 85 00",
           preserve = "edx", route = "L2", hazards = "preserved-regs", recs = "grove-walk,driving")]
    pub fn get_vehicle_non_drive_wheel_skid_value(self, _veh: GPtr<u8>, state: i32, _tr: GPtr<u8>, vel: f32) -> X87 {
        let zero = x(g::<f32>(FLT_0).read());
        if NON_DRIVE_SKID_ENABLED.get() == 0 {
            return zero;
        }
        let one = || x(g::<f32>(FLT_1).read());
        let abs = f32::from_bits(vel.to_bits() & 0x7FFF_FFFF);
        match state {
            3 => {
                if x(abs).fcom(x(g::<f32>(FLT_0_04).read())).test_any(0x41) {
                    return zero.fmul_m(NON_DRIVE_SKID_SPIN_MULT.get());
                }
                let mut v = x(abs).fmul_m(g::<f32>(FLT_5).read());
                if !one().fcom(v).test_parity(0x05) {
                    v = one();
                }
                v.fmul_m(NON_DRIVE_SKID_SPIN_MULT.get())
            }
            2 => {
                let mut v = x(abs);
                if !one().fcom(v).test_parity(0x05) {
                    v = one();
                }
                let mut v = v
                    .fmul_m(g::<f32>(FLT_0_75).read())
                    .fmul_m(NON_DRIVE_SKID_SLIDE_MULT.get());
                if self.au_settings().vehicle_audio_type().read() == 2 {
                    v = v.fmul_m(g::<f32>(FLT_0_2).read());
                }
                v
            }
            _ => zero,
        }
    }

    /// 0.0 unless enabled; state 1: `(gas - 0.4) * 1.667 * 0.75 * mult` above 0.4 (else 0 * mult); state 2
    /// / 3 as the non-drive wheel value without the audio type factor; other states 0.0. The caller at
    /// 0x4F9094 keeps EDX across the call: hooked with `preserve = "edx"` (STD-12, as the non-drive value).
    #[hook(addr = 0x4F5F30, conv = thiscall, name = "CAEVehicleAudioEntity::GetVehicleDriveWheelSkidValue", expect = "A0 80 BD 8C 00 D9 05 50 8B 85 00",
           preserve = "edx", route = "L2", hazards = "preserved-regs", recs = "grove-walk,driving")]
    pub fn get_vehicle_drive_wheel_skid_value(self, _veh: GPtr<u8>, state: i32, gas: f32, _tr: GPtr<u8>, vel: f32) -> X87 {
        let zero = x(g::<f32>(FLT_0).read());
        if DRIVE_SKID_ENABLED.get() == 0 {
            return zero;
        }
        let one = || x(g::<f32>(FLT_1).read());
        let abs = f32::from_bits(vel.to_bits() & 0x7FFF_FFFF);
        match state {
            1 => {
                let c = g::<f32>(FLT_0_4).read();
                let v = if x(gas).fcom(x(c)).test_any(0x41) {
                    zero
                } else {
                    x(gas)
                        .fsub_m(c)
                        .fmul_m(ONE_AND_TWO_THIRDS.get())
                        .fmul_m(g::<f32>(FLT_0_75).read())
                };
                v.fmul_m(DRIVE_SKID_GAS_MULT.get())
            }
            2 => {
                let mut v = x(abs);
                if !one().fcom(v).test_parity(0x05) {
                    v = one();
                }
                v.fmul_m(g::<f32>(FLT_0_75).read())
                    .fmul_m(NON_DRIVE_SKID_SLIDE_MULT.get())
            }
            3 => {
                if x(abs).fcom(x(g::<f32>(FLT_0_04).read())).test_any(0x41) {
                    return zero.fmul_m(NON_DRIVE_SKID_SPIN_MULT.get());
                }
                let mut v = x(abs).fmul_m(g::<f32>(FLT_5).read());
                if !one().fcom(v).test_parity(0x05) {
                    v = one();
                }
                v.fmul_m(NON_DRIVE_SKID_SPIN_MULT.get())
            }
            _ => zero,
        }
    }

    /// The ten dummy engine slots = (-1, 0), banks 0x8A -> slot 0x13, 0x0D -> 0x12, 0x4A -> 0x11, then the
    /// radio / driver / slot / helicopter statics cleared.
    #[hook(addr = 0x5B99F0, conv = cdecl, name = "CAEVehicleAudioEntity::StaticInitialise", expect = "53 83 CA FF B8 A2 B9 B6 00")]
    pub fn static_initialise() {
        let slots = DUMMY_ENGINE_SLOTS.ptr().cast::<u16>();
        for i in 0..10isize {
            slots.byte_add(i * 4).write(0xFFFF);
            slots.byte_add(i * 4 + 2).write(0);
        }
        audio_hardware().load_sound_bank(0x8A, 0x13);
        audio_hardware().load_sound_bank(0x0D, 0x12);
        audio_hardware().load_sound_bank(0x4A, 0x11);
        VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(0);
        PLAYER_ATTACHED_FOR_RADIO.set(0);
        PLAYER_DRIVER.set(0);
        NEXT_DUMMY_ENGINE_SLOT.set(0);
        HELICOPTORS_DISABLED.set(0);
    }

    /// `min(|velocity|^2, 0.5625)` (x87 `(x*x + y*y) + z*z`, NaN -> 0.5625) * 1.777..; -100.0 below 1e-10,
    /// else `AudioLog10(f32(v)) * 10`. `this` is unused. `AudioLog10`'s full 64-bit FYL2X result is
    /// multiplied directly, as the original does ([`audio_log10`]).
    #[hook(addr = 0x4F6150, conv = thiscall, name = "CAEVehicleAudioEntity::GetFlyingMetalVolume", expect = "8B 4C 24 04 D9 41 58")]
    pub fn get_flying_metal_volume(self, phys: GPtr<u8>) -> X87 {
        let sq = || {
            let (vx, vy, vz) = (
                x(rd::<f32>(phys, 0x50)),
                x(rd::<f32>(phys, 0x54)),
                x(rd::<f32>(phys, 0x58)),
            );
            vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz))
        };
        let max = FLYING_METAL_MAX_SPEED_SQ.get();
        let v = if sq().fcom(x(max)).test_parity(0x05) {
            x(max)
        } else {
            sq()
        };
        let v = v.fmul_m(g::<f32>(FLYING_METAL_SCALE).read());
        let stored = v.to_f32();
        if !v.fcom(x(FLYING_METAL_MIN.get())).test_parity(0x05) {
            return x(g::<f32>(FLT_M100).read());
        }
        call_audio_log10(stored).fmul_m(g::<f32>(FLT_10).read())
    }

    /// No horn for wrecked (+0xA8); with a driver-ish word (+0x45C, not 0/-1) only in status 5; then horn
    /// counter (+0x514) > 0, always on for status 0 (player), otherwise the counter is capped at 44, a
    /// pattern is drawn with `GetRandomNumberInRange(0, 7)` (the audio RNG; gta-reversed uses CGeneral)
    /// when it is exactly 44, and the pattern table decides.
    #[hook(addr = 0x4F61E0, conv = thiscall, name = "CAEVehicleAudioEntity::GetHornState-", expect = "8A 81 A8 00 00 00")]
    pub fn get_horn_state(self, out: GPtr<u8>, params: GPtr<u8>) {
        if self.is_wrecked_vehicle().read() {
            out.write(0);
            return;
        }
        let veh = || -> GPtr<u8> { g(rd::<u32>(params, 0x10) as usize) };
        let v = veh();
        let w = rd::<u16>(v, 0x45C);
        if w != 0 && w != 0xFFFF && rd::<u8>(v, 0x36) & 0xF8 != 0x28 {
            out.write(0);
            return;
        }
        let counter = rd::<u32>(v, 0x514);
        if counter == 0 {
            out.write(0);
            return;
        }
        if rd::<u8>(v, 0x36) & 0xF8 == 0 {
            out.write(1);
            return;
        }
        if counter > 0x2C {
            wr::<u32>(v, 0x514, 0x2C);
        }
        if rd::<u32>(veh(), 0x514) == 0x2C {
            let r = ae_random_int(0, 7);
            wr::<u8>(veh(), 0x518, r as u8);
        }
        let v = veh();
        let idx = (rd::<u8>(v, 0x518) as u32)
            .wrapping_mul(0x2C)
            .wrapping_sub(rd::<u32>(v, 0x514));
        let on = g::<u8>((HORN_PATTERNS as u32).wrapping_add(idx) as usize).read();
        out.write((on != 0) as u8);
    }
}

/// The shared clamp of the dummy frequency ratio: `t < 0` -> 0.0, `t >= 1` or NaN -> 1.0.
fn clamp01(t: X87) -> X87 {
    let one = x(g::<f32>(FLT_1).read());
    let zero = x(g::<f32>(FLT_0).read());
    if !t.fcom(one).test_parity(0x05) {
        // t < 1
        if !zero.fcom(t).test_any(0x41) {
            return zero;
        }
    }
    if t.fcom(one).test_parity(0x05) {
        return one;
    }
    t
}

/// The common tail: `(flag 0x40 of vehicle +0x42B ? f32(mult * freq) : freq) * st0`.
fn dummy_freq_tail(this: GPtr<u8>, st0: X87, freq: f32) -> X87 {
    let ae_vehicle_audio_entity = AeVehicleAudioEntity::from(this);
    let veh: GPtr<u8> = g(ae_vehicle_audio_entity.entity().bits().read() as usize);
    let mut f = freq;
    if rd::<u8>(veh, 0x42B) & 0x40 != 0 {
        f = x(DUMMY_FREQ_FLAG_MULT.get()).fmul_m(f).to_f32();
    }
    st0.fmul_m(f)
}

#[hook]
impl AeVehicleAudioEntity {
    /// 1.0 for model 0x1C9; else `clamp01(ratio / div) * range + base` (stored as f32), times the forward
    /// curve for audio type 2 (+0xA9) else 1.0, with the vehicle-flag factor.
    #[hook(addr = 0x4F5310, conv = thiscall, name = "CAEVehicleAudioEntity::GetFrequencyForDummyIdle", expect = "56 8B F1 8B 46 04")]
    pub fn get_frequency_for_dummy_idle(self, ratio: f32, fwd: u32) -> X87 {
        let veh: GPtr<u8> = g(self.entity().bits().read() as usize);
        if rd::<u16>(veh, 0x22) == 0x1C9 {
            return x(g::<f32>(FLT_1).read());
        }
        let t = clamp01(x(ratio).fdiv_m(DUMMY_IDLE_RATIO_DIV.get()));
        let freq = x(DUMMY_IDLE_FREQ_RANGE.get())
            .fmul(t)
            .fadd_m(DUMMY_IDLE_FREQ_BASE.get())
            .to_f32();
        let st0 = if self.state().read() == 2 {
            x(get_piecewise_linear(fwd, 5, g(DUMMY_IDLE_FWD_CURVE)) as f32)
        } else {
            x(g::<f32>(FLT_1).read())
        };
        dummy_freq_tail(self.into(), st0, freq)
    }

    /// `clamp01((ratio - off) / (1 - off)) * range + base` (stored as f32), times the forward curve for
    /// audio type 2 (+0xA9) when `fwd <= 0.99` (or NaN) else 1.0, with the vehicle-flag factor.
    #[hook(addr = 0x4F54F0, conv = thiscall, name = "CAEVehicleAudioEntity::GetFrequencyForDummyRev", expect = "D9 44 24 04 56")]
    pub fn get_frequency_for_dummy_rev(self, ratio: f32, fwd: f32) -> X87 {
        let off = DUMMY_REV_RATIO_OFFSET.get();
        let num = x(ratio).fsub_m(off);
        let den = x(g::<f32>(FLT_1).read()).fsub_m(off);
        let t = clamp01(num.fdiv(den));
        let freq = x(DUMMY_REV_FREQ_RANGE.get())
            .fmul(t)
            .fadd_m(DUMMY_REV_FREQ_BASE.get())
            .to_f32();
        let d = X87::from_f64_exact(f64::from_bits(g::<u64>(DBL_0_99).read()));
        let st0 = if self.state().read() == 2 && x(fwd).fcom(d).test_any(0x41) {
            x(get_piecewise_linear(fwd.to_bits(), 5, g(DUMMY_REV_FWD_CURVE)) as f32)
        } else {
            x(g::<f32>(FLT_1).read())
        };
        dummy_freq_tail(self.into(), st0, freq)
    }
}

/// The common tail of the dummy volumes: `vol` -= flag offset (vehicle +0x42B bit 0x40), += trailer
/// offset when vehicle +0x4C8 is set (each stored as f32); returns `(st0 + m_EventVolume) + vol`.
fn dummy_vol_tail(this: GPtr<u8>, st0: X87, vol: f32) -> X87 {
    let ae_vehicle_audio_entity = AeVehicleAudioEntity::from(this);
    let veh: GPtr<u8> = g(ae_vehicle_audio_entity.entity().bits().read() as usize);
    let mut v = vol;
    if rd::<u8>(veh, 0x42B) & 0x40 != 0 {
        v = x(v).fsub_m(DUMMY_VOL_FLAG_OFFSET.get()).to_f32();
    }
    if rd::<u32>(veh, 0x4C8) != 0 {
        v = x(DUMMY_VOL_TRAILER_OFFSET.get()).fadd_m(v).to_f32();
    }
    st0.fadd_m(ae_vehicle_audio_entity.au_settings().engine_volume_offset().read()).fadd_m(v)
}

/// `AudioLog10(f32(GetPiecewiseLinear(fwd, 5, curve))) * [0x858BA4]`
fn dummy_curve_db(fwd: u32, curve: usize) -> X87 {
    let pl = get_piecewise_linear(fwd, 5, g(curve)) as f32;
    call_audio_log10(pl).fmul_m(g::<f32>(FLT_8BA4).read())
}

#[hook]
impl AeVehicleAudioEntity {
    /// Model 0x1C9 gives `base - [0x858CA4]`; else `clamp01(ratio / div) * range + base` (f32) plus, for
    /// audio type 2 (+0xA9), the dB of the forward curve, otherwise `AudioLog10(fwd) * 10` when `fwd <=
    /// [0x862CD0]` (or NaN) else 0.0; then the common tail. `AudioLog10`'s full 64-bit FYL2X result is
    /// multiplied directly, as the original does ([`audio_log10`]).
    #[hook(addr = 0x4F51F0, conv = thiscall, name = "CAEVehicleAudioEntity::GetVolumeForDummyIdle", expect = "56 8B F1 8B 46 04")]
    pub fn get_volume_for_dummy_idle(self, ratio: f32, fwd: f32) -> X87 {
        let veh: GPtr<u8> = g(self.entity().bits().read() as usize);
        if rd::<u16>(veh, 0x22) == 0x1C9 {
            return x(DUMMY_IDLE_VOL_BASE.get()).fsub_m(g::<f32>(FLT_8CA4).read());
        }
        let t = clamp01(x(ratio).fdiv_m(DUMMY_IDLE_RATIO_DIV.get()));
        let vol = x(DUMMY_IDLE_VOL_RANGE.get())
            .fmul(t)
            .fadd_m(DUMMY_IDLE_VOL_BASE.get())
            .to_f32();
        let st0 = if self.state().read() == 2 {
            dummy_curve_db(fwd.to_bits(), DUMMY_IDLE_VOL_CURVE)
        } else if x(fwd).fcom(x(g::<f32>(FLT_2CD0).read())).test_any(0x41) {
            call_audio_log10(fwd).fmul_m(g::<f32>(FLT_10).read())
        } else {
            x(g::<f32>(FLT_0).read())
        };
        dummy_vol_tail(self.into(), st0, vol)
    }

    /// `clamp01((ratio - off) / (1 - off)) * range + base` (f32) plus, for audio type 2 (+0xA9), the dB of
    /// the forward curve when `fwd <= 0.99` (or NaN) else 0.0, otherwise `AudioLog10(f32(1 - fwd)) * 10`;
    /// then the common tail. `AudioLog10`'s full 64-bit FYL2X result is multiplied directly, as the
    /// original does ([`audio_log10`]).
    #[hook(addr = 0x4F53D0, conv = thiscall, name = "CAEVehicleAudioEntity::GetVolumeForDummyRev", expect = "D9 44 24 04 56 D8 25 F4 BB 8C 00")]
    pub fn get_volume_for_dummy_rev(self, ratio: f32, fwd: f32) -> X87 {
        let off = DUMMY_REV_RATIO_OFFSET.get();
        let num = x(ratio).fsub_m(off);
        let den = x(g::<f32>(FLT_1).read()).fsub_m(off);
        let t = clamp01(num.fdiv(den));
        let vol = x(DUMMY_REV_VOL_RANGE.get())
            .fmul(t)
            .fadd_m(DUMMY_REV_VOL_BASE.get())
            .to_f32();
        let st0 = if self.state().read() == 2 {
            let d = X87::from_f64_exact(f64::from_bits(g::<u64>(DBL_0_99).read()));
            if x(fwd).fcom(d).test_any(0x41) {
                dummy_curve_db(fwd.to_bits(), DUMMY_REV_VOL_CURVE)
            } else {
                x(g::<f32>(FLT_0).read())
            }
        } else {
            let a = x(g::<f32>(FLT_1).read()).fsub_m(fwd).to_f32();
            call_audio_log10(a).fmul_m(g::<f32>(FLT_10).read())
        };
        dummy_vol_tail(self.into(), st0, vol)
    }
}

/// `CAEVehicleAudioEntity::GetVolForPlayerEngineSound(cVehicleParams&, int16 engineState)` (0x4F5D00):
/// per state 1..=5 a linear volume (state 5 = the state-2 value, returned without the tail); any other
/// state returns the argument dword read as a float, as the bytes. Tail: -flag offset (vehicle +0x42B
/// bit 0x40), + m_EventVolume (+0xA0), + trailer offset (vehicle +0x4C8), + 3 * extra (+0x248) when the
/// extra flag (+0x244) is set and 0 <= extra <= 1.
/// Not hooked: ten callers (0x4FBE51, 0x4FC06C, ..) keep ECX (`this`) for the next call.
pub fn get_vol_for_player_engine_sound(this: AeVehicleAudioEntity, params: GPtr<u8>, state: u32) -> X87 {
    let gf = |a: usize| g::<f32>(a).read();
    let mut v = match (state as u16 as i16 as i32).wrapping_sub(1) {
        0 => x(PE_VOL_RANGE_1.get())
            .fmul_m(rd::<f32>(params, 0x3C))
            .fadd_m(PE_VOL_BASE_1.get()),
        1 => {
            let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
            if rd::<u16>(veh, 0x22) == 0x1C9 {
                x(PE_VOL_BASE_2.get()).fsub_m(gf(FLT_8CA4))
            } else {
                x(PE_VOL_RANGE_2.get())
                    .fmul_m(rd::<f32>(params, 0x2C))
                    .fadd_m(PE_VOL_BASE_2.get())
            }
        }
        2 => {
            if this.is_single_gear().read() {
                x(PE_VOL_SINGLE_GEAR.get())
            } else {
                x(PE_VOL_RANGE_3.get())
                    .fmul_m(this.crz_count().read())
                    .fadd_m(PE_VOL_BASE_3.get())
            }
        }
        3 => {
            if this.is_single_gear().read() {
                x(PE_VOL_SINGLE_GEAR.get())
            } else {
                xi(this.au_gear().read() as i32)
                    .fmul_m(PE_VOL_RANGE_4.get())
                    .fadd_m(PE_VOL_BASE_4.get())
            }
        }
        // The original calls itself through its address (state 2) and returns that value directly.
        4 => return get_vol_for_player_engine_sound(this, params, 2),
        _ => x(f32::from_bits(state)),
    };
    let veh: GPtr<u8> = g(this.entity().bits().read() as usize);
    if rd::<u8>(veh, 0x42B) & 0x40 != 0 {
        v = v.fsub_m(DUMMY_VOL_FLAG_OFFSET.get());
    }
    v = v.fadd_m(this.au_settings().engine_volume_offset().read());
    if rd::<u32>(veh, 0x4C8) != 0 {
        v = v.fadd_m(DUMMY_VOL_TRAILER_OFFSET.get());
    }
    if this.nitro_on_last_frame().read() {
        let e = this.current_nitro_ratio().read();
        // fcomp 1.0; test ah, 0x41; jp -> skip (e > 1 or NaN); fcomp 0.0; test ah, 1; jne -> skip (e < 0)
        if !x(e).fcom(x(gf(FLT_1))).test_parity(0x41) && !x(e).fcom(x(gf(FLT_0))).test_any(0x01) {
            v = v.fadd(x(PE_VOL_EXTRA_MULT.get()).fmul_m(e));
        }
    }
    v
}

#[hook]
impl AeVehicleAudioEntity {
    /// For types 0..12 the engine sound (+0xE8 + 8 * type, read before the range check as the bytes) is
    /// stopped (flag 4 cleared first) and forgotten; for the AC sound (4) the play position (+0x148) moves
    /// to +0x154, the stop time (+0x150) is now, both positions become -1 and +0x14E = `_ftol(clamp01(pos /
    /// length) * 100)` (0 when the old length is <= 0).
    #[hook(addr = 0x4F55C0, conv = thiscall, name = "CAEVehicleAudioEntity::CancelVehicleEngineSound", expect = "53 55 66 8B 6C 24 0C")]
    pub fn cancel_vehicle_engine_sound(self, ty: u32) {
        let t = ty as u16 as i16;
        let slot = self.ptr().byte_add(0xE8 + t as isize * 8);
        let snd = rd::<u32>(slot, 0);
        let len: i16 = if snd != 0 {
            rd::<i16>(g::<u8>(snd as usize), 0x70)
        } else {
            -1
        };
        if !(0..0xC).contains(&t) {
            return;
        }
        if snd != 0 {
            sound_set_flags(g(snd as usize), 4, 0);
            sound_stop_sound(g(rd::<u32>(slot, 0) as usize));
            wr::<u32>(slot, 0, 0);
        }
        if t != 4 {
            return;
        }
        let pos = self.ac_play_position_this_frame().read();
        self.ac_play_position_when_stopped().write(pos);
        self.time_ac_stopped().write(TIME_MS.get());
        self.ac_play_position_this_frame().write(-1);
        self.ac_play_position_last_frame().write(-1);
        if len <= 0 {
            self.ac_play_percent_when_stopped().write(0);
            return;
        }
        let r = clamp01(xi(pos as i32).fdiv(xi(len as i32))).fmul_m(g::<f32>(FLT_100).read());
        self.ac_play_percent_when_stopped().write(ftol32(r) as u16 as i16);
    }

    /// A dummy engine slot already holding the bank gains a reference (returns its index + 7); otherwise,
    /// if any slot is free (count <= 0), the first free one from `s_NextDummyEngineSlot` (round robin, `%
    /// 10`) gets the bank: its bank slot (index + 7) is cancelled and loaded, count = 1. Returns EAX =
    /// index + 7, or 0xFFFF when none is free.
    #[hook(addr = 0x4F4D10, conv = cdecl, name = "CAEVehicleAudioEntity::RequestBankSlot", expect = "53 55 8B 6C 24 0C")]
    pub fn request_bank_slot(bank: u32) -> u32 {
        let base = DUMMY_ENGINE_SLOTS.ptr().addr() as u32;
        let bank_of = |i: i32| g::<u16>(base.wrapping_add((i as u32).wrapping_mul(4)) as usize);
        let count_of = |i: i32| g::<i16>(base.wrapping_add((i as u32).wrapping_mul(4)).wrapping_add(2) as usize);
        let mut free: i32 = -1;
        for i in 0..10 {
            if bank_of(i).read() == bank as u16 {
                let c = count_of(i);
                c.write(c.read().wrapping_add(1));
                return (i + 7) as u32;
            }
            if count_of(i).read() <= 0 {
                free = i;
            }
        }
        if free as i16 == -1 {
            return 0xFFFF;
        }
        let next = NEXT_DUMMY_ENGINE_SLOT.get() as i16 as i32;
        for k in 0..10 {
            let c = (k + next) % 10;
            let ci = c as i16 as i32;
            if count_of(ci).read() <= 0 {
                count_of(ci).write(count_of(ci).read().wrapping_add(1));
                NEXT_DUMMY_ENGINE_SLOT.set(((ci + 1) % 10) as u16);
                free = c;
                break;
            }
        }
        let bank_slot = free.wrapping_add(7) as u32;
        sound_manager().cancel_sounds_in_bank_slot(bank_slot, 1);
        audio_hardware().load_sound_bank(bank, bank_slot);
        let fi = free as i16 as i32;
        bank_of(fi).write(bank as u16);
        count_of(fi).write(1);
        (fi + 7) as u32
    }
}

/// The replay pedal clamp of `GetAccelAndBrake`: `v < 0` -> 0.0, `v > 1` -> 1.0, else (NaN too) `v`.
fn clamp_pedal(v: f32) -> X87 {
    let one = x(g::<f32>(FLT_1).read());
    let zero = x(g::<f32>(FLT_0).read());
    // fld 1.0; fcomp v; test ah, 5; jnp -> (1 < v) skip the low clamp
    if one.fcom(x(v)).test_parity(0x05) && !zero.fcom(x(v)).test_any(0x41) {
        return zero;
    }
    if one.fcom(x(v)).test_parity(0x05) {
        x(v)
    } else {
        one
    }
}

#[hook]
impl AeVehicleAudioEntity {
    /// During replay playback the vehicle's gas / brake pedals (+0x49C / +0x4A0) clamped to 0..1 times 255
    /// (`_ftol`); otherwise the player driver's pad values when the driver exists, the entity is not
    /// exiting (+0xA7), the ped state (+0x530) is not 0x3F and it is alive; else 0. Stored as int16 at
    /// params +0x20 / +0x22.
    #[hook(addr = 0x4F5080, conv = thiscall, name = "CAEVehicleAudioEntity::GetAccelAndBrake", expect = "80 3D 88 30 A4 00 01")]
    pub fn get_accel_and_brake(self, params: GPtr<u8>) {
        if g::<u8>(REPLAY_MODE).read() == 1 {
            let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
            let k = g::<f32>(FLT_255).read();
            let a = ftol32(clamp_pedal(rd::<f32>(veh, 0x49C)).fmul_m(k));
            wr::<u16>(params, 0x20, a as u16);
            let b = ftol32(clamp_pedal(rd::<f32>(veh, 0x4A0)).fmul_m(k));
            wr::<u16>(params, 0x22, b as u16);
            return;
        }
        let p = PLAYER_DRIVER.get();
        if p != 0
            && !self.is_player_driver_about_to_exit().read()
            && rd::<u32>(g::<u8>(p as usize), 0x530) != 0x3F
            && ped_is_alive(g(p as usize)) as u8 != 0
        {
            let pad = player_get_pad_from_player(g(PLAYER_DRIVER.get() as usize));
            let a = pad_get_accelerate(pad);
            wr::<u16>(params, 0x20, a as u16);
            let b = pad_get_brake(pad);
            wr::<u16>(params, 0x22, b as u16);
            return;
        }
        wr::<u16>(params, 0x20, 0);
        wr::<u16>(params, 0x22, 0);
    }

    /// Speed ratio `f32(min(|speed|, 0.75) * 1.333)` (NaN -> 0.75); volume -100 unless the boat touches
    /// water (vehicle +0x5AC bit 0) and the ratio >= 1e-5 (or NaN), then `AudioLog10(ratio) * [0x858BA4]` +
    /// the type-6 / other offset; frequency `f32(ratio * 0.2 + 0.8)`; with `UnderWaterness >= 0.5` (or NaN)
    /// frequency *= 0.185 and volume += 6 (each stored as f32); then `UpdateBoatSound(6, 2, 3, ..)`.
    /// `AudioLog10`'s full 64-bit FYL2X result is multiplied directly, as the original does
    /// ([`audio_log10`]).
    #[hook(addr = 0x4FA0C0, conv = thiscall, name = "CAEVehicleAudioEntity::ProcessBoatMovingOverWater", expect = "51 8B 44 24 08 D9 40 1C")]
    pub fn process_boat_moving_over_water(self, params: GPtr<u8>) {
        let gf = |a: usize| g::<f32>(a).read();
        let abs = f32::from_bits(rd::<u32>(params, 0x1C) & 0x7FFF_FFFF);
        let mut v = x(abs);
        if v.fcom(x(gf(FLT_0_75))).test_parity(0x05) {
            v = x(gf(FLT_0_75));
        }
        let ratio = v.fmul_m(gf(BOAT_SPEED_SCALE)).to_f32();
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        let mut vol: f32 = f32::from_bits(0xC2C8_0000);
        if rd::<u8>(veh, 0x5AC) & 1 != 0 && x(ratio).fcom(x(gf(BOAT_MIN_SPEED))).test_parity(0x05) {
            let off = if self.au_settings().vehicle_audio_type().read() == 6 {
                BOAT_VOL_TYPE6
            } else {
                BOAT_VOL_OTHER
            };
            vol = call_audio_log10(ratio).fmul_m(gf(FLT_8BA4)).fadd_m(gf(off)).to_f32();
        }
        let mut freq = x(ratio)
            .fmul_m(BOAT_FREQ_MULT.get())
            .fadd_m(gf(BOAT_FREQ_BASE))
            .to_f32();
        if !x(gf(WEATHER_UNDERWATERNESS)).fcom(x(gf(FLT_0_5))).test_any(0x01) {
            freq = x(BOAT_UNDERWATER_FREQ.get()).fmul_m(freq).to_f32();
            vol = x(BOAT_UNDERWATER_VOL.get()).fadd_m(vol).to_f32();
        }
        self.update_boat_sound(6, 2, 3, freq.to_bits(), vol.to_bits());
    }

    /// With the engine on (vehicle +0x428 bit 0x10) and not (gas >= 0 or NaN while +0x4B4 is set): the
    /// reverse ratio is `speed / transmission max reverse velocity` with drive wheels on the ground
    /// (+0x961), else the stored gas pedal audio (+0x964, first scaled by 0.4 when +0x962 is set); its
    /// absolute value gives `speed = f32(0.2 * t + 0.75)` and, above 0.0, `volume = f32(AudioLog10(f32 t) *
    /// [0x858BA4] - 6)`; sfx 0x13 while reversing (gas < 0) else 0x14. Otherwise sfx -1, speed 1.0, volume
    /// -100. Then `PlayReverseSound`. `AudioLog10`'s full 64-bit FYL2X result is multiplied directly, as
    /// the original does ([`audio_log10`]).
    #[hook(addr = 0x4F8DF0, conv = thiscall, name = "CAEVehicleAudioEntity::ProcessReverseGear", expect = "83 EC 08 8B 54 24 0C")]
    pub fn process_reverse_gear(self, params: GPtr<u8>) {
        let gf = |a: usize| g::<f32>(a).read();
        let mut sfx: u32 = 0xFFFF_FFFF;
        let mut vol: u32 = 0xC2C8_0000;
        let mut speed: u32 = 0x3F80_0000;
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        let go = rd::<u8>(veh, 0x428) & 0x10 != 0
            && (!x(rd::<f32>(veh, 0x49C)).fcom(x(gf(FLT_0))).test_parity(0x05) || rd::<u8>(veh, 0x4B4) == 0);
        if go {
            let t = if rd::<u8>(veh, 0x961) > 0 {
                let tr: GPtr<u8> = g(rd::<u32>(params, 0x14) as usize);
                x(rd::<f32>(params, 0x1C)).fdiv_m(rd::<f32>(tr, 0x60))
            } else {
                if rd::<u8>(veh, 0x962) > 0 {
                    wr::<f32>(veh, 0x964, x(rd::<f32>(veh, 0x964)).fmul_m(gf(FLT_0_4)).to_f32());
                }
                x(rd::<f32>(veh, 0x964))
            };
            let t = if t.fcom(x(gf(FLT_0))).test_parity(0x05) {
                t
            } else {
                t.fchs()
            };
            let t_f32 = t.to_f32();
            let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
            sfx = if !x(rd::<f32>(veh, 0x49C)).fcom(x(gf(FLT_0))).test_parity(0x05) {
                0x13
            } else {
                0x14
            };
            speed = x(REVERSE_SPEED_MULT.get())
                .fmul(t)
                .fadd_m(REVERSE_SPEED_BASE.get())
                .to_f32()
                .to_bits();
            let d = X87::from_f64_exact(f64::from_bits(g::<u64>(DBL_0).read()));
            if !t.fcom(d).test_any(0x41) {
                vol = call_audio_log10(t_f32)
                    .fmul_m(gf(FLT_8BA4))
                    .fadd_m(REVERSE_VOL_OFFSET.get())
                    .to_f32()
                    .to_bits();
            }
        }
        self.play_reverse_sound(sfx, speed, vol);
    }
}

/// `m_EventVolume` (+0xD8) = `f32(fild((int8)m_pAudioEventVolumes[0x4D]) - 1.5)`.
fn set_event_volume_from_table(this: GPtr<u8>) {
    let ae_vehicle_audio_entity = AeVehicleAudioEntity::from(this);
    let tab: GPtr<u8> = g(AUDIO_EVENT_VOLUMES.get() as usize);
    let v = xi(rd::<i8>(tab, 0x4D) as i32).fsub_m(EVENT_VOLUME_OFFSET.get());
    ae_vehicle_audio_entity.event_volume().write(v.to_f32());
}

#[hook]
impl AeVehicleAudioEntity {
    /// Clears the exiting flag (+0xA7); by vehicle audio type (+0x80): 0 / 1 reset the event volume, the
    /// two gear factors (+0x23C, +0x240 = 1.0) and cancel the engine sounds (all but 2 for engine state 6,
    /// which becomes 1; else all, with a non-zero state becoming 10), stop the reverse sound and clear
    /// +0xAA; 4 / 5 / 6 cancel all twelve engine sounds and reset +0x22C = -1.0, +0x230 = -100.0; 8 stops
    /// the train brake sound; 9 resets the event volume. `s_pPlayerDriver` is cleared in every case.
    #[hook(addr = 0x4FCF40, conv = thiscall, name = "CAEVehicleAudioEntity::JustGotOutOfVehicleAsDriver", expect = "51 53 56 8B F1")]
    pub fn just_got_out_of_vehicle_as_driver(self) {
        self.is_player_driver_about_to_exit().write(false);
        match self.au_settings().vehicle_audio_type().read() {
            0 | 1 => {
                set_event_volume_from_table(self.into());
                self.fade_in().write(f32::from_bits(0x3F80_0000));
                self.fade_out().write(f32::from_bits(0x3F80_0000));
                if self.state().read() == 6 {
                    for i in 0..12u32 {
                        if i != 2 {
                            self.cancel_vehicle_engine_sound(i);
                        }
                    }
                    self.state().write(1);
                } else {
                    for i in 0..12u32 {
                        self.cancel_vehicle_engine_sound(i);
                    }
                    if self.state().read() != 0 {
                        self.state().write(10);
                    }
                }
                self.play_reverse_sound(0xFFFF_FFFF, 0x3F80_0000, 0xC2C8_0000);
                self.au_gear().write(0);
            }
            4..=6 => {
                for i in 0..12u32 {
                    self.cancel_vehicle_engine_sound(i);
                }
                self.current_rotor_frequency().write(f32::from_bits(0xBF80_0000));
                self.current_dummy_engine_volume().write(f32::from_bits(0xC2C8_0000));
            }
            8 => self.play_train_brake_sound(0xFFFF_FFFF, 0x3F80_0000, 0xC2C8_0000),
            9 => set_event_volume_from_table(self.into()),
            _ => {}
        }
        PLAYER_DRIVER.set(0);
    }

    /// Only when initialised (+0xA4). A player driver (+0xA5) that is dead or in state 0x3F (and not
    /// already exiting, +0xA7) triggers `PlayerAboutToExitVehicleAsDriver`; wrecked status (0x28) triggers
    /// `JustWreckedVehicle` once (+0xA8). `driver` = the vehicle's driver (+0x460) is a player, `player` =
    /// it is the player's vehicle; the driver / passenger transitions (+0xA5 / +0xA6) call
    /// `JustGotOutOfVehicleAsDriver`, `JustGotInVehicleAsDriver` and turn the radio on / off exactly as the
    /// exe's branch layout; then +0xA5 = driver, +0xA6 = player passenger and `ProcessVehicle(entity)`.
    #[hook(addr = 0x502280, conv = thiscall, name = "CAEVehicleAudioEntity::Service", expect = "51 56 8B F1 8A 86 A4 00 00 00")]
    pub fn service(self) {
        if !self.is_initialized().read() {
            return;
        }
        let veh: GPtr<u8> = g(self.entity().bits().read() as usize);
        if self.is_player_driver().read() {
            let d = PLAYER_DRIVER.get();
            if d != 0 && !self.is_player_driver_about_to_exit().read() {
                let dp: GPtr<u8> = g(d as usize);
                if rd::<u32>(dp, 0x530) == 0x3F || ped_is_alive(dp) as u8 == 0 {
                    player_about_to_exit_vehicle_as_driver(self.into());
                }
            }
        }
        let wrecked = rd::<u8>(g::<u8>(self.entity().bits().read() as usize), 0x36) & 0xF8 == 0x28;
        if wrecked && !self.is_wrecked_vehicle().read() {
            self.just_wrecked_vehicle();
        }
        self.is_wrecked_vehicle().write_raw(wrecked as u8);
        let drv = rd::<u32>(veh, 0x460);
        let bl = drv != 0 && ped_is_player(g(drv as usize)) != 0;
        let f = find_vehicle_of_player() == self.entity().bits().read();
        let a5 = |t: GPtr<u8>| rd::<u8>(t, 0xA5) != 0;
        let a6 = |t: GPtr<u8>| rd::<u8>(t, 0xA6) != 0;
        // Labels as in the exe: A 0x502335, B 0x502362, C 0x50237A, E 0x502381, D 0x502385, F 0x5023A8.
        let e: bool;
        let mut at_b = false;
        if !f || bl {
            e = false;
            if bl {
                if !a5(self.into()) {
                    self.just_got_in_vehicle_as_driver();
                }
                at_b = true;
            }
        } else {
            e = true;
        }
        let mut at_c = false;
        if !at_b {
            // A
            if a5(self.into()) {
                self.just_got_out_of_vehicle_as_driver();
            }
            if e && !a6(self.into()) && !a5(self.into()) {
                at_c = true;
            }
        }
        let mut at_d = false;
        if !at_c {
            // B
            if !bl {
                at_d = true;
            } else if !a5(self.into()) && !a6(self.into()) {
                at_c = true;
            }
        }
        if at_c {
            self.turn_on_radio_for_vehicle();
            // E
            at_d = !bl;
        }
        if at_d && !f && (a5(self.into()) || a6(self.into())) {
            self.turn_off_radio_for_vehicle();
        }
        // F
        self.is_player_driver().write_raw(bl as u8);
        self.is_player_passenger().write_raw(e as u8);
        self.process_vehicle(self.entity().get().into());
    }

    /// Moves the stored gas pedal value (automobile +0x964, bike type 9 +0x808) towards `|gas pedal|`
    /// (+0x49C) by at most the config steps; other types untouched. `this` is unused.
    #[hook(addr = 0x4F5EB0, conv = thiscall, name = "CAEVehicleAudioEntity::UpdateGasPedalAudio", expect = "8B 44 24 04 D9 80 9C 04 00 00")]
    pub fn update_gas_pedal_audio(self, veh: GPtr<u8>, ty: i32) {
        let vehicle = Vehicle::from(veh);
        // fld; fabs; fstp [esp+4]: |v| rounded to f32
        let v = f32::from_bits(vehicle.gas_pedal().bits().read() & 0x7FFF_FFFF);
        let off = match ty {
            0 => 0x964,
            9 => 0x808,
            _ => return,
        };
        let p = veh.byte_add(off).cast::<f32>();
        let cur = p.read();
        if !x(v).fcom(x(cur)).test_any(0x41) {
            // v > cur: min(cur + up, v)
            let t = x(GAS_PEDAL_STEP_UP.get()).fadd_m(cur);
            let r = if t.fcom(x(v)).test_parity(0x05) {
                v
            } else {
                t.to_f32()
            };
            p.write(r);
        } else {
            // v <= cur (or unordered): max(cur - down, v)
            let t = x(cur).fsub_m(GAS_PEDAL_STEP_DOWN.get());
            let r = if t.fcom(x(v)).test_any(0x41) {
                v
            } else {
                t.to_f32()
            };
            p.write(r);
        }
    }

    /// Records the driver (vehicle +0x460) and the settings (+0x80) for the radio, and starts it for radio
    /// types 0/2/3.
    #[hook(addr = 0x4F5B20, conv = thiscall, name = "CAEVehicleAudioEntity::TurnOnRadioForVehicle", expect = "8B 41 04 8B 90 60 04 00 00")]
    pub fn turn_on_radio_for_vehicle(self) {
        let veh: GPtr<u8> = g(self.entity().bits().read() as usize);
        PLAYER_ATTACHED_FOR_RADIO.set(rd::<u32>(veh, 0x460));
        let settings = self.au_settings();
        VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(settings.ptr().addr() as u32);
        if has_radio(self.into()) {
            engine_start_radio(audio_engine().into(), settings.into());
        }
    }

    /// Stops the radio for types 0/2/3, then clears both radio statics.
    #[hook(addr = 0x4F5B60, conv = thiscall, name = "CAEVehicleAudioEntity::TurnOffRadioForVehicle", expect = "0F BE 81 9B 00 00 00")]
    pub fn turn_off_radio_for_vehicle(self) {
        if has_radio(self.into()) {
            audio_engine().stop_radio(GPtr::<u8>::addr(self.au_settings().into()) as u32, 0);
        }
        PLAYER_ATTACHED_FOR_RADIO.set(0);
        VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(0);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_VEHICLE_NON_DRIVE_WHEEL_SKID_VALUE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_VEHICLE_DRIVE_WHEEL_SKID_VALUE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_CONSTRUCTOR,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_UPDATE_VEHICLE_ENGINE_SOUND,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_IS_ACC_INHIBITED,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_JUST_FINISHED_ACCELERATION_LOOP,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_SIREN_STATE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_UPDATE_GAS_PEDAL_AUDIO,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_SERVICE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_JUST_GOT_OUT_OF_VEHICLE_AS_DRIVER,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_ACCEL_AND_BRAKE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_CANCEL_VEHICLE_ENGINE_SOUND,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_REQUEST_BANK_SLOT,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_FREQUENCY_FOR_DUMMY_IDLE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_FREQUENCY_FOR_DUMMY_REV,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_HORN_STATE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_TURN_ON_RADIO_FOR_VEHICLE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_TURN_OFF_RADIO_FOR_VEHICLE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_FLYING_METAL_VOLUME,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_VOLUME_FOR_DUMMY_IDLE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_VOLUME_FOR_DUMMY_REV,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_PROCESS_BOAT_MOVING_OVER_WATER,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_PROCESS_REVERSE_GEAR,
];
