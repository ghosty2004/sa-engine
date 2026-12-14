//! PORT-AUDIO-2 hand ports, helper B (see `docs/arch/audio-port.md`, PORT-AUDIO-2).
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids (the exe wins).

use sa_core::abi::{Ax, HookReg};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{audio_engine, audio_hardware, g, rd, sound_manager, wr};
use sa_core::rdata::MINUS_TWO;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::TWO_AND_A_HALF;
use sa_core::rdata::THREE_TWENTIETHS;
use sa_core::shared_globals::CAM_VECTOR;
use sa_core::shared_globals::CAM_ENTITY;
use sa_core::shared_globals::CAMERA_WIDE_SCREEN_ON;
use sa_core::rdata::ONE;
use sa_core::rdata;
use sa_core::rdata::SIX;
use sa_core::rdata::TWENTY;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::FIVE;
use sa_core::rdata::THREE_FIFTHS;
use sa_core::rdata::ONE_THOUSANDTH;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::EIGHT;
use sa_core::rdata::MINUS_HUNDRED;
use sa_core::rdata::MINUS_THREE;
use sa_core::rdata::ONE_AND_A_QUARTER;
use sa_core::rdata::ONE_THOUSAND_SIX_HUNDRED;
use sa_core::rdata::ONE_OVER_255;
use sa_core::rdata::NINE_FIFTHS;
use sa_core::rdata::MINUS_SIX_AT_85A5C0;
use sa_core::rdata::ZERO_POINT_66;
use sa_core::rdata::NINE_AT_85EED4;
use sa_core::rdata::SEVENTEEN;
use crate::data::SF_RAIN_VOLUME;
use sa_world::globals::MI_GRASSHOUSE;
use crate::ped::CJ_BASIC_MOOD;
use crate::ped::NEXT_SPEECH_SLOT;
use sa_core::timer::FRAME_COUNTER;
use sa_core::shared_globals::UNDER_WATERNESS;

sa_core::globals! {
    list GLOBALS;
}

use crate::bindings::sound_stop_sound;
orig! {
    /// `CVehicle` virtual slot 0x64 (`GetComponentWorldPosition(int32 component, CVector& out)`)
    fn vcall_vehicle_component_world_position(veh: GPtr<u8>, component: i32, out: GPtr<u8>) = thiscall vslot 0x64 => unported;
}

/// Stops (not forgets) the `CAESound*` at `this + off` when non-null.
fn stop_sound_at(this: GPtr<u8>, off: isize) {
    let s = rd::<u32>(this, off);
    if s != 0 {
        sound_stop_sound(g(s as usize));
    }
}

// ---- CAEPedSpeechAudioEntity / CAEPedlessSpeechAudioEntity small members -------------------------

/// `CAEPedlessSpeechAudioEntity::GetAllocatedVoice()` (0x4E6090): AX = -1 (upper EAX untouched).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn pedless_get_allocated_voice(_this: GPtr<u8>) -> u16 {
    0xFFFF
}

/// `CAEPedlessSpeechAudioEntity::GetPedType()` (0x4E60B0): AX = -1 (upper EAX untouched).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn pedless_get_ped_type(_this: GPtr<u8>) -> u16 {
    0xFFFF
}

/// `CAEPedSpeechAudioEntity::GetAllocatedVoice()` (0x4E4120): AX = the voice word +0x94.
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn speech_get_allocated_voice(this: GPtr<u8>) -> u16 {
    rd::<u16>(this, 0x94)
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Initialised (+0x90) -> disabled flag +0x99 = 0.
    #[hook(addr = 0x4E3F70, conv = thiscall, name = "CAEPedSpeechAudioEntity::EnablePedSpeech", expect = "8A 81 90 00 00 00")]
    pub fn enable_ped_speech(self) {
        if self.is_initialized().read() {
            self.is_speech_disabled().write(false);
        }
    }

    /// Initialised -> +0x9A = 0.
    #[hook(addr = 0x4E3F90, conv = thiscall, name = "CAEPedSpeechAudioEntity::EnablePedSpeechForScriptSpeech", expect = "8A 81 90 00 00 00")]
    pub fn enable_ped_speech_for_script_speech(self) {
        if self.is_initialized().read() {
            self.is_speech_for_scripts_disabled().write(false);
        }
    }

    /// Initialised ? +0x98 : 0 (AL).
    #[hook(addr = 0x4E3F50, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetPedTalking", expect = "8A 81 90 00 00 00")]
    pub fn get_ped_talking(self) -> u8 {
        if !self.is_initialized().read() {
            0
        } else {
            self.is_playing_speech().read_raw()
        }
    }

    /// Initialised ? +0x96 : 0 (AL).
    #[hook(addr = 0x4E4150, conv = thiscall, name = "CAEPedSpeechAudioEntity::IsPedFemaleForAudio", expect = "8A 81 90 00 00 00")]
    pub fn is_ped_female_for_audio(self) -> u8 {
        if !self.is_initialized().read() {
            0
        } else {
            rd::<u8>(self.into(), 0x96)
        }
    }
}

/// `CAEPedSpeechAudioEntity::GetPedType()` (0x4E4130): initialised ? the word +0x92 : -1 (AX).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn speech_get_ped_type(this: GPtr<u8>) -> u16 {
    if rd::<u8>(this, 0x90) == 0 {
        0xFFFF
    } else {
        rd::<u16>(this, 0x92)
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Initialised -> +0x99 = 1 and, when the word argument is non-zero, `StopCurrentSpeech`.
    #[hook(addr = 0x4E56D0, conv = thiscall, name = "CAEPedSpeechAudioEntity::DisablePedSpeech", expect = "8A 81 90 00 00 00")]
    pub fn disable_ped_speech(self, stop: u32) {
        if !self.is_initialized().read() {
            return;
        }
        self.is_speech_disabled().write(true);
        if stop as u16 != 0 {
            self.stop_current_speech();
        }
    }

    /// As `DisablePedSpeech` with the flag +0x9A.
    #[hook(addr = 0x4E5700, conv = thiscall, name = "CAEPedSpeechAudioEntity::DisablePedSpeechForScriptSpeech", expect = "8A 81 90 00 00 00")]
    pub fn disable_ped_speech_for_script_speech(self, stop: u32) {
        if !self.is_initialized().read() {
            return;
        }
        self.is_speech_for_scripts_disabled().write(true);
        if stop as u16 != 0 {
            self.stop_current_speech();
        }
    }
}

// ---- CAETwinLoopSoundEntity / CAEWaterCannonAudioEntity --------------------------------------------

#[hook]
impl AeTwinLoopSoundEntity {
    /// `StopSound` on both sounds (+0xA0, +0xA4).
    #[hook(addr = 0x4F2930, conv = thiscall, name = "CAETwinLoopSoundEntity::StopSound", expect = "56 8B F1 8B 8E A0 00 00 00")]
    pub fn stop_sound(self) {
        stop_sound_at(self.into(), 0xA0);
        stop_sound_at(self.into(), 0xA4);
    }
}

#[hook]
impl AeWaterCannonAudioEntity {
    /// `StopSound` on the four sounds +0x90..+0x9C.
    #[hook(addr = 0x5030A0, conv = thiscall, name = "CAEWaterCannonAudioEntity::Terminate", expect = "56 57 8D B1 90 00 00 00")]
    pub fn terminate(self) {
        for i in 0..4isize {
            stop_sound_at(self.into(), 0x90 + i * 4);
        }
    }
}

// ---- CAEVehicleAudioEntity ----------------------------------------------------------------------

#[hook]
impl AeVehicleAudioEntity {
    /// Returns `CVector` through the hidden pointer, `ret 4`. Audio vehicle type +0x80 == 4 -> the
    /// vehicle's virtual 0x64 with the component word at 0x8CBD4C (sign-extended) into a local; otherwise
    /// the entity's position (matrix +0x30 or placement +4). EAX = `out`. The local starts uninitialised in
    /// the original (zeroed here).
    #[hook(addr = 0x4F96A0, conv = thiscall, name = "CAEVehicleAudioEntity::GetAircraftNearPosition", expect = "8A 81 80 00 00 00")]
    pub fn get_aircraft_near_position(self, out: Vector) -> GPtr<u8> {
        let ent: GPtr<u8> = g(self.entity().bits().read() as usize);
        let v: [u32; 3] = if self.au_settings().vehicle_audio_type().read() == 4 {
            let mut v = [0u32; 3];
            let comp = UNKNOWN_8CBD4C.get() as i32;
            vcall_vehicle_component_world_position(ent, comp, GPtr::from_raw(v.as_mut_ptr()).cast());
            v
        } else {
            let m = rd::<u32>(ent, 0x14);
            let p = Vector::from(if m != 0 {
                g(m as usize + 0x30)
            } else {
                ent.byte_add(4)
            });
            [p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits()]
        };
        out.x().write(f32::from_bits(v[0]));
        out.y().write(f32::from_bits(v[1]));
        out.z().write(f32::from_bits(v[2]));
        out.into()
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_PLAY_LOADED_SOUND,
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_ADD_SAY_EVENT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_ENABLE_PED_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_RELEASE_PED_CONVERSATION,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_ENABLE_PED_SPEECH_FOR_SCRIPT_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_PED_TALKING,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_IS_PED_FEMALE_FOR_AUDIO,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_DISABLE_PED_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_DISABLE_PED_SPEECH_FOR_SCRIPT_SPEECH,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_STOP_SOUND,
    HOOK_AE_WATER_CANNON_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_AIRCRAFT_NEAR_POSITION,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_IS_ACC_INHIBITED_BACKWARDS,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_GET_VEHICLE_AUDIO_SETTINGS,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_DOES_BANK_SLOT_CONTAIN_THIS_BANK,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_NUM_SLOTS_PLAYING_CONTEXT,
    HOOK_AE_WATER_CANNON_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_IS_GLOBAL_CONTEXT_IMPORTANT_FOR_WIDESCREEN,
    HOOK_AE_WEATHER_AUDIO_ENTITY_STATIC_RESET,
    HOOK_AE_GLOBAL_WEAPON_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_COLLISION_AUDIO_ENTITY_RESET,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_VOICE_FOR_MOOD,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_VOICE_AND_TYPE_FROM_MODEL,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_DEMAND_BANK_SLOT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_REPEAT_TIME,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_CAN_WE_PLAY_SCRIPTED_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_SET_CJ_MOOD,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_VOICE_AND_TYPE_FOR_SPECIAL_PED,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_SOUND_AND_BANK_I_DS_FOR_SCRIPTED_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_RESERVE_PED_CONVERSATION_SPEECH_SLOTS,
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_STOP_CURRENT_SPEECH,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_RELEASE_PLAYER_CONVERSATION,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_REQUEST_PLAYER_CONVERSATION,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_CAN_PED_SAY_GLOBAL_CONTEXT,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_DESTRUCTOR,
    HOOK_AE_FIRE_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_SWIM_WAKE,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_SWIM_SPLASH,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_LANDING_EVENT,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_SKATE_EVENT,
    HOOK_AE_FIRE_AUDIO_ENTITY_PLAY_WATER_SOUNDS,
    HOOK_AE_COLLISION_AUDIO_ENTITY_GET_COLLISION_SOUND_STATUS,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_JUST_WRECKED_VEHICLE,
    HOOK_AE_COLLISION_AUDIO_ENTITY_REPORT_OBJECT_DESTRUCTION,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_PED_SWING,
    HOOK_AE_PED_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_GLOBAL_WEAPON_AUDIO_ENTITY_PROJECTILE_FIRE,
    HOOK_AE_WATER_CANNON_AUDIO_ENTITY_SERVICE,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_SPEECH_CONTEXT_VOLUME_OFFSET,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_GET_SOUND_AND_BANK_I_DS,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_ADD_SAY_EVENT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_PROCESS_NITRO,
    HOOK_AE_PED_AUDIO_ENTITY_HANDLE_FOOTSTEP_EVENT,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_PROCESS_ENGINE_DAMAGE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_PROCESS_DUMMY_VEHICLE_ENGINE,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_UPDATE_TRAIN_SOUND,
    HOOK_AE_WEAPON_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_DOOR_AUDIO_ENTITY_PLAY_DOOR_SOUND,
    HOOK_AE_FIRE_AUDIO_ENTITY_PLAY_FIRE_SOUNDS,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_PEDLESS_SPEECH_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_ADD_SCRIPT_SAY_EVENT,
    HOOK_AE_PED_SPEECH_AUDIO_ENTITY_PLAY_LOADED_SOUND,
    HOOK_AE_VEHICLE_AUDIO_ENTITY_JUST_GOT_IN_VEHICLE_AS_DRIVER,
    HOOK_AE_COLLISION_AUDIO_ENTITY_REPORT_GLASS_COLLISION_EVENT,
    HOOK_AE_COLLISION_AUDIO_ENTITY_COLLISION_REPORT_WATER_SPLASH_AT_POSITION,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_FLAME_THROWER_IDLE_GAS_LOOP,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_CHAINSAW_STOP_SOUND,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_MINI_GUN_STOP_SOUND,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_WEAPON_LOOP_SOUND,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_CAMERA_SOUND,
    HOOK_AE_WEAPON_AUDIO_ENTITY_WEAPON_RELOAD,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_FLAME_THROWER_SOUNDS,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_MINI_GUN_FIRE_SOUNDS,
    HOOK_AE_WEAPON_AUDIO_ENTITY_PLAY_GOGGLE_SOUND,
];

// ---- batch 2 -------------------------------------------------------------------------------------

#[hook]
impl AeVehicleAudioEntity {
    /// Thiscall, `this` unused; ECX is overwritten with the argument. AL = 0 when `!(params+0x40 >
    /// [0x858C80])` (unordered included) and the byte +0x46 is set, else 1.
    #[hook(addr = 0x4F4FC0, conv = thiscall, name = "CAEVehicleAudioEntity::IsAccInhibitedBackwards", expect = "8B 4C 24 04 D9 41 40")]
    pub fn is_acc_inhibited_backwards(self, params: GPtr<u8>) -> u8 {
        let v = rd::<f32>(params, 0x40);
        if v > FIVE.get() {
            return 1;
        }
        if rd::<u8>(params, 0x46) != 0 { 0 } else { 1 }
    }

    /// Static, returns the 36-byte `tVehicleAudioSettings` through the hidden pointer, `ret 8`. Copies row
    /// `vehId - 400` of the table at 0x860AF0. EAX = `out`.
    #[hook(addr = 0x4F5C10, conv = stdcall, name = "CAEVehicleAudioEntity::GetVehicleAudioSettings", expect = "0F BF 44 24 08")]
    pub fn get_vehicle_audio_settings(out: GPtr<u8>, veh_id: u32) -> GPtr<u8> {
        let row = (veh_id as u16 as i16 as i32).wrapping_sub(400).wrapping_mul(36);
        let src: GPtr<u8> = g((0x860AF0i32).wrapping_add(row) as u32 as usize);
        for i in 0..9isize {
            wr::<u32>(out, i * 4, rd::<u32>(src, i * 4));
        }
        out
    }

    /// `slot - 7` in 0..10 (16-bit signed) and `s_DummyEngineSlots[slot - 7].bankSlot == bank` (AL).
    #[hook(addr = 0x4F4E30, conv = cdecl, name = "CAEVehicleAudioEntity::DoesBankSlotContainThisBank", expect = "8B 44 24 04 83 C0 F9")]
    pub fn does_bank_slot_contain_this_bank(slot: u32, bank: u32) -> u8 {
        let i = slot.wrapping_add(0xFFFF_FFF9) as u16 as i16;
        if !(0..10).contains(&i) {
            return 0;
        }
        (g::<u16>(0xB6B9A0 + i as usize * 4).read() == bank as u16) as u8
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Counts the five speech slots (0x1C bytes from 0xB61C38) with a non-zero status word whose context
    /// word (+0x14) equals the argument word. Full EAX.
    #[hook(addr = 0x4E49B0, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetNumSlotsPlayingContext", expect = "56 66 8B 74 24 08")]
    pub fn get_num_slots_playing_context(self, ctx: u32) -> u32 {
        let mut n = 0u32;
        for i in 0..5usize {
            let slot = AePedSpeechSlot::from(g::<u8>(0xB61C38 + i * 0x1C));
            if slot.status().read() != 0 && slot.g_ctx().read() == ctx as u16 {
                n += 1;
            }
        }
        n
    }
}

#[hook]
impl AeWaterCannonAudioEntity {
    /// Play position word -1 clears each of the four sound pointers (+0x90..+0x9C) equal to `sound`.
    #[hook(addr = 0x502EF0, conv = thiscall, name = "CAEWaterCannonAudioEntity::UpdateParameters", expect = "66 83 7C 24 08 FF")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        if pos as u16 != 0xFFFF {
            return;
        }
        for i in 0..4isize {
            if self.sounds().at(i as usize).bits().read() == sound {
                self.sounds().at(i as usize).clear();
            }
        }
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// AL = 1 for ped types (+0x92) 4 and 2, or contexts 0xD, 0xF, 0x74; else 0. Callers 0x4E612C /
    /// 0x4E65A0 do not read ECX/EDX afterwards.
    #[hook(addr = 0x4E46B0, conv = thiscall, name = "CAEPedSpeechAudioEntity::IsGlobalContextImportantForWidescreen", expect = "66 8B 81 92 00 00 00")]
    pub fn is_global_context_important_for_widescreen(self, ctx: u32) -> u8 {
        let ty = self.ped_audio_type().read();
        if ty == 4 || ty == 2 {
            return 1;
        }
        let c = ctx as u16 as i16 as i32;
        (c == 0xD || c == 0xF || c == 0x74) as u8
    }
}

// ---- batch 3 -------------------------------------------------------------------------------------

use crate::bindings::sound_stop_and_forget;

/// `GetVehicleTypeForAudio` jump-table index bytes (0x4F4F48 in `.text`, 0x27 entries): 0 / 1 / 2.
const VEHICLE_TYPE_FOR_AUDIO_INDEX: [u8; 0x27] = [
    0, 0, 0, 2, 0, 0, 2, 2, 2, 0, 0, 2, 2, 2, 0, 2, 2, 2, 2, 2, 2, 2, 0, 0,
    2, 1, 2, 2, 2, 1, 1, 0, 2, 2, 2, 2, 2, 2, 0,
];

/// `CAEVehicleAudioEntity::GetVehicleTypeForAudio()` (0x4F4F00): AX = 2 unless initialised (+0xA4) with
/// an entity (+4); then the byte at 0x4F4F48 indexed by the signed audio type byte +0x9C (> 0x26 -> 2).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn vehicle_get_vehicle_type_for_audio(this: AeVehicleAudioEntity) -> u16 {
    if !this.is_initialized().read() || !this.entity().is_some() {
        return 2;
    }
    let ty = this.au_settings().vehicle_audio_type_for_name().read() as i8 as i32 as u32;
    if ty > 0x26 {
        return 2;
    }
    u16::from(VEHICLE_TYPE_FOR_AUDIO_INDEX[ty as usize])
}

#[hook]
impl AeWeatherAudioEntity {
    /// Entry `nop nop nop jmp` into a `.text` chunk at 0x4064BF. `m_sfRainVolume` (0x8CC30C) = -100.0f,
    /// then the two twin-loop statics at 0xB6BB18 and 0xB6BBC0 `StopSoundAndForget` when their initialised
    /// word (+0x88) is non-zero.
    #[hook(addr = 0x5052B0, conv = cdecl, name = "CAEWeatherAudioEntity::StaticReset", expect = "90 90 90 E9 07 12 F0 FF")]
    pub fn static_reset() {
        let first = UNKNOWN_B6BBA0.get();
        SF_RAIN_VOLUME.ptr().cast::<u32>().write(0xC2C8_0000);
        if first != 0 {
            AeTwinLoopSoundEntity::from(S_RAIN_SOUND_L.ptr()).stop_sound_and_forget();
        }
        if UNKNOWN_B6BC48.get() != 0 {
            AeTwinLoopSoundEntity::from(S_RAIN_SOUND_R.ptr()).stop_sound_and_forget();
        }
    }
}

#[hook]
impl AeGlobalWeaponAudioEntity {
    /// Play position -1 clears the global-weapon sound pointer equal to `sound`: 0xB612FC first (alone),
    /// else the first match in 0xB612F0[3] (the bytes address these fields absolutely, not through `this`).
    #[hook(addr = 0x4DEF90, conv = thiscall, name = "CAEGlobalWeaponAudioEntity::UpdateParameters", expect = "66 83 7C 24 08 FF")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        if pos as u16 != 0xFFFF {
            return;
        }
        if FOG_HORN.get() == sound {
            FOG_HORN.set(0);
            return;
        }
        for i in 0..3usize {
            let p = g::<u32>(0xB612F0 + i * 4);
            if p.read() == sound {
                p.write(0);
                return;
            }
        }
    }
}

/// `CAEPedSpeechAudioEntity::ReservePlayerConversationSpeechSlot()` (0x4E3870, static): the first of
/// the five speech slots with status 0 gets status 4 and its +0x1A byte = 1, `s_pConversationPedSlot1`
/// (0xB61408) = its index; AL = 1. None free: AL = 0.
/// Not hooked: loop branches back into the patched entry (0x4E3887 -> 0x4E3872).
pub fn speech_reserve_player_conversation_speech_slot() -> u8 {
    for i in 0..5usize {
        let slot = AePedSpeechSlot::from(g::<u8>(0xB61C38 + i * 0x1C));
        if slot.status().read() == 0 {
            CONVERSATION_PED_SLOT1.set(i as u16);
            slot.is_reserved_for_player_conversation().write(true);
            slot.status().write(4);
            return 1;
        }
    }
    0
}

#[hook]
impl AeCollisionAudioEntity {
    /// Every entry (300 x 0x14 from +0x208) in state 2 stops and forgets its sound (+8), is cleared
    /// (surfaces 0xC3) and the active count (+0x204) drops.
    #[hook(addr = 0x4DA320, conv = thiscall, name = "CAECollisionAudioEntity::Reset", expect = "53 55 56 57 8B F9")]
    pub fn reset(self) {
        for i in 0..300isize {
            let e = self.ptr().byte_add(0x208 + i * 0x14);
            if rd::<u8>(e, 0x10) != 2 {
                continue;
            }
            let snd = rd::<u32>(e, 8);
            if snd != 0 {
                sound_stop_and_forget(g(snd as usize));
            }
            wr::<u32>(e, 0, 0);
            wr::<u32>(e, 4, 0);
            wr::<u8>(e, 0x11, 0xC3);
            wr::<u8>(e, 0x12, 0xC3);
            wr::<u32>(e, 8, 0);
            wr::<u8>(e, 0x10, 0);
            self.num_active_collision_sounds().write((self.num_active_collision_sounds().read() as u32).wrapping_sub(1) as i32);
        }
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// `CAEAudioUtility::GetRandomNumberInRange(0, 1)` (drawn before the mood is read) plus 2 * the mood's
    /// slot from the bytes' jump table: moods 0..9 -> +0, 2, 4, 6, 8, 10, 12, 14, 16, 18; others +10. Full
    /// EAX. (gta-reversed picks the voice the other way.)
    #[hook(addr = 0x4E4760, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetVoiceForMood", expect = "6A 01 6A 00 E8 A7 54 FF FF")]
    pub fn get_voice_for_mood(self, mood: u32) -> u32 {
        let r = crate::common::ae_random_int(0, 1) as u32;
        let m = mood as u16 as i16 as i32 as u32;
        let add = if m > 9 { 10 } else { m * 2 };
        r.wrapping_add(add)
    }
}

// ---- batch 4 -------------------------------------------------------------------------------------
use sa_stream::bindings::ped_model_info_increment_voice;

/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8)
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
/// `CAEPedSpeechAudioEntity` specific-context table (16-byte rows, `global` word at +0, repeat time at +0xC)
const SPECIFIC_CONTEXT_TABLE: usize = 0x8C6A68;

#[hook]
impl AePedSpeechAudioEntity {
    /// Ped type word = model info +0x3C (stored at +0x92 before the range check); outside 0..6 -> AL 0;
    /// type 5 tail-calls `GetVoiceAndTypeForSpecialPed(model info +4 = name hash)`; otherwise voice word =
    /// model info +0x42 (stored at +0x94); negative -> 0, else `CPedModelInfo::IncrementVoice` and AL 1.
    #[hook(addr = 0x4E58C0, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetVoiceAndTypeFromModel", expect = "8B 44 24 04 8B 04 85 C8 B0 A9 00")]
    pub fn get_voice_and_type_from_model(self, model: u32) -> u8 {
        let mi: GPtr<u8> =
            g(g::<u32>((MODEL_INFO_PTRS as u32).wrapping_add(model.wrapping_mul(4)) as usize).read() as usize);
        let ty = rd::<u16>(mi, 0x3C);
        self.ped_audio_type().write(ty);
        let ty = ty as i16;
        if !(0..6).contains(&ty) {
            return 0;
        }
        if ty == 5 {
            return self.get_voice_and_type_for_special_ped(rd::<u32>(mi, 4));
        }
        let voice = rd::<u16>(mi, 0x42);
        self.voice_id().write(voice);
        if (voice as i16) < 0 {
            return 0;
        }
        ped_model_info_increment_voice(mi);
        1
    }
}

#[hook]
impl AeVehicleAudioEntity {
    /// `RequestBankSlot`; when it returns AX -1, the first dummy engine slot 1..9 whose reference count is
    /// below slot 0's (else slot 0) gets count 0 and `RequestBankSlot` is called again. EAX = the last
    /// `RequestBankSlot` EAX.
    #[hook(addr = 0x4F4E60, conv = cdecl, name = "CAEVehicleAudioEntity::DemandBankSlot", expect = "56 8B 74 24 08")]
    pub fn demand_bank_slot(bank: u32) -> u32 {
        let r = AeVehicleAudioEntity::request_bank_slot(bank);
        if r as u16 != 0xFFFF {
            return r;
        }
        let count = |i: usize| g::<i16>(0xB6B9A2 + i * 4);
        let c0 = count(0).read();
        let mut pick = 0usize;
        for i in 1..10usize {
            if count(i).read() < c0 {
                pick = i;
                break;
            }
        }
        count(pick).write(0);
        AeVehicleAudioEntity::request_bank_slot(bank)
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// AX = the repeat-time word (+0xC) of the specific-context row whose global context equals `gCtx`
    /// (0..0x168), else 0.
    #[hook(addr = 0x4E47E0, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetRepeatTime", expect = "66 8B 54 24 04")]
    pub fn get_repeat_time(self, ctx: u32) -> u16 {
        let c = ctx as u16 as i16;
        if !(0..0x168).contains(&c) {
            return 0;
        }
        let row = |i: i16| SPECIFIC_CONTEXT_TABLE + ((i as i32) << 4) as usize;
        let mut i: i16 = 0;
        loop {
            let gl = g::<u16>(row(i)).read();
            if gl == 0xFFFF || gl == c as u16 {
                break;
            }
            i = i.wrapping_add(1);
        }
        if g::<u16>(row(i)).read() == 0xFFFF {
            return 0;
        }
        g::<u16>(row(i) + 0xC).read()
    }

    /// From `s_NextSpeechSlot` (0xB61414) round robin (`%` 5, signed), the first speech slot with status 0:
    /// AX = its index and `s_NextSpeechSlot` = (index + 1) % 5. None: AX = -1.
    #[hook(addr = 0x4E4950, conv = cdecl, name = "CAEPedSpeechAudioEntity::CanWePlayScriptedSpeech", expect = "56 57 0F BF 3D 14 14 B6 00")]
    pub fn can_we_play_scripted_speech() -> u16 {
        let next = NEXT_SPEECH_SLOT.ptr().cast::<i16>().read() as i32;
        for c in 0..5i32 {
            let s = (c + next) % 5;
            let s16 = s as i16;
            if g::<u16>((0xB61C38i32 + s16 as i32 * 0x1C) as u32 as usize).read() == 0 {
                NEXT_SPEECH_SLOT.set(((s16 as i32 + 1) % 5) as u16);
                return s16 as u16;
            }
        }
        0xFFFF
    }

    /// Override end = now + time; basic mood = `mood` for 1, 5, 7, 9 (the bytes' jump table), else -1; then
    /// the gang-banging, fat and well-dressed words.
    #[hook(addr = 0x4E3ED0, conv = cdecl, name = "CAEPedSpeechAudioEntity::SetCJMood", expect = "8B 44 24 08 8B 0D 84 CB B7 00")]
    pub fn set_cj_mood(mood: u32, time: u32, gang: u32, fat: u32, dressed: u32) {
        CJ_MOOD_OVERRIDE_TIME.set(sa_core::timer::TIME_MS.get().wrapping_add(time));
        let m = mood as u16;
        let basic = match m as i16 {
            1 | 5 | 7 | 9 => m,
            _ => 0xFFFF,
        };
        CJ_BASIC_MOOD.set(basic);
        CJ_GANG_BANGING.set(gang as u16);
        CJ_FAT.set(fat as u16);
        CJ_WELL_DRESSED.set(dressed as u16);
    }
}

// ---- batch 5 -------------------------------------------------------------------------------------

use crate::bindings::get_bank_and_sound_from_script_slot_audio_event;
use sa_core::bindings::get_uppercase_key as keygen_get_uppercase_key;

/// Special-ped names: 45 rows of 20 chars (0x8C65C0).
const SPECIAL_PED_NAMES: usize = 0x8C65C0;
/// Special-ped voices: 45 rows `{ int16 voice, int16 type, uint8 female, pad }` (0x8C6948).
const SPECIAL_PED_VOICES: usize = 0x8C6948;

#[hook]
impl AePedSpeechAudioEntity {
    /// The first of the 45 special-ped names whose `GetUppercaseKey` equals the hash (each name hashed in
    /// turn until the match); with voice and type both != -1: +0x92 = type, +0x94 = voice, +0x96 = the
    /// female byte as a word, AL 1; otherwise AL 0.
    #[hook(addr = 0x4E4170, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetVoiceAndTypeForSpecialPed", expect = "53 56 57 8B 7C 24 10")]
    pub fn get_voice_and_type_for_special_ped(self, hash: u32) -> u8 {
        let mut i = 0usize;
        while i < 0x2D {
            if keygen_get_uppercase_key(g(SPECIAL_PED_NAMES + i * 20)) == hash {
                break;
            }
            i += 1;
        }
        if i == 0x2D {
            return 0;
        }
        let row: GPtr<u8> = g(SPECIAL_PED_VOICES + i * 6);
        let voice = rd::<u16>(row, 0);
        let ty = rd::<u16>(row, 2);
        let female = rd::<u8>(row, 4);
        if voice == 0xFFFF || ty == 0xFFFF {
            return 0;
        }
        self.ped_audio_type().write(ty);
        self.voice_id().write(voice);
        self.is_female().write(female as u16 as i16);
        1
    }

    /// +0xA6 and +0xA4 = -1; `GetBankAndSoundFromScriptSlotAudioEvent(&event, &bank, &sound, -1)` with both
    /// locals -1; both >= 0 -> +0xA6 = bank word, +0xA4 = sound word, AL 1; else AL 0. The original passes
    /// the address of its own argument slot (the callee may rewrite it); here a local copy.
    #[hook(addr = 0x4E4400, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetSoundAndBankIDsForScriptedSpeech", expect = "83 EC 08 83 C8 FF")]
    pub fn get_sound_and_bank_i_ds_for_scripted_speech(self, event: u32) -> u8 {
        self.bank_id().write(0xFFFF);
        self.sound_id().write(-1);
        let mut ev = [event];
        let mut bank = [u32::MAX];
        let mut sound = [u32::MAX];
        get_bank_and_sound_from_script_slot_audio_event(
            GPtr::from_raw(ev.as_mut_ptr()).cast(),
            GPtr::from_raw(bank.as_mut_ptr()).cast(),
            GPtr::from_raw(sound.as_mut_ptr()).cast(),
            -1i32 as u32,
        );
        if (bank[0] as i32) < 0 || (sound[0] as i32) < 0 {
            return 0;
        }
        self.bank_id().write(bank[0] as u16);
        self.sound_id().write(sound[0] as u16 as i16);
        1
    }

    /// The first two speech slots with status 0 get their +0x19 byte = 1 and status 4 (first, second);
    /// `s_pConversationPedSlot1` (0xB61408) = the first index, `s_pConversationPedSlot2` (0xB61404) = the
    /// second; AL 1. Fewer than two free: AL 0.
    #[hook(addr = 0x4E37F0, conv = cdecl, name = "CAEPedSpeechAudioEntity::ReservePedConversationSpeechSlots", expect = "57 83 CF FF 33 C9")]
    pub fn reserve_ped_conversation_speech_slots() -> u8 {
        let slot = |i: usize| -> GPtr<u8> { g(0xB61C38 + i * 0x1C) };
        let mut first: Option<usize> = None;
        for c in 0..5usize {
            if rd::<u16>(slot(c), 0) != 0 {
                continue;
            }
            let Some(f) = first else {
                first = Some(c);
                continue;
            };
            wr::<u8>(slot(f), 0x19, 1);
            wr::<u8>(slot(c), 0x19, 1);
            wr::<u16>(slot(f), 0, 4);
            wr::<u16>(slot(c), 0, 4);
            CONVERSATION_PED_SLOT1.set(f as u16);
            CONVERSATION_PED_SLOT2.set(c as u16);
            return 1;
        }
        0
    }
}

// ---- batch 6 -------------------------------------------------------------------------------------

use sa_world::bindings::ped_get_ped_talking;
use sa_core::bindings::find_player_ped;
orig! {
    /// `CAEPedSpeechAudioEntity::ReservePlayerConversationSpeechSlot()` (0x4E3870)
    fn speech_reserve_player_conversation_speech_slot_call() -> u8 = cdecl 0x4E3870 => speech_reserve_player_conversation_speech_slot;
}

/// Clears speech slot `slot` (0x1C bytes at 0xB61C38) in the bytes' store order.
fn clear_speech_slot(slot: AePedSpeechSlot) {
    slot.status().write(0);
    slot.audio_entity().write(None);
    slot.sound().write(None);
    slot.sound_id().write(-1);
    slot.sound_bank_id().write(0xFFFF);
    slot.start_playback_time().write(0);
    slot.g_ctx().write(0xFFFF);
    slot.ped_audio_type().write(0xFFFF);
    slot.is_reserved_for_ped_conversation().write(false);
    slot.is_reserved_for_player_conversation().write(false);
    slot.force_audible().write(false);
}

fn speech_slot(i: i16) -> GPtr<u8> {
    g((0xB61C38i32 + i as i32 * 0x1C) as u32 as usize)
}

#[hook]
impl AePedlessSpeechAudioEntity {
    /// Initialised (+0x90) and talking (+0x98): if its speech slot (+0xA8) has status 5, the sound +0xA0 is
    /// stopped and forgotten and +0xA0 = 0; the slot is cleared, +0x98 = 0, +0xA8 = -1.
    #[hook(addr = 0x4E4E80, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::StopCurrentSpeech", expect = "53 56 8B F1 8A 86 90 00 00 00")]
    pub fn stop_current_speech(self) {
        if !self.is_initialized().read() || !self.is_playing_speech().read() {
            return;
        }
        if rd::<u16>(speech_slot(rd::<i16>(self.into(), 0xA8)), 0) == 5 {
            let s = self.sound().bits().read();
            if s != 0 {
                sound_stop_and_forget(g(s as usize));
            }
            self.sound().write(None);
        }
        clear_speech_slot(AePedSpeechSlot::from(speech_slot(rd::<i16>(self.into(), 0xA8))));
        self.is_playing_speech().write(false);
        wr::<u16>(self.into(), 0xA8, 0xFFFF);
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// With a player conversation (0xB613FC) and a slot (0xB61408) >= 0: the slot is cleared when its
    /// status is 0 or 4; then slot word = -1, the slot's +0x1A byte = 0, the conversation ped (0xB61400) =
    /// 0. The flag is cleared in both cases.
    #[hook(addr = 0x4E3960, conv = cdecl, name = "CAEPedSpeechAudioEntity::ReleasePlayerConversation", expect = "A0 FC 13 B6 00")]
    pub fn release_player_conversation() {
        if PLAYER_CONVERSATION_HAPPENING.get() == 0 {
            return;
        }
        let idx = CONVERSATION_PED_SLOT1.ptr().cast::<i16>().read();
        if idx >= 0 {
            let slot = AePedSpeechSlot::from(speech_slot(idx));
            let st = slot.status().read() as i16;
            if st == 0 || st == 4 {
                clear_speech_slot(slot);
            }
            CONVERSATION_PED_SLOT1.set(0xFFFF);
            slot.is_reserved_for_player_conversation().write(false);
            PLAYER_CONVERSATION_PED.set(0);
        }
        PLAYER_CONVERSATION_HAPPENING.set(0);
    }

    /// AL 0 when all speech is disabled, the ped's or the player's (`FindPlayerPed(-1)`, called three
    /// times) bytes +0x32E / +0x32D are set, a conversation runs, the ped is talking or no player slot can
    /// be reserved; else the conversation ped (0xB61400) = ped, the flag 0xB613FC = 1, AL 1.
    #[hook(addr = 0x4E38C0, conv = cdecl, name = "CAEPedSpeechAudioEntity::RequestPlayerConversation", expect = "A0 E6 13 B6 00")]
    pub fn request_player_conversation(ped: u32) -> u8 {
        if ALL_SPEECH_DISABLED.get() != 0 {
            return 0;
        }
        let p: GPtr<u8> = g(ped as usize);
        if rd::<u8>(p, 0x32E) != 0 || rd::<u8>(p, 0x32D) != 0 {
            return 0;
        }
        if GPtr::<u8>::addr(find_player_ped(-1)) as u32 == 0 {
            return 0;
        }
        if rd::<u8>(g((GPtr::<u8>::addr(find_player_ped(-1)) as u32) as usize), 0x32D) != 0 {
            return 0;
        }
        if rd::<u8>(g((GPtr::<u8>::addr(find_player_ped(-1)) as u32) as usize), 0x32E) != 0 {
            return 0;
        }
        if PED_CONVERSATION_HAPPENING.get() != 0 || PLAYER_CONVERSATION_HAPPENING.get() != 0 {
            return 0;
        }
        if ped_get_ped_talking(p) != 0 {
            return 0;
        }
        if speech_reserve_player_conversation_speech_slot_call() == 0 {
            return 0;
        }
        PLAYER_CONVERSATION_PED.set(ped);
        PLAYER_CONVERSATION_HAPPENING.set(1);
        1
    }
}

// ---- batch 7 -------------------------------------------------------------------------------------


#[hook]
impl AePedSpeechAudioEntity {
    /// Entry `push esi; mov esi, ecx; nop; jmp` into a `.text` chunk at 0x405FD4. AL 0 unless initialised
    /// (+0x90); the specific context `GetSpecificSpeechContext(gCtx dword, ped type word +0x92
    /// zero-extended)` must be >= 0 and, per ped type (sign-extended, the bytes' jump table), the voice's
    /// (+0x94) entry must exist: type 0 byte table 0x8AF8A8 (`(spec * 0xD1 + voice) * 2`, != 0xFF), type 1
    /// words 0x8BA4D0 (`spec * 0x2E`), type 2 words 0x8BBEF8 (`spec * 20`), type 3 words 0x8BE620 (`spec *
    /// 0x34`) (words != 0xFFFF, rows of 4 bytes); other types 0.
    #[hook(addr = 0x4E5730, conv = thiscall, name = "CAEPedSpeechAudioEntity::CanPedSayGlobalContext", expect = "56 8B F1 90 E9 9B 08 F2 FF")]
    pub fn can_ped_say_global_context(self, ctx: u32) -> u8 {
        if !self.is_initialized().read() {
            return 0;
        }
        let ty = self.ped_audio_type().read();
        let spec = AePedSpeechAudioEntity::get_specific_speech_context(ctx, ty as u32) as i16;
        if spec < 0 {
            return 0;
        }
        let voice = (self.voice_id().read() as i16) as i32;
        let s = spec as i32;
        let word_at =
            |base: i32, idx: i32| g::<u16>(base.wrapping_add(idx.wrapping_mul(4)) as u32 as usize).read();
        let ok = match ty as i16 {
            0 => {
                g::<u8>((0x8AF8A8i32).wrapping_add((s * 0xD1 + voice).wrapping_mul(2)) as u32 as usize).read()
                    != 0xFF
            }
            1 => word_at(0x8BA4D0, voice + s * 0x2E) != 0xFFFF,
            2 => word_at(0x8BBEF8, voice + s * 20) != 0xFFFF,
            3 => word_at(0x8BE620, voice + s * 0x34) != 0xFFFF,
            _ => false,
        };
        ok as u8
    }

    /// With a ped conversation (0xB613FD) and both slots (0xB61408, 0xB61404) >= 0: each slot whose status
    /// is 1..3 or 5 has its owner (+4) `StopCurrentSpeech`; slot 1 is cleared, then slot 2 (in the bytes'
    /// order, with both slot words = -1 in between) and the two conversation peds (0xB61410, 0xB6140C) = 0.
    /// The flag is cleared in both cases. PORT-AUDIO-2 left it unhooked (1 L2 mismatch on air-water /
    /// police-gang / grove); PORT-AUDIO-3 hooks it (see `docs/arch/audio-port.md`, PORT-AUDIO-3).
    #[hook(addr = 0x4E52A0, conv = cdecl, name = "CAEPedSpeechAudioEntity::ReleasePedConversation", expect = "A0 FD 13 B6 00 53 33 DB")]
    pub fn release_ped_conversation() {
        if PED_CONVERSATION_HAPPENING.get() == 0 {
            return;
        }
        let speaking = |st: i16| (1..=3).contains(&st) || st == 5;
        if CONVERSATION_PED_SLOT1.ptr().cast::<i16>().read() >= 0 && CONVERSATION_PED_SLOT2.ptr().cast::<i16>().read() >= 0 {
            let s1 = AeSound::from(speech_slot(CONVERSATION_PED_SLOT1.ptr().cast::<i16>().read()));
            if speaking(s1.bank_slot().read() as i16) {
                AePedSpeechAudioEntity::from(g::<u8>(s1.audio_entity().bits().read() as usize)).stop_current_speech();
            }
            clear_speech_slot(AePedSpeechSlot::from(speech_slot(CONVERSATION_PED_SLOT1.ptr().cast::<i16>().read())));
            let s2 = AePedSpeechSlot::from(speech_slot(CONVERSATION_PED_SLOT2.ptr().cast::<i16>().read()));
            if speaking(s2.status().read() as i16) {
                AePedSpeechAudioEntity::from(g::<u8>(rd::<u32>(s2.into(), 4) as usize)).stop_current_speech();
            }
            let s2 = AePedSpeechSlot::from(speech_slot(CONVERSATION_PED_SLOT2.ptr().cast::<i16>().read()));
            s2.sound_id().write(-1);
            s2.sound_bank_id().write(0xFFFF);
            s2.g_ctx().write(0xFFFF);
            s2.ped_audio_type().write(0xFFFF);
            CONVERSATION_PED_SLOT1.set(0xFFFF);
            CONVERSATION_PED_SLOT2.set(0xFFFF);
            s2.status().write(0);
            s2.audio_entity().write(None);
            s2.sound().write(None);
            s2.start_playback_time().write(0);
            s2.is_reserved_for_ped_conversation().write(false);
            s2.is_reserved_for_player_conversation().write(false);
            s2.force_audible().write(false);
            CONVERSATION_PED1.set(0);
            CONVERSATION_PED2.set(0);
        }
        PED_CONVERSATION_HAPPENING.set(0);
    }
}

// ---- batch 8 -------------------------------------------------------------------------------------
use sa_world::bindings::audio_terminate as vehicle_terminate;
use sa_world::bindings::sound_dtor as sound_destructor;

#[hook]
impl AeVehicleAudioEntity {
    /// Vtable 0x862CEC; `Terminate` when initialised (+0xA4); the twin-loop member (+0x184) destroyed;
    /// vtable 0x859988 (`CAEAudioEntity`) and its `CAESound` (+8) destroyed. Void (the SEH frame in the
    /// original's stack is not reproduced; no exception is raised on these paths; callers 0x6E2D26 and the
    /// unwind funclets ignore EAX).
    #[hook(addr = 0x6D0A10, conv = thiscall, name = "CAEVehicleAudioEntity::Destructor", expect = "6A FF 68 C6 86 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x862CEC);
        if self.is_initialized().read() {
            vehicle_terminate(self.into());
        }
        self.skid_sound().twin_loop_destructor();
        self.vtable().write(0x859988);
        sound_destructor(self.temp_sound().into());
    }
}

// ---- pass 2, batch 9 -----------------------------------------------------------------------------

use crate::bindings::sound_set_position;
use sa_world::bindings::fx_get_play_status;
use sa_render::bindings::fx_get_composite_matrix;

#[hook]
impl AeFireAudioEntity {
    /// Play position > 0: with an fx system (+0x84) the sound follows its composite matrix position (a
    /// 64-byte local, pos at +0x30); then by the sound's state dword +0xC: 1 = fade in (+0x14 += [0x858CA0]
    /// up to +0x10; at or past the target, or unordered, state = 2), 2 = fade out (+0x14 -= [0x858F34]
    /// while > [0x859CE4], else `StopSoundAndForget`), 4 = fx playing -> +0x14 = -100, 3 = fx playing ->
    /// +0x14 -= 1.0 while > -100. Play position -1: the fire sound pointer (+0x7C, else +0x80) equal to the
    /// sound is cleared. The x87 work is single precision (24-bit PC): every intermediate is an f32.
    #[hook(addr = 0x4DCF60, conv = thiscall, name = "CAEFireAudioEntity::UpdateParameters", expect = "66 8B 44 24 08")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        let pos = pos as u16 as i16;
        if pos <= 0 {
            if pos == -1 {
                if sound == self.sound_left().bits().read() {
                    self.sound_left().write(None);
                } else if sound == self.sound_right().bits().read() {
                    self.sound_right().write(None);
                }
            }
            return;
        }
        let s: GPtr<u8> = g(sound as usize);
        let fx = self.fx_system().bits().read();
        if fx != 0 {
            let mut m = [0u32; 16];
            fx_get_composite_matrix(g(fx as usize), GPtr::from_raw(m.as_mut_ptr()).cast());
            sound_set_position(s.addr() as u32, m[12], m[13], m[14]);
        }
        match rd::<u32>(s, 0xC) {
            1 => {
                let v = rd::<f32>(s, 0x14);
                let max = rd::<f32>(s, 0x10);
                if v.partial_cmp(&max) != Some(core::cmp::Ordering::Less) {
                    wr::<u32>(s, 0xC, 2);
                    return;
                }
                let n = v + g::<f32>(0x858CA0).read();
                let n = if n < rd::<f32>(s, 0x10) {
                    n
                } else {
                    rd::<f32>(s, 0x10)
                };
                wr::<f32>(s, 0x14, n);
            }
            2 => {
                let v = rd::<f32>(s, 0x14);
                if v > MINUS_THIRTY.get() {
                    wr::<f32>(s, 0x14, v - THREE_QUARTERS.get());
                } else {
                    sound_stop_and_forget(s);
                }
            }
            4 => {
                let fx = self.fx_system().bits().read();
                if fx != 0 && fx_get_play_status(g(fx as usize)) == 1 {
                    wr::<u32>(s, 0x14, 0xC2C8_0000);
                }
            }
            3 => {
                let fx = self.fx_system().bits().read();
                if fx != 0 && fx_get_play_status(g(fx as usize)) == 1 {
                    let v = rd::<f32>(s, 0x14);
                    if v > MINUS_HUNDRED.get() {
                        wr::<f32>(s, 0x14, v - ONE.get());
                    }
                }
            }
            _ => {}
        }
    }
}

// ---- pass 2, batch 10 ----------------------------------------------------------------------------

#[hook]
impl AePedlessSpeechAudioEntity {
    /// Virtual; FRONTIER-2 lane C turn 5. Without an entity (+0x114) it is `StopCurrentSpeech()` (a tail
    /// jump). The embedded sound (+8) is initialised with bank slot `+0xA8 + 0x14` and sfx +0xA4: front end
    /// (+0x9B) at (0, 1, 0) with volume `[0x8C80EC]` and flags word 0x387; otherwise at the entity's
    /// position with volume `[0x8C8138]`, flags 0x86 and +0x18 = `[0x8C8134]`; force audible (+0x9C): sound
    /// +0x14 = `[0x8C80EC]`. The sound registers with the entity, whose reference is cleaned up and
    /// cleared. The requested sound goes to +0xA0: created -> its speech slot's sound (+8) and status 5;
    /// else the slot is cleared, +0x98 = 0 (ped type 2: `s_bAPlayerSpeaking` = 0), +0xA8 = -1.
    #[hook(addr = 0x4E6380, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::PlayLoadedSound", expect = "83 EC 0C 53 55 56",
           route = "L2", hazards = "heap-writes")]
    pub fn play_loaded_sound(self) {
        let ent = self.attached_to().bits().read();
        if ent == 0 {
            self.stop_current_speech_port();
            return;
        }
        let snd = self.temp_sound();
        let slot = rd::<u16>(self.into(), 0xA8).wrapping_add(0x14) as u32;
        let sfx = (self.sound_id().read() as u16) as u32;
        let me = self.ptr().addr() as u32;
        if self.is_frontend().read() {
            let vol = UNKNOWN_8C80EC.get();
            sound_initialise(snd.into(), slot, sfx, me, 0, FLT_ONE_BITS, 0, vol, FLT_ONE_BITS, FLT_ONE_BITS, FLT_ONE_BITS, 0, 0, 0, 0);
            self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x387));
        } else {
            let pos = entity_pos(g(ent as usize));
            let vol = UNKNOWN_8C8138.get();
            sound_initialise(snd.into(), slot, sfx, me, pos[0], pos[1], pos[2], vol, FLT_ONE_BITS, FLT_ONE_BITS, FLT_ONE_BITS, 0, 0, 0, 0);
            self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x86));
            self.temp_sound().roll_off_factor().write(f32::from_bits(UNKNOWN_8C8134.get()));
        }
        if self.is_forced_audible().read() {
            self.temp_sound().volume().write(f32::from_bits(UNKNOWN_8C80EC.get()));
        }
        let r = self.attached_to().ptr();
        let e = rd::<u32>(r, 0);
        if e != 0 {
            sound_register_with_physical_entity(snd.into(), g(e as usize));
            sa_core::bindings::entity_clean_up_old_reference(g(rd::<u32>(r, 0) as usize), r);
            wr::<u32>(r, 0, 0);
        }
        let s = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        self.sound().bits().write(s);
        if s != 0 {
            wr::<u32>(speech_slot(rd::<i16>(self.into(), 0xA8)), 8, s);
            wr::<u16>(speech_slot(rd::<i16>(self.into(), 0xA8)), 0, 5);
            return;
        }
        clear_speech_slot(AePedSpeechSlot::from(speech_slot(rd::<i16>(self.into(), 0xA8))));
        self.is_playing_speech().write(false);
        if self.ped_audio_type().read() == 2 {
            A_PLAYER_SPEAKING.set(0);
        }
        wr::<u16>(self.into(), 0xA8, 0xFFFF);
    }

    /// `ret 0x20`; FRONTIER-2 lane C turn 6. AX = the sound (`GetSoundAndBankIDs`) or -1. Shares the ped
    /// version's checks where the bytes match, without its pain / interrupt / ped / CJ parts: refused when
    /// not initialised (+0x90), without `attachTo`, all speech disabled, script speech disabled (+0x9A);
    /// widescreen and the context not important for it; `0x96A8B0 == 2`; `ResolveProbability` fails; event
    /// != 0x34; speech disabled (+0x99) without `overrideSilence`; already talking (+0x98); a context
    /// outside 0xAD..0xAF. Then ped type +0x92 = 4 and voice type +0x94 = 10; the streaming checks as the
    /// ped version; the squared camera distance to the entity > [0x8599B8]; no free slot
    /// (`CanWePlayGlobalSpeechContext`, 0..4); `GetSoundAndBankIDs` < 0. On success the entity reference
    /// (+0x114) is cleaned up and replaced by `attachTo` (`RegisterReference`), `SetNextPlayTime`, +0xAC =
    /// event volume 0x34, +0x9B = isFrontEnd, +0x9C = isForceAudible, +0xA8 = slot, +0x98 = 1, +0xB0 =
    /// context and `LoadAndPlaySpeech(delay)` (no [0xB61C10] added, unlike the ped one). The original keeps
    /// the slot in its context argument slot and passes the `overrideSilence` slot as the
    /// `GetSoundAndBankIDs` out word: locals here. AX is the result (the upper EAX is the caller's
    /// leftover): its only caller, `CAudioEngine::SayPedless` 0x5073C0, jumps here and both of its callers
    /// discard EAX.
    #[hook(addr = 0x4E60D0, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::AddSayEvent", expect = "83 EC 18 53 56 8B F1",
           route = "L2", hazards = "heap-writes")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_say_event(self, event: u32, ctx: u32, attach_to: u32, delay: u32, prob: u32, override_silence: u32, force_audible: u32, front_end: u32) -> Ax {
        const NONE: Ax = Ax(0xFFFF);
        if !self.is_initialized().read() || attach_to == 0 || ALL_SPEECH_DISABLED.get() != 0 || self.is_speech_for_scripts_disabled().read() {
            return NONE;
        }
        if CAMERA_WIDE_SCREEN_ON.get() != 0 && AePedSpeechAudioEntity::from(self.ptr()).is_global_context_important_for_widescreen(ctx) == 0 {
            return NONE;
        }
        if GAME_STATE.get() == 2 {
            return NONE;
        }
        if ae_resolve_probability_bits(f32::from_bits(prob)) == 0 || event != 0x34 {
            return NONE;
        }
        if self.is_speech_disabled().read() && override_silence as u8 == 0 {
            return NONE;
        }
        if self.is_playing_speech().read() || !(0xAD..=0xAF).contains(&i32::from(ctx as u16 as i16)) {
            return NONE;
        }
        self.ped_audio_type().write(4);
        self.voice_id().write(0xA);
        if AePedSpeechAudioEntity::from(self.ptr()).is_global_context_important_for_streaming(ctx) != 0 || force_audible as u8 != 0 || front_end as u8 != 0 {
            if NUM_MODELS_REQUESTED.get() > 0xF && PLAYER_ATTACHED_FOR_RADIO.get() != 0 {
                return NONE;
            }
        } else if streaming_is_very_busy() as u8 != 0 {
            return NONE;
        }
        let cam_m = CAM_ENTITY.ptr().cast::<u32>().read();
        let cam: GPtr<u8> = if cam_m != 0 { g(cam_m as usize + 0x30) } else { CAM_VECTOR.ptr().cast() };
        let ent: GPtr<u8> = g(attach_to as usize);
        let m = rd::<u32>(ent, 0x14);
        let pos: GPtr<u8> = if m != 0 { g(m as usize + 0x30) } else { ent.byte_add(4) };
        let mut d = [0u32; 3];
        vector_sub(GPtr::from_raw(d.as_mut_ptr()).cast(), pos, cam);
        let mut d2 = d;
        let mag = vector_magnitude_sqr(GPtr::from_raw(d2.as_mut_ptr()).cast());
        if mag.fcom(crate::common::x(THREE_THOUSAND_SIX_HUNDRED.get())) == sa_math::x87::Cmp::Greater {
            return NONE;
        }
        let slot = speech_can_we_play_global_speech_context_call(self.into(), ctx);
        if !(0..5).contains(&(slot as i16)) {
            return NONE;
        }
        let mut spec = [override_silence];
        let r = AePedSpeechAudioEntity::from(self.ptr()).get_sound_and_bank_i_ds(ctx, GPtr::from_raw(spec.as_mut_ptr()).cast());
        if (r as i16) < 0 {
            return NONE;
        }
        let refp = self.attached_to().ptr();
        if rd::<u32>(refp, 0) != 0 {
            sa_core::bindings::entity_clean_up_old_reference(g(rd::<u32>(refp, 0) as usize), refp);
            wr::<u32>(refp, 0, 0);
        }
        wr::<u32>(refp, 0, attach_to);
        sa_core::bindings::entity_register_reference(g(attach_to as usize), refp);
        AePedSpeechAudioEntity::from(self.ptr()).set_next_play_time(ctx);
        self.event_volume().write(event_volume(0x34));
        self.is_frontend().write_raw(front_end as u8);
        self.is_forced_audible().write_raw(force_audible as u8);
        wr::<u16>(self.into(), 0xA8, slot);
        self.is_playing_speech().write(true);
        self.last_g_ctx().write(ctx as u16);
        AePedSpeechAudioEntity::from(self.ptr()).load_and_play_speech(delay);
        Ax(r as u16)
    }
}
use crate::bindings::sm_request_new_sound;
use crate::bindings::sound_initialise;
use crate::bindings::sound_register_with_physical_entity;
use sa_world::bindings::engine_is_loading_tune_active;

const FLT_ONE_BITS: u32 = 0x3F80_0000;

/// `AEAudioEventVolumes[event]` (int8 table through the pointer at 0xBD00F8) as a float.
fn event_volume(event: u32) -> f32 {
    let t = AUDIO_EVENT_VOLUMES.get();
    g::<i8>(t.wrapping_add(event) as usize).read() as f32
}

/// The entity's position (matrix +0x30 when it has one, else placement +4) as three dwords.
fn entity_pos(ent: GPtr<u8>) -> [u32; 3] {
    let m = rd::<u32>(ent, 0x14);
    let p: GPtr<u8> = if m != 0 {
        g(m as usize + 0x30)
    } else {
        ent.byte_add(4)
    };
    [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)]
}

#[hook]
impl AePedAudioEntity {
    /// Unless a sound of this event is already playing for this entity and ped (+0x94): bank 0x27 not in
    /// slot 2 -> loaded there (unless the loading tune plays) and return without the time stamp; otherwise
    /// the temp sound (+8) is initialised (slot 2, sfx 3, the ped's position, volume = event volume -
    /// [0x858BA4], 1.0 x3, zeros), +0x24 = 0.75, flags word +0x5E = 0x84, event +0x14, registered with the
    /// ped and requested. Then +0x80 = now (also when it was already playing).
    #[hook(addr = 0x4E2790, conv = thiscall, name = "CAEPedAudioEntity::HandleSwimWake", expect = "53 8B 5C 24 08")]
    pub fn handle_swim_wake(self, event: u32) {
        let ped = self.ped().bits().read();
        if sound_manager().are_sounds_of_this_event_playing_for_this_entity_and_physical(event, self.ptr().addr() as u32, ped)
            == 0
        {
            if audio_hardware().is_sound_bank_loaded(0x27, 2) == 0 {
                if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                    audio_hardware().load_sound_bank(0x27, 2);
                }
                return;
            }
            let vol = event_volume(event) - TWENTY.get();
            let p = entity_pos(g(self.ped().bits().read() as usize));
            let snd = self.temp_sound();
            sound_initialise(
                snd.into(),
                2,
                3,
                self.ptr().addr() as u32,
                p[0],
                p[1],
                p[2],
                vol.to_bits(),
                FLT_ONE_BITS,
                FLT_ONE_BITS,
                FLT_ONE_BITS,
                0,
                0,
                0,
                0,
            );
            self.temp_sound().speed().write(f32::from_bits(0x3F40_0000));
            self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x84));
            self.temp_sound().event().write(event as i32);
            sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        }
        self.last_swim_wake_trigger_time_ms().write(sa_core::timer::TIME_MS.get());
    }
}

// ---- pass 2, batch 11 ----------------------------------------------------------------------------

use crate::bindings::sound_set_flags;
use sa_world::bindings::surface_55ead0 as surface_is_audio_water;

#[hook]
impl AePedAudioEntity {
    /// Bank 0x80 not in slot 0x20 -> loaded there, return. Otherwise the splash counter word +0x7E steps
    /// (past 4 -> 0) and is the sfx: the temp sound (+8) is initialised (slot 0x20, the ped's position,
    /// event volume, 1.0 x3, zeros), +0x28 = 0x3D70D845, `SetFlags(0x80, 1)`, registered with the ped
    /// (+0x94), requested. The sfx dword pushed by the original keeps the upper half of the event-volume
    /// table pointer unless the counter wrapped (reproduced).
    #[hook(addr = 0x4E26A0, conv = thiscall, name = "CAEPedAudioEntity::HandleSwimSplash", expect = "53 56 57 6A 20")]
    pub fn handle_swim_splash(self, event: u32) {
        if audio_hardware().is_sound_bank_loaded(0x80, 0x20) == 0 {
            audio_hardware().load_sound_bank(0x80, 0x20);
            return;
        }
        let table = AUDIO_EVENT_VOLUMES.get();
        let vol = event_volume(event);
        let c = (self.sfx_id().read() as u16).wrapping_add(1);
        let sfx = if (c as i16) > 4 {
            0
        } else {
            (table & 0xFFFF_0000) | c as u32
        };
        self.sfx_id().write(sfx as u16 as i16);
        let p = entity_pos(g(self.ped().bits().read() as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            0x20,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0,
            0,
            0,
        );
        self.temp_sound().speed_variance().write(f32::from_bits(0x3D70_D845));
        sound_set_flags(snd.into(), 0x80, 1);
        sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// Nothing when the ped's flags dword +0x46C has 0x200. Water surface (ped byte +0xBA, `IsAudioWater`):
    /// bank 0x80 must be in slot 0x20 (else loaded, return); sfx = `GetRandomNumberInRange(0, 4)`, play
    /// position 0x32, volume = event volume when > 0 else 0. Otherwise bank 0 must be in slot 0x29 (else
    /// loaded, return); sfx = 6 for event 0x3A else 0, play position 0. The temp sound (+8) is initialised
    /// (the ped's position, 1.0 x3, cycles 0, flags 0xA0, speed variance 0x3D70D845), registered with the
    /// ped and requested.
    #[hook(addr = 0x4E18E0, conv = thiscall, name = "CAEPedAudioEntity::HandleLandingEvent", expect = "53 55 56 57 8B F9")]
    pub fn handle_landing_event(self, event: u32) {
        let ped = Ped::from(g::<u8>(self.ped().bits().read() as usize));
        if ped.ped_flags().read().bits() & 0x200 != 0 {
            return;
        }
        let mut vol = event_volume(event);
        let (slot, sfx, play_pos) = if (surface_is_audio_water(g(0xB79538), ped.contact_surface().read() as u32) as u32) as u8 != 0
        {
            if audio_hardware().is_sound_bank_loaded(0x80, 0x20) == 0 {
                audio_hardware().load_sound_bank(0x80, 0x20);
                return;
            }
            let r = crate::common::ae_random_int(0, 4) as u32;
            if vol.partial_cmp(&ZERO.get()) != Some(core::cmp::Ordering::Greater) {
                vol = 0.0;
            }
            (0x20u32, r, 0x32u32)
        } else {
            if audio_hardware().is_sound_bank_loaded(0, 0x29) == 0 {
                audio_hardware().load_sound_bank(0, 0x29);
                return;
            }
            (0x29u32, if event == 0x3A { 6 } else { 0 }, 0u32)
        };
        let p = entity_pos(g(self.ped().bits().read() as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            slot,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0xA0,
            0x3D70_D845,
            play_pos,
        );
        sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// Nothing when the ped's flags dword +0x46C has 0x200. Volume = event volume + offset, then
    /// `GetRandomNumberInRange(-3, 3)` + volume (drawn before the bank check). Bank 0 must be in slot 0x29
    /// (else loaded, return). The temp sound (+8) is initialised (slot 0x29, sfx 7 for event 0x38 else 8,
    /// the ped's position, volume, 1.0, `speed`, 1.0, cycles 0, flags 0x80, variance 0x3D70D845, 0),
    /// registered with the ped and requested.
    #[hook(addr = 0x4E17E0, conv = thiscall, name = "CAEPedAudioEntity::HandleSkateEvent", expect = "53 56 57 8B F9")]
    pub fn handle_skate_event(self, event: u32, vol_offset: f32, speed: u32) {
        let ped: GPtr<u8> = g(self.ped().bits().read() as usize);
        if rd::<u32>(ped, 0x46C) & 0x200 != 0 {
            return;
        }
        let vol = event_volume(event) + vol_offset;
        let r = crate::common::ae_random_int(-3, 3);
        let vol = r as f32 + vol;
        if audio_hardware().is_sound_bank_loaded(0, 0x29) == 0 {
            audio_hardware().load_sound_bank(0, 0x29);
            return;
        }
        let sfx = (event != 0x38) as u32 + 7;
        let p = entity_pos(g(self.ped().bits().read() as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            0x29,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            speed,
            FLT_ONE_BITS,
            0,
            0x80,
            0x3D70_D845,
            0,
        );
        sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

#[hook]
impl AeFireAudioEntity {
    /// A `CAESound` local (only its +8 physical pointer cleared, as the original; here the whole local
    /// starts zeroed, the original's other unwritten bytes are stack garbage copied by `RequestNewSound`)
    /// is initialised twice and requested: (slot 2, sfx 3, `posn`, event volume, 2.0, 0.75, 0.6, 0, flags
    /// 4, 0, 0) with event 3 and +0x20 = 0x3D75C290 -> +0x7C; then (slot 0, sfx 0, volume + [0x858BA4],
    /// 2.0, 1.78, 0.6, 0, 4, 0, 0) with event 4 -> +0x80; the local is destroyed. The SEH frame is not
    /// reproduced.
    #[hook(addr = 0x4DD270, conv = thiscall, name = "CAEFireAudioEntity::PlayWaterSounds", expect = "6A FF 68 18 BF 83 00", peek = 0x80)]
    pub fn play_water_sounds(self, event: u32, posn: u32) {
        // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
        let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4DD270, -0x80);
        let snd = AeSound::from(GPtr::from_raw(buf.as_mut_ptr()).cast::<u8>());
        snd.physical_entity().clear();
        let vol = event_volume(event);
        let p = Vector::from(g::<u8>(posn as usize));
        let me = self.ptr().addr() as u32;
        sound_initialise(
            snd.into(),
            2,
            3,
            me,
            p.x().read().to_bits(),
            p.y().read().to_bits(),
            p.z().read().to_bits(),
            vol.to_bits(),
            0x4000_0000,
            0x3F40_0000,
            0x3F19_999A,
            0,
            4,
            0,
            0,
        );
        snd.event().write(3);
        snd.speed_variance().write(f32::from_bits(0x3D75_C290));
        let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        let vol2 = vol + TWENTY.get();
        self.sound_left().bits().write(r);
        sound_initialise(
            snd.into(),
            0,
            0,
            me,
            p.x().read().to_bits(),
            p.y().read().to_bits(),
            p.z().read().to_bits(),
            vol2.to_bits(),
            0x4000_0000,
            0x3FE3_D70A,
            0x3F19_999A,
            0,
            4,
            0,
            0,
        );
        snd.speed_variance().write(f32::from_bits(0x3D75_C290));
        snd.event().write(4);
        let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        self.sound_right().bits().write(r);
        sound_destructor(snd.into());
    }
}

// ---- pass 3: collision ---------------------------------------------------------------------------

#[hook]
impl AeCollisionAudioEntity {
    /// Scans the 300 entries (0x14 bytes from +0x208) for the pair in either order; a match in state 2
    /// stops the scan with `*out` = its index and AL = 2; a match in another state only sets AL to that
    /// state (the scan goes on). No state-2 match: `*out` = 300, AL = the last matching entry's state (0
    /// when none). The surfaces are unused.
    #[hook(addr = 0x4DA830, conv = thiscall, name = "CAECollisionAudioEntity::GetCollisionSoundStatus", expect = "8B 54 24 04 53")]
    pub fn get_collision_sound_status(self, a: u32, b: u32, _s1: u32, _s2: u32, out: Vector) -> u8 {
        let mut al = 0u8;
        for i in 0..300u32 {
            let e = self.ptr().byte_add(0x208 + i as isize * 0x14);
            let (e0, e4) = (rd::<u32>(e, 0), rd::<u32>(e, 4));
            if (e0 == a && e4 == b) || (e0 == b && e4 == a) {
                al = rd::<u8>(e, 0x10);
                if al == 2 {
                    out.x().write(f32::from_bits(i));
                    return al;
                }
            }
        }
        out.x().write(f32::from_bits(300));
        al
    }
}

// ---- pass 3: vehicle -----------------------------------------------------------------------------

/// `SetFlags(4, 0)` + `StopSound` on the sound at `this + off` (when set), which is then cleared.
fn vehicle_stop_engine_sound(this: GPtr<u8>, off: isize) -> bool {
    let s = rd::<u32>(this, off);
    if s == 0 {
        return false;
    }
    sound_set_flags(g(s as usize), 4, 0);
    sound_stop_sound(g(rd::<u32>(this, off) as usize));
    wr::<u32>(this, off, 0);
    true
}

#[hook]
impl AeVehicleAudioEntity {
    /// When initialised (+0xA4): the 12 engine sounds (+0xE8, stride 8) and the four loop sounds
    /// +0x158/+0x160/+0x168/+0x170 get `SetFlags(4, 0)` + `StopSound` and are cleared (the loops' type
    /// words +0x156/+0x15C/+0x164/+0x16C = -1); skid and train-brake sounds stopped (`Play*Sound(-1, 1.0,
    /// -100.0)`); +0x178/+0x17C/+0x180 `StopSoundAndForget`; a player-driven (+0xA5) vehicle with radio
    /// type (+0x9B) 0, 2 or 3 stops the radio (`StopRadio(this+0x80, 0)`); its dummy bank slot (+0xE0)
    /// loses a reference when the slot (minus 7, 0..10) still holds its bank (+0xDC) and is reset to -1;
    /// +0xDC/+0xDE = -1, entity +4 = 0, +0xA9 = 0; then the player-driver (+0xA5: also `s_pPlayerDriver`
    /// 0xB6B990) or passenger (+0xA6) flag clears `s_pPlayerAttachedForRadio` /
    /// `s_pVehicleAudioSettingsForRadio`; +0xA7 = +0xA4 = 0.
    #[hook(addr = 0x4FB8C0, conv = thiscall, name = "CAEVehicleAudioEntity::Terminate", expect = "53 56 8B F1 8A 86 A4 00 00 00")]
    pub fn terminate(self) {
        if !self.is_initialized().read() {
            return;
        }
        for i in 0..12isize {
            vehicle_stop_engine_sound(self.into(), 0xE8 + i * 8);
        }
        self.play_skid_sound(0xFFFF_FFFF, FLT_ONE_BITS, 0xC2C8_0000);
        self.play_train_brake_sound(0xFFFF_FFFF, FLT_ONE_BITS, 0xC2C8_0000);
        for (snd, ty) in [
            (0x158isize, 0x156isize),
            (0x160, 0x15C),
            (0x168, 0x164),
            (0x170, 0x16C),
        ] {
            if vehicle_stop_engine_sound(self.into(), snd) {
                wr::<u16>(self.into(), ty, 0xFFFF);
            }
        }
        for off in [0x178isize, 0x17C, 0x180] {
            let s = rd::<u32>(self.into(), off);
            if s != 0 {
                sound_stop_and_forget(g(s as usize));
                wr::<u32>(self.into(), off, 0);
            }
        }
        if self.is_player_driver().read() {
            let rt = self.au_settings().radio_type().read() as i8;
            if rt == 0 || rt == 2 || rt == 3 {
                audio_engine().stop_radio(GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32 + 0x80) as usize)) as u32, 0);
            }
        }
        let slot = self.dummy_slot().read();
        if slot != 0xFFFF {
            let i = slot.wrapping_sub(7) as i16;
            if (0..10).contains(&i) && g::<u16>(0xB6B9A0 + i as usize * 4).read() == self.dummy_engine_bank().read() {
                let c = g::<i16>(0xB6B9A2 + i as usize * 4);
                let v = c.read();
                c.write(if v > 0 { v - 1 } else { 0 });
            }
            self.dummy_slot().write(0xFFFF);
        }
        let driver = self.is_player_driver().read_raw();
        self.dummy_engine_bank().write(0xFFFF);
        self.player_engine_bank().write(0xFFFF);
        self.entity().write(None);
        self.state().write(0);
        if driver != 0 {
            self.is_player_driver().write(false);
            PLAYER_DRIVER.set(0);
            PLAYER_ATTACHED_FOR_RADIO.set(0);
            VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(0);
        } else if self.is_player_passenger().read() {
            self.is_player_passenger().write(false);
            PLAYER_ATTACHED_FOR_RADIO.set(0);
            VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(0);
        }
        self.is_player_driver_about_to_exit().write(false);
        self.is_initialized().write(false);
    }
}

#[hook]
impl AeVehicleAudioEntity {
    /// A player-driven (+0xA5) vehicle with radio type (+0x9B) 0, 2 or 3 stops the radio, and
    /// `s_pPlayerAttachedForRadio` / `s_pVehicleAudioSettingsForRadio` are cleared (any radio type). Audio
    /// types (+0x80, signed) 0..9 except 7 cancel engine sounds 0..11 (the bytes' jump table). Then
    /// `PlaySkidSound(-1, 1.0, -100.0)`; the loop sounds +0x158/+0x160/ +0x168/+0x170 (type words = -1) and
    /// +0x178/+0x17C/+0x180 get `SetFlags(4, 0)` + `StopSound` and are cleared.
    #[hook(addr = 0x4FD0B0, conv = thiscall, name = "CAEVehicleAudioEntity::JustWreckedVehicle", expect = "53 56 8B F1 8A 86 A5 00 00 00")]
    pub fn just_wrecked_vehicle(self) {
        if self.is_player_driver().read() {
            let rt = self.au_settings().radio_type().read() as i8;
            if rt == 0 || rt == 2 || rt == 3 {
                audio_engine().stop_radio(GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32 + 0x80) as usize)) as u32, 0);
            }
            PLAYER_ATTACHED_FOR_RADIO.set(0);
            VEHICLE_AUDIO_SETTINGS_FOR_RADIO.set(0);
        }
        let ty = self.au_settings().vehicle_audio_type().read() as i8;
        if (0..=9).contains(&ty) && ty != 7 {
            for i in 0..12u32 {
                self.cancel_vehicle_engine_sound(i);
            }
        }
        self.play_skid_sound(0xFFFF_FFFF, FLT_ONE_BITS, 0xC2C8_0000);
        for (snd, ty) in [
            (0x158isize, 0x156isize),
            (0x160, 0x15C),
            (0x168, 0x164),
            (0x170, 0x16C),
        ] {
            if vehicle_stop_engine_sound(self.into(), snd) {
                wr::<u16>(self.into(), ty, 0xFFFF);
            }
        }
        for off in [0x178isize, 0x17C, 0x180] {
            vehicle_stop_engine_sound(self.into(), off);
        }
    }
}

// ---- pass 3: speech ------------------------------------------------------------------------------

/// Voice-name tables per audio ped type (20-byte names): [start, end).
const VOICE_NAME_TABLES: [(usize, usize); 5] = [
    (0x8AE6A8, 0x8AF6FC),
    (0x8BA0D8, 0x8BA470),
    (0x8BBD40, 0x8BBED0),
    (0x8BE1A8, 0x8BE5B8),
    (0x8C4120, 0x8C4288),
];

/// The inline `strcmp` of the bytes: equal (including the terminator).
fn cstr_eq(a: GPtr<u8>, b: GPtr<u8>) -> bool {
    let mut i = 0isize;
    loop {
        let c = rd::<u8>(a, i);
        if c != rd::<u8>(b, i) {
            return false;
        }
        if c == 0 {
            return true;
        }
        i += 1;
    }
}

/// `CAEPedSpeechAudioEntity::GetVoice(const char* name, int16 type)` (0x4E3CD0, static cdecl): AX = the
/// index of `name` in the type's voice-name table (types 0..4, the bytes' jump table), else -1.
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn speech_get_voice(name: GPtr<u8>, ty: u32) -> u16 {
    let t = ty as u16 as i16 as i32 as u32;
    if t > 4 {
        return 0xFFFF;
    }
    let (start, end) = VOICE_NAME_TABLES[t as usize];
    let mut p = start;
    let mut i = 0u16;
    while p < end {
        if cstr_eq(name, g(p)) {
            return i;
        }
        p += 20;
        i = i.wrapping_add(1);
    }
    0xFFFF
}

// ---- pass 3: collision (2) -----------------------------------------------------------------------

/// `ReportObjectDestruction` jump-table index bytes (0x4DADAC in `.text`, 0x85 entries for surfaces
/// 0x2A..0xAE): 0 = random glass sfx 0x29..0x2C, 1 = sfx 0xB, 2 = nothing.
const OBJECT_DESTRUCTION_INDEX: [u8; 0x85] = [
    0, 2, 2, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 0, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2,
    2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 0, 0, 0,
];

#[hook]
impl AeCollisionAudioEntity {
    /// Nothing for a null entity. Model 0x158 uses surface 0x2D. The model in the word at 0x8CD6F4 plays
    /// two temp sounds (+8): (slot 2, sfx 0x38, event-0x7D volume, 1.5, 0.75, 1.0, zeros), then (slot 2,
    /// sfx `GetRandomNumberInRange(0xF, 0x12)`, event-0x80 volume, 1.5, 0.56, 1.0, zeros) with +0x24 = 0,
    /// +0x18 = (float)(uint32)(now + 600), event +0x14 = 0x80, flags word +0x5E = 4. Other models take the
    /// surface of their collision data's first sphere (+8 -> +0x10), box (+0xC -> +0x18) or triangle (+0x18
    /// -> +6); no col data / none of them -> nothing. Surfaces mapped by the bytes' jump table play (slot
    /// 2, sfx, event-0x74 volume, 2.0, 1.0, 1.0, 0, 0, 0x3D70D845, 0) at the entity's position.
    #[hook(addr = 0x4DAB60, conv = thiscall, name = "CAECollisionAudioEntity::ReportObjectDestruction", expect = "53 8B 5C 24 08")]
    pub fn report_object_destruction(self, entity: u32) {
        if entity == 0 {
            return;
        }
        let ent: GPtr<u8> = g(entity as usize);
        let me = self.ptr().addr() as u32;
        let snd = self.temp_sound();
        let model = rd::<u16>(ent, 0x22);
        let surface: u8 = if model == 0x158 {
            0x2D
        } else if model as i16 as i32 == MI_GRASSHOUSE.get() as i32 {
            let p = entity_pos(ent);
            let vol = event_volume(0x7D);
            sound_initialise(
                snd.into(),
                2,
                0x38,
                me,
                p[0],
                p[1],
                p[2],
                vol.to_bits(),
                0x3FC0_0000,
                0x3F40_0000,
                FLT_ONE_BITS,
                0,
                0,
                0,
                0,
            );
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
            let p = entity_pos(ent);
            let r = crate::common::ae_random_int(0xF, 0x12) as u32;
            let vol = event_volume(0x80);
            sound_initialise(
                snd.into(),
                2,
                r,
                me,
                p[0],
                p[1],
                p[2],
                vol.to_bits(),
                0x3FC0_0000,
                0x3F0F_5C29,
                FLT_ONE_BITS,
                0,
                0,
                0,
                0,
            );
            self.temp_sound().speed().write(0.0);
            let t = sa_core::timer::TIME_MS.get().wrapping_add(600);
            self.temp_sound().client_variable().write(t as f32);
            self.temp_sound().event().write(0x80);
            self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(4));
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
            return;
        } else {
            let mi = g::<u32>(
                (MODEL_INFO_PTRS as u32).wrapping_add((model as i16 as i32 as u32).wrapping_mul(4)) as usize,
            )
            .read();
            let col = rd::<u32>(g(mi as usize), 0x14);
            let data = rd::<u32>(g(col as usize), 0x2C);
            if data == 0 {
                return;
            }
            let d = AeSoundManager::from(g::<u8>(data as usize));
            if (d.num_allocated_physical_channels().read() as i16) > 0 {
                rd::<u8>(g(d.virtually_playing_sound_list().at(0).audio_entity().bits().read() as usize), 0x10)
            } else if d.audio_hardware_handle().read() > 0 {
                rd::<u8>(g(d.virtually_playing_sound_list().at(0).physical_entity().bits().read() as usize), 0x18)
            } else if (d.virtually_playing_sound_list().at(0).bank_slot().read() as i16) > 0 {
                rd::<u8>(g(d.virtually_playing_sound_list().at(0).volume().read().to_bits() as usize), 6)
            } else {
                return;
            }
        };
        let idx = (surface as u32).wrapping_sub(0x2A);
        if idx > 0x84 {
            return;
        }
        let sfx = match OBJECT_DESTRUCTION_INDEX[idx as usize] {
            0 => {
                let r = crate::common::ae_random_int(0x29, 0x2C);
                if (r as i16) < 0 {
                    return;
                }
                r as u32
            }
            1 => 0xB,
            _ => return,
        };
        let vol = event_volume(0x74);
        let p = entity_pos(ent);
        sound_initialise(
            snd.into(),
            2,
            sfx,
            me,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            0x4000_0000,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0,
            0x3D70_D845,
            0,
        );
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

// ---- pass 3: ped (2) -----------------------------------------------------------------------------

/// `HandlePedSwing` weapon-type jump-table index bytes (0x4E1C7C in `.text`, types 0..0x2D).
const PED_SWING_WEAPON_INDEX: [u8; 0x2e] = [
    0, 0, 1, 2, 3, 4, 4, 2, 3, 0, 5, 5, 5, 5, 0, 1, 0, 0, 0, 6, 6, 6, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 6, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

#[hook]
impl AePedAudioEntity {
    /// Bank 0x8F must be in slot 5 (else loaded unless the loading tune plays; return). From the ped's
    /// current weapon type (`ped + 0x5A0 + slot(+0x718) * 0x1C`, types 0..0x2D through the bytes' table):
    /// sfx / volume offset / speed = 0x57 / -6 / 0.84, 0x2F / 0 / 1, 0x56 / 0 / 0.84, 0x58 / -3 / 1, 0x56 /
    /// 0 / 0.67, 0x56 / -6 / 0.84, or none (sfx -1). `animSfx` 0x40..0x42 forces 0x57 / -6 / 0.84,
    /// 0x43..0x44 0x57 / -2 / 0.84; otherwise no sfx -> nothing. The temp sound (+8): (slot 5, sfx, the
    /// ped's position, event volume + offset, 1.0, speed, 1.0, 0, flags 0x80, 0.04, 0), registered with the
    /// ped; a non-zero delay gives +0x28 = +0x24 = 0, +0x18 = (float)(uint32)(now + delay), event +0x14,
    /// `SetFlags(4, 1)`; then requested.
    #[hook(addr = 0x4E1A40, conv = thiscall, name = "CAEPedAudioEntity::HandlePedSwing", expect = "83 EC 08 53 55")]
    pub fn handle_ped_swing(self, event: u32, anim_sfx: u32, delay: u32) {
        let ped = self.ped().bits().read();
        let slot = rd::<u8>(g(ped as usize), 0x718) as i8 as i32;
        let weapon = (slot.wrapping_mul(0x1C) as u32)
            .wrapping_add(ped)
            .wrapping_add(0x5A0);
        if weapon == 0 {
            return;
        }
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        const SPEED_084: u32 = 0x3F57_0A3D;
        let ev_vol = event_volume(event);
        let wtype = g::<u32>(weapon as usize).read();
        let mut sfx: u32 = 0xFFFF_FFFF;
        let mut offset: f32 = 0.0;
        let mut speed: u32 = FLT_ONE_BITS;
        if wtype <= 0x2D {
            match PED_SWING_WEAPON_INDEX[wtype as usize] {
                0 => (sfx, offset, speed) = (0x57, MINUS_SIX_AT_85A5C0.get(), SPEED_084),
                1 => sfx = 0x2F,
                2 => (sfx, speed) = (0x56, SPEED_084),
                3 => (sfx, offset) = (0x58, MINUS_THREE.get()),
                4 => (sfx, speed) = (0x56, 0x3F2B_851F),
                5 => (sfx, offset, speed) = (0x56, MINUS_SIX_AT_85A5C0.get(), SPEED_084),
                _ => {}
            }
        }
        match anim_sfx.wrapping_sub(0x40) {
            0..=2 => (sfx, offset, speed) = (0x57, MINUS_SIX_AT_85A5C0.get(), SPEED_084),
            3 | 4 => (sfx, offset, speed) = (0x57, MINUS_TWO.get(), SPEED_084),
            _ => {
                if (sfx as i16) < 0 {
                    return;
                }
            }
        }
        let p = entity_pos(g(self.ped().bits().read() as usize));
        let vol = ev_vol + offset;
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            speed,
            FLT_ONE_BITS,
            0,
            0x80,
            0x3D23_D70A,
            0,
        );
        sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
        if delay != 0 {
            self.temp_sound().speed_variance().write(0.0);
            self.temp_sound().speed().write(0.0);
            let t = sa_core::timer::TIME_MS.get().wrapping_add(delay);
            self.temp_sound().client_variable().write(t as f32);
            self.temp_sound().event().write(event as i32);
            sound_set_flags(snd.into(), 4, 1);
        }
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// For the sounds +0xA0, +0x9C, +0xA4: position -1 clears the pointer, otherwise the sound follows the
    /// ped (+0x94, when set). +0x150: position -1 clears it, otherwise nothing. Other sounds with position
    /// >= 0, by event (+0xC, the bytes' table): 0x3C..0x49 -> once `now >= ftol(sound+0x10)`, speed +0x1C =
    /// 1.0; 0x4C -> volume (+0x14) follows the event volume: after `this+0x80 + 100` ms fading down by
    /// [0x858CC8] towards event volume - [0x858BA4] (at or below it, or unordered: `StopSoundAndForget` and
    /// +0x80 = 0), before that fading up by the same step to the event volume.
    #[hook(addr = 0x4E1180, conv = thiscall, name = "CAEPedAudioEntity::UpdateParameters", expect = "56 8B F1 8B 86 A0 00 00 00")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        let pos = pos as u16 as i16;
        let s = AeSound::from(g::<u8>(sound as usize));
        for off in [0xA0isize, 0x9C, 0xA4] {
            if sound == rd::<u32>(self.into(), off) {
                if pos == -1 {
                    wr::<u32>(self.into(), off, 0);
                    return;
                }
                let ped = self.ped().bits().read();
                if ped != 0 {
                    let p = entity_pos(g(ped as usize));
                    sound_set_position(s.ptr().addr() as u32, p[0], p[1], p[2]);
                }
                return;
            }
        }
        if sound == self.field_150().bits().read() {
            if pos == -1 {
                self.field_150().write(None);
            }
            return;
        }
        if pos < 0 {
            return;
        }
        let ev = (s.event().read() as u32).wrapping_sub(0x3C);
        if ev <= 0xD {
            let t = crate::common::ftol32(crate::common::x(s.client_variable().read())) as u32;
            if sa_core::timer::TIME_MS.get() >= t {
                s.speed().write(f32::from_bits(FLT_ONE_BITS));
            }
            return;
        }
        if ev != 0x10 {
            return;
        }
        let mut target = event_volume(0x4C);
        let now = sa_core::timer::TIME_MS.get();
        let step = THREE_FIFTHS.get();
        if now > self.last_swim_wake_trigger_time_ms().read().wrapping_add(100) {
            target -= TWENTY.get();
            let v = s.volume().read();
            if v > target {
                let n = v - step;
                s.volume().write(if n > target { n } else { target });
            } else {
                sound_stop_and_forget(s.into());
                self.last_swim_wake_trigger_time_ms().write(0);
            }
        } else {
            let v = s.volume().read();
            if v < target {
                let n = v + step;
                s.volume().write(if n < target { n } else { target });
            }
        }
    }
}

// ---- pass 3: global weapon -----------------------------------------------------------------------

#[hook]
impl AeGlobalWeaponAudioEntity {
    /// Only types 0x13..0x14. The variation byte +0xA4 = (signed +1) % 3. Bank 0x8F must be in slot 5 (else
    /// loaded unless the loading tune plays; return): temp sound (+8) (slot 5, sfx 0x44, the physical's
    /// position, event volume - [0x859000], 3.0, speed = dword [0x8AE5AC + v*4], 1.0, 0, flags 0x80, 0.02,
    /// 0), registered with the physical, requested. Bank 0x8A must be in slot 0x13 (else loaded; return):
    /// (slot 0x13, sfx 0x1A, position re-read, event volume, 3.0, speed * [0x8595F0], 1.0, 0, 0x80, 0.02,
    /// 0), registered, requested.
    #[hook(addr = 0x4DF060, conv = thiscall, name = "CAEGlobalWeaponAudioEntity::ProjectileFire", expect = "8B 44 24 0C 53")]
    pub fn projectile_fire(self, ty: u32, physical: u32, event: u32) {
        let vol = event_volume(event);
        if !(0x13..=0x14).contains(&(ty as i32)) {
            return;
        }
        let v = (((self.frequency_variation().read() as u8) as i8 as i32 + 1) % 3) as i8;
        self.frequency_variation().write(v as u8 as i8);
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let phys: GPtr<u8> = g(physical as usize);
        let me = self.ptr().addr() as u32;
        let snd = self.temp_sound();
        let speed_at = (0x8AE5ACi32 + v as i32 * 4) as u32 as usize;
        let p = entity_pos(phys);
        let vol1 = vol - EIGHT.get();
        let speed = g::<u32>(speed_at).read();
        sound_initialise(
            snd.into(),
            5,
            0x44,
            me,
            p[0],
            p[1],
            p[2],
            vol1.to_bits(),
            0x4040_0000,
            speed,
            FLT_ONE_BITS,
            0,
            0x80,
            0x3CA3_D70A,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        if audio_hardware().is_sound_bank_loaded(0x8A, 0x13) == 0 {
            audio_hardware().load_sound_bank(0x8A, 0x13);
            return;
        }
        let p = entity_pos(phys);
        let speed2 = g::<f32>(speed_at).read() * ONE_AND_A_QUARTER.get();
        sound_initialise(
            snd.into(),
            0x13,
            0x1A,
            me,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            0x4040_0000,
            speed2.to_bits(),
            FLT_ONE_BITS,
            0,
            0x80,
            0x3CA3_D70A,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

// ---- pass 3: water cannon ------------------------------------------------------------------------


#[hook]
impl AeWaterCannonAudioEntity {
    /// When initialised (+0x7C) with bank 0x3B in slot 0 and bank 0x27 in slot 2: "on" = the cannon's (+4)
    /// active byte for its current index (word +4, `cannon + idx + 0x30C`) and its non-zero first dword;
    /// `UpdateGenericWaterCannonSound` four times: (on, 0, 0, 0, [0x8CC27C], [0x8CC278], cannon pos[idx]
    /// (+0xC + idx*12), [0x8CC280]), (on, 1, 2, 3, [0x8CC288], [0x8CC284], same pos, [0x8CC28C]), (+0x7D,
    /// 2, 2, 3, [0x8CC294], [0x8CC290], +0x80 pos, [0x8CC298]), (+0x7D, 3, 2, 3, [0x8CC294] * [0x858B8C],
    /// [0x8CC290] - [0x858B44], +0x80 pos, [0x8CC298]). The "on" dword of the first two calls is the
    /// original's `push ecx` slot with only its low byte written: `(this & ~0xFF) | on` (reproduced).
    #[hook(addr = 0x5030D0, conv = thiscall, name = "CAEWaterCannonAudioEntity::Service", expect = "51 53 56 8B F1")]
    pub fn service(self) {
        let cannon: GPtr<u8> = g(self.entity().bits().read() as usize);
        if !self.initialized().read()
            || audio_hardware().is_sound_bank_loaded(0x3B, 0) == 0
            || audio_hardware().is_sound_bank_loaded(0x27, 2) == 0
        {
            return;
        }
        let idx = rd::<i16>(cannon, 4) as isize;
        let on = (rd::<u8>(cannon, idx + 0x30C) != 0 && rd::<u32>(cannon, 0) != 0) as u32;
        let on = (self.ptr().addr() as u32 & !0xFF) | on;
        let p = Vector::from(cannon.byte_add(0xC + idx * 12));
        let pv = [p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits()];
        self.update_generic_water_cannon_sound(on, 0, 0, 0, ONE_POINT_SEVEN_EIGHT.get().to_bits(), SIX_8CC278.get().to_bits(), pv[0], pv[1], pv[2], TWO_8CC280.get().to_bits());
        let idx = rd::<i16>(cannon, 4) as isize;
        let p = Vector::from(cannon.byte_add((idx + 1) * 12));
        let pv = [p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits()];
        self.update_generic_water_cannon_sound(on, 1, 2, 3, HALF_8CC288.get().to_bits(), MINUS_NINE_8CC284.get().to_bits(), pv[0], pv[1], pv[2], TWO_8CC28C.get().to_bits());
        let pv = [
            self.posn().x().read().to_bits(),
            self.posn().y().read().to_bits(),
            self.posn().z().read().to_bits(),
        ];
        self.update_generic_water_cannon_sound(self.splash_info_enabled().read_raw() as u32, 2, 2, 3, ONE_8CC294.get().to_bits(), MINUS_THREE_8CC290.get().to_bits(), pv[0], pv[1], pv[2], TWO_8CC298.get().to_bits());
        let pv = [
            self.posn().x().read().to_bits(),
            self.posn().y().read().to_bits(),
            self.posn().z().read().to_bits(),
        ];
        let b = MINUS_THREE_8CC290.get() - SIX.get();
        let a = ONE_8CC294.get() * HALF.get();
        self.update_generic_water_cannon_sound(self.splash_info_enabled().read_raw() as u32, 3, 2, 3, a.to_bits(), b.to_bits(), pv[0], pv[1], pv[2], TWO_8CC298.get().to_bits());
    }
}

// ---- pass 3: speech (2) --------------------------------------------------------------------------

orig! {
    /// `CAEPedSpeechAudioEntity::IsGlobalContextImportantForInterupting(int16)` (0x4E4600, `ret 4`,
    /// ECX/EDX preserved; unhooked)
    fn speech_is_important_for_interupting(ctx: u32) -> u8 = stdcall 0x4E4600 => unported;
}

/// `CAEPedSpeechAudioEntity::CanWePlayGlobalSpeechContext(int16 gCtx)` (0x4E5F10): AX = a speech slot or
/// -1. In a ped conversation (0xB613FD), for a context that is not "important for interrupting" and not
/// in 0x154..0x166, conversation ped 1 (0xB61410) uses slot word 0xB61408, ped 2 (0xB6140C) slot word
/// 0xB61404; else in a player conversation (0xB613FC) with the same context tests, the player
/// conversation ped (0xB61400) uses 0xB61408 (peds compared as `ped + 0x294 == this`). A chosen slot
/// (!= -1) is returned when its status is 4, else -1. Otherwise the round-robin free slot from
/// `s_NextSpeechSlot` (none: -1; `s_NextSpeechSlot` = (slot + 1) % 5), refused (-1) while `now` is below
/// the context's next play time (contexts 0x154..0x166: the dword `this + 0xB4 + (ctx - 0x154) * 4`,
/// other 0..0x167: `gGlobalSpeechContextNextPlayTime[ctx]`). Return u16: callers use AX only (the
/// original's upper EAX is path-dependent).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn speech_can_we_play_global_speech_context(this: GPtr<u8>, ctx: u32) -> u16 {
    let c = ctx as u16 as i16;
    let me = this.addr() as u32;
    let slot1 = CONVERSATION_PED_SLOT1.get();
    let not_scripted = !(c > 0x153 && c < 0x167);
    let mut chosen: u16 = 0xFFFF;
    let mut test = false;
    if PED_CONVERSATION_HAPPENING.get() != 0 && speech_is_important_for_interupting(ctx) == 0 && not_scripted {
        if me == CONVERSATION_PED1.get().wrapping_add(0x294) {
            chosen = slot1;
            test = chosen != 0xFFFF;
        } else if me == CONVERSATION_PED2.get().wrapping_add(0x294) {
            chosen = CONVERSATION_PED_SLOT2.get();
            test = chosen != 0xFFFF;
        }
    }
    if !test {
        if PLAYER_CONVERSATION_HAPPENING.get() == 0 || speech_is_important_for_interupting(ctx) != 0 || !not_scripted {
            return speech_free_slot_for_context(this, c);
        }
        if me == PLAYER_CONVERSATION_PED.get().wrapping_add(0x294) {
            chosen = slot1;
        }
        if chosen == 0xFFFF {
            return speech_free_slot_for_context(this, c);
        }
    }
    if rd::<u16>(speech_slot(chosen as i16), 0) == 4 {
        chosen
    } else {
        0xFFFF
    }
}

/// The round-robin tail of `CanWePlayGlobalSpeechContext` (0x4E5FC4..).
fn speech_free_slot_for_context(this: GPtr<u8>, c: i16) -> u16 {
    let next = NEXT_SPEECH_SLOT.ptr().cast::<i16>().read() as i32;
    let mut found: Option<i16> = None;
    for k in 0..5i32 {
        let s = ((k + next) % 5) as i16;
        if rd::<u16>(speech_slot(s), 0) == 0 {
            found = Some(s);
            break;
        }
    }
    let Some(s) = found else {
        return 0xFFFF;
    };
    NEXT_SPEECH_SLOT.set(((s as i32 + 1) % 5) as u16);
    if (0..0x168).contains(&c) {
        let t = if c > 0x153 && c < 0x167 {
            rd::<u32>(this, 0xB4 + (c as isize - 0x154) * 4)
        } else {
            g::<u32>(0xB61670 + c as usize * 4).read()
        };
        if sa_core::timer::TIME_MS.get() < t {
            return 0xFFFF;
        }
    }
    s as u16
}

use sa_world::bindings::get_stat_value as stats_get_stat_value;

/// `(stat 0x15 - stat 0x17) * [0x858CDC]` as the bytes compute it (two `GetStatValue` calls).
fn speech_stat_mood() -> f32 {
    let a = stats_get_stat_value(0x15) as f32;
    let b = stats_get_stat_value(0x17) as f32;
    (a - b) * ONE_THOUSANDTH.get()
}

/// The stat-scaled offset of `GetSpeechContextVolumeOffset`: the mood value clamped to [-1, 1] (with
/// the bytes' re-evaluations: up to three pairs of `GetStatValue` calls; unordered values pass), then
/// `((r + 1.0) * 0.5) * (top - base) + base`.
fn speech_stat_volume_offset(top: usize, base: usize) -> f32 {
    let one = ONE.get();
    let minus_one = MINUS_ONE.get();
    let r = if speech_stat_mood() > one {
        if speech_stat_mood() > one {
            one
        } else {
            speech_stat_mood()
        }
    } else if minus_one > speech_stat_mood() {
        minus_one
    } else if speech_stat_mood() > one {
        one
    } else {
        speech_stat_mood()
    };
    let base_v = g::<f32>(base).read();
    ((r + 1.0) * 0.5) * (g::<f32>(top).read() - base_v) + base_v
}

#[hook]
impl AePedSpeechAudioEntity {
    /// Context 0x151 -> [0x8C8128], 0x152 -> [0x8C8130], 0x162 -> stat offset (0xB61C14, 0x8C8120), 0x163
    /// -> stat offset (0xB61C18, 0x8C8124), 0x165 -> [0x8C812C], others 0.0 (the bytes' jump table). All
    /// arithmetic is single precision (24-bit PC; the double constants 1.0 and 0.5 are exact).
    #[hook(addr = 0x4E4AE0, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetSpeechContextVolumeOffset", expect = "0F BF 44 24 04")]
    pub fn get_speech_context_volume_offset(self, ctx: u32) -> crate::common::X87 {
        let v = match ctx as u16 as i16 {
            0x151 => MINUS_SIX_8C8128.get(),
            0x152 => MINUS_TWELVE.get(),
            0x162 => speech_stat_volume_offset(0xB61C14, 0x8C8120),
            0x163 => speech_stat_volume_offset(0xB61C18, 0x8C8124),
            0x165 => THREE_8C812C.get(),
            _ => ZERO.get(),
        };
        crate::common::x(v)
    }
}

orig! {
    /// `CAEPedSpeechAudioEntity::IsGlobalContextPain(int16)` (0x4E44F0, `ret 4`, unhooked)
    fn speech_is_global_context_pain(ctx: u32) -> u8 = stdcall 0x4E44F0 => unported;
    /// `CAEPedSpeechAudioEntity::GetCurrentCJMood()` (0x4E53B0, static)
    fn speech_get_current_cj_mood() -> u32 = cdecl 0x4E53B0 => unported;
    impl AePedSpeechAudioEntity {
        pub fn get_next_mood_to_use(self, mood: u32) -> u32 = thiscall 0x4E4700 => unported;
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// -1 (AX) unless `gCtx` is in 0..0x168 and the ped type word (+0x92) in 0..6 and the specific context
    /// (`GetSpecificSpeechContext`) >= 0, which is stored to `*outSpecific`. Pain contexts use the 0x8C64AC
    /// bank / 0x8C64B8 range tables (column 0 for type 2, else 1 + (+0x96 == 0)); otherwise per type (the
    /// bytes' jump table) the voice (+0x94) row: 0 bytes 0x8AF8A8 (spec <= 0x67, end byte 0xFF = none), 1
    /// words 0x8BA4D0 (<= 0x22), 2 words 0x8BBEF8 (<= 0x6F; CJ: the mood's voice, walking
    /// `GetNextMoodToUse` until a row exists or the mood is 5), 3 words 0x8BE620 (<= 0x70), 4 words
    /// 0x8C42B0 (<= 0x78), with the bank word (+0xA6) from the type's bank table. A range [first, last]
    /// gives up to 20 candidates `first + (r + i) % (last - first + 1)` (r = `GetRandomNumberInRange(0,
    /// last - first)`), stored to +0xA4 in turn; the first candidate not in the phrase memory (150 entries
    /// at 0xB61418: sound, bank) is kept; when all are remembered, the oldest one (largest memory index) is
    /// used. The memory shifts down one entry and entry 0 = (+0xA4, +0xA6). EAX = +0xA4 (zero-extended) -
    /// first. The original also writes its own argument slots (limit and counter), not reproduced; a range
    /// of zero candidates would read an uninitialised local in the original.
    #[hook(addr = 0x4E5920, conv = thiscall, name = "CAEPedSpeechAudioEntity::GetSoundAndBankIDs", expect = "83 EC 5C 53 8B 5C 24 64")]
    pub fn get_sound_and_bank_i_ds(self, ctx: u32, out: GPtr<u8>) -> u32 {
        const NONE: u32 = 0xFFFF;
        let c = ctx as u16 as i16;
        if !(0..0x168).contains(&c) {
            return NONE;
        }
        let ty = self.ped_audio_type().read();
        if !(0..6).contains(&(ty as i16)) {
            return NONE;
        }
        let spec = AePedSpeechAudioEntity::get_specific_speech_context(ctx, ty as u32) as i16;
        if spec < 0 {
            return NONE;
        }
        wr::<u16>(out, 0, spec as u16);
        let s = spec as i32;
        let voice = || (self.voice_id().read() as i16) as i32;
        let w = |a: i32| g::<u16>(a as u32 as usize).read();
        let (first, last): (u16, u16);
        if speech_is_global_context_pain(ctx) != 0 {
            let sel: i32 = if self.ped_audio_type().read() == 2 {
                0
            } else {
                (self.is_female().read() as u16 == 0) as i32 + 1
            };
            self.bank_id().write(w(0x8C64AC + sel * 2));
            let idx = (s * 3 + sel) * 4;
            first = w(0x8C64B8 + idx);
            last = w(0x8C64BA + idx);
            if first == 0xFFFF {
                return NONE;
            }
        } else {
            match self.ped_audio_type().read() as i16 {
                0 => {
                    if spec > 0x67 {
                        return NONE;
                    }
                    let v = voice();
                    self.bank_id().write(w(0x8AF700 + v * 2));
                    let idx = (s * 0xD1 + v) * 2;
                    first = g::<u8>((0x8AF8A8 + idx) as u32 as usize).read() as u16;
                    last = g::<u8>((0x8AF8A9 + idx) as u32 as usize).read() as u16;
                    if first == 0xFF {
                        return NONE;
                    }
                }
                1 => {
                    if spec > 0x22 {
                        return NONE;
                    }
                    let v = voice();
                    self.bank_id().write(w(0x8BA470 + v * 2));
                    let idx = (s * 0x2E + v) * 4;
                    first = w(0x8BA4D0 + idx);
                    last = w(0x8BA4D2 + idx);
                    if first == 0xFFFF {
                        return NONE;
                    }
                }
                2 => {
                    if spec > 0x6F {
                        return NONE;
                    }
                    let mut mood = speech_get_current_cj_mood();
                    let mut v = self.get_voice_for_mood(mood) as u16 as i16 as i32;
                    if mood as u16 != 5 {
                        loop {
                            if w(0x8BBEF8 + (v + s * 20) * 4) != 0xFFFF {
                                break;
                            }
                            mood = self.get_next_mood_to_use(mood);
                            v = self.get_voice_for_mood(mood) as u16 as i16 as i32;
                            if mood as u16 == 5 {
                                break;
                            }
                        }
                    }
                    self.bank_id().write(w(0x8BBED0 + v * 2));
                    let idx = (v + s * 20) * 4;
                    first = w(0x8BBEF8 + idx);
                    last = w(0x8BBEFA + idx);
                    if first == 0xFFFF {
                        return NONE;
                    }
                }
                3 => {
                    if spec > 0x70 {
                        return NONE;
                    }
                    let v = voice();
                    self.bank_id().write(w(0x8BE5B8 + v * 2));
                    let idx = (s * 0x34 + v) * 4;
                    first = w(0x8BE620 + idx);
                    last = w(0x8BE622 + idx);
                    if first == 0xFFFF {
                        return NONE;
                    }
                }
                4 => {
                    if spec > 0x78 {
                        return NONE;
                    }
                    let v = voice();
                    self.bank_id().write(w(0x8C4288 + v * 2));
                    let idx = (v + s * 18) * 4;
                    first = w(0x8C42B0 + idx);
                    last = w(0x8C42B2 + idx);
                    if first == 0xFFFF {
                        return NONE;
                    }
                }
                _ => return NONE,
            }
        }
        let first_i = first as i16 as i32;
        let n = (last as i16 as i32).wrapping_sub(first_i);
        let r = crate::common::ae_random_int(0, n);
        let count = n.wrapping_add(1);
        let limit: i32 = if count < 0x14 { count } else { 0x14 };
        let mut cand = [(0u16, 0u16); 20];
        let mut i: i16 = 0;
        let mut dx: i16 = 0;
        let memory = |k: i16| -> GPtr<u8> { g(0xB61418 + k as usize * 4) };
        if (limit as i16) > 0 {
            loop {
                if dx == 0x96 {
                    break;
                }
                let sum = (r as i16 as i32).wrapping_add(i as i32);
                let snd = (sum.wrapping_rem(count)).wrapping_add(first_i) as u16;
                self.sound_id().write(snd as i16);
                cand[i as usize].0 = snd;
                dx = 0;
                while dx < 0x96 {
                    let m = memory(dx);
                    if rd::<u16>(m, 0) == snd && rd::<u16>(m, 2) == self.bank_id().read() {
                        cand[i as usize].1 = dx as u16;
                        break;
                    }
                    dx += 1;
                }
                i += 1;
                if i >= limit as i16 {
                    break;
                }
            }
        }
        if i == limit as i16 && dx != 0x96 {
            let mut best = cand[0].0;
            let mut best_idx: i16 = 0;
            let n = if (limit as i16) > 0 { limit as u16 } else { 0 };
            for k in 0..n {
                let (snd, idx) = cand[k as usize];
                if (idx as i16) > best_idx {
                    best = snd;
                    best_idx = idx as i16;
                }
            }
            self.sound_id().write(best as i16);
        }
        for k in (1..=0x95i16).rev() {
            let src = memory(k - 1);
            let dst = memory(k);
            wr::<u16>(dst, 0, rd::<u16>(src, 0));
            wr::<u16>(dst, 2, rd::<u16>(src, 2));
        }
        wr::<u16>(memory(0), 0, self.sound_id().read() as u16);
        wr::<u16>(memory(0), 2, self.bank_id().read());
        ((self.sound_id().read() as u16) as u32).wrapping_sub(first_i as u32)
    }
}

use crate::bindings::ae_find_vehicle_of_player;
use sa_ped::bindings::ped_is_alive;
use sa_stream::bindings::streaming_is_very_busy;
use sa_world::bindings::vector_magnitude_sqr as vector_magnitude_sqr_st0;
use crate::bindings::ae_resolve_probability as ae_resolve_probability_bits;
use sa_world::bindings::vector_sub;
orig! {
    /// `CAEPedSpeechAudioEntity::CanWePlayGlobalSpeechContext(int16)` (0x4E5F10)
    fn speech_can_we_play_global_speech_context_call(this: GPtr<u8>, ctx: u32) -> u16 = thiscall 0x4E5F10 => speech_can_we_play_global_speech_context;
    /// `CAEPedSpeechAudioEntity::GetSpeechContextVolumeOffset(int16)` (0x4E4AE0, ST0)
    fn speech_get_speech_context_volume_offset_call_st0(this: GPtr<u8>, ctx: u32) -> f64 = thiscall 0x4E4AE0 => speech_get_speech_context_volume_offset_target_f64;
    impl AePedSpeechAudioEntity {
        pub fn get_next_play_time(self, ctx: u32) -> u32 = thiscall 0x4E49E0 => unported;
        pub fn load_and_play_speech(self, delay: u32) = thiscall 0x4E4840 => unported;
    }
}

#[hook]
impl AePedSpeechAudioEntity {
    /// AX = the sound (from `GetSoundAndBankIDs`) or -1. Refused when: not initialised (+0x90), all speech
    /// disabled, script speech disabled (+0x9A); widescreen and the context not important for it; `0x96A8B0
    /// == 2`; context 0x2D unless frame counter & 0x3F == 0 and no conversation; context 0x165 while
    /// [0xC8132C] < [0x858B8C]; `ResolveProbability` fails; event != 0x34; speech disabled (+0x99) without
    /// `overrideSilence`. A pain / interrupting context stops a talking ped's current speech unless that
    /// one is itself pain / interrupting (except 0x166); others are refused while talking. Then: dead and
    /// not pain; streaming-unimportant contexts while streaming is very busy (without the two flags), or
    /// important ones / flags while 0x8E4CB8 > 15 with a radio player attached; CJ (type 2) when another
    /// player is speaking and CJ is not, or the ped is not `FindPlayerPed(0)`; squared camera distance >
    /// [0x859600]; CJ before `GetNextPlayTime` (slot 5), others without a free slot
    /// (`CanWePlayGlobalSpeechContext`, 0..4); `GetSoundAndBankIDs` < 0. On success: `SetNextPlayTime`,
    /// +0xAC = event volume 0x34, +0x9B = isFrontEnd, +0x9C = isForceAudible, +0x9B = 1 for a driver of the
    /// player's vehicle (flag 0x100 at +0x46C) unless context 0x151, CJ adds [0x8C80E8], +0xA8 = slot,
    /// +0x98 = 1 (CJ: `s_bAPlayerSpeaking` = 1), +0xB0 = context, +0xAC += `GetSpeechContextVolumeOffset`,
    /// `LoadAndPlaySpeech(delay + [0xB61C10])`. The original writes its own argument slots (delay, the
    /// `GetSoundAndBankIDs` out word, the volume temp): a local here. Return u16 (AX; upper EAX is the
    /// callee's).
    #[hook(addr = 0x4E6550, conv = thiscall, name = "CAEPedSpeechAudioEntity::AddSayEvent", expect = "A1 10 1C B6 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_say_event(self, event: u32, ctx: u32, delay: u32, prob: u32, override_silence: u32, force_audible: u32, front_end: u32) -> u16 {
        const NONE: u16 = 0xFFFF;
        let delay = delay.wrapping_add(UNKNOWN_B61C10.get());
        if !self.is_initialized().read() || ALL_SPEECH_DISABLED.get() != 0 || self.is_speech_for_scripts_disabled().read() {
            return NONE;
        }
        let c = ctx as u16 as i16;
        if CAMERA_WIDE_SCREEN_ON.get() != 0 && self.is_global_context_important_for_widescreen(ctx) == 0 {
            return NONE;
        }
        if GAME_STATE.get() == 2 {
            return NONE;
        }
        if c == 0x2D {
            if FRAME_COUNTER.ptr().cast::<u8>().read() & 0x3F != 0
                || PED_CONVERSATION_HAPPENING.get() != 0
                || PLAYER_CONVERSATION_HAPPENING.get() != 0
            {
                return NONE;
            }
        } else if c == 0x165 && UNDER_WATERNESS.get() < HALF.get() {
            return NONE;
        }
        if ae_resolve_probability_bits(f32::from_bits(prob)) == 0 || event != 0x34 {
            return NONE;
        }
        if self.is_speech_disabled().read() && override_silence as u8 == 0 {
            return NONE;
        }
        let pain = speech_is_global_context_pain(ctx);
        if pain != 0 || speech_is_important_for_interupting(ctx) != 0 {
            if self.is_playing_speech().read() {
                let cur = rd::<i16>(speech_slot(rd::<i16>(self.into(), 0xA8)), 0x14) as i32 as u32;
                if (speech_is_global_context_pain(cur) != 0 || speech_is_important_for_interupting(cur) != 0)
                    && cur as u16 != 0x166
                {
                    return NONE;
                }
                self.stop_current_speech();
            }
        } else if self.is_playing_speech().read() {
            return NONE;
        }
        if ped_is_alive(g(self.entity().bits().read() as usize)) as u8 == 0 && pain == 0 {
            return NONE;
        }
        if self.is_global_context_important_for_streaming(ctx) != 0 || force_audible as u8 != 0 || front_end as u8 != 0 {
            if NUM_MODELS_REQUESTED.get() > 0xF && PLAYER_ATTACHED_FOR_RADIO.get() != 0 {
                return NONE;
            }
        } else if streaming_is_very_busy() as u8 != 0 {
            return NONE;
        }
        if self.ped_audio_type().read() == 2 {
            if A_PLAYER_SPEAKING.get() != 0
                && !self.is_playing_speech().read()
                && self.entity().bits().read() == GPtr::<u8>::addr(find_player_ped(0)) as u32
            {
                return NONE;
            }
            if self.entity().bits().read() != GPtr::<u8>::addr(find_player_ped(0)) as u32 {
                return NONE;
            }
        }
        let cam_m = CAM_ENTITY.ptr().cast::<u32>().read();
        let cam: GPtr<u8> = if cam_m != 0 {
            g(cam_m as usize + 0x30)
        } else {
            CAM_VECTOR.ptr().cast()
        };
        let ped = Ped::from(g::<u8>(self.entity().bits().read() as usize));
        let m = rd::<u32>(ped.into(), 0x14);
        let pos: GPtr<u8> = if m != 0 {
            g(m as usize + 0x30)
        } else {
            ped.placement().into()
        };
        let mut d = [0u32; 3];
        let dp: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
        vector_sub(dp, pos, cam);
        let mut d2 = d;
        let mag = vector_magnitude_sqr(GPtr::from_raw(d2.as_mut_ptr()).cast());
        if mag.fcom(crate::common::x(ONE_THOUSAND_SIX_HUNDRED.get())) == sa_math::x87::Cmp::Greater {
            return NONE;
        }
        let slot: u16 = if self.ped_audio_type().read() == 2 {
            if sa_core::timer::TIME_MS.get() < self.get_next_play_time(ctx) {
                return NONE;
            }
            5
        } else {
            let s = speech_can_we_play_global_speech_context_call(self.into(), ctx);
            if !(0..5).contains(&(s as i16)) {
                return NONE;
            }
            s
        };
        let mut spec = [override_silence];
        let r = self.get_sound_and_bank_i_ds(ctx, GPtr::from_raw(spec.as_mut_ptr()).cast());
        if (r as i16) < 0 {
            return NONE;
        }
        self.set_next_play_time(ctx);
        let vol = event_volume(0x34);
        self.is_frontend().write_raw(front_end as u8);
        self.is_forced_audible().write_raw(force_audible as u8);
        self.event_volume().write(vol);
        let ped = Ped::from(g::<u8>(self.entity().bits().read() as usize));
        if rd::<u32>(ped.into(), 0x58C) != 0 && ped.ped_flags().read().bits() & 0x100 != 0 {
            let v = ae_find_vehicle_of_player();
            if rd::<u32>(g(self.entity().bits().read() as usize), 0x58C) == v && c != 0x151 {
                self.is_frontend().write(true);
            }
        }
        let ty = self.ped_audio_type().read();
        if ty == 2 {
            self.event_volume().write(THREE.get() + self.event_volume().read());
        }
        wr::<u16>(self.into(), 0xA8, slot);
        self.is_playing_speech().write(true);
        if ty == 2 {
            A_PLAYER_SPEAKING.set(1);
        }
        self.last_g_ctx().write(ctx as u16);
        let off = speech_get_speech_context_volume_offset_call(self.into(), ctx);
        self.event_volume().write(off.fadd_m(self.event_volume().read()).to_f32());
        self.load_and_play_speech(delay);
        r as u16
    }
}

use sa_world::bindings::matrix_dtor as matrix_destructor;
use sa_world::bindings::task_facial_stop_all;
use sa_ai::bindings::tm_get_task_secondary as task_manager_get_task_secondary;

#[hook]
impl AePedSpeechAudioEntity {
    /// Position -1 (the speech ended): +0x98 = 0 (CJ: `s_bAPlayerSpeaking` = 0), its speech slot (+0xA8)
    /// cleared, +0xA0 = 0, +0xA4 / +0xA6 = -1; in a ped conversation the matching conversation ped (1 with
    /// slot 0xB61408, else 2 with 0xB61404), or in a player conversation the player ped with 0xB61408, puts
    /// that slot back to status 4; +0xA8 = -1, +0x9C = 0; a ped with intelligence (+0x47C) and a secondary
    /// facial task (3) gets `StopAll` (the task looked up twice). Otherwise: the slot's status = 5; a ped
    /// with flag 0x8000 (+0x46C) and byte +0x754 == 2 stops the sound; else, not front-end (+0x9B == 0),
    /// the sound follows the ped. The original keeps an unconstructed `CMatrix` local (only +0x40/+0x44
    /// zeroed) and destroys it at the end; reproduced with a zeroed local. The SEH frame is not reproduced.
    #[hook(addr = 0x4E3520, conv = thiscall, name = "CAEPedSpeechAudioEntity::UpdateParameters", expect = "6A FF 68 F8 BF 83 00")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        let mut mat = [0u32; 0x48 / 4];
        if pos as u16 == 0xFFFF {
            self.is_playing_speech().write(false);
            if self.ped_audio_type().read() == 2 {
                A_PLAYER_SPEAKING.set(0);
            }
            clear_speech_slot(AePedSpeechSlot::from(speech_slot(rd::<i16>(self.into(), 0xA8))));
            self.sound().write(None);
            self.sound_id().write(-1);
            self.bank_id().write(0xFFFF);
            let me = self.ptr().addr() as u32;
            let a8 = rd::<u16>(self.into(), 0xA8);
            let back = if PED_CONVERSATION_HAPPENING.get() != 0 {
                (me == CONVERSATION_PED1.get().wrapping_add(0x294) && a8 == CONVERSATION_PED_SLOT1.get())
                    || (me == CONVERSATION_PED2.get().wrapping_add(0x294) && a8 == CONVERSATION_PED_SLOT2.get())
            } else {
                PLAYER_CONVERSATION_HAPPENING.get() != 0
                    && me == PLAYER_CONVERSATION_PED.get().wrapping_add(0x294)
                    && CONVERSATION_PED_SLOT1.get() == a8
            };
            if back {
                wr::<u16>(speech_slot(a8 as i16), 0, 4);
            }
            let ped: GPtr<u8> = g(self.entity().bits().read() as usize);
            wr::<u16>(self.into(), 0xA8, 0xFFFF);
            self.is_forced_audible().write(false);
            let intel = rd::<u32>(ped, 0x47C);
            if intel != 0 && GPtr::<u8>::addr(task_manager_get_task_secondary(g::<u8>(intel as usize + 4).into(), 3).into()) as u32 != 0 {
                let intel = rd::<u32>(g(self.entity().bits().read() as usize), 0x47C);
                let t = GPtr::<u8>::addr(task_manager_get_task_secondary(g::<u8>(intel as usize + 4).into(), 3).into()) as u32;
                task_facial_stop_all(g(t as usize));
            }
        } else {
            wr::<u16>(speech_slot(rd::<i16>(self.into(), 0xA8)), 0, 5);
            let ped = self.entity().bits().read();
            let p: GPtr<u8> = g(ped as usize);
            if rd::<u32>(p, 0x46C) & 0x8000 != 0 && rd::<u8>(p, 0x754) == 2 {
                sound_stop_sound(g(sound as usize));
            } else if !self.is_frontend().read() && ped != 0 {
                let v = entity_pos(p);
                sound_set_position(GPtr::<u8>::addr(g(sound as usize)) as u32, v[0], v[1], v[2]);
            }
        }
        matrix_destructor(GPtr::from_raw(mat.as_mut_ptr()).cast());
    }
}
use sa_world::bindings::audio_add_event as vehicle_add_audio_event;

#[hook]
impl AeVehicleAudioEntity {
    /// Active when the vehicle (+0x10) has flag 0x80000 at +0x38C, its nitro value +0x8A4 < 0, bit 0x10 of
    /// byte +0x428 and not bit 0x40 of byte +0x42B: the first frame (+0x244 == 0) adds audio event 0x66
    /// (volume 0); the level v = (int16 params+0x20) * [0x859A3C]; a negative stored level (+0x248) takes
    /// v; the stored level moves towards v by [0x8CC040] up / [0x8CC044] down (clamped at v; unordered
    /// moves down) and is stored; `UpdateGenericVehicleSound(7, 5, 0x8F, 0xA, [0xB6BAB4]*v + [0x8CC028],
    /// [0xB6BAB0]*v + [0x8CC020], 3.0)` and `(8, 0x13, 0x8A, 0x1A, [0xB6BABC]*v + [0x8CC038], [0xB6BAB8]*v
    /// + [0x8CC030], 3.0)`; +0x244 = 1. Otherwise the two sounds +0x120 / +0x128 get `SetFlags(4, 0)` +
    /// `StopSound` and are cleared (when the flag +0x244 was set), +0x244 = 0, +0x248 = -1.0. Every x87
    /// value is single precision (24-bit PC). The original keeps two of the floats in its own argument and
    /// saved-ECX slots.
    #[hook(addr = 0x4FB070, conv = thiscall, name = "CAEVehicleAudioEntity::ProcessNitro", expect = "51 56 57 8B 7C 24 10")]
    pub fn process_nitro(self, params: GPtr<u8>) {
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        let zero = ZERO.get();
        let active = rd::<u32>(veh, 0x38C) & 0x80000 != 0
            && rd::<f32>(veh, 0x8A4) < zero
            && rd::<u8>(veh, 0x428) & 0x10 != 0
            && rd::<u8>(veh, 0x42B) & 0x40 == 0;
        if !active {
            if self.nitro_on_last_frame().read() {
                vehicle_stop_engine_sound(self.into(), 0x120);
                vehicle_stop_engine_sound(self.into(), 0x128);
            }
            self.nitro_on_last_frame().write(false);
            self.current_nitro_ratio().write(f32::from_bits(0xBF80_0000));
            return;
        }
        if !self.nitro_on_last_frame().read() {
            vehicle_add_audio_event(self.into(), 0x66, f32::from_bits(0));
        }
        let mut v = (rd::<i16>(params, 0x20) as i32 as f32) * ONE_OVER_255.get();
        if self.current_nitro_ratio().read() < zero {
            self.current_nitro_ratio().write(v);
        }
        let cur = self.current_nitro_ratio().read();
        if v.partial_cmp(&cur)
            .is_some_and(|o| o != core::cmp::Ordering::Less)
        {
            let t = ZERO_POINT_ZERO_SEVEN_FIVE.get() + cur;
            if v.partial_cmp(&t) != Some(core::cmp::Ordering::Less) {
                v = t;
            }
        } else {
            let t = cur - ZERO_POINT_ZERO_EIGHT_FIVE.get();
            if v.partial_cmp(&t) != Some(core::cmp::Ordering::Greater) {
                v = t;
            }
        }
        self.current_nitro_ratio().write(v);
        let f = |k: usize, c: usize| g::<f32>(k).read() * v + g::<f32>(c).read();
        let a = f(0xB6BABC, 0x8CC038);
        let b = f(0xB6BAB8, 0x8CC030);
        let c = f(0xB6BAB0, 0x8CC020);
        let d = f(0xB6BAB4, 0x8CC028);
        self.update_generic_vehicle_sound(7, 5, 0x8F, 0xA, d.to_bits(), c.to_bits(), 0x4040_0000);
        self.update_generic_vehicle_sound(8, 0x13, 0x8A, 0x1A, a.to_bits(), b.to_bits(), 0x4040_0000);
        self.nitro_on_last_frame().write(true);
    }
}

// `CAECollisionAudioEntity::ReportCollision` (0x4DBA10): ported and hooked in `port3_ent.rs` (PORT-AUDIO-3).
// The pass-2 port that stood here passed `speed` where `UpdateLoopingCollisionSound` takes the position
// pointer (0x4DBCCE pushes `[esp+0x28]` = posn): the cause of its L2 mismatches, not stack residue.

// ---- pass 3: ped footsteps -----------------------------------------------------------------------
use sa_world::bindings::surface_55ea50 as surface_is_audio_grass;
use sa_world::bindings::surface_55ea70 as surface_is_audio_sand;
use sa_world::bindings::surface_55ea90 as surface_is_audio_gravel;
use sa_world::bindings::surface_55eb10 as surface_is_audio_long_grass;
use sa_world::bindings::surface_is_audio_concrete;
use sa_world::bindings::surface_is_audio_metal;
use sa_world::bindings::surface_is_audio_tile;
use sa_world::bindings::surface_is_audio_wood;

/// Footstep bank `bank` in slot 0x1E: true when loaded; otherwise sounds playing in the slot (1 or 2)
/// are cancelled, the bank is loaded and false is returned.
fn footstep_bank_ready(bank: u32) -> bool {
    if audio_hardware().is_sound_bank_loaded(bank, 0x1E) != 0 {
        return true;
    }
    let n = (sound_manager().are_sounds_playing_in_bank_slot(0x1E) as u32) as u16 as i16;
    if n == 1 || n == 2 {
        sound_manager().cancel_sounds_in_bank_slot(0x1E, 0);
    }
    audio_hardware().load_sound_bank(bank, 0x1E);
    false
}

#[hook]
impl AePedAudioEntity {
    /// Nothing when the ped's flags dword +0x46C has 0x200. Volume = event volume + offset, then
    /// `GetRandomNumberInRange(-3, 3)` + volume. For the player (`FindPlayerPed(-1)`): water (the argument
    /// surface or the ped's +0xBA) -> bank 0x80 in slot 0x20 (sfx random 0..4, play position 0x32; not
    /// loaded: loaded, then the generic step); otherwise by the ped's surface: concrete -> generic; grass /
    /// long grass bank 1, sand 4 (sfx 0..3), gravel 2, wood 6, tile 5, metal 3 in slot 0x1E (sfx 0..4; bank
    /// not loaded: slot sounds cancelled, bank loaded, generic step); other surfaces generic. Generic: bank
    /// 0 in slot 0x29 (else loaded, return), sfx random 1..5. Other peds: bank 0 in 0x29 required (else
    /// loaded, return), volume - [0x858B3C], sfx 1..5. The temp sound (+8): (slot, sfx, the ped's position,
    /// volume, 1.0, `speed`, 1.0, 0, flags 0xA0, 0x3D70D845, play position), registered with the ped,
    /// requested. The original keeps the volumes in its argument slots.
    #[hook(addr = 0x4E13A0, conv = thiscall, name = "CAEPedAudioEntity::HandleFootstepEvent", expect = "53 8B D9 8B 83 94 00 00 00")]
    pub fn handle_footstep_event(self, event: u32, vol_offset: f32, speed: u32, surface: u32) {
        let ped0: GPtr<u8> = g(self.ped().bits().read() as usize);
        if rd::<u32>(ped0, 0x46C) & 0x200 != 0 {
            return;
        }
        let vol = event_volume(event) + vol_offset;
        let r = crate::common::ae_random_int(-3, 3);
        let mut vol = r as f32 + vol;
        let si = || -> GPtr<u8> { g(0xB79538) };
        let ped_surface = || rd::<u8>(g(self.ped().bits().read() as usize), 0xBA) as u32;
        let mut play_pos = 0u32;
        // (slot, sfx) or None for the generic step
        let mut chosen: Option<(u32, u32)> = None;
        if GPtr::<u8>::addr(find_player_ped(-1)) as u32 == self.ped().bits().read() {
            if (surface_is_audio_water(si(), surface as u8 as u32) as u32) as u8 != 0
                || (surface_is_audio_water(si(), ped_surface()) as u32) as u8 != 0
            {
                if audio_hardware().is_sound_bank_loaded(0x80, 0x20) != 0 {
                    let s = crate::common::ae_random_int(0, 4) as u32;
                    play_pos = 0x32;
                    chosen = Some((0x20, s));
                } else {
                    audio_hardware().load_sound_bank(0x80, 0x20);
                }
            } else if (surface_is_audio_concrete(si(), ped_surface()) as u32) as u8 != 0 {
            } else {
                let bank: Option<(u32, i32)> = if (surface_is_audio_grass(si(), ped_surface()) as u32) as u8 != 0
                    || (surface_is_audio_long_grass(si(), ped_surface()) as u32) as u8 != 0
                {
                    Some((1, 4))
                } else if (surface_is_audio_sand(si(), ped_surface()) as u32) as u8 != 0 {
                    Some((4, 3))
                } else if (surface_is_audio_gravel(si(), ped_surface()) as u32) as u8 != 0 {
                    Some((2, 4))
                } else if (surface_is_audio_wood(si(), ped_surface()) as u32) as u8 != 0 {
                    Some((6, 4))
                } else if (surface_is_audio_tile(si(), ped_surface()) as u32) as u8 != 0 {
                    Some((5, 4))
                } else if (surface_is_audio_metal(si(), ped_surface()) as u32) as u8 != 0 {
                    Some((3, 4))
                } else {
                    None
                };
                if let Some((bank, max)) = bank
                    && footstep_bank_ready(bank)
                {
                    let s = crate::common::ae_random_int(0, max) as u32;
                    chosen = Some((0x1E, s));
                }
            }
            if chosen.is_none() {
                if audio_hardware().is_sound_bank_loaded(0, 0x29) == 0 {
                    audio_hardware().load_sound_bank(0, 0x29);
                    return;
                }
                chosen = Some((0x29, crate::common::ae_random_int(1, 5) as u32));
            }
        } else {
            if audio_hardware().is_sound_bank_loaded(0, 0x29) == 0 {
                audio_hardware().load_sound_bank(0, 0x29);
                return;
            }
            vol -= rdata::THREE.get();
            chosen = Some((0x29, crate::common::ae_random_int(1, 5) as u32));
        }
        let Some((slot, sfx)) = chosen else {
            return;
        };
        let p = entity_pos(g(self.ped().bits().read() as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            slot,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            speed,
            FLT_ONE_BITS,
            0,
            0xA0,
            0x3D70_D845,
            play_pos,
        );
        sound_register_with_physical_entity(snd.into(), g(self.ped().bits().read() as usize));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

#[hook]
impl AeVehicleAudioEntity {
    /// From the vehicle's (params +0x10) health (+0x4C0) against [0x859F80] / [0x862D28] (smoke and fire),
    /// [0x862D24] / [0x862D20] (smoke only); the entity's bit 0x40 of +0x42B forces fire only; audio type
    /// +0x80 != 0 clears fire. Ratio = min(|speed (+0x1C) / transmission (+0x14) max (+0x58)|, 1.0) (no
    /// transmission: 0; unordered passes). Engine off flag +0xA8 set: no fire, the smoke sound +0x130
    /// stops. Smoke (when +0xA8 == 0): `UpdateGenericVehicleSound(9, 5, 0x8F, 0x1C, [0xB6BAA4]*r +
    /// [0x8CC000], [0xB6BAA0]*r + [0x8CBFF8], [0x8CC008])`, else +0x130 stops. Fire with bit 0x10 of the
    /// vehicle's +0x428: `(0xA, 0x13, 0x8A, 2, speed, volume, [0x8CC01C])` with volume [0xB6BAA8]*r +
    /// [0x8CC00C] and speed [0xB6BAAC]*r + [0x8CC014] (bit 0x40: volume - [0x8CBC44], speed * [0x8CBC48]);
    /// else +0x138 stops. Single-precision x87 throughout.
    #[hook(addr = 0x4FAE20, conv = thiscall, name = "CAEVehicleAudioEntity::ProcessEngineDamage", expect = "51 53 55 8B 6C 24 10")]
    pub fn process_engine_damage(self, params: GPtr<u8>) {
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        let hp = rd::<f32>(veh, 0x4C0);
        let below = |c: usize| hp < g::<f32>(c).read();
        let (mut smoke, mut fire) = if below(0x859F80) || below(0x862D28) {
            (true, true)
        } else if below(0x862D24) || below(0x862D20) {
            (true, false)
        } else {
            (false, false)
        };
        if rd::<u8>(g(self.entity().bits().read() as usize), 0x42B) & 0x40 != 0 {
            smoke = false;
            fire = true;
        }
        if self.au_settings().vehicle_audio_type().read() != 0 {
            fire = false;
        }
        let one = ONE.get();
        let tr = rd::<u32>(params, 0x14);
        let ratio: f32 = if tr == 0 {
            0.0
        } else {
            let r = (rd::<f32>(params, 0x1C) / rd::<f32>(g(tr as usize), 0x58)).abs();
            if one < r { one } else { r }
        };
        if self.is_wrecked_vehicle().read() {
            fire = false;
            vehicle_stop_engine_sound(self.into(), 0x130);
        } else if smoke {
            let a = UNKNOWN_B6BAA0.get() * ratio + MINUS_TWENTY_FOUR.get();
            let b = UNKNOWN_B6BAA4.get() * ratio + ZERO_POINT_NINE_8CC000.get();
            self.update_generic_vehicle_sound(9, 5, 0x8F, 0x1C, b.to_bits(), a.to_bits(), UNKNOWN_8CC008.get());
        } else {
            vehicle_stop_engine_sound(self.into(), 0x130);
        }
        if fire && rd::<u8>(veh, 0x428) & 0x10 != 0 {
            let flag = rd::<u8>(g(self.entity().bits().read() as usize), 0x42B) & 0x40 != 0;
            let mut vol = UNKNOWN_B6BAA8.get() * ratio + MINUS_TWENTY_FOUR_8CC00C.get();
            let mut spd = UNKNOWN_B6BAAC.get() * ratio + ZERO_POINT_NINE_8CC014.get();
            if flag {
                vol -= DUMMY_VOL_FLAG_OFFSET.get();
                spd *= DUMMY_FREQ_FLAG_MULT.get();
            }
            self.update_generic_vehicle_sound(0xA, 0x13, 0x8A, 2, spd.to_bits(), vol.to_bits(), UNKNOWN_8CC01C.get());
            return;
        }
        vehicle_stop_engine_sound(self.into(), 0x138);
    }
}


/// `min(|speed / transmission max velocity|, 1.0)` of `cVehicleParams` (no transmission: 0), as the
/// bytes compute it (single precision; unordered passes).
fn vehicle_speed_ratio(params: GPtr<u8>) -> f32 {
    let tr = rd::<u32>(params, 0x14);
    if tr == 0 {
        return 0.0;
    }
    let one = ONE.get();
    let r = (rd::<f32>(params, 0x1C) / rd::<f32>(g(tr as usize), 0x58)).abs();
    if one < r { one } else { r }
}

/// `ProcessDummyVehicleEngine` jump-table index bytes (0x501640 in `.text`, dummy states 0..10).
const DUMMY_ENGINE_STATE_INDEX: [u8; 0xb] = [
    0, 0, 1, 2, 2, 2, 2, 2, 2, 2, 0,
];

#[hook]
impl AeVehicleAudioEntity {
    /// No bank slot (+0xE0 == -1) requests one for the engine bank (+0xDC) and stops if none. A bank not
    /// yet loaded in the slot: still pending (the dummy slot holds the bank) -> nothing; else a new slot is
    /// requested and the dummy state +0xA9 = 0. Loaded: ratio = the speed ratio when the vehicle's bit 0x10
    /// of +0x428 is set (0 for entity type bits 0x20 of +0x36, else 0 when the bit is clear); dummy state
    /// (+0xA9) 0, 1, 10: ratio < [0x8CBBF0] -> `ProcessDummyStateTransition(1, ratio, params)` else 2; 2:
    /// against [0x8CBBF4]; others and the bit-clear case: transition 0.
    #[hook(addr = 0x501480, conv = thiscall, name = "CAEVehicleAudioEntity::ProcessDummyVehicleEngine", expect = "56 8B F1 66 83 BE E0 00 00 00 FF")]
    pub fn process_dummy_vehicle_engine(self, params: GPtr<u8>) {
        if self.dummy_slot().read() == 0xFFFF {
            let r = AeVehicleAudioEntity::request_bank_slot(self.dummy_engine_bank().read() as u32);
            self.dummy_slot().write(r as u16);
            if r as u16 == 0xFFFF {
                return;
            }
        }
        if audio_hardware().is_sound_bank_loaded(self.dummy_engine_bank().read() as u32, self.dummy_slot().read() as u32) == 0
        {
            let i = self.dummy_slot().read().wrapping_sub(7) as i16;
            if (0..10).contains(&i) && g::<u16>(0xB6B9A0 + i as usize * 4).read() == self.dummy_engine_bank().read() {
                return;
            }
            let r = AeVehicleAudioEntity::request_bank_slot(self.dummy_engine_bank().read() as u32);
            self.dummy_slot().write(r as u16);
            self.state().write(0);
            return;
        }
        let veh: GPtr<u8> = g(rd::<u32>(params, 0x10) as usize);
        let mut state = 0u32;
        let mut ratio = 0.0f32;
        if rd::<u8>(veh, 0x428) & 0x10 != 0 {
            ratio = vehicle_speed_ratio(params);
            if rd::<u8>(g(self.entity().bits().read() as usize), 0x36) & 0xF8 == 0x20 {
                ratio = 0.0;
            }
            let ds = self.state().read() as i8 as i32 as u32;
            if ds <= 10 {
                let limit = match DUMMY_ENGINE_STATE_INDEX[ds as usize] {
                    0 => Some(0x8CBBF0),
                    1 => Some(0x8CBBF4),
                    _ => None,
                };
                if let Some(c) = limit {
                    state = if ratio < g::<f32>(c).read() { 1 } else { 2 };
                }
            }
        }
        self.process_dummy_state_transition(state, ratio, params);
    }

    /// Nothing without a bank slot (+0xE0). Volume += +0xD8. An existing sound of the type (+0xE8 + type*8)
    /// gets volume (+0x14) and speed (+0x1C). Otherwise types 1 and 2 need the engine bank (+0xDC) loaded
    /// in the slot (the slot dword passed keeps the upper half of `this`, as the original's ECX), type 3
    /// does not; the temp sound (+8) is initialised (bankSlot, sfx, the entity's position, volume, 1.0 x3,
    /// zeros), +0x20 = type 1: [0x8CBF18] / [0x8CBEFC], type 2: [0x8CBF1C] / [0x8CBF00] (bank 0x85 /
    /// other), type 3: [0x8CBEF4]; +0x1C = volume, +0x24 = speed, flags word +0x5E = 4; the requested sound
    /// is stored at the type's slot. Other types: nothing.
    #[hook(addr = 0x4FA1C0, conv = thiscall, name = "CAEVehicleAudioEntity::UpdateTrainSound", expect = "53 56 8B F1 66 8B 8E E0 00 00 00")]
    pub fn update_train_sound(self, ty: u32, bank_slot: u32, sfx: u32, speed: u32, volume: f32) {
        let slot = self.dummy_slot().read();
        if slot == 0xFFFF {
            return;
        }
        let vol = volume + self.event_volume().read();
        let t = ty as u16 as i16 as isize;
        let field = 0xE8 + t * 8;
        let s = rd::<u32>(self.into(), field);
        if s != 0 {
            wr::<f32>(g(s as usize), 0x14, vol);
            wr::<u32>(g(rd::<u32>(self.into(), field) as usize), 0x1C, speed);
            return;
        }
        let slot_dword = (self.ptr().addr() as u32 & 0xFFFF_0000) | slot as u32;
        let bank = self.dummy_engine_bank().read();
        let dist_addr = match t {
            1 | 2 => {
                if audio_hardware().is_sound_bank_loaded(bank as u32, slot_dword) == 0 {
                    return;
                }
                None
            }
            3 => Some(0x8CBEF4usize),
            _ => return,
        };
        let p = entity_pos(g(self.entity().bits().read() as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            bank_slot,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0,
            0,
            0,
        );
        let d = dist_addr.unwrap_or_else(|| {
            let b85 = self.dummy_engine_bank().read() == 0x85;
            match (t, b85) {
                (1, true) => 0x8CBF18,
                (1, false) => 0x8CBEFC,
                (_, true) => 0x8CBF1C,
                (_, false) => 0x8CBF00,
            }
        });
        self.temp_sound().roll_off_factor().write(f32::from_bits(g::<u32>(d).read()));
        self.temp_sound().volume().write(vol);
        self.temp_sound().speed().write(f32::from_bits(speed));
        self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(4));
        let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        wr::<u32>(self.into(), field, r);
    }
}

// ---- pass 3: weapon ------------------------------------------------------------------------------


#[hook]
impl AeWeaponAudioEntity {
    /// Position -1: the sound +0x9C is forgotten, else a sound of event 8 with state +0x7F == 2 sets it to
    /// 3. Position >= 0, by the sound's event (+0xC; `now` read at entry; "expired" = field + 300 < now,
    /// unsigned): 1 -> volume -1 while 0xB72914 is set; 2 -> expired +0x84: stop and forget, +0x84 = 0;
    /// else volume fades up by [0x858CA0] to event 0x91's volume - [0x859030]; 3 -> expired +0x88: stop,
    /// +0x88 = 0; 4 -> expired +0x8C: stop, +0x8C = 0; else speed (+0x1C) up by [0x858C58] to [0x862E1C]; 5
    /// / 6 -> expired +0x90: `PlayMiniGunStopSound(sound physical)`; then unless state +0x7F is 0 / 1 (5)
    /// or 1 (6): stop, +0x7C / +0x7D = 0; 7 -> unless +0x7F == 1: volume -[0x858CE8] while > [0x859CE4],
    /// else stop; 9 -> expired +0x94: +0x80 = 4; +0x80 != 0: stop; 10 -> +0x80 == 2: +0x94 + 400 < now:
    /// +0x94 = now, +0x80 = 1; else speed down by [0x858FCC] to [0x862E1C]; +0x80 == 1: speed up by
    /// [0x858B10] to 1.0, then expired +0x94: `PlayChainsawStopSound`; other: stop; 12 -> +0x80 == 3 and
    /// position > 1000: +0x80 = 0; 13 / 14 -> once `ftol(sound+0x10) + 820 / 2200 < now` (signed): speed
    /// 0.84 / 1.0; others (incl. 8, 11) -> volume fades down by [0x858FA0] to 0. Single-precision x87.
    #[hook(addr = 0x504B70, conv = thiscall, name = "CAEWeaponAudioEntity::UpdateParameters", expect = "53 55 8B 2D 84 CB B7 00")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        use core::cmp::Ordering::{Greater, Less};
        let now = sa_core::timer::TIME_MS.get();
        let p = pos as u16 as i16;
        let s = AeSound::from(g::<u8>(sound as usize));
        if p < 0 {
            if p == -1 {
                if sound == self.flame_thrower_idle_gas_loop_sound().bits().read() {
                    self.flame_thrower_idle_gas_loop_sound().write(None);
                } else if (s.event().read() as u32) == 8 && self.mini_gun_state().read() == 2 {
                    self.mini_gun_state().write(3);
                }
            }
            return;
        }
        let expired = |off: isize, add: u32| rd::<u32>(self.into(), off).wrapping_add(add) < now;
        let gf = |a: usize| g::<f32>(a).read();
        // value at `off` moves up by `step` towards `lim` when below it
        let fade_up = |off: isize, step: f32, lim: f32| {
            let v = rd::<f32>(s.into(), off);
            if v.partial_cmp(&lim) == Some(Less) {
                let n = v + step;
                wr::<f32>(s.into(), off, if n.partial_cmp(&lim) == Some(Less) { n } else { lim });
            }
        };
        let fade_down = |off: isize, step: f32, lim: f32| {
            let v = rd::<f32>(s.into(), off);
            if v.partial_cmp(&lim) == Some(Greater) {
                let n = v - step;
                wr::<f32>(
                    s.into(),
                    off,
                    if n.partial_cmp(&lim) == Some(Greater) {
                        n
                    } else {
                        lim
                    },
                );
            }
        };
        match s.event().read() as u32 {
            1 => {
                if g::<u32>(0xB72914).read() != 0 {
                    s.volume().write(s.volume().read() - gf(0x858624));
                }
            }
            2 => {
                if expired(0x84, 300) {
                    sound_stop_and_forget(s.into());
                    self.last_flame_thrower_fire_time_ms().write(0);
                } else {
                    let target = event_volume(0x91) - gf(0x859030);
                    fade_up(0x14, gf(0x858CA0), target);
                }
            }
            3 => {
                if expired(0x88, 300) {
                    sound_stop_and_forget(s.into());
                    self.last_spray_can_fire_time_ms().write(0);
                }
            }
            4 => {
                if expired(0x8C, 300) {
                    sound_stop_and_forget(s.into());
                    self.last_fire_ext_fire_time_ms().write(0);
                } else {
                    fade_up(0x1C, gf(0x858C58), gf(0x862E1C));
                }
            }
            5 => {
                if expired(0x90, 300) {
                    self.play_mini_gun_stop_sound(s.physical_entity().bits().read());
                }
                let st = self.mini_gun_state().read();
                if st != 0 && st != 1 {
                    sound_stop_and_forget(s.into());
                    self.is_mini_gun_spin_active().write(false);
                }
            }
            6 => {
                if expired(0x90, 300) {
                    self.play_mini_gun_stop_sound(s.physical_entity().bits().read());
                }
                if self.mini_gun_state().read() != 1 {
                    sound_stop_and_forget(s.into());
                    self.is_mini_gun_fire_active().write(false);
                }
            }
            7 => {
                if self.mini_gun_state().read() != 1 {
                    let v = s.volume().read();
                    if v > MINUS_THIRTY.get() {
                        s.volume().write(v - ONE_AND_A_HALF.get());
                    } else {
                        sound_stop_and_forget(s.into());
                    }
                }
            }
            9 => {
                if expired(0x94, 300) {
                    self.chainsaw_state().write(4);
                }
                if self.chainsaw_state().read() != 0 {
                    sound_stop_and_forget(s.into());
                }
            }
            10 => match self.chainsaw_state().read() {
                2 => {
                    if expired(0x94, 400) {
                        self.last_chainsaw_event_time_ms().write(now);
                        self.chainsaw_state().write(1);
                    } else {
                        fade_down(0x1C, THREE_TWENTIETHS.get(), gf(0x862E1C));
                    }
                }
                1 => {
                    fade_up(0x1C, gf(0x858B10), gf(0x858624));
                    if expired(0x94, 300) {
                        self.play_chainsaw_stop_sound(s.physical_entity().bits().read());
                    }
                }
                _ => sound_stop_and_forget(s.into()),
            },
            12 => {
                if self.chainsaw_state().read() == 3 && p > 1000 {
                    self.chainsaw_state().write(0);
                }
            }
            13 | 14 => {
                let add: i32 = if (s.event().read() as u32) == 13 { 0x334 } else { 0x898 };
                let t = crate::common::ftol32(crate::common::x(s.client_variable().read())).wrapping_add(add);
                if t < now as i32 {
                    s.speed().write(f32::from_bits(if add == 0x334 { 0x3F57_0A3D } else { FLT_ONE_BITS }));
                }
            }
            _ => fade_down(0x14, TWO_AND_A_HALF.get(), ZERO.get()),
        }
    }
}

// ---- pass 3: door --------------------------------------------------------------------------------

#[hook]
impl AeDoorAudioEntity {
    /// Bank 0x33 must be in slot 0x1F (else loaded). A `CAESound` local (only +8 cleared in the original;
    /// the residue kept through `peek`) is initialised (slot 0x1F, sfx, position, event volume + delta,
    /// 2.0, speed, 1.0, 0, flags 4, 0, 0); the position is `posn` unless it is (-1000, -1000, -1000) (dword
    /// compare) or exactly (0, 0, 0), then (0, 1, 0) with `SetFlags(1, 1)` (front end; otherwise
    /// `SetFlags(1, 0)`); event +0xC = the event; requested; the local destroyed. The `SetFlags` value
    /// dword's upper half is the original's leftover EAX (only the word is read). SEH frame not reproduced.
    #[hook(addr = 0x4DC6D0, conv = thiscall, name = "CAEDoorAudioEntity::PlayDoorSound", expect = "6A FF 68 B8 BE 83 00", peek = 0x80)]
    pub fn play_door_sound(self, sfx: u32, event: u32, posn: u32, vol_delta: f32, speed: u32) {
        // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
        let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4DC6D0, -0x80);
        let snd = AeSound::from(GPtr::from_raw(buf.as_mut_ptr()).cast::<u8>());
        snd.physical_entity().clear();
        if audio_hardware().is_sound_bank_loaded(0x33, 0x1F) == 0 {
            audio_hardware().load_sound_bank(0x33, 0x1F);
        } else {
            let vol = event_volume(event) + vol_delta;
            let p = Vector::from(g::<u8>(posn as usize));
            let raw = [p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits()];
            let off_screen = raw.iter().all(|&v| v == 0xC47A_0000);
            let zero = ZERO.get();
            let at_origin = !off_screen && (0..3).all(|i| rd::<f32>(p.into(), i * 4) == zero);
            let (pos, front_end) = if off_screen || at_origin {
                ([0u32, FLT_ONE_BITS, 0u32], 1u32)
            } else {
                (raw, 0u32)
            };
            sound_initialise(
                snd.into(),
                0x1F,
                sfx,
                self.ptr().addr() as u32,
                pos[0],
                pos[1],
                pos[2],
                vol.to_bits(),
                0x4000_0000,
                speed,
                FLT_ONE_BITS,
                0,
                4,
                0,
                0,
            );
            sound_set_flags(snd.into(), 1, front_end);
            snd.event().write(event as i32);
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        }
        sound_destructor(snd.into());
    }
}

#[hook]
impl AeFireAudioEntity {
    /// The variation byte 0xB612EC = (signed +1) % 5 picks the speed dword at 0x8AE598; a `CAESound` local
    /// (only +8 cleared in the original; the residue kept through `peek`) is initialised (slot 4, sfx 0,
    /// `posn`, event volume, 2.0, speed, 1.0, 0, flags 4, 0, 0) and requested -> +0x7C. With bank 0x8A in
    /// slot 0x13: (slot 0x13, sfx 0x1A, volume - [0x85F100], 2.0, speed * [0x858CC8], 1.0, 0, 4, 0, 0),
    /// then local +0x10 = volume + [0x858B3C] and event +0xC = 1, requested (result unused); else the bank
    /// is loaded. The local is destroyed. SEH frame not reproduced.
    #[hook(addr = 0x4DD0D0, conv = thiscall, name = "CAEFireAudioEntity::PlayFireSounds", expect = "6A FF 68 F8 BE 83 00", peek = 0x80)]
    pub fn play_fire_sounds(self, event: u32, posn: u32) {
        // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
        let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4DD0D0, -0x80);
        let snd = AeSound::from(GPtr::from_raw(buf.as_mut_ptr()).cast::<u8>());
        snd.physical_entity().clear();
        let v = ((SN_LAST_FIRE_FREQUENCY_INDEX.get() as i8 as i32 + 1) % 5) as i8;
        let me = self.ptr().addr() as u32;
        SN_LAST_FIRE_FREQUENCY_INDEX.set(v as u8);
        let vol = event_volume(event);
        let speed_at = (0x8AE598i32 + v as i32 * 4) as u32 as usize;
        let p = Vector::from(g::<u8>(posn as usize));
        sound_initialise(
            snd.into(),
            4,
            0,
            me,
            p.x().read().to_bits(),
            p.y().read().to_bits(),
            p.z().read().to_bits(),
            vol.to_bits(),
            0x4000_0000,
            g::<u32>(speed_at).read(),
            FLT_ONE_BITS,
            0,
            4,
            0,
            0,
        );
        let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        self.sound_left().bits().write(r);
        if audio_hardware().is_sound_bank_loaded(0x8A, 0x13) != 0 {
            let speed2 = g::<f32>(speed_at).read() * THREE_FIFTHS.get();
            let vol2 = vol - SEVENTEEN.get();
            sound_initialise(
                snd.into(),
                0x13,
                0x1A,
                me,
                p.x().read().to_bits(),
                p.y().read().to_bits(),
                p.z().read().to_bits(),
                vol2.to_bits(),
                0x4000_0000,
                speed2.to_bits(),
                FLT_ONE_BITS,
                0,
                4,
                0,
                0,
            );
            snd.client_variable().write(vol + rdata::THREE.get());
            snd.event().write(1);
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        } else {
            audio_hardware().load_sound_bank(0x8A, 0x13);
        }
        sound_destructor(snd.into());
    }
}

// ---- pass 3: vehicle (2) -------------------------------------------------------------------------

use sa_veh::bindings::uses_siren as vehicle_uses_siren;

/// `CAEVehicleAudioEntity::Initialise` model jump-table index bytes (0x4F7998 in `.text`, models
/// 0x1C0..0x247): 0 -> +0xB0 = 1, 1 -> 0.
const VEHICLE_INIT_MODEL_INDEX: [u8; 0x88] = [
    0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 0, 0, 1, 0, 1, 1, 1, 1, 1, 1, 1, 1, 0,
];

#[hook]
impl AeVehicleAudioEntity {
    /// Resets the entity's state (in the bytes' store order), the 12 engine sound slots (+0xE4 type word =
    /// index, +0xE8 sound = 0), copies the model's 36-byte `tVehicleAudioSettings` (0x860AF0 + (model -
    /// 400) * 36) to +0x80, +0xC8 = `UsesSiren`, radio type +0x9B == 2 -> +0x9A = 0xD, +0xD8 = event 0x4D
    /// volume, +0xB0 from the bytes' model table. Then by audio type (+0x80, the bytes' table): engine bank
    /// word +0xDC = +0x84 and +0xDE = +0x82, types 0, 1, 9 lower +0xD8 by [0x8CBD50]; types 0, 3, 8 (not
    /// bank 0x81), 1, 2, 9 request a dummy bank slot (+0xE0) unless already initialised (+0xA4) or the bank
    /// is -1; type 5 too (no 0x81 test); types 4 / 6 only set the banks; then +0xA4 = 1. Type 7 and types
    /// outside 0..9 return before +0xA4 is set.
    #[hook(addr = 0x4F7670, conv = thiscall, name = "CAEVehicleAudioEntity::Initialise", expect = "51 8B 54 24 08")]
    pub fn initialise(self, entity: u32) {
        let e = self;
        e.time_last_serviced().write(0);
        wr::<u32>(e.into(), 4, entity);
        for off in [0xA5isize, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA] {
            wr::<u8>(e.into(), off, 0);
        }
        e.crz_count().write(0.0);
        e.dummy_slot().write(0xFFFF);
        e.rain_drop_counter().write(0);
        e.do_count_stalls().write(0);
        e.stalled_count().write(0);
        e.swap_stalled_time().write(0);
        e.is_silent_stalled().write(false);
        e.time_splash_last_triggered().write(0);
        e.time_before_allow_accelerate().write(0);
        e.time_before_allow_cruise().write(0);
        e.nitro_on_last_frame().write(false);
        e.is_helicopter_disabled().write(false);
        e.ac_play_position_this_frame().write(-1);
        e.ac_play_position_last_frame().write(-1);
        e.ac_play_position_when_stopped().write(0);
        e.ac_play_percent_when_stopped().write(0);
        e.frames_ago_ac_looped().write(0);
        for i in 0..12isize {
            wr::<u16>(e.into(), 0xE4 + i * 8, i as u16);
            wr::<u32>(e.into(), 0xE8 + i * 8, 0);
        }
        e.horn_volume().write(f32::from_bits(0xC2C8_0000));
        e.current_dummy_engine_volume().write(f32::from_bits(0xC2C8_0000));
        for off in [0x156isize, 0x15C, 0x164, 0x16C] {
            wr::<u16>(e.into(), off, 0xFFFF);
        }
        e.current_dummy_engine_frequency().write(f32::from_bits(0xBF80_0000));
        e.current_rotor_frequency().write(f32::from_bits(0xBF80_0000));
        e.current_nitro_ratio().write(f32::from_bits(0xBF80_0000));
        for off in [0x158isize, 0x160, 0x168, 0x170, 0x178, 0x17C, 0x180, 0x238] {
            wr::<u32>(e.into(), off, 0);
        }
        e.fade_in().write(f32::from_bits(FLT_ONE_BITS));
        e.fade_out().write(0.0);
        let ent: GPtr<u8> = g(entity as usize);
        let row = (rd::<i16>(ent, 0x22) as i32).wrapping_sub(400).wrapping_mul(36);
        let src: GPtr<u8> = g((0x860AF0i32).wrapping_add(row) as u32 as usize);
        for i in 0..9isize {
            wr::<u32>(e.into(), 0x80 + i * 4, rd::<u32>(src, i * 4));
        }
        e.has_siren().write_raw(vehicle_uses_siren(ent.into()));
        if e.au_settings().radio_type().read() as i8 == 2 {
            e.au_settings().radio_station().write(0xD);
        }
        e.event_volume().write(event_volume(0x4D));
        let m = (rd::<i16>(g(entity as usize), 0x22) as i32).wrapping_sub(0x1C0) as u32;
        let b0 = m <= 0x87 && VEHICLE_INIT_MODEL_INDEX[m as usize] == 0;
        e.is_single_gear().write_raw(b0 as u8);
        let ty = e.au_settings().vehicle_audio_type().read() as i8;
        let lower_volume = || e.event_volume().write(e.event_volume().read() - EVENT_VOLUME_OFFSET.get());
        let request = || {
            let r = AeVehicleAudioEntity::request_bank_slot(e.dummy_engine_bank().read() as u32);
            e.dummy_slot().write(r as u16);
        };
        match ty {
            0 | 3 | 8 => {
                if ty == 0 {
                    lower_volume();
                }
                e.player_engine_bank().write(e.au_settings().player_bank().read());
                let initialised = e.is_initialized().read();
                let bank = e.au_settings().dummy_bank().read();
                e.dummy_engine_bank().write(bank);
                if !initialised && bank != 0xFFFF && bank != 0x81 {
                    request();
                }
            }
            1 | 2 | 9 => {
                e.player_engine_bank().write(e.au_settings().player_bank().read());
                if ty != 2 {
                    lower_volume();
                }
                let initialised = e.is_initialized().read();
                let bank = e.au_settings().dummy_bank().read();
                e.dummy_engine_bank().write(bank);
                if !initialised && bank != 0xFFFF {
                    request();
                }
            }
            5 => {
                let bank = e.au_settings().dummy_bank().read();
                e.dummy_engine_bank().write(bank);
                e.player_engine_bank().write(e.au_settings().player_bank().read());
                if bank != 0xFFFF && !e.is_initialized().read() {
                    request();
                }
            }
            4 | 6 => {
                e.dummy_engine_bank().write(e.au_settings().dummy_bank().read());
                e.player_engine_bank().write(e.au_settings().player_bank().read());
            }
            _ => return,
        }
        e.is_initialized().write(true);
    }
}

#[hook]
impl AePedlessSpeechAudioEntity {
    /// The speech slot (+0xA8) address is taken first. Position -1: +0x98 = 0, the slot cleared, +0xA0 = 0,
    /// +0xA4 / +0xA6 / +0xA8 = -1, +0x9C = 0. Otherwise the slot's status = 5 and, not front-end (+0x9B ==
    /// 0) for an event 0x34 sound with an entity (+0x114), the sound follows that entity. An unconstructed
    /// `CMatrix` local (+0x40 / +0x44 zeroed) is destroyed at the end (zeroed local here); SEH frame not
    /// reproduced.
    #[hook(addr = 0x4E4D10, conv = thiscall, name = "CAEPedlessSpeechAudioEntity::UpdateParameters", expect = "6A FF 68 18 C0 83 00")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        let mut mat = [0u32; 0x48 / 4];
        let slot = speech_slot(rd::<i16>(self.into(), 0xA8));
        if pos as u16 == 0xFFFF {
            self.is_playing_speech().write(false);
            clear_speech_slot(AePedSpeechSlot::from(slot));
            self.sound().write(None);
            self.sound_id().write(-1);
            self.bank_id().write(0xFFFF);
            wr::<u16>(self.into(), 0xA8, 0xFFFF);
            self.is_forced_audible().write(false);
        } else {
            wr::<u16>(slot, 0, 5);
            let s = AeSound::from(g::<u8>(sound as usize));
            if !self.is_frontend().read() && (s.event().read() as u32) == 0x34 {
                let ent = self.attached_to().bits().read();
                if ent != 0 {
                    let p = entity_pos(g(ent as usize));
                    sound_set_position(s.ptr().addr() as u32, p[0], p[1], p[2]);
                }
            }
        }
        matrix_destructor(GPtr::from_raw(mat.as_mut_ptr()).cast());
    }
}


#[hook]
impl AePedSpeechAudioEntity {
    /// Nothing unless initialised (+0x90), speech not all disabled, no widescreen, event 0x35, not silenced
    /// (+0x99) without `overrideSilence`, not talking (+0x98) and streaming not very busy. CJ (type 2) uses
    /// slot 5 unless another player is speaking; others `CanWePlayScriptedSpeech` (0..4). Needs
    /// `GetSoundAndBankIDsForScriptedSpeech(scriptEvent)`. Then +0x9B = isFrontEnd, +0x9C = isForceAudible,
    /// +0xAC = event 0x35 volume, +0x9B = 1 for a driver (flag 0x100 at +0x46C) of the player's vehicle, CJ
    /// adds [0x8C80E8], +0xA8 = slot, +0x98 = 1 (CJ: `s_bAPlayerSpeaking` = 1), +0xB0 = -1,
    /// `LoadAndPlaySpeech(0)`.
    #[hook(addr = 0x4E4F70, conv = thiscall, name = "CAEPedSpeechAudioEntity::AddScriptSayEvent", expect = "56 8B F1 8A 86 90 00 00 00")]
    pub fn add_script_say_event(self, event: u32, script_event: u32, override_silence: u32, force_audible: u32, front_end: u32) {
        if !self.is_initialized().read()
            || ALL_SPEECH_DISABLED.get() != 0
            || CAMERA_WIDE_SCREEN_ON.get() != 0
            || event != 0x35
        {
            return;
        }
        if self.is_speech_disabled().read() && override_silence as u8 == 0 {
            return;
        }
        if self.is_playing_speech().read() || streaming_is_very_busy() as u8 != 0 {
            return;
        }
        let slot: u16 = if self.ped_audio_type().read() == 2 {
            if A_PLAYER_SPEAKING.get() != 0 && !self.is_playing_speech().read() {
                return;
            }
            5
        } else {
            let s = AePedSpeechAudioEntity::can_we_play_scripted_speech();
            if !(0..5).contains(&(s as i16)) {
                return;
            }
            s
        };
        if self.get_sound_and_bank_i_ds_for_scripted_speech(script_event) == 0 {
            return;
        }
        self.is_frontend().write_raw(front_end as u8);
        self.is_forced_audible().write_raw(force_audible as u8);
        self.event_volume().write(event_volume(0x35));
        let ped = Ped::from(g::<u8>(self.entity().bits().read() as usize));
        if ped.vehicle().bits().read() != 0 && ped.ped_flags().read().bits() & 0x100 != 0 {
            let v = ae_find_vehicle_of_player();
            if rd::<u32>(g(self.entity().bits().read() as usize), 0x58C) == v {
                self.is_frontend().write(true);
            }
        }
        let ty = self.ped_audio_type().read();
        if ty == 2 {
            self.event_volume().write(THREE.get() + self.event_volume().read());
        }
        wr::<u16>(self.into(), 0xA8, slot);
        self.is_playing_speech().write(true);
        if ty == 2 {
            A_PLAYER_SPEAKING.set(1);
        }
        self.last_g_ctx().write(0xFFFF);
        self.load_and_play_speech(0);
    }
}

use sa_ai::bindings::facial_set_request as task_facial_set_request;
use crate::views::{
    AeCollisionAudioEntity, AeDoorAudioEntity, AeFireAudioEntity, AeGlobalWeaponAudioEntity, AePedAudioEntity,
    AePedSpeechAudioEntity, AePedSpeechSlot, AePedlessSpeechAudioEntity, AeSoundManager,
    AeTwinLoopSoundEntity, AeVehicleAudioEntity, AeWaterCannonAudioEntity, AeWeaponAudioEntity,
    AeWeatherAudioEntity,
};
use sa_ped::views::{AeSound, AeSoundFlags};
use sa_world::views::Ped;
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{AUDIO_EVENT_VOLUMES, DUMMY_FREQ_FLAG_MULT, DUMMY_VOL_FLAG_OFFSET, EVENT_VOLUME_OFFSET, ZERO_POINT_ZERO_SEVEN_FIVE, ZERO_POINT_ZERO_EIGHT_FIVE, HALF_8CC288, ZERO_POINT_SEVEN_NINE_THREE_SEVEN, ZERO_POINT_NINE_8CC000, ZERO_POINT_NINE_8CC014, ONE_POINT_SEVEN_EIGHT, ONE_8CC294, TWO_8CC280, TWO_8CC28C, TWO_8CC298, THREE, THREE_8C812C, SIX_8CC278, MINUS_TWELVE, MINUS_TWENTY_FOUR, MINUS_TWENTY_FOUR_8CC00C, MINUS_THREE_8CC290, MINUS_SIX_8C8128, MINUS_NINE_8CC284, FOG_HORN, SN_LAST_FIRE_FREQUENCY_INDEX, S_RAIN_SOUND_L, S_RAIN_SOUND_R, UNKNOWN_8C80EC, UNKNOWN_8C8134, UNKNOWN_8C8138, UNKNOWN_8CBD4C, UNKNOWN_8CC008, UNKNOWN_8CC01C, UNKNOWN_B61C10, UNKNOWN_B6BAA0, UNKNOWN_B6BAA4, UNKNOWN_B6BAA8, UNKNOWN_B6BAAC, UNKNOWN_B6BBA0, UNKNOWN_B6BC48};
use sa_core::rdata::{THREE_THOUSAND_SIX_HUNDRED, MINUS_THIRTY};
use crate::ped::{
    ALL_SPEECH_DISABLED, A_PLAYER_SPEAKING, CJ_FAT, CJ_GANG_BANGING, CJ_MOOD_OVERRIDE_TIME, CJ_WELL_DRESSED,
    CONVERSATION_PED1, CONVERSATION_PED2, CONVERSATION_PED_SLOT1, CONVERSATION_PED_SLOT2,
    PED_CONVERSATION_HAPPENING, PLAYER_CONVERSATION_HAPPENING, PLAYER_CONVERSATION_PED,
};
use crate::vehicle::{PLAYER_ATTACHED_FOR_RADIO, PLAYER_DRIVER, VEHICLE_AUDIO_SETTINGS_FOR_RADIO};
use sa_stream::streaming::NUM_MODELS_REQUESTED;
use sa_world::world::gamelogic::GAME_STATE;

#[hook]
impl AePedSpeechAudioEntity {
    /// Nothing without an entity (+4). A `CAESound` local (only +8 cleared in the original; the residue
    /// kept through `peek`) is initialised with bank slot `+0xA8 + 0x14` and sfx +0xA4: front end (+0x9B)
    /// at (0, 1, 0) with volume [0x8C80EC] and flags word +0x56 = 0x307; otherwise at the entity's position
    /// with volume +0xAC, flags 6 and +0x18 = [0x8C80F0] (radio player attached, 0xB6B98C) or [0x8C80F4];
    /// force audible (+0x9C): local +0x14 = [0x8C80EC]. The requested sound goes to +0xA0; when one was
    /// created: its speech slot's sound (+8) and status 5, and, unless the context (+0xB0) is 0x151 /
    /// 0x152, the ped's facial task (`GetTaskSecondary(3)`, not null-checked) gets `SetRequest(7, 2800, -1,
    /// 0)`; otherwise the slot is cleared, +0x98 = 0 (CJ: `s_bAPlayerSpeaking` = 0), +0xA8 = -1. The local
    /// is destroyed; SEH frame not reproduced.
    #[hook(addr = 0x4E5CD0, conv = thiscall, name = "CAEPedSpeechAudioEntity::PlayLoadedSound", expect = "6A FF 68 38 C0 83 00", peek = 0x80)]
    pub fn play_loaded_sound(self) {
        // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
        let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4E5CD0, -0x80);
        let snd = AeSound::from(GPtr::from_raw(buf.as_mut_ptr()).cast::<u8>());
        snd.physical_entity().clear();
        let ent = self.entity().bits().read();
        if ent != 0 {
            let pos = entity_pos(g(ent as usize));
            let slot = rd::<u16>(self.into(), 0xA8).wrapping_add(0x14) as u32;
            let sfx = (self.sound_id().read() as u16) as u32;
            let me = self.ptr().addr() as u32;
            if self.is_frontend().read() {
                sound_initialise(
                    snd.into(),
                    slot,
                    sfx,
                    me,
                    0,
                    FLT_ONE_BITS,
                    0,
                    UNKNOWN_8C80EC.get(),
                    FLT_ONE_BITS,
                    FLT_ONE_BITS,
                    FLT_ONE_BITS,
                    0,
                    0,
                    0,
                    0,
                );
                snd.flags().write(AeSoundFlags::from_bits_retain(0x307));
            } else {
                sound_initialise(
                    snd.into(),
                    slot,
                    sfx,
                    me,
                    pos[0],
                    pos[1],
                    pos[2],
                    self.event_volume().read().to_bits(),
                    FLT_ONE_BITS,
                    FLT_ONE_BITS,
                    FLT_ONE_BITS,
                    0,
                    0,
                    0,
                    0,
                );
                snd.flags().write(AeSoundFlags::from_bits_retain(6));
                let d = if PLAYER_ATTACHED_FOR_RADIO.get() != 0 {
                    0x8C80F0
                } else {
                    0x8C80F4
                };
                snd.roll_off_factor().write(f32::from_bits(g::<u32>(d).read()));
            }
            if self.is_forced_audible().read() {
                snd.volume().write(f32::from_bits(UNKNOWN_8C80EC.get()));
            }
            let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
            self.sound().bits().write(r);
            if r != 0 {
                wr::<u32>(speech_slot(rd::<i16>(self.into(), 0xA8)), 8, r);
                wr::<u16>(speech_slot(rd::<i16>(self.into(), 0xA8)), 0, 5);
                let c = self.last_g_ctx().read();
                if c != 0x152 && c != 0x151 {
                    let intel = rd::<u32>(g(self.entity().bits().read() as usize), 0x47C);
                    let t = GPtr::<u8>::addr(task_manager_get_task_secondary(g::<u8>(intel as usize + 4).into(), 3).into()) as u32;
                    task_facial_set_request(GPtr::<u8>::addr(g(t as usize)) as u32, 7, 0xAF0, 0xFFFF_FFFF, 0);
                }
            } else {
                clear_speech_slot(AePedSpeechSlot::from(speech_slot(rd::<i16>(self.into(), 0xA8))));
                self.is_playing_speech().write(false);
                if self.ped_audio_type().read() == 2 {
                    A_PLAYER_SPEAKING.set(0);
                }
                wr::<u16>(self.into(), 0xA8, 0xFFFF);
            }
        }
        sound_destructor(snd.into());
    }
}


#[hook]
impl AeVehicleAudioEntity {
    /// +0xA7 = 0, `s_pPlayerDriver` (0xB6B990) = the vehicle's driver (+0x460). By audio type (+0x80): 0 /
    /// 1: +0xAA = 0, +0xAC = 0, +0x148 / +0x14A = -1, +0xD8 = event 0x4D volume, slot 0x28's sounds
    /// cancelled when any play; with both engine banks (+0xDC, +0xDE) set: a dummy slot demanded if none
    /// (+0xE0), bank +0xDE loaded into slot 0x28 if missing, then dummy state 1 with a slot cancels engine
    /// sounds except 2 and sets state 6, else cancels all 12 and sets state 0. 4 / 5 / 6: all engine sounds
    /// cancelled, +0xDE loaded into 0x28 (cancelling the slot's sounds first) if missing, a dummy slot
    /// demanded if none, +0x22C = -1.0, +0x230 = -100.0. 2: volume, slot 0x28 cancelled, engine sounds
    /// cancelled, dummy slot if none, +0xDE loaded if missing. 3: volume, dummy slot if none. 8: as 2
    /// without cancelling engine sounds. 9: as 2 but the dummy slot only when +0xDC is set. Other types:
    /// nothing more.
    #[hook(addr = 0x4F5700, conv = thiscall, name = "CAEVehicleAudioEntity::JustGotInVehicleAsDriver", expect = "51 53 56 8B F1")]
    pub fn just_got_in_vehicle_as_driver(self) {
        let e = self;
        e.is_player_driver_about_to_exit().write(false);
        PLAYER_DRIVER.set(rd::<u32>(g(rd::<u32>(e.into(), 4) as usize), 0x460));
        let store_volume = || e.event_volume().write(event_volume(0x4D));
        let cancel_slot = || {
            if (sound_manager().are_sounds_playing_in_bank_slot(0x28) as u32) as u16 != 0 {
                sound_manager().cancel_sounds_in_bank_slot(0x28, 0);
            }
        };
        let cancel_engine = |skip: Option<u32>| {
            for i in 0..12u32 {
                if Some(i) != skip {
                    e.cancel_vehicle_engine_sound(i);
                }
            }
        };
        let demand = || {
            let r = AeVehicleAudioEntity::demand_bank_slot(e.dummy_engine_bank().read() as u32);
            e.dummy_slot().write(r as u16);
        };
        let de_loaded = || audio_hardware().is_sound_bank_loaded(e.player_engine_bank().read() as u32, 0x28) != 0;
        let load_de = || {
            audio_hardware().load_sound_bank(e.player_engine_bank().read() as u32, 0x28);
        };
        match e.au_settings().vehicle_audio_type().read() {
            0 | 1 => {
                e.au_gear().write(0);
                e.crz_count().write(0.0);
                e.ac_play_position_this_frame().write(-1);
                e.ac_play_position_last_frame().write(-1);
                store_volume();
                cancel_slot();
                if e.dummy_engine_bank().read() == 0xFFFF || e.player_engine_bank().read() == 0xFFFF {
                    return;
                }
                if e.dummy_slot().read() == 0xFFFF {
                    demand();
                }
                if !de_loaded() {
                    load_de();
                }
                if e.state().read() == 1 && e.dummy_slot().read() != 0xFFFF {
                    cancel_engine(Some(2));
                    e.state().write(6);
                } else {
                    cancel_engine(None);
                    e.state().write(0);
                }
            }
            4..=6 => {
                cancel_engine(None);
                if e.player_engine_bank().read() != 0xFFFF && !de_loaded() {
                    cancel_slot();
                    load_de();
                }
                if e.dummy_engine_bank().read() != 0xFFFF && e.dummy_slot().read() == 0xFFFF {
                    demand();
                }
                e.current_rotor_frequency().write(f32::from_bits(0xBF80_0000));
                e.current_dummy_engine_volume().write(f32::from_bits(0xC2C8_0000));
            }
            2 => {
                store_volume();
                cancel_slot();
                cancel_engine(None);
                if e.dummy_slot().read() == 0xFFFF {
                    demand();
                }
                if !de_loaded() {
                    load_de();
                }
            }
            3 => {
                store_volume();
                if e.dummy_slot().read() == 0xFFFF {
                    demand();
                }
            }
            8 => {
                store_volume();
                cancel_slot();
                if e.dummy_slot().read() == 0xFFFF {
                    demand();
                }
                if !de_loaded() {
                    load_de();
                }
            }
            9 => {
                store_volume();
                cancel_slot();
                cancel_engine(None);
                if e.dummy_slot().read() == 0xFFFF && e.dummy_engine_bank().read() != 0xFFFF {
                    demand();
                }
                if !de_loaded() {
                    load_de();
                }
            }
            _ => {}
        }
    }
}

// ---- pass 3: collision (4) -----------------------------------------------------------------------

#[hook]
impl AeCollisionAudioEntity {
    /// Events 0x7B..0x80 (the bytes' table): sfx 0x33, 0x44, 0x38 (speed 0.75), 0x38,
    /// `GetRandomNumberInRange(0xF, 0x12)`, the same with speed 0.56; others nothing. The temp sound (+8):
    /// (slot 2, sfx, `posn`, event volume, 1.5, speed, 1.0, zeros); a non-zero delay gives +0x24 = 0, +0x18
    /// = (float)(uint32)(now + delay), event +0x14, flags word +0x5E = 4; requested.
    #[hook(addr = 0x4DA070, conv = thiscall, name = "CAECollisionAudioEntity::ReportGlassCollisionEvent", expect = "51 53 8B 5C 24 0C")]
    pub fn report_glass_collision_event(self, event: u32, posn: u32, delay: u32) {
        let mut speed = FLT_ONE_BITS;
        let sfx: u32 = match event.wrapping_sub(0x7B) {
            0 => 0x33,
            1 => 0x44,
            2 => {
                speed = 0x3F40_0000;
                0x38
            }
            3 => 0x38,
            4 => crate::common::ae_random_int(0xF, 0x12) as u32,
            5 => {
                let r = crate::common::ae_random_int(0xF, 0x12) as u32;
                speed = 0x3F0F_5C29;
                r
            }
            _ => return,
        };
        let vol = event_volume(event);
        let p = Vector::from(g::<u8>(posn as usize));
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            2,
            sfx,
            self.ptr().addr() as u32,
            p.x().read().to_bits(),
            p.y().read().to_bits(),
            p.z().read().to_bits(),
            vol.to_bits(),
            0x3FC0_0000,
            speed,
            FLT_ONE_BITS,
            0,
            0,
            0,
            0,
        );
        if delay != 0 {
            self.temp_sound().speed().write(0.0);
            let t = sa_core::timer::TIME_MS.get().wrapping_add(delay);
            self.temp_sound().client_variable().write(t as f32);
            self.temp_sound().event().write(event as i32);
            self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(4));
        }
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// The vector by value, `ret 0x10`. Bank 0x27 must be in slot 2 (else loaded unless the loading tune
    /// plays). Volume = event 0x76 volume + offset. The temp sound (+8): (slot 2, sfx 0x43, `posn`, volume,
    /// 2.5, 1.26, 1.0, 0, flags 4, 0, 0), event +0x14 = 1, requested; then (sfx 0x42, speed 0.0) with event
    /// 2 and +0x18 = (float)(uint32)(now + 166), requested.
    #[hook(addr = 0x4DA190, conv = thiscall, name = "CAECollisionAudioEntity::ReportWaterSplash-at-position", expect = "51 53 55 56 57")]
    pub fn collision_report_water_splash_at_position(self, px: u32, py: u32, pz: u32, vol_offset: f32) {
        if audio_hardware().is_sound_bank_loaded(0x27, 2) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x27, 2);
            }
            return;
        }
        let vol = (event_volume(0x76) + vol_offset).to_bits();
        let me = self.ptr().addr() as u32;
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            2,
            0x43,
            me,
            px,
            py,
            pz,
            vol,
            0x4020_0000,
            0x3FA1_47AE,
            FLT_ONE_BITS,
            0,
            4,
            0,
            0,
        );
        self.temp_sound().event().write(1);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        sound_initialise(
            snd.into(),
            2,
            0x42,
            me,
            px,
            py,
            pz,
            vol,
            0x4020_0000,
            0,
            FLT_ONE_BITS,
            0,
            4,
            0,
            0,
        );
        self.temp_sound().event().write(2);
        let t = sa_core::timer::TIME_MS.get().wrapping_add(0xA6);
        self.temp_sound().client_variable().write(t as f32);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

// ---- pass 3: weapon (2) --------------------------------------------------------------------------

#[hook]
impl AeWeaponAudioEntity {
    /// Without a loop sound (+0x9C): the temp sound (+8) (slot 5, sfx 0xA, the physical's position, event
    /// 0x9E volume, 0.66, 1.0, 1.0, 0, flags 0x84, 0, 0), registered with the physical, requested -> +0x9C.
    #[hook(addr = 0x503870, conv = thiscall, name = "CAEWeaponAudioEntity::PlayFlameThrowerIdleGasLoop", expect = "53 56 57 8B F9")]
    pub fn play_flame_thrower_idle_gas_loop(self, physical: u32) {
        if self.flame_thrower_idle_gas_loop_sound().is_some() {
            return;
        }
        let phys: GPtr<u8> = g(physical as usize);
        let p = entity_pos(phys);
        let vol = event_volume(0x9E);
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            0xA,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            0x3F28_F5C3,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0x84,
            0,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        let r = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        self.flame_thrower_idle_gas_loop_sound().bits().write(r);
    }

    /// No physical or bank 0x24 not in slot 0x28 -> chainsaw state +0x80 = 4. Otherwise, unless the state
    /// is already 3, the temp sound (+8) (slot 0x28, sfx 2, the physical's position, event 0x9A volume,
    /// 0.66, 1.0, 1.0, 0, flags 0x84, 0, 0) is registered with the physical, event +0x14 = 0xC, requested;
    /// state = 3.
    #[hook(addr = 0x504AA0, conv = thiscall, name = "CAEWeaponAudioEntity::PlayChainsawStopSound", expect = "55 8B 6C 24 08")]
    pub fn play_chainsaw_stop_sound(self, physical: u32) {
        if physical == 0 || audio_hardware().is_sound_bank_loaded(0x24, 0x28) == 0 {
            self.chainsaw_state().write(4);
            return;
        }
        if self.chainsaw_state().read() != 3 {
            let vol = event_volume(0x9A);
            let phys: GPtr<u8> = g(physical as usize);
            let p = entity_pos(phys);
            let snd = self.temp_sound();
            sound_initialise(
                snd.into(),
                0x28,
                2,
                self.ptr().addr() as u32,
                p[0],
                p[1],
                p[2],
                vol.to_bits(),
                0x3F28_F5C3,
                FLT_ONE_BITS,
                FLT_ONE_BITS,
                0,
                0x84,
                0,
                0,
            );
            sound_register_with_physical_entity(snd.into(), phys);
            self.temp_sound().event().write(0xC);
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        }
        self.chainsaw_state().write(3);
    }

    /// No physical -> minigun state +0x7F = 3. State 2: stays 2. Bank 0x8F must be in slot 5 (else loaded
    /// unless the loading tune plays; state unchanged). The temp sound (+8): (slot 5, sfx 0x3F, the
    /// physical's position, event 0x9D volume, max distance [0x85BA50] * (1.0, or [0x859BB4] for a vehicle
    /// (+0x36 & 7 == 2) of class 4 at +0x594, which also uses speed 0.79 instead of 1.0), 1.0, 0, flags
    /// 0x84, 0, 0), registered, event +0x14 = 8, requested; state = 2.
    #[hook(addr = 0x504960, conv = thiscall, name = "CAEWeaponAudioEntity::PlayMiniGunStopSound", expect = "83 EC 08 55 8B 6C 24 10")]
    pub fn play_mini_gun_stop_sound(self, physical: u32) {
        if physical == 0 {
            self.mini_gun_state().write(3);
            return;
        }
        if self.mini_gun_state().read() != 2 {
            if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
                if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                    audio_hardware().load_sound_bank(0x8F, 5);
                }
                return;
            }
            let vol = event_volume(0x9D);
            let phys: GPtr<u8> = g(physical as usize);
            let (k, speed) = if rd::<u8>(phys, 0x36) & 7 == 2 && rd::<u32>(phys, 0x594) == 4 {
                (NINE_FIFTHS.get(), 0x3F4B_2FECu32)
            } else {
                (1.0f32, FLT_ONE_BITS)
            };
            let p = entity_pos(phys);
            let max_dist = k * ZERO_POINT_66.get();
            let snd = self.temp_sound();
            sound_initialise(
                snd.into(),
                5,
                0x3F,
                self.ptr().addr() as u32,
                p[0],
                p[1],
                p[2],
                vol.to_bits(),
                max_dist.to_bits(),
                speed,
                FLT_ONE_BITS,
                0,
                0x84,
                0,
                0,
            );
            sound_register_with_physical_entity(snd.into(), phys);
            self.temp_sound().event().write(8);
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        }
        self.mini_gun_state().write(2);
    }

    /// Bank 0x8F must be in slot 5 (else loaded unless the loading tune plays). The temp sound (+8): (slot
    /// 5, sfx, the physical's position, event volume + offset, 1.0, speed, 1.0, 0, flags 0xA4, 0, 0),
    /// registered with the physical, event +0x14 = `soundEvent`, requested.
    #[hook(addr = 0x504610, conv = thiscall, name = "CAEWeaponAudioEntity::PlayWeaponLoopSound", expect = "53 56 57 6A 05")]
    #[allow(clippy::too_many_arguments)]
    pub fn play_weapon_loop_sound(self, physical: u32, sfx: u32, event: u32, vol_offset: f32, speed: u32, sound_event: u32) {
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let vol = event_volume(event) + vol_offset;
        let phys: GPtr<u8> = g(physical as usize);
        let p = entity_pos(phys);
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            FLT_ONE_BITS,
            speed,
            FLT_ONE_BITS,
            0,
            0xA4,
            0,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        self.temp_sound().event().write(sound_event as i32);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// `ret 0xC`. Bank 0x8F must be in slot 5 (else loaded unless the loading tune plays). The temp sound
    /// (+8): (slot 5, sfx 0x2D, the physical's position, event volume + offset, 0.66, 1.0, 1.0, 0, flags
    /// 0x90, 0, 0), registered with the physical, requested.
    #[hook(addr = 0x5046F0, conv = thiscall, name = "CAEWeaponAudioEntity::PlayCameraSound", expect = "53 56 57 6A 05")]
    pub fn play_camera_sound(self, physical: u32, event: u32, vol_offset: f32) {
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let vol = event_volume(event) + vol_offset;
        let phys: GPtr<u8> = g(physical as usize);
        let p = entity_pos(phys);
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            0x2D,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            0x3F28_F5C3,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0x90,
            0,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// Nothing without a physical; bank 0x8F must be in slot 5 (else loaded unless the loading tune plays).
    /// Weapon types 22..34 (the bytes' table; `r` = event != 0x92): 22, 23 -> 0x42 / 0x37 (event 0x92); 24
    /// -> 0x33 / 0x37; 25, 27 -> 0x47 + r; 26 -> 0x45 + r; 28, 29, 32 -> 0x54 + r; 30, 31 -> 0x1F + r; 33
    /// -> only event 0x92: 0x20 with volume offset -6.0; 34 -> 0x20 / 0x37; other types nothing. The temp
    /// sound (+8): (slot 5, sfx, the physical's position, event volume + offset, 0.66, 1.0, 1.0, 0, flags
    /// 0x80, 0, 0), registered with the physical, requested.
    #[hook(addr = 0x503690, conv = thiscall, name = "CAEWeaponAudioEntity::WeaponReload", expect = "51 53 55 56 57")]
    pub fn weapon_reload(self, ty: u32, physical: u32, event: u32) {
        if physical == 0 {
            return;
        }
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let r = (event != 0x92) as u32;
        let mut offset = 0.0f32;
        let sfx: u32 = match ty.wrapping_sub(0x16) {
            0 | 1 => {
                if r != 0 {
                    0x42
                } else {
                    0x37
                }
            }
            2 => {
                if r != 0 {
                    0x33
                } else {
                    0x37
                }
            }
            3 | 5 => 0x47 + r,
            4 => 0x45 + r,
            6 | 7 | 10 => 0x54 + r,
            8 | 9 => 0x1F + r,
            11 => {
                if r != 0 {
                    return;
                }
                offset = f32::from_bits(0xC0C0_0000);
                0x20
            }
            12 => {
                if r != 0 {
                    0x20
                } else {
                    0x37
                }
            }
            _ => return,
        };
        let vol = event_volume(event) + offset;
        let phys: GPtr<u8> = g(physical as usize);
        let p = entity_pos(phys);
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            sfx,
            self.ptr().addr() as u32,
            p[0],
            p[1],
            p[2],
            vol.to_bits(),
            0x3F28_F5C3,
            FLT_ONE_BITS,
            FLT_ONE_BITS,
            0,
            0x80,
            0,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }

    /// Bank 0x8F must be in slot 5 (else loaded unless the loading tune plays). Volume = event volume +
    /// offset. sfx1 != -1: temp sound (+8) (slot 5, sfx1, the physical's position, volume - [0x858B44],
    /// 0.66, speed, 1.0, 0, flags 0x84, 0.02, 0), registered, requested. Bank 0x8A must be in slot 0x13
    /// (else loaded). sfx2 != -1: (slot 0x13, sfx2, volume - [0x858BA4], 2.0, speed * [0x862E18], 1.0, 0,
    /// 0x84, 0, 0), registered, event +0x14 = 2, requested.
    #[hook(addr = 0x504470, conv = thiscall, name = "CAEWeaponAudioEntity::PlayFlameThrowerSounds", expect = "53 55 56 57 6A 05")]
    #[allow(clippy::too_many_arguments)]
    pub fn play_flame_thrower_sounds(self, physical: u32, sfx1: u32, sfx2: u32, event: u32, vol_offset: f32, speed: u32) {
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let vol = event_volume(event) + vol_offset;
        let phys: GPtr<u8> = g(physical as usize);
        let me = self.ptr().addr() as u32;
        let snd = self.temp_sound();
        if sfx1 as u16 != 0xFFFF {
            let p = entity_pos(phys);
            let v1 = vol - SIX.get();
            sound_initialise(
                snd.into(),
                5,
                sfx1,
                me,
                p[0],
                p[1],
                p[2],
                v1.to_bits(),
                0x3F28_F5C3,
                speed,
                FLT_ONE_BITS,
                0,
                0x84,
                0x3CA3_D70A,
                0,
            );
            sound_register_with_physical_entity(snd.into(), phys);
            sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        }
        if audio_hardware().is_sound_bank_loaded(0x8A, 0x13) == 0 {
            audio_hardware().load_sound_bank(0x8A, 0x13);
            return;
        }
        if sfx2 as u16 == 0xFFFF {
            return;
        }
        let p = entity_pos(phys);
        let s2 = f32::from_bits(speed) * ZERO_POINT_SEVEN_NINE_THREE_SEVEN.get();
        let v2 = vol - TWENTY.get();
        sound_initialise(
            snd.into(),
            0x13,
            sfx2,
            me,
            p[0],
            p[1],
            p[2],
            v2.to_bits(),
            0x4000_0000,
            s2.to_bits(),
            FLT_ONE_BITS,
            0,
            0x84,
            0,
            0,
        );
        sound_register_with_physical_entity(snd.into(), phys);
        self.temp_sound().event().write(2);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}


#[hook]
impl AeWeaponAudioEntity {
    /// Events 0x96 / 0x91 and 0x95: unless the fire flag +0x7D is set, `PlayGunSounds(physical, 0xF, 0x10,
    /// 0xB, 0xC, 0xD, 0x96 (0x98 for 0x95), 0, 1.0, 1.0)` and +0x7D = 1; then state +0x7F = 1. Event 0x97:
    /// without the spin flag +0x7C, bank 0x8F must be in slot 5 (else: loading tune -> return; otherwise
    /// `LoadSoundBank` and return, the original's tail jump), the temp sound (+8) (slot 5, sfx 0xE, the
    /// physical's position, event 0x97 volume, 0.66, 1.0, 0.0, 0, flags 0x84, 0, 0) registered, event +0x14
    /// = 5, requested, +0x7C = 1; then state = 0. All but the early returns end with +0x90 = now (other
    /// events only that).
    #[hook(addr = 0x5047C0, conv = thiscall, name = "CAEWeaponAudioEntity::PlayMiniGunFireSounds", expect = "8B 44 24 08 3D 96 00 00 00")]
    pub fn play_mini_gun_fire_sounds(self, physical: u32, event: u32) {
        match event {
            0x96 | 0x91 | 0x95 => {
                if !self.is_mini_gun_fire_active().read() {
                    let ev = if event == 0x95 { 0x98 } else { 0x96 };
                    self.play_gun_sounds(g::<u8>(physical as usize), 0xF, 0x10, 0xB, 0xC, 0xD, ev, 0.0, f32::from_bits(FLT_ONE_BITS), f32::from_bits(FLT_ONE_BITS));
                    self.is_mini_gun_fire_active().write(true);
                }
                self.mini_gun_state().write(1);
            }
            0x97 => {
                if !self.is_mini_gun_spin_active().read() {
                    if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
                        if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                            audio_hardware().load_sound_bank(0x8F, 5);
                        }
                        return;
                    }
                    let vol = event_volume(0x97);
                    let phys: GPtr<u8> = g(physical as usize);
                    let p = entity_pos(phys);
                    let snd = self.temp_sound();
                    sound_initialise(
                        snd.into(),
                        5,
                        0xE,
                        self.ptr().addr() as u32,
                        p[0],
                        p[1],
                        p[2],
                        vol.to_bits(),
                        0x3F28_F5C3,
                        FLT_ONE_BITS,
                        0,
                        0,
                        0x84,
                        0,
                        0,
                    );
                    sound_register_with_physical_entity(snd.into(), phys);
                    self.temp_sound().event().write(5);
                    sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
                    self.is_mini_gun_spin_active().write(true);
                }
                self.mini_gun_state().write(0);
            }
            _ => {}
        }
        self.last_mini_gun_fire_time_ms().write(sa_core::timer::TIME_MS.get());
    }

    /// Bank 0x8F must be in slot 5 (else: unless the loading tune plays, `LoadSoundBank` through the
    /// original's tail jump). `ResolveProbability(0.5)` picks speeds (1.19, 1.0) or (1.0, 1.19). The temp
    /// sound (+8) is initialised (slot 5, sfx, (-1, 0, 0), event volume - [0x85EED4], 1.0, first speed,
    /// 1.0, zeros), flags word +0x5E = 0x1001, requested; then at (1, 0, 0) with the second speed,
    /// likewise.
    #[hook(addr = 0x503500, conv = thiscall, name = "CAEWeaponAudioEntity::PlayGoggleSound", expect = "83 EC 20 8B 44 24 28")]
    pub fn play_goggle_sound(self, sfx: u32, event: u32) {
        let vol = event_volume(event);
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
                audio_hardware().load_sound_bank(0x8F, 5);
            }
            return;
        }
        let (s1, s2) = if ae_resolve_probability_bits(f32::from_bits(0x3F00_0000)) != 0 {
            (0x3F98_3809u32, FLT_ONE_BITS)
        } else {
            (FLT_ONE_BITS, 0x3F98_3809u32)
        };
        let vol2 = (vol - NINE_AT_85EED4.get()).to_bits();
        let me = self.ptr().addr() as u32;
        let snd = self.temp_sound();
        sound_initialise(
            snd.into(),
            5,
            sfx,
            me,
            0xBF80_0000,
            0,
            0,
            vol2,
            FLT_ONE_BITS,
            s1,
            FLT_ONE_BITS,
            0,
            0,
            0,
            0,
        );
        self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x1001));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
        sound_initialise(
            snd.into(),
            5,
            sfx,
            me,
            FLT_ONE_BITS,
            0,
            0,
            vol2,
            FLT_ONE_BITS,
            s2,
            FLT_ONE_BITS,
            0,
            0,
            0,
            0,
        );
        self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x1001));
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, snd.ptr().addr() as u32);
    }
}

/// `vector_magnitude_sqr_st0` with its ST0 result as `X87` (orig! returns stay register-sized).
fn vector_magnitude_sqr(v: GPtr<u8>) -> crate::common::X87 {
    crate::common::X87::from_f64_exact(vector_magnitude_sqr_st0(v.cast::<u8>()).to_f64())
}

/// `speech_get_speech_context_volume_offset_call_st0` with its ST0 result as `X87`.
#[allow(dead_code)]
fn speech_get_speech_context_volume_offset_call(this: GPtr<u8>, ctx: u32) -> crate::common::X87 {
    crate::common::X87::from_f64_exact(speech_get_speech_context_volume_offset_call_st0(this, ctx))
}

/// Phase B target of `speech_get_speech_context_volume_offset_call_st0`: the port's ST0 result as f64.
#[allow(dead_code)]
fn speech_get_speech_context_volume_offset_target_f64(this: GPtr<u8>, ctx: u32) -> f64 {
    AePedSpeechAudioEntity::from(this).get_speech_context_volume_offset_port(ctx).to_f64()
}

#[cfg(test)]
mod image_constant_tests {
    use super::*;

    #[test]
    fn constants_equal_the_original_bytes() {
        sa_testkit::check_image_bytes(0x4F4F48, &VEHICLE_TYPE_FOR_AUDIO_INDEX);
        sa_testkit::check_image_bytes(0x4DADAC, &OBJECT_DESTRUCTION_INDEX);
        sa_testkit::check_image_bytes(0x4E1C7C, &PED_SWING_WEAPON_INDEX);
        sa_testkit::check_image_bytes(0x501640, &DUMMY_ENGINE_STATE_INDEX);
        sa_testkit::check_image_bytes(0x4F7998, &VEHICLE_INIT_MODEL_INDEX);
    }
}
