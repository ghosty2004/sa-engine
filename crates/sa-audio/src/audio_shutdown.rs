//! The audio engine's shutdown: `CAudioEngine::Shutdown` and the user-track decoders' library shutdowns it
//! reaches through `CAEUserRadioTrackManager::Shutdown` (ported from the 1.0 US bytes, gta-reversed
//! `AudioEngine.cpp` / `AEUserRadioTrackManager.cpp` as reading aids).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::bindings::{amb_is_active, cut_is_active, cut_stop, frontend_add_audio_event, ped_speech_reset,
                      radio_is_radio_on, radio_stop_radio_call};
use crate::common::{ambience_track_manager, audio_hardware, cutscene_track_manager, radio_track_manager,
                    sound_manager, user_radio_track_manager};
use crate::data::{AUDIO_EVENT_VOLUMES, UNKNOWN_B6BAD8, WMV_CORE_MODULE};
use crate::port2_a::weather_static_reset;
use crate::views::{AeUserRadioTrackManager, AudioEngine};
use sa_core::bindings::{crt_free as free_array, crt_free_8214bd as operator_delete, memory_free};

orig! {
    /// KERNEL32 `FreeLibrary` (IAT 0x858110)
    fn free_library(m: u32) -> i32 = stdcall cell 0x858110 => unported;
    /// QuickTime `ExitMovies()` (0x819840)
    fn qt_exit_movies() = cdecl 0x819840 => unported;
    /// QuickTime `TerminateQTML()` (0x819770)
    fn qt_terminate_qtml() = cdecl 0x819770 => unported;
}

/// 1.0f as the word the original pushes
const ONE_F32: u32 = 0x3F80_0000;

/// `CAEWMADecoder::Shutdown` (0x502BF0, cdecl): a loaded library is freed and the reader entry cleared.
#[hook(addr = 0x502BF0, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "A1 D8 BA B6 00 85 C0",
       unverified = "frontier-rest-2", route = "split", hazards = "none", note = "unloads wmvcore.dll (exit path)")]
pub fn wma_decoder_shutdown() {
    if UNKNOWN_B6BAD8.get() != 0 {
        free_library(WMV_CORE_MODULE.get());
        UNKNOWN_B6BAD8.set(0);
    }
}

/// `CAEMFDecoder::Shutdown` (0x4E7850, cdecl): QuickTime's `ExitMovies`, then `TerminateQTML` (a tail jump).
#[hook(addr = 0x4E7850, conv = cdecl, name = "(missed by ghidra: cat7-call)", expect = "E8 EB 1F 33 00 E9",
       unverified = "frontier-rest-2", route = "split", hazards = "none", note = "shuts QuickTime down (exit path)")]
pub fn mf_decoder_shutdown() {
    qt_exit_movies();
    qt_terminate_qtml();
}

#[hook]
impl AeUserRadioTrackManager {
    /// Loaded user tracks: their info block freed (`CMemoryMgr::Free`; the pointer stays). Then the WMA and
    /// QuickTime decoders' shutdowns.
    #[hook(addr = 0x4F2FB0, conv = thiscall, name = "CAEUserRadioTrackManager::Shutdown", expect = "8A 41 04 84 C0 74 0F",
           unverified = "frontier-rest-2", route = "split", hazards = "heap-writes", note = "exit path")]
    pub fn shutdown(self) {
        if self.user_tracks_loaded().read() {
            if let Some(info) = self.user_tracks_info().read() {
                memory_free(info.into());
            }
        }
        wma_decoder_shutdown();
        mf_decoder_shutdown();
    }
}

#[hook]
impl AudioEngine {
    /// The radio stopped (no settings, during pause), else the ambience track stopped and waited for, else the
    /// cutscene track stopped. Then the collision entity and the radio manager reset, the front-end events
    /// 0x24 and 0x23 (volume 0, speed 1.0) and its reset, the script entity's reset, the weather and speech
    /// static resets; the global weapon entity destroyed and freed (the field is not cleared); the sound
    /// manager reset and terminated, the hardware terminated, the audio event volume table (0xBD00F8) freed and cleared; finally the
    /// user radio manager's `Shutdown` (a tail jump).
    #[hook(addr = 0x507CB0, conv = thiscall, name = "CAudioEngine::Shutdown", expect = "56 8B F1 B9 F8 B6 8C 00",
           unverified = "frontier-rest-2", route = "L3-only", hazards = "heap-writes", note = "exit path")]
    pub fn shutdown(self) {
        let radio = radio_track_manager();
        if radio_is_radio_on(radio.into()) != 0 {
            radio_stop_radio_call(radio.into(), GPtr::NULL, 1);
        } else if amb_is_active(ambience_track_manager().into()) != 0 {
            crate::bindings::engine_stop_ambience_track(self.into(), 1);
        } else if cut_is_active(cutscene_track_manager().into()) != 0 {
            cut_stop(cutscene_track_manager().into());
        }
        self.collision_ae().reset();
        radio.reset();
        let fe = self.frontend_ae();
        let fe_addr = GPtr::<u8>::from(fe).addr() as u32;
        frontend_add_audio_event(fe_addr, 0x24, 0, ONE_F32);
        frontend_add_audio_event(fe_addr, 0x23, 0, ONE_F32);
        fe.reset();
        self.script_ae().reset();
        weather_static_reset();
        ped_speech_reset();
        if let Some(w) = self.global_weapon_ae().read() {
            w.destructor();
            operator_delete(w.into());
        }
        sound_manager().reset();
        sound_manager().terminate();
        audio_hardware().terminate();
        free_array(GPtr::from_addr(AUDIO_EVENT_VOLUMES.get() as usize));
        AUDIO_EVENT_VOLUMES.set(0);
        user_radio_track_manager().shutdown();
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_WMA_DECODER_SHUTDOWN,
    HOOK_MF_DECODER_SHUTDOWN,
    HOOK_AE_USER_RADIO_TRACK_MANAGER_SHUTDOWN,
    HOOK_AUDIO_ENGINE_SHUTDOWN,
];
