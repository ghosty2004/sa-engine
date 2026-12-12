//! Stopping and joining the audio worker threads (`CAESmoothFadeThread`, `CAEStreamThread`) and
//! `CAEAudioHardware::Terminate`, which uses them (ported from the 1.0 US bytes, gta-reversed
//! `AESmoothFadeThread.cpp` / `AEStreamThread.cpp` / `AEAudioHardware.cpp` as reading aids).

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use sa_core::mem::GPtr;
use crate::views::{AeAudioHardware, AeSmoothFadeThread, AeStreamThread};
use crate::port3_lead::mp3_track_loader_destructor;
use sa_core::bindings::crt_free_8214bd as operator_delete;
use sa_stream::cdstream::wait_for_single_object;

orig! {
    /// KERNEL32 `DeleteCriticalSection` (IAT 0x8580E0)
    fn delete_critical_section(cs: GPtr<u8>) = stdcall cell 0x8580E0 => unported;
    /// virtual slot 0: the scalar deleting destructor (`this, flags`)
    fn delete_object(obj: GPtr<u8>, flags: i32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `IUnknown::Release` (COM vtable +8)
    fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `AESmoothFadeThread`, the one `CAESmoothFadeThread`
    pub static AE_SMOOTH_FADE_THREAD @ 0xB608D0: [u8; 0x81C] = [0; 0x81C];
}

#[hook]
impl AeSmoothFadeThread {
    /// Clears the active flag; the thread procedure leaves its loop on it.
    #[hook(addr = 0x4eea30, conv = thiscall, name = "CAESmoothFadeThread::Stop", expect = "C6 81 09 08 00 00 00 C3",
           unverified = "frontier-rest-1", route = "L2", hazards = "none")]
    pub fn stop(self) {
        self.active().write(false);
    }

    /// `WaitForSingleObject(thread, INFINITE)`; its result.
    #[hook(addr = 0x4eea40, conv = thiscall, name = "CAESmoothFadeThread::WaitForExit", expect = "8B 01 6A FF 50",
           unverified = "frontier-rest-1", route = "split", hazards = "none",
           note = "joins the fade thread")]
    pub fn wait_for_exit(self) -> u32 {
        wait_for_single_object(GPtr::from_addr(u32::from_le_bytes(self.thread_handle().read()) as usize), u32::MAX)
    }
}

#[hook]
impl AeStreamThread {
    /// Thread inactive (+0x11); an active stream's MP3 track loader is destroyed and freed; not active.
    #[hook(addr = 0x4f1590, conv = thiscall, name = "CAEStreamThread::Stop", expect = "53 56 8B F1 8A 46 10",
           unverified = "frontier-rest-2", route = "split", hazards = "heap-writes",
           note = "closes the track file (exit path)")]
    pub fn stop(self) {
        self.thread_active().write(false);
        if self.active().read() {
            let loader = self.mp3_track_loader().read();
            if !loader.is_null() {
                mp3_track_loader_destructor(loader);
                operator_delete(loader);
            }
        }
        self.active().write(false);
    }

    /// `DeleteCriticalSection(&critical_section)`.
    #[hook(addr = 0x4f11e0, conv = thiscall, name = "CAEStreamThread::~CAEStreamThread", expect = "83 C1 38 51 FF 15 E0 80 85 00",
           unverified = "frontier-rest-1", route = "split", hazards = "none",
           note = "deletes the OS critical section")]
    pub fn destructor(self) {
        delete_critical_section(self.critical_section().ptr().cast());
    }

    /// `WaitForSingleObject(thread, INFINITE)`; its result.
    #[hook(addr = 0x4f1220, conv = thiscall, name = "CAEStreamThread::WaitForExit", expect = "8B 01 6A FF 50",
           unverified = "frontier-rest-1", route = "split", hazards = "none",
           note = "joins the stream thread")]
    pub fn wait_for_exit(self) -> u32 {
        wait_for_single_object(GPtr::from_addr(u32::from_le_bytes(self.handle().read()) as usize), u32::MAX)
    }
}

#[hook]
impl AeAudioHardware {
    /// Not initialised; the stream thread stopped, the smooth-fade thread told to stop, both joined; the 64
    /// channels deleted (scalar deleting destructor) and cleared; the MP3 bank loader and the track loader
    /// destroyed, freed and cleared; the 3D listener and the DirectSound device released and cleared.
    #[hook(addr = 0x4d97a0, conv = thiscall, name = "CAEAudioHardware::Terminate", expect = "53 55 56 8B F1 57",
           unverified = "frontier-rest-2", route = "L3-only", hazards = "heap-writes",
           note = "joins the audio threads and releases DirectSound (exit path)")]
    pub fn terminate(self) {
        self.initialised().write(false);
        let fade = AeSmoothFadeThread::from(AE_SMOOTH_FADE_THREAD.ptr().cast::<u8>());
        self.stream_thread().stop();
        fade.stop();
        self.stream_thread().wait_for_exit();
        fade.wait_for_exit();
        for i in 0..64 {
            let ch = self.channels().at(i);
            if let Some(c) = ch.read() {
                delete_object(c.into(), 1);
                ch.write(None);
            }
        }
        if let Some(bank) = self.mp3_bank_loader().read() {
            bank.deconstructor();
            operator_delete(bank.into());
            self.mp3_bank_loader().write(None);
        }
        let track = self.mp3_track_loader().read();
        if !track.is_null() {
            mp3_track_loader_destructor(track);
            operator_delete(track);
            self.mp3_track_loader().write(GPtr::NULL);
        }
        let listener = self.direct_sound3d_listener().read();
        if !listener.is_null() {
            com_release(listener);
        }
        self.direct_sound3d_listener().write(GPtr::NULL);
        let device = self.ds_device().read();
        if !device.is_null() {
            com_release(device);
        }
        self.ds_device().write(GPtr::NULL);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_STREAM_THREAD_STOP,
    HOOK_AE_AUDIO_HARDWARE_TERMINATE,
    HOOK_AE_SMOOTH_FADE_THREAD_STOP,
    HOOK_AE_SMOOTH_FADE_THREAD_WAIT_FOR_EXIT,
    HOOK_AE_STREAM_THREAD_DESTRUCTOR,
    HOOK_AE_STREAM_THREAD_WAIT_FOR_EXIT,
];
