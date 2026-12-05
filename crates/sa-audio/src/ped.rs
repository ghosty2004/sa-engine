//! `CAEPedAudioEntity`, `CAEPedSpeechAudioEntity`, `CAEPedlessSpeechAudioEntity` and
//! `CAEPedWeaponAudioEntity` (PORT-AUDIO).
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids. The
//! global-context predicates follow the exe's jump tables (gta-reversed uses a context-info lookup).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::timer::TIME_MS;
use sa_core::{hook, orig};

use crate::common::{ae_random_int, audio_hardware, g, rd, sound_manager, wr};
use crate::entities::{stop_sound_field};

sa_core::globals! {
    list GLOBALS;
    /// `CAEPedSpeechAudioEntity::s_nCJWellDressed`, `s_nCJFat`, `s_nCJGangBanging`, `s_nCJBasicMood`
    pub static CJ_WELL_DRESSED @ 0xB613D0: u16 = 0;
    pub static CJ_FAT @ 0xB613D4: u16 = 0;
    pub static CJ_GANG_BANGING @ 0xB613D8: u16 = 0;
    pub static CJ_BASIC_MOOD @ 0xB613DC: u16 = 0;
    /// `CAEPedSpeechAudioEntity::s_bAPlayerSpeaking`
    pub static A_PLAYER_SPEAKING @ 0xB613E5: u8 = 0;
    /// `CAEPedSpeechAudioEntity::s_bAllSpeechDisabled`
    pub static ALL_SPEECH_DISABLED @ 0xB613E6: u8 = 0;
    /// `CAEPedSpeechAudioEntity::s_Conversation[8]` (int16)
    pub static CONVERSATION @ 0xB613EC: [u16; 8] = [0; 8];
    /// `CAEPedSpeechAudioEntity::s_bPlayerConversationHappening`
    pub static PLAYER_CONVERSATION_HAPPENING @ 0xB613FC: u8 = 0;
    /// `CAEPedSpeechAudioEntity::s_bPedConversationHappening`
    pub static PED_CONVERSATION_HAPPENING @ 0xB613FD: u8 = 0;
    /// `CAEPedSpeechAudioEntity::s_pPlayerConversationPed`
    pub static PLAYER_CONVERSATION_PED @ 0xB61400: u32 = 0;
    /// `CAEPedSpeechAudioEntity::s_pConversationPedSlot2` / `s_pConversationPedSlot1` (int16)
    pub static CONVERSATION_PED_SLOT2 @ 0xB61404: u16 = 0;
    pub static CONVERSATION_PED_SLOT1 @ 0xB61408: u16 = 0;
    /// `CAEPedSpeechAudioEntity::s_pConversationPed2` / `s_pConversationPed1`
    pub static CONVERSATION_PED2 @ 0xB6140C: u32 = 0;
    pub static CONVERSATION_PED1 @ 0xB61410: u32 = 0;
    /// `CAEPedSpeechAudioEntity::s_NextSpeechSlot`
    pub static NEXT_SPEECH_SLOT @ 0xB61414: u16 = 0;
    /// `CAEPedSpeechAudioEntity::s_PhraseMemory[150][2]` (int16)
    pub static PHRASE_MEMORY @ 0xB61418: [u16; 300] = [0; 300];
    /// `CAEPedSpeechAudioEntity::s_nCJMoodOverrideTime`
    pub static CJ_MOOD_OVERRIDE_TIME @ 0xB613E0: u32 = 0;
    /// `CAEPedSpeechAudioEntity::s_bForceAudible` (catalogue name; set by `Service`)
    pub static SPEECH_FORCE_AUDIBLE @ 0xB613E4: u8 = 0;
    /// `CAEPedSpeechAudioEntity::gGlobalSpeechContextNextPlayTime[360]`
    pub static GLOBAL_SPEECH_CONTEXT_NEXT_PLAY_TIME @ 0xB61670: [u32; 0x168] = [0; 0x168];
}

/// `CAEPedSpeechAudioEntity` specific-context table: 16-byte rows `{ int16 global, int16 specific[6], .. }`,
/// ended by a row whose `global` is -1.
const SPECIFIC_CONTEXT_TABLE: usize = 0x8C6A68;
/// `const char* [6]`: the audio ped type names (`GetAudioPedType`).
const AUDIO_PED_TYPE_NAMES: usize = 0x8C8108;
/// `CAEPedSpeechAudioEntity::s_PedSpeechSlots[6]` (0x1C each: +0 status u16, +4 owner, +0xC sfx u16,
/// +0xE bank u16, +0x10 start time, +0x18 flag); constructed by statics.rs, accessed by address here.
const PED_SPEECH_SLOTS: usize = 0xB61C38;
pub use crate::bindings::ped_speech_reset as speech_reset_call;
pub use sa_world::bindings::speech_constructor;
orig! {
    /// Virtual slot 0xC of the speech slot's owner (`CAEPedSpeechAudioEntity::PlayLoadedSound`)
    pub fn vcall_speech_play_loaded_sound(this: GPtr<u8>) = thiscall vslot 0x0C => unported;
}

// ---- CAEPedAudioEntity ----------------------------------------------------------------------------

#[hook]
impl AePedAudioEntity {
    /// Bank 0 into slot 0x29, bank 0x80 into slot 0x20.
    #[hook(addr = 0x5B98A0, conv = cdecl, name = "CAEPedAudioEntity::StaticInitialise", expect = "6A 29 6A 00 B9 B8 F8 B5 00")]
    pub fn static_initialise() {
        audio_hardware().load_sound_bank(0, 0x29);
        audio_hardware().load_sound_bank(0x80, 0x20);
    }

    /// Ped at +0x94, state cleared, the three "last volume" floats = -100.0, initialised flag +0x7C = 1.
    #[hook(addr = 0x4E0E80, conv = thiscall, name = "CAEPedAudioEntity::Initialise", expect = "8B 44 24 04 BA 00 00 C8 C2")]
    pub fn initialise(self, ped: u32) {
        const MINUS_100: u32 = 0xC2C8_0000;
        wr::<u32>(self.into(), 0x94, ped);
        self.sfx_id().write(0);
        self.last_swim_wake_trigger_time_ms().write(0);
        self.jet_pack_playing().write(false);
        self.jet_pack_sound0().write(None);
        self.volume1().write(f32::from_bits(MINUS_100));
        self.jet_pack_sound1().write(None);
        self.volume2().write(f32::from_bits(MINUS_100));
        self.field_150().write(None);
        self.field_154().write(f32::from_bits(MINUS_100));
        self.field_158().write(f32::from_bits(MINUS_100));
        self.can_add_event().write(true);
    }

    /// The three jet-pack sounds (+0x9C, +0xA0, +0xA4).
    #[hook(addr = 0x4E1120, conv = thiscall, name = "CAEPedAudioEntity::StopJetPackSound", expect = "56 8B F1 8B 8E 9C 00 00 00")]
    pub fn stop_jet_pack_sound(self) {
        stop_sound_field(self.into(), 0x9C);
        stop_sound_field(self.into(), 0xA0);
        stop_sound_field(self.into(), 0xA4);
    }

    /// Stops the sounds, clears the jet-pack flag +0x98.
    #[hook(addr = 0x4E2A70, conv = thiscall, name = "CAEPedAudioEntity::TurnOffJetPack", expect = "56 8B F1 E8 A8 E6 FF FF")]
    pub fn turn_off_jet_pack(self) {
        self.stop_jet_pack_sound();
        self.jet_pack_playing().write(false);
    }

    /// Clears the flag and ped, stops the jet pack, cancels its sounds, and stops the twin-loop entity at
    /// +0xA8 when its bank slot word (+0x130) is set.
    #[hook(addr = 0x4E1360, conv = thiscall, name = "CAEPedAudioEntity::Terminate", expect = "56 8B F1 C6 46 7C 00")]
    pub fn terminate(self) {
        self.can_add_event().write(false);
        self.ped().write(None);
        self.stop_jet_pack_sound();
        sound_manager().cancel_sounds_owned_by_audio_entity(self.ptr().addr() as u32, 1);
        if (self.twin_loop_sound_entity().is_in_use().read() as u16) != 0 {
            self.twin_loop_sound_entity().stop_sound_and_forget();
        }
    }
}

// ---- CAEPedWeaponAudioEntity ----------------------------------------------------------------------

#[hook]
impl AePedWeaponAudioEntity {
    /// Clears +0xA0 (byte) and +0xA4 (ped), then `CAEWeaponAudioEntity::Terminate`.
    #[hook(addr = 0x4E6AC0, conv = thiscall, name = "CAEPedWeaponAudioEntity::Terminate", expect = "33 C0 88 81 A0 00 00 00")]
    pub fn terminate(self) {
        self.initialised().write(false);
        self.ped().write(None);
        AeWeaponAudioEntity::from(self.ptr()).terminate();
    }

    /// When initialised (+0xA0) with a ped (+0xA4), dispatches on the ped's active weapon (`ped + 0x5A0 +
    /// 0x1C * (int8)ped[0x718]`, type at +0): 0x91 / 0x96 / 0x97 fire, 0x92 / 0x93 reload, 0x99..=0x9B
    /// chainsaw, 0x9C stealth kill.
    #[hook(addr = 0x4E69F0, conv = thiscall, name = "CAEPedWeaponAudioEntity::AddAudioEvent", expect = "8A 81 A0 00 00 00")]
    pub fn add_audio_event(self, event: u32) {
        if !self.initialised().read() {
            return;
        }
        let ped = rd::<u32>(self.into(), 0xA4);
        if ped == 0 {
            return;
        }
        let p: GPtr<u8> = g(ped as usize);
        let slot = rd::<i8>(p, 0x718) as i32;
        let weapon = (slot.wrapping_mul(0x1C) as u32)
            .wrapping_add(ped)
            .wrapping_add(0x5A0);
        if weapon == 0 {
            return;
        }
        let ty = || g::<u32>(weapon as usize).read();
        match event.wrapping_sub(0x91) {
            0 | 5 | 6 => AeWeaponAudioEntity::from(self.ptr()).weapon_fire(ty(), ped, event),
            1 | 2 => AeWeaponAudioEntity::from(self.ptr()).weapon_reload(ty(), ped, event),
            8..=10 => AeWeaponAudioEntity::from(self.ptr()).report_chainsaw_event(ped, event),
            11 => AeWeaponAudioEntity::from(self.ptr()).report_stealth_kill(ty(), ped, event),
            _ => {}
        }
    }
}

// ---- CAEPedSpeechAudioEntity ----------------------------------------------------------------------

#[hook]
impl AePedSpeechAudioEntity {
    /// For a listed context (< 360), next time = now + (int16)(`GetRandomNumberInRange(1, 1000)` + the
    /// row's repeat time at +0xC); pain contexts (0x154..=0x166) go to the entity's own table (+0xB4),
    /// others to the global one.
    #[hook(addr = 0x4E4A20, conv = thiscall, name = "CAEPedSpeechAudioEntity::SetNextPlayTime", expect = "53 57 8B 7C 24 0C")]
    pub fn set_next_play_time(self, global_ctx: u32) {
        let gc = global_ctx as u16 as i16;
        if !(0..0x168).contains(&gc) {
            return;
        }
        let mut i: i16 = 0;
        loop {
            let key = g::<u16>(SPECIFIC_CONTEXT_TABLE + ((i as isize as usize) << 4)).read();
            if key == 0xFFFF || key as i16 == gc {
                break;
            }
            i = i.wrapping_add(1);
        }
        let row = SPECIFIC_CONTEXT_TABLE + ((i as isize as usize) << 4);
        if g::<u16>(row).read() == 0xFFFF {
            return;
        }
        let r = ae_random_int(1, 1000);
        let delay = (r as u16).wrapping_add(g::<u16>(row + 0xC).read()) as i16 as i32;
        let t = delay.wrapping_add(TIME_MS.get() as i32) as u32;
        if gc > 0x153 && gc < 0x167 {
            wr::<u32>(self.into(), 0xB4 + (gc as isize - 0x154) * 4, t);
        } else {
            GLOBAL_SPEECH_CONTEXT_NEXT_PLAY_TIME
                .ptr()
                .cast::<u32>()
                .byte_add(gc as isize * 4)
                .write(t);
        }
    }
}

/// `CAEPedSpeechAudioEntity::IsGlobalContextPain(int16)` (0x4E44F0, static): 0x153 < ctx < 0x167.
/// Not hooked: the caller at 0x4E6683 keeps EDX across the call (sa-hook callers test). A phase B native (STD-8;
/// every caller there is a port).
#[sa_core::native(addr = 0x4E44F0, conv = stdcall, name = "CAEPedSpeechAudioEntity::IsGlobalContextPain")]
pub fn speech_is_global_context_pain(ctx: u32) -> u8 {
    let c = ctx as u16 as i16;
    (c > 0x153 && c < 0x167) as u8
}

/// `CAEPedSpeechAudioEntity::IsGlobalContextImportantForInterupting(int16)` (0x4E4600, static): the
/// exe's jump table is true for 13, 15, 125, 126 and 127.
/// Not hooked: callers 0x4E5F29 / 0x4E5F76 / 0x4E668D keep ECX/EDX across the call. A phase B native (STD-8).
#[sa_core::native(addr = 0x4E4600, conv = stdcall, name = "CAEPedSpeechAudioEntity::IsGlobalContextImportantForInterupting")]
pub fn speech_is_global_context_important_for_interupting(ctx: u32) -> u8 {
    matches!(ctx as u16 as i16, 13 | 15 | 125..=127) as u8
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Always for audio ped types 2 and 4 (+0x92); otherwise the exe's jump table (13, 15, 48..=64,
    /// 125..=127, 161..=171).
    #[hook(addr = 0x4E4510, conv = thiscall, name = "CAEPedSpeechAudioEntity::IsGlobalContextImportantForStreaming", expect = "66 8B 81 92 00 00 00")]
    pub fn is_global_context_important_for_streaming(self, ctx: u32) -> u8 {
        let ty = self.ped_audio_type().read();
        if ty == 4 || ty == 2 {
            return 1;
        }
        matches!(ctx as u16 as i16, 13 | 15 | 48..=64 | 125..=127 | 161..=171) as u8
    }

    /// static. The row of the specific-context table for `globalCtx` (< 360), column `audioPedType` (< 6);
    /// -1 when out of range or not listed.
    #[hook(addr = 0x4E4470, conv = stdcall, name = "CAEPedSpeechAudioEntity::GetSpecificSpeechContext", expect = "66 8B 54 24 04")]
    pub fn get_specific_speech_context(global_ctx: u32, ped_type: u32) -> u16 {
        let gc = global_ctx as u16 as i16;
        let pt = ped_type as u16 as i16;
        if !(0..0x168).contains(&gc) || !(0..6).contains(&pt) {
            return 0xFFFF;
        }
        let mut i: i16 = 0;
        loop {
            let key = g::<u16>(SPECIFIC_CONTEXT_TABLE + ((i as isize as usize) << 4)).read();
            if key == 0xFFFF || key as i16 == gc {
                break;
            }
            i = i.wrapping_add(1);
        }
        let row = SPECIFIC_CONTEXT_TABLE + ((i as isize as usize) << 4);
        if g::<u16>(row).read() == 0xFFFF {
            return 0xFFFF;
        }
        g::<u16>(row + 2 + pt as usize * 2).read()
    }

    /// The index of the name in the six-entry name table (exact `strcmp` match), else -1.
    #[hook(addr = 0x4E3C60, conv = cdecl, name = "CAEPedSpeechAudioEntity::GetAudioPedType", expect = "53 55 8B 6C 24 0C")]
    pub fn get_audio_ped_type(name: GPtr<u8>) -> u16 {
        for i in 0..6u16 {
            let s = g::<u32>(AUDIO_PED_TYPE_NAMES + i as usize * 4).read();
            let s: GPtr<u8> = g(s as usize);
            let mut k = 0isize;
            loop {
                let a = name.byte_add(k).read();
                if a != s.byte_add(k).read() {
                    break;
                }
                if a == 0 {
                    return i;
                }
                k += 1;
            }
        }
        0xFFFF
    }
}

/// `CAEPedSpeechAudioEntity::Reset()` (0x4E37B0, static): every global context's next play time =
/// now + `GetRandomNumberInRange(3000, 7000)` (the exe's audio RNG, not `CGeneral`); CJ mood override 0.
/// Not hookable: the protection reads the dword at 0x4E37B4 (inside the patched entry) at 0x156FF88.
pub fn speech_reset() {
    let times = GLOBAL_SPEECH_CONTEXT_NEXT_PLAY_TIME.ptr().cast::<u32>();
    for i in 0..0x168isize {
        let now = TIME_MS.get();
        let r = ae_random_int(3000, 7000);
        times.byte_add(i * 4).write(r.wrapping_add(now as i32) as u32);
    }
    CJ_MOOD_OVERRIDE_TIME.set(0);
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Per speech slot, a loading sound (1) whose sound is loaded becomes 2; a loaded one (2) whose start
    /// time has come plays through its owner's virtual slot 0xC, or is freed (0) without owner;
    /// `s_bForceAudible` = any slot in state 3 or 5 with its flag (+0x18) set (freed slots are skipped).
    #[hook(addr = 0x4E3710, conv = cdecl, name = "CAEPedSpeechAudioEntity::Service", expect = "53 56 57 32 DB")]
    pub fn service() {
        let mut any = false;
        for i in 0..6u32 {
            let sl = AePedSpeechSlot::from(g::<u8>(PED_SPEECH_SLOTS + i as usize * 0x1C));
            let mut st = sl.status().read();
            if st == 1 {
                let loaded = audio_hardware().is_sound_loaded(sl.sound_bank_id().read() as u32, (sl.sound_id().read() as u16) as u32, i + 0x14);
                if loaded != 0 {
                    sl.status().write(2);
                    st = 2;
                }
            }
            if st == 2 && sl.start_playback_time().read() <= TIME_MS.get() {
                let owner = rd::<u32>(sl.into(), 4);
                if owner == 0 {
                    sl.status().write(0);
                    continue;
                }
                vcall_speech_play_loaded_sound(g(owner as usize));
            }
            let st = sl.status().read();
            if (st == 5 || st == 3) && sl.force_audible().read() {
                any = true;
            }
        }
        SPEECH_FORCE_AUDIBLE.set(any as u8);
    }

    /// Clears the six speech slots, the phrase memory (-1), calls `Reset` and then redraws every global
    /// context's next play time itself (now + `GetRandomNumberInRange(3000, 7000)`, a second 360 draws),
    /// then resets the conversation, CJ mood and speaking statics.
    #[hook(addr = 0x5B98C0, conv = cdecl, name = "CAEPedSpeechAudioEntity::StaticInitialise", expect = "51 53 56 33 DB")]
    pub fn static_initialise() {
        for i in 0..6usize {
            let sl = AePedSpeechSlot::from(g::<u8>(PED_SPEECH_SLOTS + i * 0x1C));
            sl.status().write(0);
            sl.audio_entity().write(None);
            sl.sound().write(None);
            sl.sound_id().write(-1);
            sl.sound_bank_id().write(0xFFFF);
            sl.start_playback_time().write(0);
            sl.g_ctx().write(0xFFFF);
            sl.ped_audio_type().write(0xFFFF);
            sl.is_reserved_for_ped_conversation().write(false);
            sl.is_reserved_for_player_conversation().write(false);
            sl.force_audible().write(false);
        }
        PHRASE_MEMORY.set([0xFFFF; 300]);
        NEXT_SPEECH_SLOT.set(0);
        speech_reset_call();
        let times = GLOBAL_SPEECH_CONTEXT_NEXT_PLAY_TIME.ptr().cast::<u32>();
        for i in 0..0x168isize {
            let now = TIME_MS.get();
            let r = ae_random_int(3000, 7000);
            times.byte_add(i * 4).write(r.wrapping_add(now as i32) as u32);
        }
        CONVERSATION_PED1.set(0);
        CONVERSATION_PED2.set(0);
        CONVERSATION_PED_SLOT1.set(0xFFFF);
        CONVERSATION_PED_SLOT2.set(0xFFFF);
        PLAYER_CONVERSATION_PED.set(0);
        PED_CONVERSATION_HAPPENING.set(0);
        PLAYER_CONVERSATION_HAPPENING.set(0);
        CONVERSATION.set([0xFFFF; 8]);
        CJ_BASIC_MOOD.set(0xFFFF);
        CJ_GANG_BANGING.set(0xFFFF);
        CJ_FAT.set(0xFFFF);
        CJ_WELL_DRESSED.set(0xFFFF);
        NEXT_SPEECH_SLOT.set(0);
        ALL_SPEECH_DISABLED.set(0);
        A_PLAYER_SPEAKING.set(0);
        SPEECH_FORCE_AUDIBLE.set(0);
        CJ_MOOD_OVERRIDE_TIME.set(0);
    }

    /// Stops the current speech and resets the state (entity, flags, sound / phrase ids = -1, last volume =
    /// -100.0).
    #[hook(addr = 0x4E5670, conv = thiscall, name = "CAEPedSpeechAudioEntity::Terminate", expect = "56 8B F1 E8 38 E9 FF FF")]
    pub fn terminate(self) {
        self.stop_current_speech();
        self.entity().write(None);
        self.is_initialized().write(false);
        self.ped_audio_type().write(0xFFFF);
        self.voice_id().write(0xFFFF);
        self.is_playing_speech().write(false);
        self.is_speech_disabled().write(false);
        self.is_speech_for_scripts_disabled().write(false);
        self.sound().write(None);
        self.sound_id().write(-1);
        self.bank_id().write(0xFFFF);
        wr::<u16>(self.into(), 0xA8, 0xFFFF);
        self.event_volume().write(f32::from_bits(0xC2C8_0000));
    }
}

// ---- CAEPedlessSpeechAudioEntity ------------------------------------------------------------------

#[hook]
impl AePedlessSpeechAudioEntity {
    /// The base constructor, then vtable 0x85F330; returns `this`. (The base constructor 0x4E4F10 is not
    /// hooked: this caller keeps `this` in EDX across it.)
    #[hook(addr = 0x4E6070, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::Constructor", expect = "8B D1 E8 99 EE FF FF")]
    pub fn constructor(self) -> GPtr<u8> {
        speech_constructor(self.into());
        self.vtable().write(0x85F330);
        self.into()
    }

    /// Entity and state cleared, 19 dwords from +0xB4 zeroed, last volume -100.0, +0xB0 = -1, audio ped
    /// type (+0x92) = 4, +0x90 = 1.
    #[hook(addr = 0x4E4E10, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::Initialise", expect = "8B D1 53 33 DB")]
    pub fn initialise(self) {
        self.entity().write(None);
        wr::<u32>(self.into(), 0x114, 0);
        self.sound().write(None);
        self.event_volume().write(f32::from_bits(0xC2C8_0000));
        self.last_g_ctx().write(0xFFFF);
        for i in 0..0x13isize {
            wr::<u32>(self.into(), 0xB4 + i * 4, 0);
        }
        self.is_playing_speech().write(false);
        self.is_speech_disabled().write(false);
        self.is_speech_for_scripts_disabled().write(false);
        self.is_frontend().write(false);
        self.is_forced_audible().write(false);
        self.is_female().write(0);
        self.ped_audio_type().write(4);
        self.is_initialized().write(true);
    }
}
use sa_world::bindings::sound_dtor;
use crate::views::{
    AePedAudioEntity, AePedSpeechAudioEntity, AePedSpeechSlot, AePedWeaponAudioEntity,
    AePedlessSpeechAudioEntity, AeWeaponAudioEntity,
};
use sa_core::view::View;
use crate::data::{ONE_FIFTH, ONE, UNKNOWN_8AE5F8, UNKNOWN_B61384, UNKNOWN_B613B0};

#[hook]
impl AePedAudioEntity {
    /// Thiscall; batch `mvpl-audio-1`. Vtable 0x86C2A8, the twin-loop sound entity member (+0xA8)
    /// destructor, then the `CAEAudioEntity` part: vtable 0x859988 and the `CAESound` member (+8)
    /// destructor. The SEH frame of the original is not needed (nothing in between throws).
    #[hook(addr = 0x5de920, conv = thiscall, name = "CAEPedAudioEntity::~CAEPedAudioEntity", expect = "6A FF E9 A3 9B E2 FF",
           route = "L2", hazards = "heap-writes,entry-protection-read", recs = "grove-walk",
           note = "the entry jumps through the fragment 0x4084CA (push of the SEH handler; the protection reads it at 0x402195, keycells); writes the ped's audio entity (ped object)")]
    pub fn ped_audio_entity_dtor(self) {
        self.vtable().write(0x86C2A8);
        self.twin_loop_sound_entity().twin_loop_destructor();
        self.vtable().write(0x859988);
        sound_dtor(self.temp_sound().into());
    }
}

/// One jet-pack level step of `UpdateJetPack`: `field + step` capped at `max` (kept unless `< max`, NaN capped) or
/// `field - step` floored at `min` (kept unless `> min`, NaN floored), each on the x87 and stored as f32.
fn jet_pack_step(this: GPtr<u8>, off: isize, up: bool, step: usize, bound: usize) {
    use sa_math::fpu::x;
    let k = g::<f32>(bound).read();
    let v = if up {
        let t = x(g::<f32>(step).read()).fadd_m(rd::<f32>(this, off));
        if !t.fcom(x(k)).test_parity(5) { t } else { x(k) }
    } else {
        let t = x(rd::<f32>(this, off)).fsub_m(g::<f32>(step).read());
        if !t.fcom(x(k)).test_any(0x41) { t } else { x(k) }
    };
    wr::<f32>(this, off, v.to_f32());
}

#[hook]
impl AePedAudioEntity {
    /// Thiscall, `ret 8`; FRONTIER-2 lane C turn 7, the jet-pack scenario. Only when initialised (+0x98)
    /// with the three jet-pack sounds (+0x9C, +0xA0, +0xA4). Thrust above the double 0.5: the levels +0x84
    /// / +0x8C / +0x90 rise (capped) and +0x88 falls (floored); else the reverse, each by its `.data` step
    /// (0x8AE5F0..0x8AE640). Then `s = sin(angle)` (x87; its f32 kept in the thrust argument slot): sound
    /// +0x9C volume = `master + level 0x84`, speed = `|s| * [0xB613B0] + [0x8AE608]` (|s| of the x87
    /// value); +0xA0 volume = `master + level 0x88`, speed = `[0x8AE5F8]`; +0xA4 volume = `master + level
    /// 0x8C`, speed = `(|f32(s)| * [0x8AE620] + 1) * level 0x90`; master = `[0xB61384]`.
    #[hook(addr = 0x4E0EE0, conv = thiscall, name = "CAEPedAudioEntity::UpdateJetPack", expect = "8A 81 98 00 00 00",
           unverified = "frontier2-c13-r", route = "L2", hazards = "x87-transcendental")]
    pub fn update_jet_pack(self, thrust: f32, angle: f32) {
        use sa_math::fpu::x;
        use sa_math::x87::X87;
        if !self.jet_pack_playing().read()
            || rd::<u32>(self.into(), 0xA0) == 0
            || rd::<u32>(self.into(), 0x9C) == 0
            || rd::<u32>(self.into(), 0xA4) == 0
        {
            return;
        }
        let up = !x(thrust).fcom(X87::from_f64_exact(0.5)).test_any(0x41);
        if up {
            jet_pack_step(self.into(), 0x84, true, 0x8A_E640, 0x8A_E604);
            jet_pack_step(self.into(), 0x88, false, 0x8A_E634, 0x8A_E5F0);
            jet_pack_step(self.into(), 0x8C, true, 0x8A_E628, 0x8A_E614);
            jet_pack_step(self.into(), 0x90, true, 0x8A_E62C, 0x8A_E61C);
        } else {
            jet_pack_step(self.into(), 0x84, false, 0x8A_E63C, 0x8A_E600);
            jet_pack_step(self.into(), 0x88, true, 0x8A_E638, 0x8A_E5F4);
            jet_pack_step(self.into(), 0x8C, false, 0x8A_E624, 0x8A_E610);
            jet_pack_step(self.into(), 0x90, false, 0x8A_E630, 0x8A_E618);
        }
        let abs = |v: X87| if !v.fcom(X87::zero()).test_parity(5) { v.fchs() } else { v };
        let s = x(angle).fsin();
        let s32 = s.to_f32();
        let speed = abs(s).fmul_m(UNKNOWN_B613B0.get()).fadd_m(ONE.get());
        let b = abs(x(s32));
        let master = || x(UNKNOWN_B61384.get());
        let snd = |off: isize| rd::<GPtr<u8>>(self.into(), off);
        wr::<f32>(snd(0x9C), 0x14, master().fadd_m(self.volume1().read()).to_f32());
        wr::<f32>(snd(0x9C), 0x1C, speed.to_f32());
        wr::<f32>(snd(0xA0), 0x14, master().fadd_m(self.volume2().read()).to_f32());
        wr::<u32>(snd(0xA0), 0x1C, UNKNOWN_8AE5F8.get());
        wr::<f32>(snd(0xA4), 0x14, master().fadd_m(self.volume3().read()).to_f32());
        let v = b.fmul_m(ONE_FIFTH.get()).fadd_m(1.0).fmul_m(self.jet_pack_sound_speed_mult().read());
        wr::<f32>(snd(0xA4), 0x1C, v.to_f32());
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_PED_AUDIO_ENTITY_UPDATE_JET_PACK,
    HOOK_AE_PED_AUDIO_ENTITY_PED_AUDIO_ENTITY_DTOR,
    HOOK_AE_PED_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_PED_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_PED_AUDIO_ENTITY_STOP_JET_PACK_SOUND,
    HOOK_AE_PED_AUDIO_ENTITY_TURN_OFF_JET_PACK,
    HOOK_AE_PED_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_PED_WEAPON_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_PED_WEAPON_AUDIO_ENTITY_ADD_AUDIO_EVENT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_SET_NEXT_PLAY_TIME,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_SERVICE,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_IS_GLOBAL_CONTEXT_IMPORTANT_FOR_STREAMING,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_SPECIFIC_SPEECH_CONTEXT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_AUDIO_PED_TYPE,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_CONSTRUCTOR,
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_INITIALISE,
];
