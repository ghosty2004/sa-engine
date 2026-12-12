//! Stopping and joining the audio worker threads: `CAESmoothFadeThread` and `CAEStreamThread` (ported from the
//! 1.0 US bytes, gta-reversed `AESmoothFadeThread.cpp` / `AEStreamThread.cpp` as reading aids).

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use sa_core::mem::GPtr;
use crate::views::{AeSmoothFadeThread, AeStreamThread};
use sa_stream::cdstream::wait_for_single_object;

orig! {
    /// KERNEL32 `DeleteCriticalSection` (IAT 0x8580E0)
    fn delete_critical_section(cs: GPtr<u8>) = stdcall cell 0x8580E0 => unported;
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

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_SMOOTH_FADE_THREAD_STOP,
    HOOK_AE_SMOOTH_FADE_THREAD_WAIT_FOR_EXIT,
    HOOK_AE_STREAM_THREAD_DESTRUCTOR,
    HOOK_AE_STREAM_THREAD_WAIT_FOR_EXIT,
];
