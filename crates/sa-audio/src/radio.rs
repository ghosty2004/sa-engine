//! `CAERadioTrackManager`, `CAEAmbienceTrackManager`, `CAECutsceneTrackManager`, `CAEUserRadioTrackManager` logic (PORT-AUDIO).
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids.
//!
//! Not hookable (entry < 5 bytes, `mov/lea; ret`): `CAERadioTrackManager::HasRadioRetuneJustStarted`
//! 0x4E8370 (`this[+6]`), `CAERadioTrackManager::GetRadioStationListenTimes` 0x4E83E0 (`this + 0x18`).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{audio_engine, audio_hardware, g, rd, user_radio_track_manager, wr};

sa_core::globals! {
    list GLOBALS;
    /// `CAERadioTrackManager::m_nMusicTrackIndexHistory[14]` (20 `int8` each, newest first)
    pub static MUSIC_TRACK_INDEX_HISTORY @ 0xB62B40: [u8; 14 * 20] = [0; 14 * 20];
    /// `CAERadioTrackManager::m_nDJBanterIndexHistory[14]` (15 `int32` each)
    pub static DJ_BANTER_INDEX_HISTORY @ 0xB61D78: [u8; 14 * 15 * 4] = [0; 14 * 15 * 4];
    /// `CAERadioTrackManager::m_nAdvertIndexHistory[14]` (40 `int32` each)
    pub static ADVERT_INDEX_HISTORY @ 0xB620C0: [u8; 14 * 40 * 4] = [0; 14 * 40 * 4];
    /// `CAERadioTrackManager::m_nStats*` (0xB62C58..0xB62C73: last-hit hours / clock, mission flags)
    pub static RADIO_STATS @ 0xB62C58: [u8; 0x1C] = [0; 0x1C];
    /// `CAERadioTrackManager::m_nIdentIndexHistory[14]` (8 `int32` each)
    pub static IDENT_INDEX_HISTORY @ 0xB62980: [u8; 14 * 8 * 4] = [0; 14 * 8 * 4];
}
/// `TheText` (`CText`)
const THE_TEXT: usize = 0xC1B340;
/// "STA%02d"-style station key format (0x85F3A0)
const FMT_STATION_KEY: usize = 0x85F3A0;
/// Station key of radio id 12 (0x85F3A8, 8 bytes)
const KEY_STATION_12: usize = 0x85F3A8;
/// Station key of radio id 13 (0x85F3B0, 8 bytes)
const KEY_STATION_13: usize = 0x85F3B0;

pub use sa_world::bindings::ae_random_int;
pub use crate::bindings::ae_resolve_probability as resolve_probability;
pub use crate::bindings::hw_set_channel_volume;
pub use crate::bindings::player_vehicle_audio_settings_for_radio;
pub use crate::bindings::queue_up_tracks_for_station;
pub use sa_core::bindings::file_set_dir_my_documents;
pub use sa_core::bindings::find_player_vehicle;
pub use sa_core::bindings::font_set_background;
pub use sa_core::bindings::font_set_color;
pub use sa_core::bindings::font_set_edge;
pub use sa_core::bindings::font_set_font_style;
pub use sa_core::bindings::font_set_orientation;
pub use sa_core::bindings::font_set_proportional;
pub use sa_input::bindings::get_pad as pad_get_pad;
pub use sa_core::bindings::memory_malloc;
pub use sa_core::bindings::rgba_ctor;
pub use sa_core::bindings::sprintf1;
pub use sa_core::bindings::text_get;
pub use sa_world::bindings::audio_is_cutscene_track_active as engine_is_cutscene_track_active;
pub use sa_world::bindings::stats_get_full_favorite_radio_station_list;
pub use sa_core::bindings::audio_report_frontend_event as report_frontend_audio_event;
pub use sa_core::bindings::file_close;
pub use sa_core::bindings::file_get_total_size;
pub use sa_core::bindings::file_read;
pub use sa_core::bindings::file_set_dir;
pub use sa_core::bindings::font_draw_fonts;
pub use sa_core::bindings::font_print_string;
pub use sa_core::bindings::font_set_drop_color;
pub use sa_core::bindings::font_set_justify;
pub use sa_core::bindings::font_set_right_justify_wrap;
pub use sa_core::bindings::font_set_scale;
pub use sa_core::bindings::open_file as file_open;
pub use sa_stream::bindings::hud_colours_get_rgb;
pub use sa_world::bindings::get_stat_value as stats_get_stat_value;
orig! {
    /// `CPad::NextStationJustUp()` (0x5405B0)
    pub fn pad_next_station_just_up(pad: GPtr<u8>) -> u8 = thiscall 0x5405B0 => unported;
    /// `CPad::LastStationJustUp()` (0x5405E0)
    pub fn pad_last_station_just_up(pad: GPtr<u8>) -> u8 = thiscall 0x5405E0 => unported;
    /// `CAEWMADecoder::InitLibrary()` (0x502B80)
    pub fn wma_init_library() -> u8 = cdecl 0x502B80 => unported;
    /// `CAEMFDecoder::InitLibrary()` (0x4E7C70)
    pub fn mf_init_library() -> u8 = cdecl 0x4E7C70 => unported;
    impl AeCutsceneTrackManager {
        pub fn start_track_playback(self) = thiscall 0x4DBF10 => unported;
    }
}

use sa_core::field::buf_ptr as local;
use crate::views::{
    AeAmbienceTrackManager, AeAudioHardware, AeCutsceneTrackManager, AeRadioTrackManager,
    AeUserRadioTrackManager, AudioEngine, VehicleAudioSettings,
};
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{
    CAM_FLOAT_B6F14C, CUTSCENE_PREV_PLAY_TIME, MENU_RADIO_MODE, MP3_EXTENSION_TYPE, USER_TRACKS_WORD,
};
use sa_core::light::CLOCK_HOURS;
use sa_core::platform::RS_MAXIMUM_WIDTH;
use sa_core::timer::TIME_MS_PAUSE_MODE;
// ---------------------------------------------------------------------------------------------------
// CAERadioTrackManager
// ---------------------------------------------------------------------------------------------------

#[hook]
impl AeRadioTrackManager {
    /// `this[+7]`.
    #[hook(addr = 0x4E82E0, conv = thiscall, name = "CAERadioTrackManager::SetRadioAutoRetuneOnOff", expect = "8A 44 24 04 88 41 07")]
    pub fn set_radio_auto_retune_on_off(self, on: u8) {
        self.radio_auto_select().write_raw(on);
    }

    /// False only when the mode (+0x68) is 7 (stopped), the initialised byte (+0) is 0 and the station list
    /// counters (+0x6C, +0x70) are 0.
    #[hook(addr = 0x4E8350, conv = thiscall, name = "CAERadioTrackManager::IsRadioOn", expect = "83 79 68 07 75 16")]
    pub fn is_radio_on(self) -> u8 {
        let off = self.mode().read() as u32 == 7
            && !self.initialised().read()
            && (self.stations_listed().read() as u32) == 0
            && (self.stations_list_down().read() as u32) == 0;
        u8::from(!off)
    }

    /// The player vehicle's radio settings exist and their radio type (+0x1B) is 0, 2 or 3.
    #[hook(addr = 0x4E9800, conv = cdecl, name = "CAERadioTrackManager::IsVehicleRadioActive", expect = "E8 CB B6 00 00")]
    pub fn is_vehicle_radio_active() -> u8 {
        let s = GPtr::from_addr(player_vehicle_audio_settings_for_radio() as usize);
        if s.is_null() {
            return 0;
        }
        u8::from(matches!(rd::<u8>(s, 0x1B), 0 | 2 | 3))
    }

    /// Ids 13 and 12 copy fixed 8-byte keys, others `sprintf(out, fmt, id - 1)`.
    #[hook(addr = 0x4E8380, conv = thiscall, name = "CAERadioTrackManager::GetRadioStationNameKey", expect = "8A 44 24 04 3C 0D")]
    pub fn get_radio_station_name_key(self, id: u32, out: Vector) {
        let id = id as u8;
        let src = match id {
            13 => KEY_STATION_13,
            12 => KEY_STATION_12,
            _ => {
                sprintf1(out.into(), g(FMT_STATION_KEY), i32::from(id as i8) - 1);
                return;
            }
        };
        out.x().write(f32::from_bits(g::<u32>(src).read()));
        out.y().write(f32::from_bits(g::<u32>(src + 4).read()));
    }

    /// Null for ids <= 0, otherwise `TheText.Get(key)` with the key built in an 8-byte local.
    #[hook(addr = 0x4E9E10, conv = thiscall, name = "CAERadioTrackManager::GetRadioStationName", expect = "8B 44 24 04 83 EC 08")]
    pub fn get_radio_station_name(self, id: u32) -> GPtr<u8> {
        if (id as u8 as i8) <= 0 {
            return GPtr::from_addr(0);
        }
        let mut key = [0u8; 8];
        self.get_radio_station_name_key(id, Vector::from(local(&mut key)));
        text_get(g(THE_TEXT), local(&mut key))
    }

    /// Negative indices and a repeat of the newest entry are ignored; otherwise the station's 20-entry
    /// history shifts by one, `index` goes first and the station's tracks-in-a-row counter (`this[+8 +
    /// id]`) grows.
    #[hook(addr = 0x4E96C0, conv = thiscall, name = "CAERadioTrackManager::AddMusicTrackIndexToHistory", expect = "57 8B F9 8A 4C 24 0C")]
    pub fn add_music_track_index_to_history(self, id: u32, index: u32) {
        let index = index as u8;
        if (index as i8) < 0 {
            return;
        }
        let id = isize::from(id as u8 as i8);
        let h = MUSIC_TRACK_INDEX_HISTORY.ptr().cast::<u8>().byte_add(id * 20);
        if rd::<u8>(h, 0) == index {
            return;
        }
        for k in (1..20).rev() {
            let v = rd::<u8>(h, k - 1);
            wr::<u8>(h, k, v);
        }
        wr::<u8>(h, 0, index);
        let c = self.ptr().byte_add(id + 8);
        c.cast::<u8>().write(rd::<u8>(c, 0).wrapping_add(1));
    }

    /// `SetChannelFlags((uint16)m_HwClientHandle, 0, 0x37)`, `StartTrackPlayback()` on the hardware, then
    /// `UpdateRadioVolumes()`.
    #[hook(addr = 0x4EA640, conv = thiscall, name = "CAERadioTrackManager::StartTrackPlayback", expect = "56 8B F1 33 C0")]
    pub fn start_track_playback(self) {
        let hw = audio_hardware();
        AeAudioHardware::from(hw).set_channel_flags(u32::from(rd::<u16>(self.into(), 0x64)), 0, 0x37);
        AeAudioHardware::from(hw).start_track_playback();
        self.update_radio_volumes()
    }

    /// `m_bBassEnhance` (+4); while the radio plays (mode +0x68 == 2) the active settings' bass (+0xEA) and
    /// gain (+0xEC) are copied to the requested settings (+0xAE, +0xB0) and applied with `SetBassSetting(on
    /// ? bass : 0, gain)`.
    #[hook(addr = 0x4E9DB0, conv = thiscall, name = "CAERadioTrackManager::SetBassEnhanceOnOff", expect = "51 83 79 68 02")]
    pub fn set_bass_enhance_on_off(self, on: u32) {
        let on = on as u8;
        self.bass_enhance().write_raw(on);
        if (self.mode().read() as u32) != 2 {
            return;
        }
        let gain = crate::common::x(rd(self.into(), 0xEC)).to_f32(); // fld / fst: an SNaN is quieted
        let bass = self.active_settings().bass_setting().read();
        self.requested_settings().bass_gain().write(gain);
        self.requested_settings().bass_setting().write(bass);
        let hw = audio_hardware();
        if on != 0 {
            // the setting is pushed from the `push ecx` slot (this) with its low byte replaced
            let setting = (self.ptr().addr() as u32 & 0xFFFF_FF00) | u32::from(bass);
            AeAudioHardware::from(hw).set_bass_setting(setting, gain);
        } else {
            AeAudioHardware::from(hw).set_bass_setting(0, gain);
        }
    }
}

/// `CTimer::m_UserPause` / `CTimer::m_CodePause` (owned by sa-core's timer)
const USER_PAUSE: usize = 0xB7CB49;
const CODE_PAUSE: usize = 0xB7CB48;
/// `FrontEndMenuManager.m_bMenuActive` (0xBA6831)
const MENU_ACTIVE: usize = 0xBA6831;
/// `CAERadioTrackManager::m_nNumMusicTracks...` per-station track counts (0x8C9010, int32[])
const STATION_TRACK_COUNTS: u32 = 0x8C9010;

fn paused() -> bool {
    g::<u8>(USER_PAUSE).read() != 0 || g::<u8>(CODE_PAUSE).read() != 0
}

#[hook]
impl AeRadioTrackManager {
    /// Paused: frequency factor 1.0 when enabled in pause mode (+3), else 0.0, and the pause flag (+5) set;
    /// the player vehicle's radio active (type 0/2/3) or the ambience radio active: factor 1.0, flag
    /// cleared; otherwise `StopRadio(null, false)` and front-end event 0x23, flag cleared.
    #[hook(addr = 0x4EA590, conv = thiscall, name = "CAERadioTrackManager::CheckForPause", expect = "51 A0 49 CB B7 00")]
    pub fn check_for_pause(self) {
        let factor: f32;
        if paused() {
            factor = if self.enabled_in_pause_mode().read() { 1.0 } else { 0.0 };
            self.pause_mode().write(true);
        } else {
            let s = GPtr::from_addr(player_vehicle_audio_settings_for_radio() as usize);
            let active = !s.is_null() && matches!(rd::<u8>(s, 0x1B), 0 | 2 | 3);
            if !active && audio_engine().is_ambience_radio_active() == 0 {
                self.stop_radio(VehicleAudioSettings::from(GPtr::<u8>::NULL), 0);
                report_frontend_audio_event(GPtr::from(audio_engine()), 0x23, 0.0, 1.0);
                self.pause_mode().write(false);
                return;
            }
            factor = 1.0;
            self.pause_mode().write(false);
        }
        audio_hardware().set_channel_frequency_scaling_factor(u32::from(rd::<u16>(self.into(), 0x64)), 0, factor.to_bits());
    }

    /// Not reversed by gta-reversed. Id 11 asks `ChooseTalkRadioShow()`; otherwise draws
    /// `GetRandomNumberInRange(0, count - 1)` until its low byte is none of the station's newest `min(20,
    /// count - 2)` history entries.
    #[hook(addr = 0x4EA270, conv = thiscall, name = "CAERadioTrackManager::ChooseMusicTrackIndex", expect = "8A 44 24 04 3C 0B")]
    pub fn choose_music_track_index(self, id: u32) -> i32 {
        let id = id as u8;
        if id == 11 {
            return self.choose_talk_radio_show() as i32;
        }
        let st = isize::from(id as i8);
        let count_at =
            || g::<i32>(STATION_TRACK_COUNTS.wrapping_add((st as u32).wrapping_mul(4)) as usize).read();
        let h = MUSIC_TRACK_INDEX_HISTORY.ptr().cast::<u8>().byte_add(st * 20);
        'draw: loop {
            let r = ae_random_int(0, count_at().wrapping_sub(1));
            let n = count_at().wrapping_sub(2).min(20);
            let mut k: i8 = 0;
            while i32::from(k) < n {
                if r as u8 == rd::<u8>(h, isize::from(k)) {
                    continue 'draw;
                }
                k = k.wrapping_add(1);
            }
            return r;
        }
    }
}

/// Ident index ranges per station (0x8C8FB0: start, end int32 pairs; start 0x782 = none)
const IDENT_RANGES: u32 = 0x8C8FB0;
/// DJ banter index ranges per station (0x8C8CB0, same layout), sizing the banter history check
const DJ_BANTER_RANGES: u32 = 0x8C8CB0;
/// "No entries" marker of the range tables
const NO_RANGE: i32 = 0x782;

/// `(start, end)` of entry `id` of an int32-pair table at `base` (32-bit wrapping address).
fn range(base: u32, id: isize) -> (i32, i32) {
    let a = base.wrapping_add((id as u32).wrapping_mul(8)) as usize;
    (g::<i32>(a).read(), g::<i32>(a + 4).read())
}

#[hook]
impl AeRadioTrackManager {
    /// Not reversed by gta-reversed. -1 without idents; otherwise draws `GetRandomNumberInRange(start,
    /// end)` until it is not one of the station's newest `min(8, end - start - 1)` idents, and (station 6)
    /// not ident 0x44C while stat 0x152 is 0.
    #[hook(addr = 0x4E94C0, conv = thiscall, name = "CAERadioTrackManager::ChooseIdentIndex", expect = "53 8A 5C 24 08")]
    pub fn choose_ident_index(self, id: u32) -> i32 {
        let id = id as u8;
        let st = isize::from(id as i8);
        if range(IDENT_RANGES, st).0 == NO_RANGE {
            return -1;
        }
        let h = IDENT_INDEX_HISTORY.ptr().cast::<u8>().byte_add(st * 32);
        'draw: loop {
            let (start, end) = range(IDENT_RANGES, st);
            let r = ae_random_int(start, end);
            // fcomp 0.0; test ah, 44h; jnp -> draw again (equal)
            if id == 6
                && r == 0x44C
                && !crate::common::x(stats_get_stat_value(0x152) as f32)
                    .fcom(crate::common::x(0.0))
                    .test_parity(0x44)
            {
                continue 'draw;
            }
            let (start, end) = range(IDENT_RANGES, st);
            let n = end.wrapping_sub(start).wrapping_sub(1).min(8);
            let mut k = 0i32;
            while k < n {
                if r == rd::<i32>(h, k as isize * 4) {
                    continue 'draw;
                }
                k += 1;
            }
            return r;
        }
    }

    /// not reversed by gta-reversed. -1 without entries; otherwise one draw `r` in `[0, count)` and the
    /// first of `start + (r + k) % count` (k = 0..count) that is none of the station's newest `min(15,
    /// banterEnd - banterStart - 1)` banter indices (ranges of 0x8C8CB0); -1 when all are.
    #[hook(addr = 0x4E95E0, conv = thiscall, name = "CAERadioTrackManager::ChooseDJBanterIndexFromList", expect = "53 0F BE 5C 24 08")]
    pub fn choose_dj_banter_index_from_list(self, id: u32, list: GPtr<u8>) -> i32 {
        let st = isize::from(id as u8 as i8);
        let e = list.byte_add(st.wrapping_mul(8));
        let start = rd::<i32>(e, 0);
        if start == NO_RANGE {
            return -1;
        }
        let count = rd::<i32>(e, 4).wrapping_sub(start).wrapping_add(1);
        let r = ae_random_int(0, count.wrapping_sub(1));
        if count <= 0 {
            return -1;
        }
        let (b0, b1) = range(DJ_BANTER_RANGES, st);
        let m = b1.wrapping_sub(b0).wrapping_sub(1);
        let start = rd::<i32>(e, 0);
        let h = DJ_BANTER_INDEX_HISTORY.ptr().cast::<u8>();
        let mut k = 0i32;
        while k < count {
            let cand = k.wrapping_add(r).wrapping_rem(count).wrapping_add(start);
            let n = m.min(15);
            let mut c = 0i32;
            let mut hit = false;
            while c < n {
                let idx = (st as i32).wrapping_mul(15).wrapping_add(c);
                if cand == rd::<i32>(h, idx as isize * 4) {
                    hit = true;
                    break;
                }
                c += 1;
            }
            if !hit {
                return cand;
            }
            k += 1;
        }
        -1
    }
}

/// `TheCamera` byte +0x3D (0xB6F065), tested by the HUD-style draws
const CAM_BYTE_B6F065: usize = 0xB6F065;
const RS_MAXIMUM_HEIGHT: usize = 0xC17048;
/// `HudColour` (`CHudColours`)
const HUD_COLOUR: usize = 0xBAB22C;

/// `fild dword [g]; fmul [a]; fmul [b]` as an f32.
fn scaled(g_addr: usize, a: usize, b: usize) -> f32 {
    crate::common::xi(g::<i32>(g_addr).read())
        .fmul_m(g::<f32>(a).read())
        .fmul_m(g::<f32>(b).read())
        .to_f32()
}

#[hook]
impl AeRadioTrackManager {
    /// Not while paused, with the camera byte 0xB6F065 set, without a player vehicle or during replay
    /// playback. A pending display request (+1) with an active vehicle radio starts a 2.5 s display
    /// (+0x54). While it lasts, the station `requested (+0xAD) + list offset (+0x6C)` (0 = none; wrapped
    /// into 1..13) is printed at the top centre in font style 2 with the HUD colour 6 (8 while the station
    /// list moves).
    #[hook(addr = 0x4E9E50, conv = thiscall, name = "CAERadioTrackManager::DisplayRadioStationName", expect = "51 A0 49 CB B7 00")]
    pub fn display_radio_station_name(self) {
        if paused() || g::<u8>(CAM_BYTE_B6F065).read() != 0 {
            return;
        }
        if find_player_vehicle(-1, 0).is_null() || g::<u8>(REPLAY_MODE).read() == 1 {
            return;
        }
        if self.display_station_name().read() && AeRadioTrackManager::is_vehicle_radio_active() != 0 {
            self.time_to_display_radio_name().write(sa_core::timer::TIME_MS.get().wrapping_add(2500));
            self.display_station_name().write(false);
        }
        if sa_core::timer::TIME_MS.get() >= self.time_to_display_radio_name().read() {
            return;
        }
        let mut id = i32::from(self.requested_settings().station_id().read() as i8).wrapping_add(self.stations_listed().read());
        if id == 0 {
            return;
        }
        if id <= 0 {
            id += 13;
        } else if id >= 14 {
            id -= 13;
        }
        let text = self.get_radio_station_name(id as u32);
        font_set_font_style(2);
        font_set_justify(0);
        font_set_background(0, 0);
        let sy = scaled(RS_MAXIMUM_HEIGHT, 0x859524, 0x858C20);
        let sx = scaled(RS_MAXIMUM_WIDTH.addr() as usize, 0x859520, 0x858CC8);
        font_set_scale(f32::from_bits(sx.to_bits()).to_bits(), f32::from_bits(sy.to_bits()).to_bits());
        font_set_proportional(1);
        font_set_orientation(0);
        font_set_right_justify_wrap(f32::from_bits(0));
        font_set_edge(1);
        let mut rgba = [0u8; 4];
        let p = rgba_ctor(local(&mut rgba), 0, 0, 0, 0xFF);
        font_set_drop_color(rd::<u32>(p, 0));
        let colour = if (self.stations_listed().read() as u32) == 0 && (self.stations_list_down().read() as u32) == 0 {
            6
        } else {
            8
        };
        let mut out = [0u8; 4];
        let c = hud_colours_get_rgb(g(HUD_COLOUR), local(&mut out), colour);
        font_set_color(rd::<u32>(c, 0));
        let py = scaled(RS_MAXIMUM_HEIGHT, 0x859524, 0x858F8C);
        let px = crate::common::xi(RS_MAXIMUM_WIDTH.get() / 2).to_f32();
        font_print_string(f32::from_bits(px.to_bits()), f32::from_bits(py.to_bits()), text);
        font_draw_fonts();
    }
}
const RETUNE_DELAY_LIMIT: usize = 0x858C20;

#[hook]
impl AeRadioTrackManager {
    /// With a station (+0xE9) and the radio on or starting, no cutscene track and an active player-vehicle
    /// radio of type 0 (not in replay), a script request (+0x7C) or the pad's next / last station buttons
    /// move the list offset (+0x6C, old value +0x70, time +0x50, flags +1 / +6). A pending offset retunes:
    /// to station `requested + offset` (wrapped into 1..13; the byte is built in the `push ecx` slot, so
    /// the argument's upper bytes are `this`'s) after stopping the radio (station 13 / 12 without user
    /// tracks: at once, events 0x26 / 0x23), else after 1.5 s and 2 s / 4 s (camera value at 0xB6F14C above
    /// 0x858C20) since +0x60.
    #[hook(addr = 0x4EB660, conv = thiscall, name = "CAERadioTrackManager::CheckForStationRetune", expect = "51 56 8B F1 8A 8E E9 00 00 00")]
    pub fn check_for_station_retune(self) {
        let cur = self.active_settings().station_id().read();
        if cur == 0 {
            return;
        }
        let engine = audio_engine();
        let mode = self.mode().read() as u32;
        self.retune_just_started().write(false);
        let now = || sa_core::timer::TIME_MS.get();
        let input = mode <= 2
            || self.initialised().read()
            || (self.stations_listed().read() as u32) != 0
            || (self.stations_list_down().read() as u32) != 0
            || cur == 13;
        'input: {
            if !input || AudioEngine::from(engine).get_cutscene_track_status() != 0 {
                break 'input;
            }
            let s = GPtr::from_addr(player_vehicle_audio_settings_for_radio() as usize);
            if s.is_null() || !matches!(rd::<u8>(s, 0x1B), 0 | 2 | 3) || g::<u8>(REPLAY_MODE).read() == 1 {
                break 'input;
            }
            if rd::<u8>(GPtr::from_addr(player_vehicle_audio_settings_for_radio() as usize), 0x1B) != 0 {
                return;
            }
            let req = self.radio_station_script_request().read();
            if req >= 0 {
                let old = self.stations_listed().read();
                let off = req.wrapping_sub(i32::from(self.requested_settings().station_id().read() as i8));
                self.stations_list_down().write(old);
                self.stations_listed().write(off);
                self.radio_station_script_request().write(-1);
            } else if pad_next_station_just_up(pad_get_pad(0)) != 0 {
                let old = self.stations_listed().read();
                self.stations_list_down().write(old);
                self.stations_listed().write(old.wrapping_add(1));
            } else if pad_last_station_just_up(pad_get_pad(0)) != 0 {
                let old = self.stations_listed().read();
                self.stations_list_down().write(old);
                self.stations_listed().write(old.wrapping_sub(1));
            } else {
                break 'input;
            }
            self.time_radio_station_retuned().write(now());
            self.display_station_name().write(true);
            self.retune_just_started().write(true);
        }
        if (self.stations_listed().read() as u32) == 0 && (self.stations_list_down().read() as u32) == 0 {
            return;
        }
        let mut st = self.requested_settings().station_id().read().wrapping_add(rd::<u8>(self.into(), 0x6C));
        if (st as i8) <= 0 {
            st = st.wrapping_add(13);
        } else if (st as i8) >= 14 {
            st = st.wrapping_add(0xF3);
        }
        let slot = (self.ptr().addr() as u32 & 0xFFFF_FF00) | u32::from(st);
        if st == 13 || (st == 12 && USER_TRACKS_WORD.get() == 0) {
            self.stop_radio(VehicleAudioSettings::from(GPtr::<u8>::NULL), 0);
            report_frontend_audio_event(engine.into(), 0x26, 0.0, 1.0);
            report_frontend_audio_event(engine.into(), 0x23, 0.0, 1.0);
        } else {
            if self.active_settings().station_id().read() == 13 {
                report_frontend_audio_event(engine.into(), 0x25, 0.0, 1.0);
                self.active_settings().station_id().write(0xFF);
            } else {
                self.stop_radio(VehicleAudioSettings::from(GPtr::<u8>::NULL), 0);
            }
            report_frontend_audio_event(engine.into(), 0x22, 0.0, 1.0);
            let far = crate::common::x(CAM_FLOAT_B6F14C.get())
                .fcom(crate::common::x(g::<f32>(RETUNE_DELAY_LIMIT).read()));
            let delay: u32 = if far.test_any(0x41) { 2000 } else { 4000 };
            let t = now();
            if t <= self.time_radio_station_retuned().read().wrapping_add(1500) || t <= self.play_begin_time().read().wrapping_add(delay) {
                return;
            }
        }
        self.start_radio_manual_port(slot, u32::from(self.active_settings().bass_setting().read()), self.active_settings().bass_gain().read().to_bits(), 0);
        self.stations_listed().write(0);
        self.stations_list_down().write(0);
    }

    /// Resets the requested queue (+0x88: 5 track ids -1, types 6, indices -1) and queues tracks with
    /// `QueueUpTracksForStation` (types: 0 ident?, 1, 2, 3, 4, 5 music, as the original passes them) chosen
    /// by `ResolveProbability` draws (0.95, 0.17, 0.9, 0.5), in exactly the original's branch order. The
    /// station argument is passed on as the full dword it arrived in.
    #[hook(addr = 0x4EB180, conv = thiscall, name = "CAERadioTrackManager::ChooseTracksForStation", expect = "51 53 56 8B F1 57")]
    pub fn choose_tracks_for_station(self, station: u32) {
        let settings = self.requested_settings();
        for k in 0..5isize {
            wr::<i32>(self.into(), 0x88 + 4 * k, -1);
            wr::<u8>(self.into(), 0xB4 + k, 6);
            wr::<u8>(self.into(), 0xBB + k, 0xFF);
        }
        let mut idx = [0u8; 1];
        let ip = local(&mut idx);
        let q = |st: u32, ty: u32| queue_up_tracks_for_station(self.into(), st, ip, ty, settings.into());
        let rp = |p: u32| resolve_probability(f32::from_bits(p)) != 0;
        const P95: u32 = 0x3F73_3333;
        const P17: u32 = 0x3E2E_147B;
        const P90: u32 = 0x3F66_6666;
        const P50: u32 = 0x3F00_0000;
        let bl = station as u8;
        if rp(P95) {
            if bl == 12 {
                q(12, 4);
                q(12, 4);
                if MENU_RADIO_MODE.get() == 0 && rp(P17) {
                    q(12, 1);
                }
                return;
            }
            if rp(P90) {
                q(station, 4);
                return;
            }
            if !rp(P50) {
                q(station, 5);
                let i = isize::from(rd::<u8>(ip, 0) as i8);
                self.add_music_track_index_to_history(station, u32::from(rd::<u8>(self.into(), 0xBA + i)));
                if bl == 0 {
                    q(0, 2);
                    return;
                }
                if !rp(P50) {
                    if rp(P50) {
                        q(station, 0);
                    }
                    if q(station, 2) == 0 {
                        q(station, 1);
                    }
                    return;
                }
            }
            // 0x4EB26B
            if rp(P50) {
                q(station, 0);
            }
            q(station, 3);
            return;
        }
        if bl == 0 {
            q(0, 2);
            q(station, 3);
            return;
        }
        if rp(P50) {
            q(station, 0);
        }
        if q(station, 2) == 0 {
            q(station, 1);
        }
        if bl == 12 {
            q(12, 4);
        } else {
            q(station, 3);
        }
    }
}

#[hook]
impl AeRadioTrackManager {
    /// Every field and static reset in the original's order: listen times copied from `CStats`, the
    /// per-station histories (music, ident, advert, DJ banter) and radio states (+0x100 + 0x2C * station)
    /// cleared to -1 / type 6, a random requested station `GetRandomNumberInRange(1, 13)`, both settings
    /// blocks reset (the active one a copy of the requested one), the mission-stat statics, and the user
    /// track play mode (+0x36C). Returns true.
    #[hook(addr = 0x5B9390, conv = thiscall, name = "CAERadioTrackManager::Initialise", expect = "83 EC 0C 8B 44 24 10")]
    pub fn initialise(self, handle: u32) -> u8 {
        self.hw_client_handle().write(handle as i32);
        self.mode().write(7);
        self.initialised().write(false);
        self.display_station_name().write(false);
        let fav = stats_get_full_favorite_radio_station_list();
        for k in 0..14isize {
            wr::<u32>(self.into(), 0x18 + 4 * k, rd::<u32>(fav, 4 * k));
        }
        let music = MUSIC_TRACK_INDEX_HISTORY.ptr().cast::<u8>();
        let ident = IDENT_INDEX_HISTORY.ptr().cast::<u8>();
        let advert = ADVERT_INDEX_HISTORY.ptr().cast::<u8>();
        let dj = DJ_BANTER_INDEX_HISTORY.ptr().cast::<u8>();
        for st in 0..14isize {
            for k in 0..5 {
                wr::<i32>(music, st * 20 + 4 * k, -1);
            }
            for k in 0..8 {
                wr::<i32>(ident, st * 32 + 4 * k, -1);
            }
            for k in 0..40 {
                wr::<i32>(advert, st * 0xA0 + 4 * k, -1);
            }
            for k in 0..15 {
                wr::<i32>(dj, st * 0x3C + 4 * k, -1);
            }
            let e = self.ptr().byte_add(0x110 + st * 0x2C);
            wr::<i32>(e, -4, -1);
            wr::<i32>(e, 0, -1);
            wr::<u8>(e, 0x17, 0xFF);
            wr::<u8>(e, 0x18, 0xFF);
            wr::<i32>(e, 4, -1);
            for k in 0..3 {
                wr::<u32>(e, 4 * k - 0x10, 0);
                wr::<i32>(e, 8 + 4 * k, -1);
                wr::<u8>(e, 0x14 + k, 6);
            }
            wr::<u8>(self.into(), 8 + st, 0);
        }
        let r = ae_random_int(1, 13);
        self.requested_settings().station_id().write(r as u8);
        self.requested_settings().bass_setting().write(0);
        self.requested_settings().track_flags().write(2);
        for k in 0..5isize {
            wr::<u8>(self.into(), 0xBB + k, 0xFF);
            wr::<i32>(self.into(), 0x88 + 4 * k, -1);
            wr::<u8>(self.into(), 0xB4 + k, 6);
        }
        self.requested_settings().curr_track_id().write(-1);
        self.requested_settings().prev_track_id().write(-1);
        self.requested_settings().curr_track_type().write(6);
        self.requested_settings().curr_track_idx().write(-1);
        self.requested_settings().prev_track_type().write(6);
        self.requested_settings().prev_track_idx().write(-1);
        for off in [0xA4isize, 0xA8, 0x6C, 0x70, 0x50, 0x54, 0x58] {
            wr::<u32>(self.into(), off, 0);
        }
        self.saved_game_clock_days().write(0xFF);
        self.saved_game_clock_hours().write(0xFF);
        self.prev().write(0);
        self.play_begin_time().write(0);
        self.retune_started_time().write(0);
        self.enabled_in_pause_mode().write(false);
        self.radio_auto_select().write(true);
        self.bass_enhance().write(true);
        self.saved_radio_station_id().write(-1);
        self.radio_station_menu_request().write(-1);
        self.radio_station_script_request().write(-1);
        for k in 0..15isize {
            wr::<u32>(self.into(), 0xC4 + 4 * k, rd::<u32>(self.into(), 0x88 + 4 * k));
        }
        let stats = RADIO_STATS.ptr().cast::<u8>();
        wr::<u8>(stats, 0x1B, 3);
        wr::<u8>(stats, 0x1A, 0xFF);
        self.pause_mode().write(false);
        self.retune_just_started().write(false);
        self.radio_ducked_volume().write(0.0);
        self.radio_duck_fade_rate().write(0.0);
        wr::<u8>(stats, 0x19, 0);
        wr::<u8>(stats, 2, 0xFF);
        wr::<u8>(stats, 1, 0xFF);
        wr::<u8>(stats, 0, 0xFF);
        for k in (3..=0x18isize).rev() {
            wr::<u8>(stats, k, 0);
        }
        self.field_368().write(0);
        let mode = user_radio_track_manager().get_user_track_play_mode();
        self.user_track_play_mode().write(mode);
        1
    }
}

#[hook]
impl AeRadioTrackManager {
    /// Stations >= 14 become 13 (also in the argument slot, low byte). While paused, the enabled-in-pause
    /// flag (+3) is set and a playing radio already on that station only stamps its state's pause time
    /// (+0x10C + 0x2C * station). Otherwise an active ambience track either keeps the radio off (unpaused
    /// and overriding: front-end event 0x23) or is stopped; then the requested station / bass / gain
    /// (+0xAD, +0xAE, +0xB0) are set, and the track queue reset (station 13), resumed (`TrackRadioStation`)
    /// or rebuilt (`ChooseTracksForStation`, play time `GetRandomNumberInRange(0, 300000)` at +0xA4); the
    /// radio becomes initialised, modes 0..2 become 3 and the state's pause time -1.
    #[hook(addr = 0x4EB3C0, conv = thiscall, name = "CAERadioTrackManager::StartRadio-manual", expect = "53 8A 5C 24 08")]
    pub fn start_radio_manual_port(self, station: u32, bass: u32, gain_bits: u32, b: u32) {
        let mut slot = station;
        let mut st = station as u8 as i8;
        if st >= 14 {
            st = 13;
            slot = (slot & 0xFFFF_FF00) | 13;
        }
        let engine = audio_engine();
        let state = |s: i8| self.ptr().byte_add(0x10C + isize::from(s) * 0x2C);
        if paused() {
            self.enabled_in_pause_mode().write(true);
            if self.is_radio_on_port() != 0 && st == self.active_settings().station_id().read() as i8 {
                wr::<u32>(state(st), 0, TIME_MS_PAUSE_MODE.get());
                return;
            }
        }
        if st != 13 && AudioEngine::from(engine).is_ambience_track_active() != 0 {
            if !paused() && AudioEngine::from(engine).does_ambience_track_override_radio() != 0 {
                report_frontend_audio_event(engine.into(), 0x23, 0.0, 1.0);
                return;
            }
            AudioEngine::from(engine).stop_ambience_track(0);
        }
        self.requested_settings().station_id().write(st as u8);
        self.requested_settings().bass_setting().write(bass as u8);
        self.requested_settings().bass_gain().write(f32::from_bits(gain_bits));
        if st == 13 {
            for k in 0..5isize {
                wr::<i32>(self.into(), 0x88 + 4 * k, -1);
                wr::<u8>(self.into(), 0xB4 + k, 6);
                wr::<u8>(self.into(), 0xBB + k, 0xFF);
            }
        } else if rd::<i32>(state(st), 4) < 0 || self.track_radio_station(slot, b) == 0 {
            self.choose_tracks_for_station(u32::from(self.requested_settings().station_id().read()));
            self.requested_settings().play_time().write(ae_random_int(0, 300_000));
        }
        self.initialised().write(true);
        if (self.mode().read() as u32) <= 2 {
            self.mode().write(3);
        }
        wr::<i32>(state(self.requested_settings().station_id().read() as i8), 0, -1);
    }
}

/// `CReplay::Mode`
const REPLAY_MODE: usize = 0xA43088;
const CLOCK_DAYS: usize = 0xB70154;
const CLOCK_MONTH: usize = 0xB70155;
const DAYS_IN_MONTH: u32 = 0x8CCF24;

#[hook]
impl AeRadioTrackManager {
    /// : `nop; nop; jmp` to its first compare at 0x407490. Nothing during replay playback; radio type 3:
    /// `StartRadio(0, bass (+6), gain (+8), 0)`; other non-zero types: nothing. Type 0: the vehicle's
    /// station (+0x1A), or, with auto-retune on (+7) and a saved station (+0x74) that is valid (> 0, != 13,
    /// != the vehicle's) and saved less than 60 s ago (+0x58) and at most 5 game hours ago (saved day +0x16
    /// / hour +0x17 against the clock, wrapping through the previous month's length), front-end event 0x22
    /// and the saved station.
    #[hook(addr = 0x4EB550, conv = thiscall, name = "CAERadioTrackManager::StartRadio-with-settings", expect = "90 90 E9 39 BF F1 FF")]
    pub fn start_radio_with_settings(self, settings: VehicleAudioSettings) {
        if g::<u8>(REPLAY_MODE).read() == 1 {
            return;
        }
        let ty = settings.radio_type().read();
        if ty == 3 {
            self.start_radio_manual_port(0, u32::from(settings.bass_setting().read()), settings.bass_factor().read().to_bits(), 0);
            return;
        }
        if ty != 0 {
            return;
        }
        let station = if retune_to_saved(self, settings.into()) {
            report_frontend_audio_event(GPtr::from(audio_engine()), 0x22, 0.0, 1.0);
            u32::from(rd::<u8>(self.into(), 0x74))
        } else {
            u32::from(settings.radio_station().read())
        };
        self.start_radio_manual_port(station, u32::from(settings.bass_setting().read()), settings.bass_factor().read().to_bits(), 0);
    }
}

/// The auto-retune condition of `StartRadio(tVehicleAudioSettings*)`.
fn retune_to_saved(this: AeRadioTrackManager, settings: GPtr<u8>) -> bool {
    if !this.radio_auto_select().read() {
        return false;
    }
    let saved = this.saved_radio_station_id().read();
    if saved < 0 || saved == i32::from(rd::<u8>(settings, 0x1A) as i8) || saved == 13 || saved == 0 {
        return false;
    }
    let now = sa_core::timer::TIME_MS.get();
    if now > this.saved_time_ms().read().wrapping_add(60_000) {
        return false;
    }
    let hour = this.saved_game_clock_hours().read() as i8;
    let day = this.saved_game_clock_days().read() as i8;
    if hour < 0 || day < 0 {
        return false;
    }
    let mut d = i32::from(g::<u8>(CLOCK_DAYS).read()).wrapping_sub(i32::from(day));
    if d < 0 {
        let mut m = (g::<u8>(CLOCK_MONTH).read() as i8).wrapping_sub(1);
        if m < 0 {
            m = m.wrapping_add(12);
        }
        let len = g::<u8>(DAYS_IN_MONTH.wrapping_add(i32::from(m) as u32) as usize).read();
        d = d.wrapping_add(i32::from(len));
    }
    let h = d
        .wrapping_mul(24)
        .wrapping_sub(i32::from(hour))
        .wrapping_add(i32::from(CLOCK_HOURS.get()));
    h <= 5
}

// ---------------------------------------------------------------------------------------------------
// CAEAmbienceTrackManager / CAECutsceneTrackManager / CAEUserRadioTrackManager
// ---------------------------------------------------------------------------------------------------

#[hook]
impl AeAmbienceTrackManager {
    /// Status (+8) != 8.
    #[hook(addr = 0x4D6CF0, conv = thiscall, name = "CAEAmbienceTrackManager::IsAmbienceTrackActive", expect = "83 79 08 08 0F 95 C0")]
    pub fn is_ambience_track_active(self) -> u8 {
        u8::from(rd::<u32>(self.into(), 8) != 8)
    }

    /// The radio-active byte (+3) >= 0.
    #[hook(addr = 0x4D6D40, conv = thiscall, name = "CAEAmbienceTrackManager::IsAmbienceRadioActive", expect = "8A 41 03 84 C0")]
    pub fn is_ambience_radio_active(self) -> u8 {
        u8::from(self.ambience_radio_station().read() as i8 >= 0)
    }

    /// A status (+8) of 0..3 becomes 4; the bytes +0, +1, +2 are cleared in every case.
    #[hook(addr = 0x4D6CC0, conv = thiscall, name = "CAEAmbienceTrackManager::StopAmbienceTrack", expect = "8B 41 08 33 D2")]
    pub fn stop_ambience_track(self) {
        if rd::<u32>(self.into(), 8) <= 3 {
            wr::<u32>(self.into(), 8, 4);
        }
        self.override_radio().write(false);
        self.last_ambience_overrode_radio().write(false);
        self.start_ambience_at_beginning().write(false);
    }

    /// The track's frequency factor is 0 while paused or in the menu, else the stored factor (+0x1C);
    /// applied twice to channel 0 of slot (+4), as the bytes.
    #[hook(addr = 0x4D6DF0, conv = thiscall, name = "CAEAmbienceTrackManager::CheckForPause", expect = "51 A0 49 CB B7 00")]
    pub fn check_for_pause(self) {
        let factor = if paused() || g::<u8>(MENU_ACTIVE).read() != 0 {
            0
        } else {
            self.freq_factor().read().to_bits()
        };
        let hw = audio_hardware();
        for _ in 0..2 {
            AeAudioHardware::from(hw).set_channel_frequency_scaling_factor(u32::from(rd::<u16>(self.into(), 4)), 0, factor);
        }
    }

    /// Bass EQ off, channel volume (+0x18) on slot (+4) channel 0, channel flags 0x21, then the hardware's
    /// `StartTrackPlayback()` (tail call, EAX passed through).
    #[hook(addr = 0x4D6DA0, conv = thiscall, name = "CAEAmbienceTrackManager::StartTrackPlayback", expect = "56 8B F1 B9 B8 F8 B5 00")]
    pub fn start_track_playback(self) {
        let hw = audio_hardware();
        AeAudioHardware::from(hw).disable_bass_eq();
        hw_set_channel_volume(hw.ptr().addr() as u32, u32::from(rd::<u16>(self.into(), 4)), 0, self.volume().read().to_bits(), 0);
        AeAudioHardware::from(hw).set_channel_flags(u32::from(rd::<u16>(self.into(), 4)), 0, 0x21);
        AeAudioHardware::from(hw).start_track_playback()
    }

    /// The track and volume updated unless a cutscene track plays, the game is paused or the menu is open;
    /// then the status (+8, jump table 0x4D7854): 0 PlayTrack(+0x20, -1, offset, +0x28) -> 1 with offset 0
    /// (restart flag +2), a random `[0, 600000]` without a saved position (+0x10 < 0), else `max(saved +
    /// elapsed since +0x14, saved + 7000)`; 1 -> 2 at play time -2; 2 StartTrackPlayback -> 3; 3
    /// CheckForPause and the channel volume (+0x18); 4 saves the position (or forgets it when the track
    /// (+0x20) is the stopped one (+0xC)), volume -100, StopTrack -> 7; 5 StopSound(+4, 0) -> 6; 6
    /// StopTrack -> 7; 7 -> 8 at -6, StopTrack at -7 / -2.
    #[hook(addr = 0x4D76C0, conv = thiscall, name = "CAEAmbienceTrackManager::Service", expect = "56 8B F1 57 B9 90 BC B6 00")]
    pub fn service(self, play_time: i32) {
        let engine = audio_engine();
        if engine_is_cutscene_track_active(engine.into()) == 0 && !paused() && g::<u8>(MENU_ACTIVE).read() == 0 {
            self.update_ambience_track_and_volume();
        }
        let hw = audio_hardware();
        match rd::<u32>(self.into(), 8) {
            0 => {
                let offset = if self.start_ambience_at_beginning().read() {
                    0
                } else {
                    let saved = self.prev_ambience_play_time_ms().read();
                    if saved < 0 {
                        ae_random_int(0, 600_000)
                    } else {
                        let since = self.prev_ambience_stop_time_ms().read() as u32;
                        let mut e = saved;
                        if since != 0 {
                            e = e.wrapping_add(sa_core::timer::TIME_MS.get().wrapping_sub(since) as i32);
                        }
                        let lim = saved.wrapping_add(7000);
                        if e > lim { e } else { lim }
                    }
                };
                AeAudioHardware::from(hw).play_track(rd(self.into(), 0x20), -1i32 as u32, offset as u32, u32::from(self.requested_settings().track_flags().read()), 0, 0);
                wr::<u32>(self.into(), 8, 1);
            }
            1 => {
                if play_time == -2 {
                    wr::<u32>(self.into(), 8, 2);
                }
            }
            2 => {
                self.start_track_playback();
                wr::<u32>(self.into(), 8, 3);
            }
            3 => {
                self.check_for_pause();
                hw_set_channel_volume(hw.ptr().addr() as u32, u32::from(rd::<u16>(self.into(), 4)), 0, self.volume().read().to_bits(), 0);
            }
            4 => {
                if (self.requested_settings().track_id().read() as u32) == self.special_mission_ambience_track_id().read() as u32 {
                    self.prev_ambience_play_time_ms().write(-1);
                    self.prev_ambience_stop_time_ms().write(0);
                } else {
                    self.prev_ambience_play_time_ms().write(play_time);
                    self.prev_ambience_stop_time_ms().write(sa_core::timer::TIME_MS.get() as i32);
                }
                self.volume().write(f32::from_bits(0xC2C8_0000)); // -100.0
                AeAudioHardware::from(hw).stop_track();
                wr::<u32>(self.into(), 8, 7);
            }
            5 => {
                AeAudioHardware::from(hw).stop_sound(u32::from(rd::<u16>(self.into(), 4)), 0);
                wr::<u32>(self.into(), 8, 6);
            }
            6 => {
                AeAudioHardware::from(hw).stop_track();
                wr::<u32>(self.into(), 8, 7);
            }
            7 => match play_time {
                -6 => wr::<u32>(self.into(), 8, 8),
                -7 | -2 => AeAudioHardware::from(hw).stop_track(),
                _ => {}
            },
            _ => {}
        }
    }
}

#[hook]
impl AeCutsceneTrackManager {
    /// Status (+8) != 8.
    #[hook(addr = 0x4DBEB0, conv = thiscall, name = "CAECutsceneTrackManager::IsCutsceneTrackActive", expect = "83 79 08 08 0F 95 C0")]
    pub fn is_cutscene_track_active(self) -> u8 {
        u8::from(self.status().read() as u32 != 8)
    }

    /// The jump table at 0x4DBEE0 maps the status (+8) 0,1 -> 1, 2 -> 2, 3 -> 3, 4..7 -> 4; above 7 -> 0.
    #[hook(addr = 0x4DBEC0, conv = thiscall, name = "CAECutsceneTrackManager::GetCutsceneTrackStatus", expect = "8B 41 08 83 F8 07")]
    pub fn get_cutscene_track_status(self) -> u8 {
        match self.status().read() as u32 {
            0 | 1 => 1,
            2 => 2,
            3 => 3,
            4..=7 => 4,
            _ => 0,
        }
    }
}

#[hook]
impl AeCutsceneTrackManager {
    /// Stores the play time (+0x28; the old one at 0x8AE588), the hardware's track length (+0x2C) and
    /// playing track (+0x24), then steps the status (+8, jump table 0x4DC0B4): 0 PlayTrack(+0xC, -1, +0x14,
    /// +0x1C) -> 1; 1 -> 2 at play time -2; 2 -> 3 with StartTrackPlayback once requested (+0); 3
    /// CheckForPause, -> 8 at -6; 4/6 StopTrack -> 7; 5 StopSound(+4, 0) -> 6; 7 -> 8 at -6, StopTrack at
    /// -2 / -7.
    #[hook(addr = 0x4DBFB0, conv = thiscall, name = "CAECutsceneTrackManager::Service", expect = "56 8B F1 8B 46 28")]
    pub fn service(self, play_time: i32) {
        let old = self.track_play_time().read() as u32;
        self.track_play_time().write(play_time);
        CUTSCENE_PREV_PLAY_TIME.set(old);
        let hw = audio_hardware();
        self.track_length_ms().write(AeAudioHardware::from(hw).get_track_length_ms() as i32);
        self.playing_track_id().write(AeAudioHardware::from(hw).get_playing_track_id());
        match self.status().read() as u32 {
            0 => {
                AeAudioHardware::from(hw).play_track(rd(self.into(), 0xC), -1i32 as u32, rd(self.into(), 0x14), u32::from(self.is_user_track().read() as u8), 0, 0);
                self.status().write(1);
            }
            1 => {
                if self.track_play_time().read() == -2 {
                    self.status().write(2);
                }
            }
            2 => {
                if self.play_request().read() {
                    self.start_track_playback();
                    self.status().write(3);
                    self.play_request().write(false);
                }
            }
            3 => {
                self.check_for_pause();
                if self.track_play_time().read() == -6 {
                    self.status().write(8);
                }
            }
            4 | 6 => {
                AeAudioHardware::from(hw).stop_track();
                self.status().write(7);
            }
            5 => {
                AeAudioHardware::from(hw).stop_sound(u32::from(rd::<u16>(self.into(), 4)), 0);
                self.status().write(6);
            }
            7 => match self.track_play_time().read() {
                -6 => self.status().write(8),
                -2 | -7 => AeAudioHardware::from(hw).stop_track(),
                _ => {}
            },
            _ => {}
        }
    }
}

#[hook]
impl AeUserRadioTrackManager {
    /// `FrontEndMenuManager.m_nRadioMode` (AL only).
    #[hook(addr = 0x4F3330, conv = thiscall, name = "CAEUserRadioTrackManager::GetUserTrackPlayMode", expect = "A0 F8 67 BA 00")]
    pub fn get_user_track_play_mode(self) -> u8 {
        MENU_RADIO_MODE.get()
    }
}

/// User track list file name (0x860A88), its open mode (0x859C6C) and "" (0x858B54)
const USER_TRACKS_FILE: usize = 0x860A88;
const USER_TRACKS_MODE: usize = 0x859C6C;
const EMPTY_DIR: usize = 0x858B54;

#[hook]
impl AeUserRadioTrackManager {
    /// Loads the user track list from My Documents into a `CMemoryMgr::Malloc` buffer (+0) and counts its
    /// 12-byte entries (+6, u16); false when the file cannot be opened (handle <= 0) or is empty.
    #[hook(addr = 0x4F2FD0, conv = thiscall, name = "CAEUserRadioTrackManager::ReadUserTracks", expect = "53 57 8B D9 E8 87 58 04 00")]
    pub fn read_user_tracks(self) -> u8 {
        file_set_dir_my_documents();
        let f = GPtr::<u8>::addr(file_open(g(USER_TRACKS_FILE), g(USER_TRACKS_MODE))) as i32;
        file_set_dir(g(EMPTY_DIR));
        if f <= 0 {
            return 0;
        }
        let size = file_get_total_size(GPtr::from_addr(f as usize)) as u32;
        if size == 0 {
            file_close(GPtr::from_addr(f as usize));
            return 0;
        }
        self.user_tracks_count().write((size / 12) as u16);
        let buf = memory_malloc(size, 0);
        self.user_tracks_info().set(buf.into());
        file_read(GPtr::from_addr(f as usize), buf, size);
        file_close(GPtr::from_addr(f as usize));
        1
    }
}

#[hook]
impl AeUserRadioTrackManager {
    /// User tracks read (+4, +5), the decoder flags (+8..+0xC) = Vorbis, WAV, WMA (`InitLibrary`), MF
    /// (`InitLibrary`); without MF, ".mp3" goes to the WMA decoder (3). Returns true.
    #[hook(addr = 0x4F35B0, conv = thiscall, name = "CAEUserRadioTrackManager::Initialise", expect = "56 8B F1 E8 18 FA FF FF")]
    pub fn initialise(self) -> u8 {
        let r = self.read_user_tracks();
        self.user_tracks_loaded_copy().write_raw(r);
        self.user_tracks_loaded().write_raw(r);
        wr::<u32>(self.into(), 8, 0);
        self.ba_decoders_supported().at(4).write(false);
        self.ba_decoders_supported().at(1).write(true);
        self.ba_decoders_supported().at(2).write(true);
        self.ba_decoders_supported().at(3).write_raw(wma_init_library());
        let mf = mf_init_library();
        self.ba_decoders_supported().at(4).write_raw(mf);
        if mf == 0 {
            MP3_EXTENSION_TYPE.set(3);
        }
        1
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AE_RADIO_TRACK_MANAGER_SET_RADIO_AUTO_RETUNE_ON_OFF,
    HOOK_AE_RADIO_TRACK_MANAGER_IS_RADIO_ON,
    HOOK_AE_RADIO_TRACK_MANAGER_IS_VEHICLE_RADIO_ACTIVE,
    HOOK_AE_RADIO_TRACK_MANAGER_GET_RADIO_STATION_NAME_KEY,
    HOOK_AE_RADIO_TRACK_MANAGER_GET_RADIO_STATION_NAME,
    HOOK_AE_RADIO_TRACK_MANAGER_ADD_MUSIC_TRACK_INDEX_TO_HISTORY,
    HOOK_AE_RADIO_TRACK_MANAGER_START_TRACK_PLAYBACK,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_IS_AMBIENCE_TRACK_ACTIVE,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_IS_AMBIENCE_RADIO_ACTIVE,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_STOP_AMBIENCE_TRACK,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_IS_CUTSCENE_TRACK_ACTIVE,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_GET_CUTSCENE_TRACK_STATUS,
    HOOK_AE_USER_RADIO_TRACK_MANAGER_GET_USER_TRACK_PLAY_MODE,
    HOOK_AE_RADIO_TRACK_MANAGER_SET_BASS_ENHANCE_ON_OFF,
    HOOK_AE_USER_RADIO_TRACK_MANAGER_INITIALISE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHECK_FOR_PAUSE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_MUSIC_TRACK_INDEX,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_CHECK_FOR_PAUSE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_IDENT_INDEX,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_DJ_BANTER_INDEX_FROM_LIST,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_START_TRACK_PLAYBACK,
    HOOK_AE_RADIO_TRACK_MANAGER_START_RADIO_WITH_SETTINGS,
    HOOK_AE_RADIO_TRACK_MANAGER_START_RADIO_MANUAL_PORT,
    HOOK_AE_USER_RADIO_TRACK_MANAGER_READ_USER_TRACKS,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_SERVICE,
    HOOK_AE_RADIO_TRACK_MANAGER_DISPLAY_RADIO_STATION_NAME,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_SERVICE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHECK_FOR_STATION_RETUNE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_TRACKS_FOR_STATION,
    HOOK_AE_RADIO_TRACK_MANAGER_INITIALISE,
];
