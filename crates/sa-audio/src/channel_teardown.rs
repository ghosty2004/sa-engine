//! The audio channels' and streaming decoders' destructors: the game-object teardown of `CAEAudioChannel`,
//! `CAEStaticChannel` (vtable 0x85F3CC) and `CAEStreamingChannel`, releasing the DirectSound buffers the
//! (stays-original) sound output created. Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::bindings::crt_free_8214bd as operator_delete;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::{hook, orig};

use crate::port4_hw::smooth_fade_request_fade;
use crate::stream_threads::AE_SMOOTH_FADE_THREAD;
use crate::views::{AeAudioChannel, AeStreamingChannel, AeStreamingDecoder};

sa_core::globals! {
    list GLOBALS;
    /// `g_numSoundChannelsUsed`
    pub static SOUND_CHANNELS_USED @ 0xB5F898: u32 = 0;
    /// `CAEAudioChannel`'s vtable
    pub static AUDIO_CHANNEL_VTABLE @ 0x85F03C: [u32; 9] =
        [0x4D7C00, 0x82263A, 0x82263A, 0x82263A, 0x82263A, 0x82263A, 0x82263A, 0x82263A, 0x4D7D00];
    /// `CAEStaticChannel`'s vtable
    pub static STATIC_CHANNEL_VTABLE @ 0x85F3CC: [u32; 9] =
        [0x4F1020, 0x4F10D0, 0x4F0F40, 0x4F0F70, 0x4F0FA0, 0x4F0BD0, 0x4F1040, 0x4F0FB0, 0x4D7D00];
    /// `CAEStreamingChannel`'s vtable
    pub static STREAMING_CHANNEL_VTABLE @ 0x85F3F0: [u32; 9] =
        [0x4F27F0, 0x4F2550, 0x4F2040, 0x4F19E0, 0x4F1880, 0x4F1D40, 0x4F1870, 0x4F21C0, 0x4F2060];
}

orig! {
    /// `IUnknown::Release`
    fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x08 => unported;
    /// `IDirectSoundBuffer::Stop`
    fn buffer_stop(buf: GPtr<u8>) -> i32 = stdcall vslot 0x48 => unported;
    /// `IDirectSoundBuffer8::SetFX(count, descs, results)`
    fn buffer_set_fx(buf: GPtr<u8>, count: u32, descs: u32, results: u32) -> i32 = stdcall vslot 0x54 => unported;
    /// a streaming decoder's scalar deleting destructor (vtable slot 6)
    fn decoder_delete(dec: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x18 => unported;
}

/// -100.0f, the fade target in dB, as the word the original pushes
const FADE_OUT_DB: u32 = 0xC2C8_0000;
/// The fade-out time in ms
const FADE_OUT_MS: u32 = 0x23;
/// The streaming states' "stopped" value
const STATE_STOPPED: i32 = -5;

impl AeAudioChannel {
    /// The vtable; a buffer counts one channel less; the buffer and the 3D buffer released and cleared.
    fn release_buffers(self, vtable: &sa_core::mem::Global<[u32; 9]>) {
        self.vtable().write(vtable.ptr().addr() as u32);
        if !self.direct_sound_buffer().read().is_null() {
            SOUND_CHANNELS_USED.set(SOUND_CHANNELS_USED.get().wrapping_sub(1));
        }
        let buf = self.direct_sound_buffer().read();
        if !buf.is_null() {
            com_release(buf);
        }
        self.direct_sound_buffer().write(GPtr::NULL);
        let buf3d = self.direct_sound3_d_buffer().read();
        if !buf3d.is_null() {
            com_release(buf3d);
        }
        self.direct_sound3_d_buffer().write(GPtr::NULL);
    }
}

#[hook]
impl AeAudioChannel {
    /// `~CAEAudioChannel()`: [`release_buffers`](Self::release_buffers) with its own vtable.
    #[hook(addr = 0x4d7910, conv = thiscall, name = "CAEAudioChannel::~CAEAudioChannel", expect = "56 8B F1 8B 46 08 85 C0",
           unverified = "frontier-rest-4", route = "L2", hazards = "none",
           note = "releases DirectSound buffers created by the stays-original sound output")]
    pub fn destructor(self) {
        self.release_buffers(&AUDIO_CHANNEL_VTABLE);
    }

    /// The scalar deleting destructor (the destructor inlined), freed when bit 0 of `flags`. Returns this.
    #[hook(addr = 0x4d7c00, conv = thiscall, name = "CAEAudioChannel::~CAEAudioChannel", expect = "56 8B F1 8B 46 08 85 C0",
           unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }

    /// `~CAEStaticChannel()`: the buffers released under its own vtable, then `~CAEAudioChannel()`.
    #[hook(addr = 0x4f0b50, conv = thiscall, name = "FUN_004f0b50", expect = "6A FF 68 D8 C0 83 00",
           unverified = "frontier-rest-4", route = "L2", hazards = "none")]
    pub fn static_channel_destructor(self) {
        self.release_buffers(&STATIC_CHANNEL_VTABLE);
        self.destructor();
    }

    /// `CAEStaticChannel`'s scalar deleting destructor. Returns this.
    #[hook(addr = 0x4f1020, conv = thiscall, name = "CAEAudioChannel::~CAEAudioChannel", expect = "56 8B F1 E8 28 FB FF FF",
           unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes")]
    pub fn static_channel_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.static_channel_destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }
}

#[hook]
impl AeStreamingChannel {
    /// `~CAEStreamingChannel()`: a fade-out to -100 dB over 35 ms (stopping) requested, else the buffer stopped;
    /// state stopped, no stopping frames; the effects cleared; the silence buffer and the buffer released and
    /// cleared; both decoders deleted (slot 6) and cleared; then `~CAEAudioChannel()`.
    #[hook(addr = 0x4f2200, conv = thiscall, name = "CAEStreamingChannel::Destructor", expect = "6A FF 68 38 C1 83 00",
           unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes",
           note = "stops and releases DirectSound buffers created by the stays-original sound output")]
    pub fn destructor(self) {
        let channel = AeAudioChannel::from(self.ptr());
        channel.vtable().write(STREAMING_CHANNEL_VTABLE.ptr().addr() as u32);
        let buf = channel.direct_sound_buffer().read();
        if !smooth_fade_request_fade(AE_SMOOTH_FADE_THREAD.ptr().addr() as u32, buf.addr() as u32, FADE_OUT_DB,
                                     FADE_OUT_MS, 1) {
            buffer_stop(channel.direct_sound_buffer().read());
        }
        self.state().write(STATE_STOPPED.to_le_bytes());
        self.stopping_frame_count().write(0);
        let buf = channel.direct_sound_buffer().read();
        if !buf.is_null() {
            buffer_set_fx(buf, 0, 0, 0);
        }
        let silence = self.silence_buffer().read();
        if !silence.is_null() {
            com_release(silence);
        }
        self.silence_buffer().write(GPtr::NULL);
        let buf = channel.direct_sound_buffer().read();
        if !buf.is_null() {
            com_release(buf);
        }
        channel.direct_sound_buffer().write(GPtr::NULL);
        for decoder in [self.streaming_decoder(), self.next_streaming_decoder()] {
            if let Some(d) = decoder.read() {
                decoder_delete(d.ptr(), 1);
                decoder.write(None);
            }
        }
        channel.destructor();
    }

    /// The scalar deleting destructor. Returns this.
    #[hook(addr = 0x4f27f0, conv = thiscall, name = "CAEStreamingChannel::~CAEStreamingChannel",
           expect = "56 8B F1 E8 08 FA FF FF",
           unverified = "frontier-rest-4", route = "L2", hazards = "heap-writes")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }
}

#[hook]
impl AeStreamingDecoder {
    /// The scalar deleting destructor (the destructor inlined). Returns this.
    #[hook(addr = 0x4f2860, conv = thiscall, name = "CAEStreamingDecoder::~CAEStreamingDecoder",
           expect = "56 8B F1 57 8B 7E 04",
           unverified = "frontier-rest-4", route = "split", hazards = "heap-writes",
           note = "closes the stream's file handle")]
    pub fn deleting_destructor(self, flags: u32) -> GPtr<u8> {
        self.destructor();
        if flags & 1 != 0 {
            operator_delete(self.ptr());
        }
        self.ptr()
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_AE_AUDIO_CHANNEL_DESTRUCTOR,
    HOOK_AE_AUDIO_CHANNEL_DELETING_DESTRUCTOR,
    HOOK_AE_AUDIO_CHANNEL_STATIC_CHANNEL_DESTRUCTOR,
    HOOK_AE_AUDIO_CHANNEL_STATIC_CHANNEL_DELETING_DESTRUCTOR,
    HOOK_AE_STREAMING_CHANNEL_DESTRUCTOR,
    HOOK_AE_STREAMING_CHANNEL_DELETING_DESTRUCTOR,
    HOOK_AE_STREAMING_DECODER_DELETING_DESTRUCTOR,
];
