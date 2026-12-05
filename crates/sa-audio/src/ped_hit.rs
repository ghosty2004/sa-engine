//! FRONTIER-2 (batch `frontier2-1`): `CAEPedAudioEntity::HandlePedHit` (0x4E1CC0, user-hit in melee). Ported from the 1.0 US bytes (gta-reversed has not reversed it): the weapon's hit
//! sound through the exe's byte jump table, then the event's second sound through three nested tables.

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::bindings::{sm_request_new_sound, sound_initialise, sound_register_with_physical_entity, sound_set_flags};
use crate::common::{GPtr, X87, audio_engine, audio_hardware, g, rd, sound_manager, wr, x, xi};
use sa_world::bindings::{ae_random_int, engine_is_loading_tune_active, report_collision};
use sa_world::world::common::entity_pos;
use crate::views::AePedAudioEntity;
use sa_core::views::Vector;
use sa_core::view::View;
use sa_core::timer::TIME_MS;

/// The per-event volume table pointer (`[0xBD00F8]`, one int8 per event).
const EVENT_VOLUMES: usize = 0xBD_00F8;

orig! {
    /// The surface volume 0x4DA510 (cdecl, ST0)
    fn surface_volume_o(surface: u32) -> X87 = reg("args = stack") 0x4DA510 => crate::port3_ent::collision_surface_volume;
}

/// Where the original continues after choosing the sounds.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    /// 0x4E1EB4: the hit sound when its id (int16) is not negative, then `CheckSecond`
    CheckFirst,
    /// 0x4E1EC0: the hit sound, then `CheckSecond`
    First,
    /// 0x4E2164: the second sound when its id (int16) is not negative
    CheckSecond,
    /// 0x4E216D: the second sound
    Second,
}

#[hook]
impl AePedAudioEntity {
    /// Needs sound bank 0x8F in slot 5 (else: unless the loading tune plays, it is requested, nothing
    /// else). The base volume is `(int8)[[0xBD00F8] + event] + volume`. The hit sound (slot 5, speed
    /// variance 0.06) by the ped's current weapon: 0 / 44 / 45 → 0x3A, the bat-like ones 0x2C, 2 → 0x30, 3
    /// → 0x23, 4 → 0x39 (variance 0.03), 5 → 0x22, 6 → 0x4B, 7 → 0x43, 8 → 0x38, 10..13 → 0x32, 14 → 0x36
    /// (0.07), 15 → 0x2E, others none. Hitting a ped (events 0x3D..0x44): a second sound (default slot 5,
    /// volume offset -3) by event and weapon (punch ranges 0x28..0x2B / 0x24..0x27 with volume offsets 1 /
    /// -10 / -15 on the hit sound, 0x51 / 0x52 body hits, the chainsaw's bank 0x1B in slot 3 with 7..9,
    /// 0x3B..0x3E); hitting anything else reports a collision (0x3E with the surface) to the audio engine
    /// and for events 0x3D..0x3F and 0x41..0x43 offsets the hit sound by the surface volume (0x4DA510).
    /// Each sound: `Initialise` at the ped, registered with it; a positive `maxVolume` sets a stop time
    /// `now + maxVolume` (+0x10 of the sound), the event (+0xC) and flag 4; `RequestNewSound`.
    #[hook(addr = 0x4E1CC0, conv = thiscall, name = "CAEPedAudioEntity::HandlePedHit", expect = "83 EC 14 53 55 56 8B F1",
           route = "L2", hazards = "heap-writes",
           note = "the hit-sound test runs through the protection thunk 0x4067B5 and back")]
    #[allow(clippy::too_many_lines)]
    pub fn handle_ped_hit(self, event: u32, physical: u32, surface: u32, volume: u32, max_volume: u32) {
        let ped = self.ped().get();
        let slot = isize::from(ped.active_weapon_slot().read() as i8);
        let weapon = ped.ptr().byte_add(0x5A0 + slot * 0x1C);
        let mut bank: u32 = 5;
        let mut off1: u32 = 0;
        let mut off2: u32 = 0xC040_0000;
        let mut variance: u32 = 0x3D70_D845;
        if weapon.is_null() {
            return;
        }
        if audio_hardware().is_sound_bank_loaded(0x8F, 5) == 0 {
            if engine_is_loading_tune_active(GPtr::from(audio_engine())) != 0 {
                return;
            }
            audio_hardware().load_sound_bank(0x8F, 5);
            return;
        }
        let base = g::<GPtr<i8>>(EVENT_VOLUMES).read().byte_add(event as isize).read();
        let vol = xi(i32::from(base)).fadd_m(f32::from_bits(volume)).to_f32();
        let w = rd::<u32>(weapon, 0);
        let mut hit: i32 = match w {
            0 | 44 | 45 => 0x3A,
            1 | 16..=18 | 22..=34 | 37..=43 => 0x2C,
            2 => 0x30,
            3 => 0x23,
            4 => {
                variance = 0x3CF5_C28F;
                0x39
            }
            5 => 0x22,
            6 => 0x4B,
            7 => 0x43,
            8 => 0x38,
            10..=13 => 0x32,
            14 => {
                variance = 0x3D8F_5C29;
                0x36
            }
            15 => 0x2E,
            _ => -1,
        };
        let entity = GPtr::<u8>::from_addr(physical as usize);
        let t = event.wrapping_sub(0x3D);
        let mut second: i32;
        let next;
        // the ped's position, as ReportCollision gets it
        let report = || {
            let ped = self.ped().get();
            report_collision(audio_engine().into(), ped.into(), entity, 0x3E, surface & 0xFF, entity_pos(ped.into()), GPtr::NULL, 1.0, 1.0, 1, 0);
        };
        if !entity.is_null() && rd::<u8>(entity, 0x36) & 7 == 3 {
            second = 3;
            let punch = |lo: i32, hi: i32, off: u32, off1: &mut u32| {
                *off1 = off;
                ae_random_int(lo, hi)
            };
            match t {
                0 | 1 => {
                    let (lo, hi) = if t == 0 { (0x28, 0x2B) } else { (0x24, 0x27) };
                    match w.wrapping_sub(1) {
                        0 => {
                            second = punch(lo, hi, 0x3F80_0000, &mut off1);
                            next = Next::CheckFirst;
                        }
                        3 | 7 => {
                            second = 0x51;
                            off2 = 0xC110_0000;
                            next = Next::Second;
                        }
                        4 => {
                            second = punch(lo, hi, 0xC120_0000, &mut off1);
                            next = Next::CheckFirst;
                        }
                        8 => {
                            if audio_hardware().is_sound_bank_loaded(0x1B, second as u32) == 0 {
                                return;
                            }
                            bank = second as u32;
                            second = ae_random_int(7, 9);
                            next = Next::CheckSecond;
                        }
                        13 => {
                            second = -1;
                            next = Next::CheckFirst;
                        }
                        _ => {
                            second = punch(lo, hi, 0xC170_0000, &mut off1);
                            next = Next::CheckFirst;
                        }
                    }
                }
                2 => match w.wrapping_sub(4) {
                    0 | 4 => {
                        second = 0x51;
                        off2 = 0xC110_0000;
                        next = Next::Second;
                    }
                    1 => {
                        off1 = 0xC120_0000;
                        second = 0x52;
                        off2 = 0xC0C0_0000;
                        next = Next::CheckFirst;
                    }
                    5 => {
                        if audio_hardware().is_sound_bank_loaded(0x1B, second as u32) == 0 {
                            return;
                        }
                        bank = second as u32;
                        second = ae_random_int(7, 9);
                        next = Next::CheckSecond;
                    }
                    10 => {
                        second = -1;
                        next = Next::CheckFirst;
                    }
                    _ => {
                        off1 = 0xC170_0000;
                        second = 0x52;
                        off2 = 0xC0C0_0000;
                        next = Next::CheckFirst;
                    }
                },
                3 => {
                    second = 0x52;
                    off2 = 0xC0C0_0000;
                    next = Next::Second;
                }
                4 | 6 => {
                    hit = 0x3A;
                    second = ae_random_int(0x28, 0x2B);
                    next = Next::First;
                }
                5 => {
                    hit = 0x3A;
                    second = ae_random_int(0x24, 0x27);
                    next = Next::First;
                }
                7 => {
                    second = ae_random_int(0x3B, 0x3E);
                    next = Next::CheckSecond;
                }
                _ => {
                    second = -1;
                    next = Next::CheckFirst;
                }
            }
        } else {
            second = -1;
            match t {
                0..=2 => {
                    off1 = surface_volume_o(surface & 0xFF).to_f32().to_bits();
                    report();
                    next = Next::CheckFirst;
                }
                3 | 7 => {
                    report();
                    return;
                }
                4..=6 => {
                    hit = 0x3A;
                    off1 = surface_volume_o(surface & 0xFF).to_f32().to_bits();
                    report();
                    next = Next::First;
                }
                _ => next = Next::CheckFirst,
            }
        }
        let play = |bank: u32, sfx: i32, off: u32, variance: u32| {
            let ped = self.ped().get();
            let p = Vector::from(entity_pos(ped.into()));
            let v = x(vol).fadd_m(f32::from_bits(off)).to_f32().to_bits();
            let sound = self.temp_sound();
            sound_initialise(sound.into(), bank, sfx as u32, self.ptr().addr() as u32, p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits(), v,
                             0x3F80_0000, 0x3F80_0000, 0x3F80_0000, 0, 0x80, variance, 0);
            sound_register_with_physical_entity(sound.into(), self.ped().get().into());
            if max_volume > 0 {
                self.temp_sound().speed_variance().write(0.0);
                self.temp_sound().speed().write(0.0);
                let t = TIME_MS.get().wrapping_add(max_volume);
                let mut f = xi(t as i32);
                if (t as i32) < 0 {
                    f = f.fadd_m(g::<f32>(0x85_8C54).read());
                }
                wr(self.into(), 0x18, f.to_f32());
                self.temp_sound().event().write(event as i32);
                sound_set_flags(sound.into(), 4, 1);
            }
            sm_request_new_sound(sound_manager().ptr().addr() as u32, sound.ptr().addr() as u32);
        };
        let first = match next {
            Next::CheckFirst => hit as i16 >= 0,
            Next::First => true,
            Next::CheckSecond | Next::Second => false,
        };
        if first {
            play(5, hit, off1, variance);
        }
        if next != Next::Second && (second as i16) < 0 {
            return;
        }
        play(bank, second, off2, 0x3D70_D845);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AE_PED_AUDIO_ENTITY_HANDLE_PED_HIT];
