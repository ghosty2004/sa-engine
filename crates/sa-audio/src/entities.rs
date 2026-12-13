//! The smaller `CAE*AudioEntity` classes (PORT-AUDIO): `CAEWeaponAudioEntity`,
//! `CAEGlobalWeaponAudioEntity`, `CAECollisionAudioEntity`, `CAEDoorAudioEntity`, `CAEFireAudioEntity`,
//! `CAEExplosionAudioEntity`, `CAEWeatherAudioEntity`, `CAEScriptAudioEntity`, `CAEFrontendAudioEntity`,
//! `CAEPoliceScannerAudioEntity`, `CAETwinLoopSoundEntity`, `CAEWaterCannonAudioEntity`.
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids.
//!
//! Common `CAEAudioEntity` layout: +0 vtable, +4 entity, +0x7C.. class fields.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use sa_core::timer::{TIME_MS, TIME_MS_PAUSE_MODE};

use crate::common::{ae_random_int, audio_engine, audio_hardware, ftol32, g, rd, sound_manager, wr, x};
use crate::views::{AeCollisionAudioEntity, AeDoorAudioEntity, AeExplosionAudioEntity, AeFireAudioEntity, AeFrontendAudioEntity, AeGlobalWeaponAudioEntity, AeScriptAudioEntity, AeTwinLoopSoundEntity, AeWaterCannonAudioEntity, AeWeaponAudioEntity, AeWeatherAudioEntity};
use sa_ped::views::AeSound;
use sa_core::view::View;

sa_core::globals! {
    list GLOBALS;
    /// `CAEPoliceScannerAudioEntity::s_fVolumeOffset`
    pub static PS_VOLUME_OFFSET @ 0xB61CF8: u32 = 0;
    /// `CAEPoliceScannerAudioEntity::s_bStoppingScanner`
    pub static PS_STOPPING_SCANNER @ 0xB61CFC: u8 = 0;
    /// `CAEPoliceScannerAudioEntity::s_pSound` (`CAESound*`)
    pub static PS_SOUND @ 0xB61D00: u32 = 0;
    /// `CAEPoliceScannerAudioEntity::s_pCurrentSlots`
    pub static PS_CURRENT_SLOTS @ 0xB61D10: u32 = 0;
    /// `CAEPoliceScannerAudioEntity::s_pPSControlling`
    pub static PS_CONTROLLING @ 0xB61D48: u32 = 0;
    /// `CAEPoliceScannerAudioEntity::s_nScannerPlaybackState`
    pub static PS_PLAYBACK_STATE @ 0xB61D4C: u16 = 0;
    /// `CAEPoliceScannerAudioEntity::s_bScannerDisabled`
    pub static PS_SCANNER_DISABLED @ 0xB61D4E: u8 = 0;
    /// `CAEPoliceScannerAudioEntity::s_NextNewScannerDialogueTime`
    pub static PS_NEXT_DIALOGUE_TIME @ 0xB61D50: u32 = 0;
}
pub use crate::bindings::sound_set_position;
pub use crate::bindings::sound_stop_and_forget;
pub use sa_world::bindings::engine_is_loading_tune_active;
pub use crate::bindings::ps_finished_playing_call as ps_finished_playing_scanner_dialogue;
pub use sa_world::bindings::sound_dtor as sound_destructor;
use sa_core::views::Entity;
orig! {
    impl AeWeaponAudioEntity {
        pub fn weapon_fire(self, ty: u32, physical: u32, event: u32) = thiscall 0x504F80 => unported;
    }
}

/// `CAECollisionAudioEntity` sound-id ranges per surface: 16-byte rows `{ .., +0 min, +4 max, .. }` at
/// 0x8AD908 (`.data`).
const COLLISION_SOUND_RANGES: usize = 0x8AD908;
/// 0.0f (`.rdata`)
const FLT_0: usize = 0x858B50;
/// 1.0f (`.rdata`)
const FLT_1: usize = 0x858624;

/// Stops and forgets the `CAESound*` stored at `this + off` and clears it.
pub fn stop_sound_field(this: GPtr<u8>, off: isize) {
    let s = rd::<u32>(this, off);
    if s != 0 {
        sound_stop_and_forget(g(s as usize));
        wr::<u32>(this, off, 0);
    }
}

// ---- CAEWeaponAudioEntity -------------------------------------------------------------------------

#[hook]
impl AeWeaponAudioEntity {
    /// +0x7F = 3, +0x80 = 4; bank 0x8F into slot 5 unless the loading tune is playing.
    #[hook(addr = 0x503450, conv = thiscall, name = "CAEWeaponAudioEntity::Initialise", expect = "C6 41 7F 03 C6 81 80 00 00 00 04")]
    pub fn initialise(self) {
        self.mini_gun_state().write(3);
        self.chainsaw_state().write(4);
        if engine_is_loading_tune_active(GPtr::from(audio_engine())) == 0 {
            audio_hardware().load_sound_bank(0x8F, 5);
        }
    }

    /// Cancels every sound it owns.
    #[hook(addr = 0x503480, conv = thiscall, name = "CAEWeaponAudioEntity::Terminate", expect = "6A 01 51 B9 B0 2C B6 00")]
    pub fn terminate(self) {
        sound_manager().cancel_sounds_owned_by_audio_entity(self.ptr().addr() as u32, 1);
    }

    /// The sound at +0x9C.
    #[hook(addr = 0x5034E0, conv = thiscall, name = "CAEWeaponAudioEntity::StopFlameThrowerIdleGasLoop", expect = "56 8B F1 8B 8E 9C 00 00 00")]
    pub fn stop_flame_thrower_idle_gas_loop(self) {
        stop_sound_field(self.into(), 0x9C);
    }
}

// ---- CAEGlobalWeaponAudioEntity ------------------------------------------------------------------

#[hook]
impl AeGlobalWeaponAudioEntity {
    /// With a physical, events 0x91 / 0x95 fire, 0x92 / 0x93 reload, 0x94 fires a projectile; others
    /// ignored.
    #[hook(addr = 0x4DFAA0, conv = thiscall, name = "CAEGlobalWeaponAudioEntity::AddAudioEvent", expect = "8B 54 24 0C 85 D2")]
    pub fn add_audio_event(self, event: u32, ty: u32, physical: u32) {
        if physical == 0 {
            return;
        }
        match event.wrapping_sub(0x91) {
            0 | 4 => AeWeaponAudioEntity::from(self.ptr()).weapon_fire(ty, physical, event),
            1 | 2 => AeWeaponAudioEntity::from(self.ptr()).weapon_reload(ty, physical, event),
            3 => self.projectile_fire(ty, physical, event),
            _ => {}
        }
    }
}

// ---- CAECollisionAudioEntity ----------------------------------------------------------------------

#[hook]
impl AeCollisionAudioEntity {
    /// Banks 0x27 -> slot 2, 0x1B -> slot 3.
    #[hook(addr = 0x4DA050, conv = thiscall, name = "CAECollisionAudioEntity::InitialisePostLoading", expect = "6A 02 6A 27 B9 B8 F8 B5 00")]
    pub fn initialise_post_loading(self) {
        audio_hardware().load_sound_bank(0x27, 2);
        audio_hardware().load_sound_bank(0x1B, 3);
    }

    /// The 300 collision entries (0x14 bytes from +0x208) cleared with both surfaces 0xC3, the
    /// last-sound-id words +0x7C..+0x201 and +0x202 = -1, +0x204 = 0.
    #[hook(addr = 0x5B9BD0, conv = thiscall, name = "CAECollisionAudioEntity::Initialise", expect = "53 56 8B F1 33 C9")]
    pub fn initialise(self) {
        self.num_active_collision_sounds().write(0);
        for i in 0..300isize {
            let e = self.ptr().byte_add(0x208 + i * 0x14);
            wr::<u32>(e, 0, 0);
            wr::<u32>(e, 4, 0);
            wr::<u8>(e, 0x11, 0xC3);
            wr::<u8>(e, 0x12, 0xC3);
            wr::<u32>(e, 8, 0);
            wr::<u8>(e, 0x10, 0);
            wr::<u32>(e, 0xC, 0);
        }
        for i in 0..0x61isize {
            wr::<u32>(self.into(), 0x7C + i * 4, 0xFFFF_FFFF);
        }
        self.collision_sound_id_history().at(194).write(-1);
        self.last_bullet_hit_sound_id().write(-1);
    }

    /// Every entry in state 2 whose end time (+0xC) has passed (`now` read once, unsigned compare) stops
    /// its sound (+8, kept non-null check), is cleared (surfaces 0xC3) and the active count (+0x204) drops.
    #[hook(addr = 0x4DA2C0, conv = thiscall, name = "CAECollisionAudioEntity::Service", expect = "51 A1 84 CB B7 00")]
    pub fn service(self) {
        let now = TIME_MS.get();
        for i in 0..300isize {
            let e = self.ptr().byte_add(0x208 + i * 0x14);
            if rd::<u8>(e, 0x10) != 2 || now < rd::<u32>(e, 0xC) {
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

    /// The first entry without a sound (+8) gets the arguments; status 2 ends at now + 100 ms, others 0;
    /// the active count (+0x204) grows. Nothing when all 300 are used.
    #[hook(addr = 0x4DAAC0, conv = thiscall, name = "CAECollisionAudioEntity::AddCollisionSoundToList", expect = "33 C0 8D 91 10 02 00 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_collision_sound_to_list(self, e1: u32, e2: u32, surf1: u32, surf2: u32, sound: u32, status: u32) {
        for i in 0..300isize {
            let e = self.ptr().byte_add(0x208 + i * 0x14);
            if rd::<u32>(e, 8) != 0 {
                continue;
            }
            wr::<u32>(e, 0, e1);
            wr::<u32>(e, 4, e2);
            wr::<u8>(e, 0x11, surf1 as u8);
            wr::<u8>(e, 0x12, surf2 as u8);
            wr::<u32>(e, 8, sound);
            wr::<u8>(e, 0x10, status as u8);
            let end = if status == 2 {
                TIME_MS.get().wrapping_add(100)
            } else {
                0
            };
            wr::<u32>(e, 0xC, end);
            self.num_active_collision_sounds().write((self.num_active_collision_sounds().read() as u32).wrapping_add(1) as i32);
            return;
        }
    }

    /// Only with bank 0x1B in slot 3; a vehicle (`[+0x36] & 7 == 2`) replaces the low byte of the surface
    /// dword with 0xBC when its subclass (+0x594) is 10, else 0x3F; then plays the bullet hit sound.
    #[hook(addr = 0x4DBDF0, conv = thiscall, name = "CAECollisionAudioEntity::ReportBulletHit", expect = "56 6A 03 8B F1")]
    pub fn report_bullet_hit(self, entity: GPtr<u8>, surface: u32, posn: u32, angle: u32) {
        let entity_view = Entity::from(entity);
        if audio_hardware().is_sound_bank_loaded(0x1B, 3) == 0 {
            return;
        }
        let mut sf = surface;
        if !entity.is_null() && entity_view.info().kind().get() == 2 {
            let b: u32 = if rd::<u32>(entity, 0x594) == 10 {
                0xBC
            } else {
                0x3F
            };
            sf = (sf & 0xFFFF_FF00) | b;
        }
        self.play_bullet_hit_collision_sound(sf, posn, angle);
    }

    /// By the sound's event (+0xC): 2 / 3 / 128 set the speed (+0x1C) to 1.26 / 0.94 / 0.56 once playing
    /// (`pos >= 0`) and `now >= _ftol(sound +0x10)`; 1 nothing; any other event, when finished (`pos ==
    /// -1`), clears the collision entry holding the sound.
    #[hook(addr = 0x4DA370, conv = thiscall, name = "CAECollisionAudioEntity::UpdateParameters", expect = "56 8B 74 24 08")]
    pub fn update_parameters(self, sound: GPtr<u8>, pos: u32) {
        let p = pos as u16 as i16;
        let speed = match rd::<u32>(sound, 0xC) {
            1 => return,
            2 => 0x3FA1_47AE,
            3 => 0x3F70_A3D7,
            128 => 0x3F0F_5C29,
            _ => {
                if p != -1 {
                    return;
                }
                for i in 0..300isize {
                    let e = self.ptr().byte_add(0x208 + i * 0x14);
                    if rd::<u32>(e, 8) != sound.addr() as u32 {
                        continue;
                    }
                    wr::<u32>(e, 0, 0);
                    wr::<u32>(e, 4, 0);
                    wr::<u8>(e, 0x11, 0xC3);
                    wr::<u8>(e, 0x12, 0xC3);
                    wr::<u32>(e, 8, 0);
                    wr::<u8>(e, 0x10, 0);
                    self.num_active_collision_sounds().write((self.num_active_collision_sounds().read() as u32).wrapping_sub(1) as i32);
                    return;
                }
                return;
            }
        };
        if p < 0 {
            return;
        }
        let start = ftol32(x(rd::<f32>(sound, 0x10))) as u32;
        if TIME_MS.get() < start {
            return;
        }
        wr::<u32>(sound, 0x1C, speed);
    }

    /// The surface's single id, or `GetRandomNumberInRange(min, max)` (the audio RNG, as the exe) redrawn
    /// until it differs from the surface's last id (+0x7C + 2 * surface, compared as int16). Returns the
    /// full EAX.
    #[hook(addr = 0x4DAA50, conv = thiscall, name = "CAECollisionAudioEntity::ChooseCollisionSoundID", expect = "53 56 57 0F B6 7C 24 10")]
    pub fn choose_collision_sound_id(self, surface: u32) -> u32 {
        let sf = surface as u8 as usize;
        let row = COLLISION_SOUND_RANGES + (sf << 4);
        let min = g::<i32>(row).read();
        if min == g::<i32>(row + 4).read() {
            return min as u32;
        }
        loop {
            let r = ae_random_int(g::<i32>(row).read(), g::<i32>(row + 4).read());
            if r as u16 != rd::<u16>(self.into(), 0x7C + sf as isize * 2) {
                return r as u32;
            }
        }
    }
}

// ---- CAEDoorAudioEntity ---------------------------------------------------------------------------

#[hook]
impl AeDoorAudioEntity {
    /// Bank 0x33 into slot 0x1F.
    #[hook(addr = 0x5B9A80, conv = cdecl, name = "CAEDoorAudioEntity::StaticInitialise", expect = "6A 1F 6A 33 B9 B8 F8 B5 00")]
    pub fn static_initialise() {
        audio_hardware().load_sound_bank(0x33, 0x1F);
    }

    /// Clears the two times at +0x7C / +0x80 and cancels its sounds.
    #[hook(addr = 0x4DC6B0, conv = thiscall, name = "CAEDoorAudioEntity::Reset", expect = "33 C0 6A 01 89 41 7C")]
    pub fn reset(self) {
        self.time().write(0);
        self.moving_door_time().write(0);
        sound_manager().cancel_sounds_owned_by_audio_entity(self.ptr().addr() as u32, 1);
    }

    /// Only event 0xA3, when no such sound plays for `this` and more than 4000 ms passed since the last one
    /// (+0x80, unsigned): plays sfx 1 at the physical's position (matrix +0x30 or placement +4) and records
    /// the time (`now` read on entry).
    #[hook(addr = 0x4DC9F0, conv = thiscall, name = "CAEDoorAudioEntity::AddAudioEvent-1", expect = "81 7C 24 04 A3 00 00 00")]
    pub fn door_add_audio_event_1(self, event: u32, physical: GPtr<u8>) {
        let now = TIME_MS.get();
        if event != 0xA3 {
            return;
        }
        if (sound_manager().are_sounds_of_this_event_playing_for_this_entity(0xA3, self.ptr().addr() as u32) as u32) as u16 != 0 {
            return;
        }
        if now <= self.moving_door_time().read().wrapping_add(4000) {
            return;
        }
        let m = rd::<u32>(physical, 0x14);
        let pos = if m != 0 {
            m.wrapping_add(0x30)
        } else {
            physical.byte_add(4).addr() as u32
        };
        self.play_door_sound(1, 0xA3, pos, 0.0, 0x3F80_0000);
        self.moving_door_time().write(now);
    }

    /// While a door sound plays (`pos > 0`), an opening (0x9F) / closing (0xA1) sound more than 10 s after
    /// the last change (+0x7C, unsigned, `now` read on entry) becomes the "fully open / shut" sound (0xA0 /
    /// 0xA2, sfx 2, at the sound's position +0x24, speed 1.0 / 0.79) when that is not yet playing and the
    /// moving sound still is (all sounds of `this` cancelled first); the time is recorded and the sound
    /// forgotten. Within the 10 s the sound is only forgotten when the end sound already plays.
    #[hook(addr = 0x4DCA60, conv = thiscall, name = "CAEDoorAudioEntity::UpdateParameters", expect = "66 83 7C 24 08 00")]
    pub fn update_parameters(self, sound: AeSound, pos: u32) {
        let now = TIME_MS.get();
        if pos as u16 as i16 <= 0 {
            return;
        }
        let (end_event, speed) = match sound.event().read() as u32 {
            0x9F => (0xA0u32, 0x3F80_0000u32),
            0xA1 => (0xA2, 0x3F4A_3D71),
            _ => return,
        };
        let playing =
            |ev: u32| (sound_manager().are_sounds_of_this_event_playing_for_this_entity(ev, self.ptr().addr() as u32) as u32) as u16 != 0;
        if now <= self.time().read().wrapping_add(10000) {
            if playing(end_event) {
                sound_stop_and_forget(sound.into());
            }
            return;
        }
        if !playing(end_event) && playing(end_event - 1) {
            sound_manager().cancel_sounds_owned_by_audio_entity(self.ptr().addr() as u32, 1);
            self.play_door_sound(2, end_event, sound.curr_pos().ptr().addr() as u32, 0.0, speed);
        }
        self.time().write(now);
        sound_stop_and_forget(sound.into());
    }
}

// ---- CAEFireAudioEntity ---------------------------------------------------------------------------

#[hook]
impl AeFireAudioEntity {
    /// Bank 0x34 into slot 4.
    #[hook(addr = 0x5B9A90, conv = cdecl, name = "CAEFireAudioEntity::StaticInitialise", expect = "6A 04 6A 34 B9 B8 F8 B5 00")]
    pub fn static_initialise() {
        audio_hardware().load_sound_bank(0x34, 4);
    }

    /// The fx pointer at +0x84, the two sounds cleared.
    #[hook(addr = 0x4DCF20, conv = thiscall, name = "CAEFireAudioEntity::Initialise", expect = "8B 44 24 04 89 81 84 00 00 00")]
    pub fn initialise(self, fx: u32) {
        self.fx_system().bits().write(fx);
        self.sound_left().write(None);
        self.sound_right().write(None);
    }

    /// Cancels its sounds, then clears +0x84.
    #[hook(addr = 0x4DCF40, conv = thiscall, name = "CAEFireAudioEntity::Terminate", expect = "56 8B F1 6A 01 56")]
    pub fn terminate(self) {
        sound_manager().cancel_sounds_owned_by_audio_entity(self.ptr().addr() as u32, 1);
        self.fx_system().clear();
    }

    /// Event 0x89 plays the water sounds when the fx (+0x84) exists and neither sound (+0x7C, +0x80) is
    /// active; events 0x8A..=0x8C are ignored; any other event plays the fire sounds when the fx exists and
    /// +0x7C is free.
    #[hook(addr = 0x4DD3C0, conv = thiscall, name = "CAEFireAudioEntity::AddAudioEvent", expect = "8B 44 24 04 3D 89 00 00 00")]
    pub fn add_audio_event(self, event: i32, posn: u32) {
        if event == 0x89 {
            if self.fx_system().bits().read() != 0 && self.sound_left().bits().read() == 0 && !self.sound_right().is_some() {
                self.play_water_sounds(0x89, posn);
            }
            return;
        }
        if event > 0x89 && event <= 0x8C {
            return;
        }
        if self.fx_system().bits().read() != 0 && !self.sound_left().is_some() {
            self.play_fire_sounds(event as u32, posn);
        }
    }
}

// ---- CAEExplosionAudioEntity ----------------------------------------------------------------------

#[hook]
impl AeExplosionAudioEntity {
    /// Bank 0x34 into slot 4.
    #[hook(addr = 0x5B9A60, conv = cdecl, name = "CAEExplosionAudioEntity::StaticInitialise", expect = "6A 04 6A 34 B9 B8 F8 B5 00")]
    pub fn static_initialise() {
        audio_hardware().load_sound_bank(0x34, 4);
    }

    /// Entity = 0, vtable 0x862E60, +0x7C = 0; returns `this`.
    #[hook(addr = 0x5074B0, conv = thiscall, name = "CAEExplosionAudioEntity::CAEExplosionAudioEntity", expect = "8B C1 33 C9 89 48 10")]
    pub fn explosion_constructor(self) -> GPtr<u8> {
        self.temp_sound().physical_entity().clear();
        self.vtable().write(0x862E60);
        wr::<u8>(self.into(), 0x7C, 0);
        self.into()
    }

    /// While playing (`pos > 0`) a positive volume decays by 1.0 per call, clamped at 0.0.
    #[hook(addr = 0x4DCB90, conv = thiscall, name = "CAEExplosionAudioEntity::UpdateParameters", expect = "66 83 7C 24 08 00")]
    pub fn update_parameters(self, sound: AeSound, pos: u32) {
        if pos as u16 as i16 <= 0 {
            return;
        }
        let zero = g::<f32>(FLT_0).read();
        let v = x(sound.volume().read());
        if v.fcom(x(zero)).test_any(0x41) {
            return;
        }
        let t = v.fsub_m(g::<f32>(FLT_1).read());
        let r = if t.fcom(x(zero)).test_any(0x41) {
            zero
        } else {
            t.to_f32()
        };
        sound.volume().write(r);
    }
}

// ---- CAEWeatherAudioEntity ------------------------------------------------------------------------

#[hook]
impl AeWeatherAudioEntity {
    /// Bank 0x69 into slot 6.
    #[hook(addr = 0x5B9A70, conv = cdecl, name = "CAEWeatherAudioEntity::StaticInitialise", expect = "6A 06 6A 69 B9 B8 F8 B5 00")]
    pub fn static_initialise() {
        audio_hardware().load_sound_bank(0x69, 6);
    }

    /// +0x10 = 0, vtable 0x872A74, +0x7C = 0; returns `this`.
    #[hook(addr = 0x72A620, conv = thiscall, name = "CAEWeatherAudioEntity::CAEWeatherAudioEntity", expect = "8B C1 33 C9 89 48 10")]
    pub fn weather_constructor(self) -> GPtr<u8> {
        self.temp_sound().physical_entity().clear();
        self.vtable().write(0x872A74);
        self.thunder_frequency_variation_counter().write(0);
        self.into()
    }
}

// ---- CAEScriptAudioEntity -------------------------------------------------------------------------

#[hook]
impl AeScriptAudioEntity {
    /// Slots >= 4 are finished; slots 2/3 when nothing plays in bank slot `slot + 0x1A`; slots 0/1 when the
    /// dword at `this + (slot + 5) * 32` is 0.
    #[hook(addr = 0x4EBFE0, conv = thiscall, name = "CAEScriptAudioEntity::IsMissionAudioSampleFinished", expect = "8A 44 24 04 3C 04")]
    pub fn is_mission_audio_sample_finished(self, slot: u32) -> u8 {
        let s = slot as u8;
        if s >= 4 {
            return 1;
        }
        if s >= 2 {
            let r = sound_manager().are_sounds_playing_in_bank_slot(s as u32 + 0x1A) as u32;
            return (r as u16 == 0) as u8;
        }
        (rd::<u32>(self.into(), (s as isize + 5) << 5) == 0) as u8
    }

    /// The four mission-audio slots (0x20 bytes from +0x90): position = (-1000, -1000, -1000), two cleared
    /// dwords, three ids = -1.
    #[hook(addr = 0x5B9B60, conv = thiscall, name = "CAEScriptAudioEntity::Initialise", expect = "83 EC 0C 53 55")]
    pub fn initialise(self) {
        const MINUS_1000: u32 = 0xC47A_0000;
        for i in 0..4isize {
            let b = self.ptr().byte_add(0x90 + i * 0x20);
            wr::<u32>(b, 0x14, 0xFFFF_FFFF);
            wr::<u32>(b, 0x18, 0xFFFF_FFFF);
            wr::<u32>(b, 0x1C, 0xFFFF_FFFF);
            wr::<u32>(b, 0, MINUS_1000);
            wr::<u32>(b, 0xC, 0);
            wr::<u32>(b, 0x10, 0);
            wr::<u32>(b, 4, MINUS_1000);
            wr::<u32>(b, 8, MINUS_1000);
        }
    }

    /// Vtables (0x862E58; the embedded entities at +0x104 / +0x18C get 0x85998C / 0x862E60), their entity
    /// pointers and the script state cleared, +0x88 = 1.0; returns `this`.
    #[hook(addr = 0x5074D0, conv = thiscall, name = "CAEScriptAudioEntity::Constructor", expect = "8B C1 33 C9 89 48 10")]
    pub fn constructor(self) -> GPtr<u8> {
        self.temp_sound().physical_entity().clear();
        self.vtable().write(0x862E58);
        self.door_audio_entity().temp_sound().physical_entity().clear();
        self.door_audio_entity().vtable().write(0x85998C);
        self.door_audio_entity().time().write(0);
        self.door_audio_entity().moving_door_time().write(0);
        self.door_audio_entity().field84().write(0);
        self.explosion_audio_entity().temp_sound().physical_entity().clear();
        self.explosion_audio_entity().vtable().write(0x862E60);
        wr::<u8>(self.into(), 0x218, 0);
        self.last_mini_game_loop_trigger_time_ms().write(0);
        self.mesh_gate_trigger_count().write(0);
        self.mini_game_one_shot_triggered().write(false);
        self.crane_volume().write(0.0);
        self.crane_frequency_scaling().write(f32::from_bits(0x3F80_0000));
        self.crane().write(None);
        self.in_a_crane().write(false);
        self.mission_sound_envelope_phase().write(0.0);
        self.into()
    }

    /// Forwards to `ProcessMissionAudioEvent(event, physical, 0, 0, 1.0)`.
    #[hook(addr = 0x4EE940, conv = thiscall, name = "CAEScriptAudioEntity::ReportMissionAudioEvent-2", expect = "8B 44 24 08 8B 54 24 04")]
    pub fn script_report_mission_audio_event_2(self, event: u32, a2: u32) {
        self.process_mission_audio_event(event, GPtr::from_addr(a2 as usize), 0, 0, 0x3F80_0000);
    }
}

// ---- CAEFrontendAudioEntity -----------------------------------------------------------------------

#[hook]
impl AeFrontendAudioEntity {
    /// Sounds of event 0x32 playing for `this` (the sound manager's EAX is returned unchanged).
    #[hook(addr = 0x4DD470, conv = thiscall, name = "CAEFrontendAudioEntity::IsLoadingTuneActive", expect = "51 6A 32 B9 B0 2C B6 00")]
    pub fn is_loading_tune_active(self) -> u32 {
        sound_manager().are_sounds_of_this_event_playing_for_this_entity(0x32, self.ptr().addr() as u32) as u32
    }
}

// ---- CAEPoliceScannerAudioEntity ------------------------------------------------------------------

/// `CAEPoliceScannerAudioEntity::StaticInitialise()` (0x5B9C30): every static cleared.
#[hook(addr = 0x5B9C30, conv = cdecl, name = "CAEPoliceScannerAudioEntity::StaticInitialise", expect = "33 C0 A3 50 1D B6 00")]
pub fn police_scanner_static_initialise() {
    PS_NEXT_DIALOGUE_TIME.set(0);
    PS_SCANNER_DISABLED.set(0);
    PS_PLAYBACK_STATE.set(0);
    PS_CONTROLLING.set(0);
    PS_CURRENT_SLOTS.set(0);
    PS_VOLUME_OFFSET.set(0);
}

/// `CAEPoliceScannerAudioEntity::StopScanner(bool instantly)` (0x4E6DC0, static): only while a dialogue
/// plays; sets `s_bStoppingScanner`, and when `instantly` stops the sound and finishes the dialogue.
#[hook(addr = 0x4E6DC0, conv = cdecl, name = "CAEPoliceScannerAudioEntity::StopScanner", expect = "66 83 3D 4C 1D B6 00 00")]
pub fn police_scanner_stop_scanner(instantly: u32) {
    if PS_PLAYBACK_STATE.get() == 0 {
        return;
    }
    PS_STOPPING_SCANNER.set(1);
    if instantly as u8 == 0 {
        return;
    }
    let s = PS_SOUND.get();
    if s != 0 {
        sound_stop_and_forget(g(s as usize));
        PS_SOUND.set(0);
    }
    ps_finished_playing_scanner_dialogue();
}

// ---- CAETwinLoopSoundEntity -----------------------------------------------------------------------

#[hook]
impl AeTwinLoopSoundEntity {
    /// Both sounds (+0xA0, +0xA4), then the bank slot word at +0x88 cleared.
    #[hook(addr = 0x4F2960, conv = thiscall, name = "CAETwinLoopSoundEntity::StopSoundAndForget", expect = "56 8B F1 8B 8E A0 00 00 00")]
    pub fn stop_sound_and_forget(self) {
        stop_sound_field(self.into(), 0xA0);
        stop_sound_field(self.into(), 0xA4);
        self.is_in_use().write(0);
    }

    /// A finished sound (`pos == -1`) is forgotten; while the first sound (+0xA0) plays past the swap time
    /// (+0x94, against `CTimer::m_snTimeInMillisecondsPauseMode`) the two sounds swap.
    #[hook(addr = 0x4F2E90, conv = thiscall, name = "CAETwinLoopSoundEntity::UpdateParameters", expect = "66 83 7C 24 08 FF")]
    pub fn update_parameters(self, sound: u32, pos: u32) {
        if pos as u16 == 0xFFFF {
            if sound == self.sounds().at(0).bits().read() {
                self.sounds().at(0).write(None);
            }
            if sound == self.sounds().at(1).bits().read() {
                self.sounds().at(1).write(None);
            }
        }
        if sound == self.sounds().at(0).bits().read() && TIME_MS_PAUSE_MODE.get() > self.time_to_swap_sounds_ms().read() {
            self.swap_sounds();
        }
    }

    /// Stores the arguments, no sounds, no previous sfx (-1), first sound flag +0x98 = 1, bank slot word
    /// +0x88 = 1.
    #[hook(addr = 0x4F28A0, conv = thiscall, name = "CAETwinLoopSoundEntity::Initialise", expect = "66 8B 44 24 04")]
    #[allow(clippy::too_many_arguments)]
    pub fn initialise(self, bank: u32, sfx1: u32, sfx2: u32, parent: u32, a5: u32, a6: u32, a7: u32, a8: u32) {
        self.bank_slot().write(bank as u16);
        self.sound_i_ds().at(1).write(sfx2 as u16 as i16);
        self.swap_time_min().write(a5 as u16);
        self.sound_i_ds().at(0).write(sfx1 as u16 as i16);
        self.sounds_lengths().at(0).write(-1);
        self.sounds_lengths().at(1).write(-1);
        self.audio_entity().bits().write(parent);
        self.sounds().at(0).write(None);
        self.sounds().at(1).write(None);
        self.swap_time_max().write(a6 as u16);
        self.sound_play_percentages().at(0).write(a7 as u16 as i16);
        self.is_playing_first_sound().write(true);
        self.sound_play_percentages().at(1).write(a8 as u16 as i16);
        self.is_in_use().write(1);
    }

    /// With both sounds alive, the playing one's volume moves to the other and it is muted (-100.0), the
    /// "first is playing" flag (+0x98) flips, and the next swap time =
    /// `CTimer::m_snTimeInMillisecondsPauseMode + GetRandomNumberInRange(min +0x8E, max +0x90)`.
    #[hook(addr = 0x4F2C10, conv = thiscall, name = "CAETwinLoopSoundEntity::SwapSounds", expect = "56 8B F1 8B 8E A0 00 00 00")]
    pub fn swap_sounds(self) {
        let s1 = self.sounds().at(0).bits().read();
        let s2 = self.sounds().at(1).bits().read();
        if s1 == 0 || s2 == 0 {
            return;
        }
        let (p1, p2): (GPtr<u8>, GPtr<u8>) = (g(s1 as usize), g(s2 as usize));
        if self.is_playing_first_sound().read() {
            wr::<f32>(p2, 0x14, x(rd::<f32>(p1, 0x14)).to_f32());
            wr::<u32>(g::<u8>(self.sounds().at(0).bits().read() as usize), 0x14, 0xC2C8_0000);
            self.is_playing_first_sound().write(false);
        } else {
            wr::<f32>(p1, 0x14, x(rd::<f32>(p2, 0x14)).to_f32());
            wr::<u32>(g::<u8>(self.sounds().at(1).bits().read() as usize), 0x14, 0xC2C8_0000);
            self.is_playing_first_sound().write(true);
        }
        let max = self.swap_time_max().read() as i32;
        let min = self.swap_time_min().read() as i32;
        let now = TIME_MS_PAUSE_MODE.get();
        let r = ae_random_int(min, max);
        self.time_to_swap_sounds_ms().write((r as u32).wrapping_add(now));
    }

    /// Stops both sounds when initialised (+0x88), then the base part (vtable 0x859988) destroys its
    /// embedded `CAESound` (+8). Void, as the C++ destructor (the original's EAX after its SEH epilogue is
    /// not the callee's; no caller reads it).
    #[hook(addr = 0x4F2B80, conv = thiscall, name = "CAETwinLoopSoundEntity::~CAETwinLoopSoundEntity", expect = "6A FF 68 58 C1 83 00")]
    pub fn twin_loop_destructor(self) {
        self.vtable().write(0x85F438);
        if (self.is_in_use().read() as u16) != 0 {
            stop_sound_field(self.into(), 0xA0);
            stop_sound_field(self.into(), 0xA4);
            self.is_in_use().write(0);
        }
        self.vtable().write(0x859988);
        sound_destructor(self.temp_sound().into());
    }

    /// Both sounds get the position and speed (+0x1C); only the audible one (flag +0x98: first, else
    /// second) gets the volume (+0x14, raw copy).
    #[hook(addr = 0x4F29A0, conv = thiscall, name = "CAETwinLoopSoundEntity::UpdateTwinLoopSound", expect = "53 8B 5C 24 0C")]
    pub fn update_twin_loop_sound(self, px: u32, py: u32, pz: u32, volume: u32, speed: u32) {
        let s1 = self.sounds().at(0).bits().read();
        if s1 != 0 {
            sound_set_position(GPtr::<u8>::addr(g(s1 as usize)) as u32, px, py, pz);
            if self.is_playing_first_sound().read() {
                wr::<u32>(g::<u8>(self.sounds().at(0).bits().read() as usize), 0x14, volume);
            }
            wr::<u32>(g::<u8>(self.sounds().at(0).bits().read() as usize), 0x1C, speed);
        }
        let s2 = self.sounds().at(1).bits().read();
        if s2 != 0 {
            sound_set_position(GPtr::<u8>::addr(g(s2 as usize)) as u32, px, py, pz);
            if !self.is_playing_first_sound().read() {
                wr::<u32>(g::<u8>(self.sounds().at(1).bits().read() as usize), 0x14, volume);
            }
            wr::<u32>(g::<u8>(self.sounds().at(1).bits().read() as usize), 0x1C, speed);
        }
    }
}

// ---- CAEWaterCannonAudioEntity --------------------------------------------------------------------

#[hook]
impl AeWaterCannonAudioEntity {
    /// Entity at +4, the three sounds (+0x80..+0x88), +0x7D and +0x8C cleared, initialised flag +0x7C = 1.
    #[hook(addr = 0x503060, conv = thiscall, name = "CAEWaterCannonAudioEntity::Initialise", expect = "83 EC 0C 8B 44 24 10")]
    pub fn initialise(self, entity: u32) {
        self.entity().bits().write(entity);
        self.posn().x().write(0.0);
        self.posn().y().write(0.0);
        self.posn().z().write(0.0);
        self.splash_info_enabled().write(false);
        self.splash_magnitude().write(0.0);
        self.initialized().write(true);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AE_WEAPON_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_WEAPON_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_WEAPON_AUDIO_ENTITY_STOP_FLAME_THROWER_IDLE_GAS_LOOP,
    HOOK_AE_GLOBAL_WEAPON_AUDIO_ENTITY_ADD_AUDIO_EVENT,
    HOOK_AE_COLLISION_AUDIO_ENTITY_INITIALISE_POST_LOADING,
    HOOK_AE_COLLISION_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_COLLISION_AUDIO_ENTITY_SERVICE,
    HOOK_AE_COLLISION_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_COLLISION_AUDIO_ENTITY_REPORT_BULLET_HIT,
    HOOK_AE_COLLISION_AUDIO_ENTITY_ADD_COLLISION_SOUND_TO_LIST,
    HOOK_AE_COLLISION_AUDIO_ENTITY_CHOOSE_COLLISION_SOUND_ID,
    HOOK_AE_DOOR_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_DOOR_AUDIO_ENTITY_RESET,
    HOOK_AE_DOOR_AUDIO_ENTITY_DOOR_ADD_AUDIO_EVENT_1,
    HOOK_AE_DOOR_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_FIRE_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_FIRE_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_FIRE_AUDIO_ENTITY_TERMINATE,
    HOOK_AE_FIRE_AUDIO_ENTITY_ADD_AUDIO_EVENT,
    HOOK_AE_EXPLOSION_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_EXPLOSION_AUDIO_ENTITY_EXPLOSION_CONSTRUCTOR,
    HOOK_AE_EXPLOSION_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_WEATHER_AUDIO_ENTITY_STATIC_INITIALISE,
    HOOK_AE_WEATHER_AUDIO_ENTITY_WEATHER_CONSTRUCTOR,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_IS_MISSION_AUDIO_SAMPLE_FINISHED,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_INITIALISE,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_CONSTRUCTOR,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_SCRIPT_REPORT_MISSION_AUDIO_EVENT_2,
    HOOK_AE_FRONTEND_AUDIO_ENTITY_IS_LOADING_TUNE_ACTIVE,
    HOOK_POLICE_SCANNER_STATIC_INITIALISE,
    HOOK_POLICE_SCANNER_STOP_SCANNER,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_STOP_SOUND_AND_FORGET,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_INITIALISE,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_SWAP_SOUNDS,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_TWIN_LOOP_DESTRUCTOR,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_UPDATE_TWIN_LOOP_SOUND,
    HOOK_AE_TWIN_LOOP_SOUND_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_WATER_CANNON_AUDIO_ENTITY_INITIALISE,
];
