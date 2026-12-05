//! `CAudioEngine` (PORT-AUDIO): the engine facade (`AudioEngine` 0xB6BC90, 0x1FD8 bytes; +0xB4 the
//! front-end entity, +0x2A0 the script entity, +0x4BC the collision entity, +0x1E34 the global weapon
//! entity pointer, +0x1E38 the pedless speech entity, +0x1F50 the door entity). Ported from the 1.0 US
//! bytes; gta-reversed `AudioEngine.cpp` and `docs/re/specs/AUDIO/CAudioEngine.deviations.md` as reading
//! aids.
//!
//! Most members are one `mov ecx, <manager>` / `add ecx, <member>` and a tail `jmp` into the manager or
//! entity. The ports call the target through `orig!` with the same `this` and pass every stack word
//! through unchanged as `u32` (bit-exact also for float and byte arguments, whose upper bytes the
//! original forwards as they are); a non-void target's EAX is returned whole, as the tail jump does.
//! The real C++ parameter types are in each target's doc comment.

#![allow(clippy::too_many_arguments)]

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use crate::common::{
    ambience_track_manager, audio_hardware, cutscene_track_manager, f32_of, radio_track_manager,
    sound_manager, xi,
};
use crate::views::{
    AeAmbienceTrackManager, AeAudioHardware, AeCutsceneTrackManager, AeRadioTrackManager, AeScriptAudioEntity,
    AudioEngine, VehicleAudioSettings,
};
use sa_core::view::View;
use sa_core::views::Vector;

/// No globals of its own (`AudioEngine` itself is reached by address).
pub const GLOBALS: &[GlobalDesc] = &[];
pub use crate::bindings::cut_stop;
pub use crate::bindings::frontend_add_audio_event;
pub use crate::bindings::hw_service;
pub use crate::bindings::sm_service as sound_manager_service;
pub use crate::bindings::cut_play_preloaded;
pub use crate::bindings::player_vehicle_audio_settings_for_radio as vehicle_settings_for_radio;
orig! {
    impl AeAudioHardware {
        pub fn get_beat_info(self, out: GPtr<u8>) = thiscall 0x4D8FA0 => unported;
    }
    impl AeRadioTrackManager {
        pub fn set_bass_setting(self, setting: u32, gain: u32) = thiscall 0x4E82F0 => unported;
    }
}

/// 1.0f as the word the original pushes
const ONE_F32: u32 = 0x3F80_0000;

#[hook]
impl AudioEngine {
    /// `AESoundManager.PauseManually(false)`.
    #[hook(addr = 0x506DB0, conv = thiscall, name = "CAudioEngine::Restart", expect = "6A 00 B9 B0 2C B6 00")]
    pub fn restart(self) {
        sound_manager().pause_manually(0);
    }
}

/// `fild` of the sign-extended byte times 1/64 (`[0x85A7D4]`), stored as f32.
fn volume_factor(v: u32) -> f32 {
    f32_of(xi(v as u8 as i8 as i32).fmul_m(0.015625))
}

#[hook]
impl AudioEngine {
    /// `AEAudioHardware.SetMusicMasterScalingFactor(v / 64)`.
    #[hook(addr = 0x506DE0, conv = thiscall, name = "CAudioEngine::SetMusicMasterVolume", expect = "0F BE 44 24 04")]
    pub fn set_music_master_volume(self, v: u32) {
        audio_hardware().set_music_master_scaling_factor(volume_factor(v));
    }

    /// `AEAudioHardware.SetEffectsMasterScalingFactor(v / 64)`.
    #[hook(addr = 0x506E10, conv = thiscall, name = "CAudioEngine::SetEffectsMasterVolume", expect = "0F BE 44 24 04")]
    pub fn set_effects_master_volume(self, v: u32) {
        audio_hardware().set_effects_master_scaling_factor(volume_factor(v));
    }

    /// The collision entity's `ReportGlassCollisionEvent(event, pos, 0)`.
    #[hook(addr = 0x506EE0, conv = thiscall, name = "CAudioEngine::ReportGlassCollisionEvent", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn report_glass_collision_event(self, event: u32, pos: u32) {
        self.collision_ae().report_glass_collision_event(event, pos, 0);
    }

    /// Copies the vector and calls the collision entity's `ReportWaterSplash(posn, volume)`.
    #[hook(addr = 0x506F10, conv = thiscall, name = "CAudioEngine::ReportWaterSplash-vec", expect = "8B 44 24 10 50")]
    pub fn report_water_splash_vec(self, x: u32, y: u32, z: u32, volume: f32) {
        self.collision_ae().collision_report_water_splash_at_position(x, y, z, volume);
    }

    /// The door entity's `AddAudioEvent(0xA3, physical)`.
    #[hook(addr = 0x506F50, conv = thiscall, name = "CAudioEngine::ReportDoorMovement", expect = "8B 44 24 04 50")]
    pub fn report_door_movement(self, physical: GPtr<u8>) {
        self.door_ae().door_add_audio_event_1(0xA3, physical);
    }

    /// `AERadioTrackManager.SetBassSetting(s, 1.0)`.
    #[hook(addr = 0x506FA0, conv = thiscall, name = "CAudioEngine::SetRadioBassSetting", expect = "8B 44 24 04 68 00 00 80 3F")]
    pub fn set_radio_bass_setting(self, setting: u32) {
        radio_track_manager().set_bass_setting(setting, ONE_F32);
    }

    /// `this` +0 "cutscene track playing", +1 "stopped while not waiting", +2 the radio station to restart
    /// (signed byte, < 0 = the player vehicle's). With `wait`, services the track
    /// (`AEAudioHardware.Service`) until it is inactive, then restarts the radio if the vehicle radio is
    /// active.
    #[hook(addr = 0x507080, conv = thiscall, name = "CAudioEngine::StopCutsceneTrack", expect = "56 8B F1 B9 54 E5 8A 00")]
    pub fn stop_cutscene_track(self, wait: u32) {
        let cut = cutscene_track_manager();
        let hw = audio_hardware();
        let radio = radio_track_manager();
        cut_stop(cut.into());
        if wait as u8 == 0 {
            if self.playing_mission_complete_track().read() {
                self.stopping_mission_complete_track().write(true);
                self.playing_mission_complete_track().write(false);
            }
            return;
        }
        if AeCutsceneTrackManager::from(cut).is_cutscene_track_active() != 0 {
            loop {
                let t = AeAudioHardware::from(hw).get_track_play_time();
                AeCutsceneTrackManager::from(cut).service(t);
                hw_service(hw.ptr().addr() as u32);
                sa_core::orig::busy_wait();
                if AeCutsceneTrackManager::from(cut).is_cutscene_track_active() == 0 {
                    break;
                }
            }
        }
        let station = self.current_radio_station_id().read();
        if (station as i8) < 0 {
            if AeRadioTrackManager::is_vehicle_radio_active() != 0 {
                let s = vehicle_settings_for_radio();
                AeRadioTrackManager::from(radio).start_radio_with_settings(VehicleAudioSettings::from(GPtr::<u8>::from_addr(s as usize)));
            }
            self.playing_mission_complete_track().write(false);
            return;
        }
        if AeRadioTrackManager::is_vehicle_radio_active() != 0 {
            AeRadioTrackManager::from(radio).start_radio_manual_port(u32::from(self.current_radio_station_id().read()), 0, 0, 0);
        }
        self.current_radio_station_id().write(0xFF);
        self.playing_mission_complete_track().write(false);
    }

    /// Plays the preloaded cutscene track and stores the flag at +0.
    #[hook(addr = 0x507180, conv = thiscall, name = "CAudioEngine::PlayPreloadedBeatTrack", expect = "56 8B F1 B9 54 E5 8A 00")]
    pub fn play_preloaded_beat_track(self, flag: u32) {
        cut_play_preloaded(GPtr::from(cutscene_track_manager()));
        self.playing_mission_complete_track().write_raw(flag as u8);
    }
}

#[hook]
impl AudioEngine {
    /// `StopCutsceneTrack(true)`.
    #[hook(addr = 0x5071A0, conv = thiscall, name = "CAudioEngine::StopBeatTrack", expect = "6A 01 E8 D9 FE FF FF")]
    pub fn stop_beat_track(self) {
        self.stop_cutscene_track(1);
    }

    /// Fills `this + 8` from the hardware and returns it.
    #[hook(addr = 0x5071B0, conv = thiscall, name = "CAudioEngine::GetBeatInfo", expect = "56 8D 71 08 56")]
    pub fn get_beat_info(self) -> GPtr<u8> {
        let info = self.beat_info();
        audio_hardware().get_beat_info(info.into());
        info.into()
    }

    /// Fills `this + 8`; EAX = 1 when that pointer is not null and its +0xA0 dword is not 0, else 0.
    #[hook(addr = 0x5071D0, conv = thiscall, name = "CAudioEngine::IsBeatInfoPresent", expect = "56 8D 71 08 56")]
    pub fn is_beat_info_present(self) -> u32 {
        let info = self.beat_info();
        audio_hardware().get_beat_info(info.into());
        u32::from(!info.is_null() && (info.is_beat_info_present().read() as u32) != 0)
    }

    /// Stops the ambience track; with `wait`, services it (`AEAudioHardware.Service`) until it is inactive.
    #[hook(addr = 0x507220, conv = thiscall, name = "CAudioEngine::StopAmbienceTrack", expect = "B9 5C C1 8A 00")]
    pub fn stop_ambience_track(self, wait: u32) {
        let amb = ambience_track_manager();
        let hw = audio_hardware();
        AeAmbienceTrackManager::from(amb).stop_ambience_track();
        if wait as u8 == 0 || AeAmbienceTrackManager::from(amb).is_ambience_track_active() == 0 {
            return;
        }
        loop {
            let t = AeAudioHardware::from(hw).get_track_play_time();
            AeAmbienceTrackManager::from(amb).service(t);
            hw_service(hw.ptr().addr() as u32);
            sa_core::orig::busy_wait();
            if AeAmbienceTrackManager::from(amb).is_ambience_track_active() == 0 {
                break;
            }
        }
    }

    /// AL = the ambience manager's first byte (`mov al, [0x8AC15C]`; the upper EAX bytes are the caller's).
    #[hook(addr = 0x507270, conv = thiscall, name = "CAudioEngine::DoesAmbienceTrackOverrideRadio", expect = "A0 5C C1 8A 00")]
    pub fn does_ambience_track_override_radio(self) -> u8 {
        ambience_track_manager().ptr().read()
    }

    /// The script entity's `ReportMissionAudioEvent(event, object, 0.0, 1.0)`.
    #[hook(addr = 0x507350, conv = thiscall, name = "CAudioEngine::ReportMissionAudioEvent-obj", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn report_mission_audio_event_obj(self, event: u32, object: u32) {
        self.script_ae().script_report_mission_audio_event_physical(event, object, 0, ONE_F32);
    }

    /// As the object variant.
    #[hook(addr = 0x507370, conv = thiscall, name = "CAudioEngine::ReportMissionAudioEvent-ped", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn report_mission_audio_event_ped(self, event: u32, ped: u32) {
        self.script_ae().script_report_mission_audio_event_physical(event, ped, 0, ONE_F32);
    }

    /// As the object variant.
    #[hook(addr = 0x507390, conv = thiscall, name = "CAudioEngine::ReportMissionAudioEvent-veh", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn report_mission_audio_event_veh(self, event: u32, vehicle: u32) {
        self.script_ae().script_report_mission_audio_event_physical(event, vehicle, 0, ONE_F32);
    }

    /// The front-end entity's `AddAudioEvent(0x32, 0.0, 1.0)`, then `AESoundManager.Service()` (tail jump).
    #[hook(addr = 0x507410, conv = thiscall, name = "CAudioEngine::StartLoadingTune", expect = "68 00 00 80 3F")]
    pub fn start_loading_tune(self) {
        frontend_add_audio_event(GPtr::<u8>::addr(self.frontend_ae().into()) as u32, 0x32, 0, ONE_F32);
        sound_manager_service(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUDIO_ENGINE_RESTART,
    HOOK_AUDIO_ENGINE_SET_MUSIC_MASTER_VOLUME,
    HOOK_AUDIO_ENGINE_SET_EFFECTS_MASTER_VOLUME,
    HOOK_AUDIO_ENGINE_REPORT_GLASS_COLLISION_EVENT,
    HOOK_AUDIO_ENGINE_REPORT_WATER_SPLASH_VEC,
    HOOK_AUDIO_ENGINE_REPORT_DOOR_MOVEMENT,
    HOOK_AUDIO_ENGINE_SET_RADIO_BASS_SETTING,
    HOOK_AUDIO_ENGINE_STOP_CUTSCENE_TRACK,
    HOOK_AUDIO_ENGINE_PLAY_PRELOADED_BEAT_TRACK,
    HOOK_AUDIO_ENGINE_STOP_BEAT_TRACK,
    HOOK_AUDIO_ENGINE_GET_BEAT_INFO,
    HOOK_AUDIO_ENGINE_IS_BEAT_INFO_PRESENT,
    HOOK_AUDIO_ENGINE_STOP_AMBIENCE_TRACK,
    HOOK_AUDIO_ENGINE_DOES_AMBIENCE_TRACK_OVERRIDE_RADIO,
    HOOK_AUDIO_ENGINE_REPORT_MISSION_AUDIO_EVENT_OBJ,
    HOOK_AUDIO_ENGINE_REPORT_MISSION_AUDIO_EVENT_PED,
    HOOK_AUDIO_ENGINE_REPORT_MISSION_AUDIO_EVENT_VEH,
    HOOK_AUDIO_ENGINE_START_LOADING_TUNE,
    // the tail-jump forwarders
    HOOK_AUDIO_ENGINE_IS_LOADING_TUNE_ACTIVE,
    HOOK_AUDIO_ENGINE_RESET_STATISTICS,
    HOOK_AUDIO_ENGINE_SET_MUSIC_FADER_SCALING_FACTOR,
    HOOK_AUDIO_ENGINE_SET_EFFECTS_FADER_SCALING_FACTOR,
    HOOK_AUDIO_ENGINE_SET_NON_STREAM_FADER_SCALING_FACTOR,
    HOOK_AUDIO_ENGINE_SET_STREAM_FADER_SCALING_FACTOR,
    HOOK_AUDIO_ENGINE_DISABLE_EFFECTS_LOADING,
    HOOK_AUDIO_ENGINE_ENABLE_EFFECTS_LOADING,
    HOOK_AUDIO_ENGINE_REPORT_FRONTEND_AUDIO_EVENT,
    HOOK_AUDIO_ENGINE_REPORT_COLLISION,
    HOOK_AUDIO_ENGINE_REPORT_BULLET_HIT,
    HOOK_AUDIO_ENGINE_REPORT_OBJECT_DESTRUCTION,
    HOOK_AUDIO_ENGINE_REPORT_WATER_SPLASH_PHYSICAL,
    HOOK_AUDIO_ENGINE_REPORT_WEAPON_EVENT,
    HOOK_AUDIO_ENGINE_STOP_RADIO,
    HOOK_AUDIO_ENGINE_SET_RADIO_AUTO_RETUNE_ON_OFF,
    HOOK_AUDIO_ENGINE_SET_BASS_ENHANCE_ON_OFF,
    HOOK_AUDIO_ENGINE_INITIALISE_RADIO_STATION_ID,
    HOOK_AUDIO_ENGINE_IS_RADIO_ON,
    HOOK_AUDIO_ENGINE_HAS_RADIO_RETUNE_JUST_STARTED,
    HOOK_AUDIO_ENGINE_IS_RADIO_RETUNE_IN_PROGRESS,
    HOOK_AUDIO_ENGINE_GET_RADIO_STATION_NAME,
    HOOK_AUDIO_ENGINE_GET_RADIO_STATION_NAME_KEY,
    HOOK_AUDIO_ENGINE_GET_RADIO_STATION_LISTEN_TIMES,
    HOOK_AUDIO_ENGINE_DISPLAY_RADIO_STATION_NAME,
    HOOK_AUDIO_ENGINE_GET_CURRENT_RADIO_STATION_ID,
    HOOK_AUDIO_ENGINE_IS_VEHICLE_RADIO_ACTIVE,
    HOOK_AUDIO_ENGINE_PLAY_PRELOADED_CUTSCENE_TRACK,
    HOOK_AUDIO_ENGINE_IS_CUTSCENE_TRACK_ACTIVE,
    HOOK_AUDIO_ENGINE_GET_CUTSCENE_TRACK_STATUS,
    HOOK_AUDIO_ENGINE_GET_BEAT_TRACK_STATUS,
    HOOK_AUDIO_ENGINE_PAUSE_BEAT_TRACK,
    HOOK_AUDIO_ENGINE_IS_AMBIENCE_TRACK_ACTIVE,
    HOOK_AUDIO_ENGINE_IS_AMBIENCE_RADIO_ACTIVE,
    HOOK_AUDIO_ENGINE_PRELOAD_MISSION_AUDIO,
    HOOK_AUDIO_ENGINE_GET_MISSION_AUDIO_LOADING_STATUS,
    HOOK_AUDIO_ENGINE_PLAY_LOADED_MISSION_AUDIO,
    HOOK_AUDIO_ENGINE_IS_MISSION_AUDIO_SAMPLE_FINISHED,
    HOOK_AUDIO_ENGINE_GET_MISSION_AUDIO_EVENT,
    HOOK_AUDIO_ENGINE_GET_MISSION_AUDIO_POSITION,
    HOOK_AUDIO_ENGINE_CLEAR_MISSION_AUDIO,
    HOOK_AUDIO_ENGINE_SET_MISSION_AUDIO_POSITION,
    HOOK_AUDIO_ENGINE_ATTACH_MISSION_AUDIO_TO_PED,
    HOOK_AUDIO_ENGINE_ATTACH_MISSION_AUDIO_TO_OBJECT,
    HOOK_AUDIO_ENGINE_ATTACH_MISSION_AUDIO_TO_PHYSICAL,
    HOOK_AUDIO_ENGINE_REPORT_MISSION_AUDIO_EVENT_VEC,
    HOOK_AUDIO_ENGINE_REPORT_MISSION_AUDIO_EVENT_PHYSICAL,
    HOOK_AUDIO_ENGINE_SAY_PEDLESS,
    HOOK_AUDIO_ENGINE_PAUSE_ALL_SOUNDS,
    HOOK_AUDIO_ENGINE_RESUME_ALL_SOUNDS,
];

// ---- tail-jump forwarders (generated from the bytes: target, this adjustment, stack words) ----
pub use crate::bindings::frontend_add_audio_event as t_report_frontend_audio_event;
pub use crate::bindings::cut_play_preloaded as t_play_preloaded_cutscene_track;
pub use crate::bindings::t_attach_mission_audio_to_object as t_attach_mission_audio_to_ped;
pub use crate::bindings::t_attach_mission_audio_to_object as t_attach_mission_audio_to_physical;
pub use crate::bindings::t_attach_mission_audio_to_object;
orig! {
    impl AeRadioTrackManager {
        pub fn has_radio_retune_just_started(self) -> u8 = thiscall 0x4E8370 => unported;
        pub fn get_radio_station_listen_times(self) -> u32 = thiscall 0x4E83E0 => unported;
    }
    impl AeScriptAudioEntity {
        pub fn get_mission_audio_event(self, slot: u32) -> u32 = thiscall 0x4EC020 => unported;
        pub fn set_mission_audio_position(self, slot: u32, pos: u32) = thiscall 0x4EC0C0 => unported;
    }
}

#[hook]
impl AudioEngine {
    /// `jmp CAEFrontendAudioEntity::IsLoadingTuneActive` on `this + 0xB4`. AL is the target's (`bool` /
    /// `int8`; tail jump).
    #[hook(addr = 0x506D90, conv = thiscall, name = "CAudioEngine::IsLoadingTuneActive", expect = "81 C1 B4 00 00 00")]
    pub fn is_loading_tune_active(self) -> u8 {
        self.frontend_ae().is_loading_tune_active() as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8 as u8
    }

    /// `jmp CAERadioTrackManager::ResetStatistics` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x506DA0, conv = thiscall, name = "CAudioEngine::ResetStatistics", expect = "B9 F8 B6 8C 00")]
    pub fn reset_statistics(self) {
        radio_track_manager().reset_statistics()
    }

    /// `jmp CAEAudioHardware::SetMusicFaderScalingFactor` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E40, conv = thiscall, name = "CAudioEngine::SetMusicFaderScalingFactor", expect = "B9 B8 F8 B5 00")]
    pub fn set_music_fader_scaling_factor(self, factor: u32) {
        audio_hardware().set_music_fader_scaling_factor(factor)
    }

    /// `jmp CAEAudioHardware::SetEffectsFaderScalingFactor` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E50, conv = thiscall, name = "CAudioEngine::SetEffectsFaderScalingFactor", expect = "B9 B8 F8 B5 00")]
    pub fn set_effects_fader_scaling_factor(self, factor: u32) {
        audio_hardware().set_effects_fader_scaling_factor(factor)
    }

    /// `jmp CAEAudioHardware::SetNonStreamFaderScalingFactor` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E60, conv = thiscall, name = "CAudioEngine::SetNonStreamFaderScalingFactor", expect = "B9 B8 F8 B5 00")]
    pub fn set_non_stream_fader_scaling_factor(self, factor: u32) {
        audio_hardware().set_non_stream_fader_scaling_factor(factor)
    }

    /// `jmp CAEAudioHardware::SetStreamFaderScalingFactor` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E70, conv = thiscall, name = "CAudioEngine::SetStreamFaderScalingFactor", expect = "B9 B8 F8 B5 00")]
    pub fn set_stream_fader_scaling_factor(self, factor: u32) {
        audio_hardware().set_stream_fader_scaling_factor(factor)
    }

    /// `jmp CAEAudioHardware::DisableEffectsLoading` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E80, conv = thiscall, name = "CAudioEngine::DisableEffectsLoading", expect = "B9 B8 F8 B5 00")]
    pub fn disable_effects_loading(self) {
        audio_hardware().disable_effects_loading_2()
    }

    /// `jmp CAEAudioHardware::EnableEffectsLoading` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x506E90, conv = thiscall, name = "CAudioEngine::EnableEffectsLoading", expect = "B9 B8 F8 B5 00")]
    pub fn enable_effects_loading(self) {
        audio_hardware().enable_effects_loading()
    }

    /// `jmp CAEFrontendAudioEntity::AddAudioEvent` on `this + 0xB4`.
    #[hook(addr = 0x506EA0, conv = thiscall, name = "CAudioEngine::ReportFrontendAudioEvent", expect = "81 C1 B4 00 00 00")]
    pub fn report_frontend_audio_event(self, event: u32, volume_change: u32, speed: u32) {
        t_report_frontend_audio_event(GPtr::<u8>::addr(self.frontend_ae().into()) as u32, event, volume_change, speed)
    }

    /// `jmp CAECollisionAudioEntity::ReportCollision` on `this + 0x4BC`.
    #[hook(addr = 0x506EB0, conv = thiscall, name = "CAudioEngine::ReportCollision", expect = "81 C1 BC 04 00 00")]
    pub fn report_collision(self, entity1: u32, entity2: u32, surf1: u32, surf2: u32, pos: u32, normal: u32, impact1: u32, impact2: u32, one_shot: u32, unknown: u32) {
        self.collision_ae().report_collision(entity1, entity2, surf1, surf2, pos, normal, impact1, impact2, one_shot, unknown)
    }

    /// `jmp CAECollisionAudioEntity::ReportBulletHit` on `this + 0x4BC`.
    #[hook(addr = 0x506EC0, conv = thiscall, name = "CAudioEngine::ReportBulletHit", expect = "81 C1 BC 04 00 00")]
    pub fn report_bullet_hit(self, entity: GPtr<u8>, surface: u32, pos: u32, angle: u32) {
        self.collision_ae().report_bullet_hit(entity, surface, pos, angle)
    }

    /// `jmp CAECollisionAudioEntity::ReportObjectDestruction` on `this + 0x4BC`.
    #[hook(addr = 0x506ED0, conv = thiscall, name = "CAudioEngine::ReportObjectDestruction", expect = "81 C1 BC 04 00 00")]
    pub fn report_object_destruction(self, entity: u32) {
        self.collision_ae().report_object_destruction(entity)
    }

    /// `jmp CAECollisionAudioEntity::ReportWaterSplash-for-physical` on `this + 0x4BC`.
    #[hook(addr = 0x506F00, conv = thiscall, name = "CAudioEngine::ReportWaterSplash-phs", expect = "81 C1 BC 04 00 00")]
    pub fn report_water_splash_physical(self, physical: u32, volume: u32, force: u32) {
        self.collision_ae().collision_report_water_splash_physical(physical, volume, force)
    }

    /// `jmp CAEGlobalWeaponAudioEntity::AddAudioEvent` on `*(this + 0x1E34)`.
    #[hook(addr = 0x506F40, conv = thiscall, name = "CAudioEngine::ReportWeaponEvent", expect = "8B 89 34 1E 00 00")]
    pub fn report_weapon_event(self, event: u32, weapon_type: u32, physical: u32) {
        self.global_weapon_ae().get().add_audio_event(event, weapon_type, physical)
    }

    /// `jmp CAERadioTrackManager::StopRadio` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x506F70, conv = thiscall, name = "CAudioEngine::StopRadio", expect = "B9 F8 B6 8C 00")]
    pub fn stop_radio(self, settings: u32, during_pause: u32) {
        radio_track_manager().stop_radio(VehicleAudioSettings::from(GPtr::<u8>::from_addr(settings as usize)), during_pause)
    }

    /// `jmp CAERadioTrackManager::SetRadioAutoRetuneOnOff` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x506F80, conv = thiscall, name = "CAudioEngine::SetRadioAutoRetuneOnOff", expect = "B9 F8 B6 8C 00")]
    pub fn set_radio_auto_retune_on_off(self, on: u8) {
        radio_track_manager().set_radio_auto_retune_on_off(on)
    }

    /// `jmp CAERadioTrackManager::SetBassEnhanceOnOff` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x506F90, conv = thiscall, name = "CAudioEngine::SetBassEnhanceOnOff", expect = "B9 F8 B6 8C 00")]
    pub fn set_bass_enhance_on_off(self, on: u32) {
        radio_track_manager().set_bass_enhance_on_off(on)
    }

    /// `jmp CAERadioTrackManager::InitialiseRadioStationID` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x506FC0, conv = thiscall, name = "CAudioEngine::InitialiseRadioStationID", expect = "B9 F8 B6 8C 00")]
    pub fn initialise_radio_station_id(self, id: u8) {
        radio_track_manager().initialise_radio_station_id(id)
    }

    /// `jmp CAERadioTrackManager::IsRadioOn` on `AE_RADIO_TRACK_MANAGER`. AL is the target's (`bool` /
    /// `int8`; tail jump).
    #[hook(addr = 0x506FD0, conv = thiscall, name = "CAudioEngine::IsRadioOn", expect = "B9 F8 B6 8C 00")]
    pub fn is_radio_on(self) -> u8 {
        radio_track_manager().is_radio_on()
    }

    /// `jmp CAERadioTrackManager::HasRadioRetuneJustStarted` on `AE_RADIO_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x506FE0, conv = thiscall, name = "CAudioEngine::HasRadioRetuneJustStarted", expect = "B9 F8 B6 8C 00")]
    pub fn has_radio_retune_just_started(self) -> u8 {
        radio_track_manager().has_radio_retune_just_started()
    }

    /// `jmp CAEFrontendAudioEntity::IsRadioTuneSoundActive` on `this + 0xB4`. AL is the target's (`bool` /
    /// `int8`; tail jump).
    #[hook(addr = 0x506FF0, conv = thiscall, name = "CAudioEngine::IsRadioRetuneInProgress", expect = "81 C1 B4 00 00 00")]
    pub fn is_radio_retune_in_progress(self) -> u8 {
        self.frontend_ae().is_radio_tune_sound_active()
    }

    /// `jmp CAERadioTrackManager::GetRadioStationName` on `AE_RADIO_TRACK_MANAGER`. EAX is the target's
    /// (tail jump).
    #[hook(addr = 0x507000, conv = thiscall, name = "CAudioEngine::GetRadioStationName", expect = "B9 F8 B6 8C 00")]
    pub fn get_radio_station_name(self, id: u32) -> u32 {
        GPtr::<u8>::addr(radio_track_manager().get_radio_station_name(id)) as u32
    }

    /// `jmp CAERadioTrackManager::GetRadioStationNameKey` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x507010, conv = thiscall, name = "CAudioEngine::GetRadioStationNameKey", expect = "B9 F8 B6 8C 00")]
    pub fn get_radio_station_name_key(self, id: u32, out: Vector) {
        radio_track_manager().get_radio_station_name_key(id, out)
    }

    /// `jmp CAERadioTrackManager::GetRadioStationListenTimes` on `AE_RADIO_TRACK_MANAGER`. EAX is the
    /// target's (tail jump).
    #[hook(addr = 0x507020, conv = thiscall, name = "CAudioEngine::GetRadioStationListenTimes", expect = "B9 F8 B6 8C 00")]
    pub fn get_radio_station_listen_times(self) -> u32 {
        radio_track_manager().get_radio_station_listen_times()
    }

    /// `jmp CAERadioTrackManager::DisplayRadioStationName` on `AE_RADIO_TRACK_MANAGER`.
    #[hook(addr = 0x507030, conv = thiscall, name = "CAudioEngine::DisplayRadioStationName", expect = "B9 F8 B6 8C 00")]
    pub fn display_radio_station_name(self) {
        radio_track_manager().display_radio_station_name()
    }

    /// `jmp CAERadioTrackManager::GetCurrentRadioStationID` on `AE_RADIO_TRACK_MANAGER`. AL is the target's
    /// (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507040, conv = thiscall, name = "CAudioEngine::GetCurrentRadioStationID", expect = "B9 F8 B6 8C 00")]
    pub fn get_current_radio_station_id(self) -> u8 {
        radio_track_manager().get_current_radio_station_id()
    }

    /// `jmp CAERadioTrackManager::IsVehicleRadioActive` on `AE_RADIO_TRACK_MANAGER`. AL is the target's
    /// (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507050, conv = thiscall, name = "CAudioEngine::IsVehicleRadioActive", expect = "B9 F8 B6 8C 00")]
    pub fn is_vehicle_radio_active(self) -> u8 {
        AeRadioTrackManager::is_vehicle_radio_active()
    }

    /// `jmp CAECutsceneTrackManager::PlayPreloadedCutsceneTrack` on `AE_CUTSCENE_TRACK_MANAGER`.
    #[hook(addr = 0x507070, conv = thiscall, name = "CAudioEngine::PlayPreloadedCutsceneTrack", expect = "B9 54 E5 8A 00")]
    pub fn play_preloaded_cutscene_track(self) {
        t_play_preloaded_cutscene_track(GPtr::from(cutscene_track_manager()))
    }

    /// `jmp CAECutsceneTrackManager::IsCutsceneTrackActive` on `AE_CUTSCENE_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507150, conv = thiscall, name = "CAudioEngine::IsCutsceneTrackActive", expect = "B9 54 E5 8A 00")]
    pub fn is_cutscene_track_active(self) -> u8 {
        cutscene_track_manager().is_cutscene_track_active()
    }

    /// `jmp CAECutsceneTrackManager::GetCutsceneTrackStatus` on `AE_CUTSCENE_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507160, conv = thiscall, name = "CAudioEngine::GetCutsceneTrackStatus", expect = "B9 54 E5 8A 00")]
    pub fn get_cutscene_track_status(self) -> u8 {
        cutscene_track_manager().get_cutscene_track_status()
    }

    /// `jmp CAECutsceneTrackManager::GetCutsceneTrackStatus` on `AE_CUTSCENE_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507170, conv = thiscall, name = "CAudioEngine::GetBeatTrackStatus", expect = "B9 54 E5 8A 00")]
    pub fn get_beat_track_status(self) -> u8 {
        cutscene_track_manager().get_cutscene_track_status()
    }

    /// `jmp CAECutsceneTrackManager::PauseTrack` on `AE_CUTSCENE_TRACK_MANAGER`.
    #[hook(addr = 0x507200, conv = thiscall, name = "CAudioEngine::PauseBeatTrack", expect = "B9 54 E5 8A 00")]
    pub fn pause_beat_track(self, pause: u8) {
        cutscene_track_manager().pause_track(pause)
    }

    /// `jmp CAEAmbienceTrackManager::IsAmbienceTrackActive` on `AE_AMBIENCE_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507210, conv = thiscall, name = "CAudioEngine::IsAmbienceTrackActive", expect = "B9 5C C1 8A 00")]
    pub fn is_ambience_track_active(self) -> u8 {
        ambience_track_manager().is_ambience_track_active()
    }

    /// `jmp CAEAmbienceTrackManager::IsAmbienceRadioActive` on `AE_AMBIENCE_TRACK_MANAGER`. AL is the
    /// target's (`bool` / `int8`; tail jump).
    #[hook(addr = 0x507280, conv = thiscall, name = "CAudioEngine::IsAmbienceRadioActive", expect = "B9 5C C1 8A 00")]
    pub fn is_ambience_radio_active(self) -> u8 {
        ambience_track_manager().is_ambience_radio_active()
    }

    /// `jmp CAEScriptAudioEntity::PreloadMissionAudio` on `this + 0x2A0`.
    #[hook(addr = 0x507290, conv = thiscall, name = "CAudioEngine::PreloadMissionAudio", expect = "81 C1 A0 02 00 00")]
    pub fn preload_mission_audio(self, slot: u32, event: u32) {
        self.script_ae().preload_mission_audio(slot, event)
    }

    /// `jmp CAEScriptAudioEntity::GetMissionAudioLoadingStatus` on `this + 0x2A0`. AL is the target's
    /// (`bool` / `int8`; tail jump).
    #[hook(addr = 0x5072A0, conv = thiscall, name = "CAudioEngine::GetMissionAudioLoadingStatus", expect = "81 C1 A0 02 00 00")]
    pub fn get_mission_audio_loading_status(self, slot: u32) -> u8 {
        self.script_ae().get_mission_audio_loading_status(slot as u8)
    }

    /// `jmp CAEScriptAudioEntity::PlayLoadedMissionAudio` on `this + 0x2A0`.
    #[hook(addr = 0x5072B0, conv = thiscall, name = "CAudioEngine::PlayLoadedMissionAudio", expect = "81 C1 A0 02 00 00")]
    pub fn play_loaded_mission_audio(self, slot: u32) {
        self.script_ae().play_loaded_mission_audio(slot)
    }

    /// `jmp CAEScriptAudioEntity::IsMissionAudioSampleFinished` on `this + 0x2A0`. AL is the target's
    /// (`bool` / `int8`; tail jump).
    #[hook(addr = 0x5072C0, conv = thiscall, name = "CAudioEngine::IsMissionAudioSampleFinished", expect = "81 C1 A0 02 00 00")]
    pub fn is_mission_audio_sample_finished(self, slot: u32) -> u8 {
        self.script_ae().is_mission_audio_sample_finished(slot)
    }

    /// `jmp CAEScriptAudioEntity::GetMissionAudioEvent` on `this + 0x2A0`. EAX is the target's (tail jump).
    #[hook(addr = 0x5072D0, conv = thiscall, name = "CAudioEngine::GetMissionAudioEvent", expect = "81 C1 A0 02 00 00")]
    pub fn get_mission_audio_event(self, slot: u32) -> u32 {
        self.script_ae().get_mission_audio_event(slot)
    }

    /// `jmp CAEScriptAudioEntity::GetMissionAudioPosition` on `this + 0x2A0`. EAX is the target's (tail
    /// jump).
    #[hook(addr = 0x5072E0, conv = thiscall, name = "CAudioEngine::GetMissionAudioPosition", expect = "81 C1 A0 02 00 00")]
    pub fn get_mission_audio_position(self, slot: u32) -> u32 {
        self.script_ae().get_mission_audio_position(slot)
    }

    /// `jmp CAEScriptAudioEntity::ClearMissionAudio` on `this + 0x2A0`.
    #[hook(addr = 0x5072F0, conv = thiscall, name = "CAudioEngine::ClearMissionAudio", expect = "81 C1 A0 02 00 00")]
    pub fn clear_mission_audio(self, slot: u32) {
        self.script_ae().clear_mission_audio(slot)
    }

    /// `jmp CAEScriptAudioEntity::SetMissionAudioPosition` on `this + 0x2A0`.
    #[hook(addr = 0x507300, conv = thiscall, name = "CAudioEngine::SetMissionAudioPosition", expect = "81 C1 A0 02 00 00")]
    pub fn set_mission_audio_position(self, slot: u32, pos: u32) {
        self.script_ae().set_mission_audio_position(slot, pos)
    }

    /// `jmp CAEScriptAudioEntity::AttachMissionAudioToPhysical` on `this + 0x2A0`.
    #[hook(addr = 0x507310, conv = thiscall, name = "CAudioEngine::AttachMissionAudioToPed", expect = "81 C1 A0 02 00 00")]
    pub fn attach_mission_audio_to_ped(self, slot: u32, ped: u32) {
        t_attach_mission_audio_to_ped(self.script_ae().into(), slot, ped)
    }

    /// `jmp CAEScriptAudioEntity::AttachMissionAudioToPhysical` on `this + 0x2A0`.
    #[hook(addr = 0x507320, conv = thiscall, name = "CAudioEngine::AttachMissionAudioToObject", expect = "81 C1 A0 02 00 00")]
    pub fn attach_mission_audio_to_object(self, slot: u32, object: u32) {
        t_attach_mission_audio_to_object(self.script_ae().into(), slot, object)
    }

    /// `jmp CAEScriptAudioEntity::AttachMissionAudioToPhysical` on `this + 0x2A0`.
    #[hook(addr = 0x507330, conv = thiscall, name = "CAudioEngine::AttachMissionAudioToPhysical", expect = "81 C1 A0 02 00 00")]
    pub fn attach_mission_audio_to_physical(self, slot: u32, physical: u32) {
        t_attach_mission_audio_to_physical(self.script_ae().into(), slot, physical)
    }

    /// `jmp CAEScriptAudioEntity::ReportMissionAudioEvent-2` on `this + 0x2A0`.
    #[hook(addr = 0x507340, conv = thiscall, name = "CAudioEngine::ReportMissionAudioEvent-vec", expect = "81 C1 A0 02 00 00")]
    pub fn report_mission_audio_event_vec(self, event: u32, pos: u32) {
        self.script_ae().script_report_mission_audio_event_2(event, pos)
    }

    /// `jmp CAEScriptAudioEntity::ReportMissionAudioEvent-1` on `this + 0x2A0`.
    #[hook(addr = 0x5073B0, conv = thiscall, name = "CAudioEngine::ReportMissionAudioEvent-phs", expect = "81 C1 A0 02 00 00")]
    pub fn report_mission_audio_event_physical(self, event: u32, physical: u32, a3: u32, a4: u32) {
        self.script_ae().script_report_mission_audio_event_physical(event, physical, a3, a4)
    }

    /// `jmp CAEPedlessSpeechAudioEntity::AddSayEvent` on `this + 0x1E38`.
    #[hook(addr = 0x5073C0, conv = thiscall, name = "CAudioEngine::SayPedless", expect = "81 C1 38 1E 00 00")]
    pub fn say_pedless(self, event: u32, ctx: u32, attach_to: u32, delay_ms: u32, probability: u32, override_silence: u32, force_audible: u32, frontend: u32) {
        self.pedless_speech_ae().add_say_event(event, ctx, attach_to, delay_ms, probability, override_silence, force_audible, frontend);
    }

    /// `jmp CAEAudioHardware::PauseAllSounds` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x507430, conv = thiscall, name = "CAudioEngine::PauseAllSounds", expect = "B9 B8 F8 B5 00")]
    pub fn pause_all_sounds(self) {
        audio_hardware().pause_all_sounds()
    }

    /// `jmp CAEAudioHardware::ResumeAllSounds` on `AE_AUDIO_HARDWARE`.
    #[hook(addr = 0x507440, conv = thiscall, name = "CAudioEngine::ResumeAllSounds", expect = "B9 B8 F8 B5 00")]
    pub fn resume_all_sounds(self) {
        audio_hardware().resume_all_sounds()
    }
}
