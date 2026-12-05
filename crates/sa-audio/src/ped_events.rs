//! `CAEPedAudioEntity::AddAudioEvent` (batch `mvpi-audio-1`): the ped audio entity's event dispatcher.
//! Ported from the 1.0 US bytes (the SEH handler push sits in the fragment 0x406864); unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::{GPtr, audio_hardware, g, rd, sound_manager, wr, xi};

/// The per-event volume table pointer (`[0xBD00F8]`, one int8 per event).
const EVENT_VOLUMES: usize = 0xBD00F8;

use sa_world::bindings::ae_random_int;
use crate::bindings::sm_request_new_sound;
use sa_world::bindings::sound_dtor;
use crate::bindings::sound_initialise;

use sa_world::world::common::entity_pos_u as entity_pos;
use crate::views::AePedAudioEntity;
use sa_ped::views::AeSound;
use sa_core::view::View;

/// One of the two event-0x77 sounds: `Initialise(2, sfx, this, pos, volume, 1, 1, 1, 0, 0, 0, 0)`,
/// +0x1C = `speed`, +0x20 = 0.06, +0x18 = 1.5, event +0xC = `event`, `RequestNewSound`.
fn play(sound: AeSound, this: GPtr<u8>, physical: GPtr<u8>, sfx: u32, vol: u32, speed: u32, event: u32) {
    let p = entity_pos(physical);
    let (px, py, pz) = (p.read(), p.wrapping_index(1).read(), p.wrapping_index(2).read());
    sound_initialise(sound.into(), 2, sfx, this.addr() as u32, px, py, pz, vol, 0x3F80_0000, 0x3F80_0000, 0x3F80_0000, 0, 0, 0, 0);
    sound.speed().write(f32::from_bits(speed));
    sound.speed_variance().write(f32::from_bits(0x3D75_C290));
    sound.roll_off_factor().write(f32::from_bits(0x3FC0_0000));
    sound.event().write(event as i32);
    sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32);
}

#[hook]
impl AePedAudioEntity {
    /// A stack `CAESound` (only +8 cleared; destroyed with `~CAESound` on every path). Nothing when +0x7C
    /// (initialised) is clear, +0x94 (the ped) is null or the event is outside 0x36..0x77. Through the
    /// exe's byte jump table: 0x36-0x37 → `HandleFootstepEvent(event, volume, speed, surface)`; 0x38-0x39 →
    /// `HandleSkateEvent(event, volume, speed)`; 0x3A-0x3B → `HandleLandingEvent`; 0x3C →
    /// `HandlePedSwing(event, a5, a6)`; 0x3D-0x44 → `HandlePedHit(event, physical, surface, volume, a6)`;
    /// 0x45-0x49 → `HandlePedJacked`; 0x4A-0x4B → `HandleSwimSplash`; 0x4C → `HandleSwimWake`; 0x77: volume
    /// = (float)(int8)[[0xBD00F8] + 0x77] + volume (x87, stored as f32); unless bank 0x27 is loaded in slot
    /// 2 or a 0x77 sound of this entity plays, nothing; else sound 0x1D of slot 2 at the physical's
    /// position (event 0x77), then, unless a 0x79 sound of this entity plays, a random sfx 0x2F..0x31
    /// (`GetRandomNumberInRange(0x2F, 0x31)`) as event 0x79; each with +0x1C = speed, +0x20 = 0.06, +0x18 =
    /// 1.5. The other events do nothing.
    ///
    /// The stack sound's bytes that `Initialise` does not write are stack leftovers in the original (zero
    /// here) and `RequestNewSound` copies them.
    #[hook(addr = 0x4e2bb0, conv = thiscall, name = "CAEPedAudioEntity::AddAudioEvent", expect = "6A FF E9 AD 3C F2 FF",
           route = "L2", hazards = "uninit-locals", recs = "grove-walk")]
    #[allow(clippy::too_many_arguments)]
    pub fn add_audio_event(self, event: u32, vol: u32, speed: u32, physical: GPtr<u8>, surface: u32, a5: u32, a6: u32) {
        let mut buf = [0u32; 0x74 / 4];
        let sound = GPtr::from_raw(buf.as_mut_ptr().cast::<u8>());
        wr::<u32>(sound, 8, 0);
        if self.can_add_event().read() && rd::<u32>(self.into(), 0x94) != 0 {
            match event {
                0x36 | 0x37 => self.handle_footstep_event(event, f32::from_bits(vol), speed, surface),
                0x38 | 0x39 => self.handle_skate_event(event, f32::from_bits(vol), speed),
                0x3A | 0x3B => self.handle_landing_event(event),
                0x3C => self.handle_ped_swing(event, a5, a6),
                0x3D..=0x44 => self.handle_ped_hit(event, physical.addr() as u32, surface, vol, a6),
                0x45..=0x49 => self.handle_ped_jacked(event),
                0x4A | 0x4B => self.handle_swim_splash(event),
                0x4C => self.handle_swim_wake(event),
                0x77 => {
                    let table = g::<GPtr<u8>>(EVENT_VOLUMES).read();
                    let v = xi(i32::from(rd::<i8>(table, 0x77))).fadd_m(f32::from_bits(vol)).to_f32().to_bits();
                    if audio_hardware().is_sound_bank_loaded(0x27, 2) != 0
                        && (sound_manager().are_sounds_of_this_event_playing_for_this_entity(0x77, self.ptr().addr() as u32) as u32) as u16 == 0
                    {
                        play(AeSound::from(sound), self.into(), physical, 0x1D, v, speed, 0x77);
                        if (sound_manager().are_sounds_of_this_event_playing_for_this_entity(0x79, self.ptr().addr() as u32) as u32) as u16 == 0 {
                            let sfx = ae_random_int(0x2F, 0x31);
                            play(AeSound::from(sound), self.into(), physical, sfx as u32, v, speed, 0x79);
                        }
                    }
                }
                _ => {}
            }
        }
        sound_dtor(sound);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AE_PED_AUDIO_ENTITY_ADD_AUDIO_EVENT];
