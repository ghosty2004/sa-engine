//! Helpers shared by the PORT-AUDIO modules: raw field access (sa-world's), x87 shorthands, the audio
//! singletons and the calls several modules make.

pub use sa_core::mem::GPtr;

pub use sa_math::x87::X87;
pub use sa_world::world::common::{at, f32_of, ftol32, g, rd, wr, x, xi};

use crate::views::{
    AeAmbienceTrackManager, AeAudioHardware, AeCutsceneTrackManager, AeRadioTrackManager, AeSoundManager,
    AeUserRadioTrackManager, AudioEngine,
};
use crate::data::{AE_AMBIENCE_TRACK_MANAGER, AE_CUTSCENE_TRACK_MANAGER, AE_RADIO_TRACK_MANAGER};

sa_core::globals! {
    list GLOBALS;
    pub static AUDIO_ENGINE @ 0xB6BC90: [u8; 0x1FD8] = [0; 0x1FD8];
    pub static AUDIO_HARDWARE @ 0xB5F8B8: [u8; 0x1014] = [0; 0x1014];
    pub static SOUND_MANAGER @ 0xB62CB0: [u8; 0x8CBC] = [0; 0x8CBC];
    pub static USER_RADIO_TRACK_MANAGER @ 0xB6B970: [u8; 0x1C] = [0; 0x1C];
}

#[inline]
pub fn audio_engine() -> AudioEngine {
    AUDIO_ENGINE.place()
}

#[inline]
pub fn audio_hardware() -> AeAudioHardware {
    AUDIO_HARDWARE.place()
}

#[inline]
pub fn sound_manager() -> AeSoundManager {
    SOUND_MANAGER.place()
}

#[inline]
pub fn user_radio_track_manager() -> AeUserRadioTrackManager {
    USER_RADIO_TRACK_MANAGER.place()
}

#[inline]
pub fn radio_track_manager() -> AeRadioTrackManager {
    AeRadioTrackManager::from(AE_RADIO_TRACK_MANAGER.ptr())
}

#[inline]
pub fn ambience_track_manager() -> AeAmbienceTrackManager {
    AeAmbienceTrackManager::from(AE_AMBIENCE_TRACK_MANAGER.ptr())
}

#[inline]
pub fn cutscene_track_manager() -> AeCutsceneTrackManager {
    AeCutsceneTrackManager::from(AE_CUTSCENE_TRACK_MANAGER.ptr())
}

pub use sa_world::bindings::ae_random_int;
pub use crate::bindings::ae_resolve_probability;
