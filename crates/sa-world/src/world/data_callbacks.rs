//! World functions the game reaches only through function pointers: `CCheat::MayhemCheat` (from the cheat table)
//! and the phone call's pick-up / put-down animation callbacks. Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::{Array, Field, View};
use sa_core::hook;
use sa_math::fpu::x;

use super::cheat::{CHEATS_ACTIVE, NUM_CHEATS};
use crate::bindings::{
    acquaintance_ped_ctor, add_message_q, anim_blend_animation, event_acquaintance_ped_dtor, event_group_add,
    get_ped_flag, ped_set_ped_state, set_as_acquaintance,
};
use crate::views::{Ped, PedFlags};
use sa_anim::views::{AnimBlendAssociation, AnimFlags};
use sa_core::bindings::get_pad;
use sa_core::pool::PED_POOL;
use sa_core::pools::for_used_slots_backwards;
use sa_core::timer::TIME_MS;
use sa_input::views::{Pad, PadFlags};
use sa_stream::bindings::ped_is_player;

use crate::bindings::ped_scanner_get_closest_ped_in_range;
use crate::bindings::set_ped_type_as_acquaintance;

sa_core::globals! {
    list GLOBALS;
    /// `CPhoneInfo`'s ped waiting for the pick-up animation
    pub static PHONE_CALLBACK_PED @ 0x977BB8: GPtr<u8> = GPtr::NULL;
    /// `CPhoneInfo::bPickingUpPhone`
    pub static PICKING_UP_PHONE @ 0x977BBC: u8 = 0;
    /// `CPhoneInfo::pPhoneDisplayingMessages`
    pub static PHONE_DISPLAYING_MESSAGES @ 0x977BC0: GPtr<u8> = GPtr::NULL;
    /// `CPhoneInfo::bDisplayingPhoneMessage`
    pub static DISPLAYING_PHONE_MESSAGE @ 0x977BC4: u8 = 0;
    /// `CPhoneInfo::PhoneEnableControlsTimer`
    pub static PHONE_ENABLE_CONTROLS_TIMER @ 0x977BC8: u32 = 0;
}

/// The cheat's entry in `CCheat::m_aCheatsActive`.
const MAYHEM: usize = 0xE;
/// The acquaintance kind "hate" and the ped types 4..=0x16 the cheat sets.
const HATE: i32 = 4;
const PED_TYPES: core::ops::RangeInclusive<i32> = 4..=0x16;

fn cheat_flag() -> Field<u8> {
    CHEATS_ACTIVE.place::<Array<Field<u8>, NUM_CHEATS>>().at(MAYHEM)
}

/// `CCheat::MayhemCheat()` (0x439B20, cdecl, SEH frame not reproduced): the toggle flipped; when it turns on, every
/// civilian / gang ped type (4..=0x16) hates every other (`SetPedTypeAsAcquaintance(4, type, 0xFFFFF)`), and every
/// used ped of the pool that is not a player (from the last slot down) hates them too and gets a
/// `CEventAcquaintancePedHate` (word +0xE = 1000) about the closest ped its scanner (intelligence +0x124) has in
/// range, added to its event group (intelligence +0x68) and destroyed.
#[hook(addr = 0x439B20, conv = cdecl, name = "CCheat::MayhemCheat", expect = "64 A1 00 00 00 00 8A 15 3E 91 96 00",
       unverified = "frontier2-world1", route = "L2", hazards = "heap-writes")]
pub fn mayhem_cheat() {
    let on = u8::from(cheat_flag().read() == 0);
    cheat_flag().write(on);
    if on == 0 {
        return;
    }
    for t in PED_TYPES {
        set_ped_type_as_acquaintance(HATE as u32, t as u32, 0xFFFFF);
    }
    for_used_slots_backwards(PED_POOL.get(), |p| {
        if ped_is_player(p) != 0 {
            return;
        }
        let ped = Ped::from(p);
        for t in PED_TYPES {
            set_as_acquaintance(ped.acquaintance().ptr(), HATE, get_ped_flag(t));
        }
        let intel = ped.intelligence().read();
        let closest = ped_scanner_get_closest_ped_in_range(intel.byte_add(0x124));
        if closest.is_null() {
            return;
        }
        // `CEventAcquaintancePedHate`: the `CEventAcquaintancePed` constructor, then its own vtable (0x858E68).
        let hate_vtbl = 0x0085_8E68u32;
        let mut ev = [0u32; 6];
        let e: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
        acquaintance_ped_ctor(e.addr() as u32, closest.addr() as u32);
        let e32: GPtr<u32> = e.cast();
        e32.write(hate_vtbl);
        e.byte_add(0xE).cast::<u16>().write(1000);
        event_group_add(ped.intelligence().read().byte_add(0x68), e, 0);
        e32.write(hate_vtbl);
        event_acquaintance_ped_dtor(e32);
    });
}

sa_core::view!(pub struct PhoneInfo, size 0x34);

impl PhoneInfo {
    /// The six messages the call shows.
    #[inline(always)]
    pub fn messages(self) -> Array<Field<GPtr<u8>>, 6> {
        self.field(0xC)
    }

    #[inline(always)]
    pub fn repeated_message_start_time(self) -> Field<u32> {
        self.field(0x24)
    }

    #[inline(always)]
    pub fn state(self) -> Field<i32> {
        self.field(0x2C)
    }
}

/// The phone states the pick-up moves on from (ringing with a repeat, 4) and to.
const PHONE_REPEAT_RINGING: i32 = 4;
const PHONE_REPEAT_TALKING: i32 = 7;
const PHONE_TALKING: i32 = 8;
const MESSAGE_TIME: u32 = 3000;
/// `ANIM_GROUP_DEFAULT`'s phone-talk animation and the blend delta of both blends.
const ANIM_PHONE_TALK: u32 = 0x93;
const BLEND_DELTA: f32 = 8.0;
const HALF: f32 = 0.5;

/// `CPhoneInfo::PhonePickUpCB(assoc, phone)` (0x453E40, cdecl): each of the phone's six messages queued for 3000 ms
/// (`AddMessageQ(msg, 3000, 0, 1)`), the controls re-enabled after their total (as a u16) from now, the phone
/// displaying its messages, the call state 4 → 7, else 8 with the repeat timer at now; the waiting ped's move state
/// set to 1 and its animation group's idle (3) blended in; when the pick-up animation is past half its blend, the
/// phone-talk animation (0x93) is blended too. The waiting ped is cleared.
#[hook(addr = 0x453E40, conv = cdecl, name = "CPhoneInfo::PhonePickUpCB", expect = "53 55 8B 6C 24 10 56 57 33 F6",
       unverified = "frontier2-world1", route = "L2", hazards = "heap-writes")]
pub fn phone_pick_up_cb(assoc: GPtr<u8>, phone: GPtr<u8>) {
    let info = PhoneInfo::from(phone);
    let mut total = 0u32;
    for i in 0..6 {
        let m = info.messages().at(i).read();
        if !m.is_null() {
            add_message_q(m, MESSAGE_TIME, 0, 1);
            total += MESSAGE_TIME;
        }
    }
    PHONE_ENABLE_CONTROLS_TIMER.set((total as u16 as u32).wrapping_add(TIME_MS.get()));
    DISPLAYING_PHONE_MESSAGE.set(1);
    PHONE_DISPLAYING_MESSAGES.set(phone);
    PICKING_UP_PHONE.set(0);
    if info.state().read() == PHONE_REPEAT_RINGING {
        info.state().write(PHONE_REPEAT_TALKING);
    } else {
        info.state().write(PHONE_TALKING);
        info.repeated_message_start_time().write(TIME_MS.get());
    }
    let ped = Ped::from(PHONE_CALLBACK_PED.get());
    ped.move_state().write(1);
    anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 3, BLEND_DELTA);
    if !x(AnimBlendAssociation::from(assoc).blend_amount().read()).fcom(x(HALF)).test_any(0x41) {
        let p = PHONE_CALLBACK_PED.get();
        if !p.is_null() {
            anim_blend_animation(Ped::from(p).rw_object().read(), 0, ANIM_PHONE_TALK, BLEND_DELTA);
        }
    }
    PHONE_CALLBACK_PED.set(GPtr::NULL);
}

/// `CPhoneInfo::PhonePutDownCB(assoc, ped)` (0x453F40, cdecl): the put-down animation auto-removes and blends out
/// (delta -1000), the pad's "talks on phone" control lock is released, the ped updates its heading from the
/// animation once it is past half its blend, and a ped still answering (state 0x13) goes back to idle (1).
#[hook(addr = 0x453F40, conv = cdecl, name = "CPhoneInfo::PhonePutDownCB", expect = "56 8B 74 24 08 80 4E 2E 04",
       unverified = "frontier2-world1", route = "L2", hazards = "heap-writes")]
pub fn phone_put_down_cb(assoc: GPtr<u8>, ped: GPtr<u8>) {
    let a = AnimBlendAssociation::from(assoc);
    a.flags().update(|f| f | AnimFlags::IS_BLEND_AUTO_REMOVE);
    a.blend_delta().write(-1000.0);
    Pad::from(get_pad(0)).disable_player_controls().update(|f| f - PadFlags::PLAYER_TALKS_ON_PHONE);
    let ped = Ped::from(ped);
    if !x(a.blend_amount().read()).fcom(x(HALF)).test_any(0x41) {
        ped.ped_flags().update(|f| f | PedFlags::UPDATE_ANIM_HEADING);
    }
    if ped.ped_state().read() == 0x13 {
        ped_set_ped_state(ped.ptr(), 1);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_MAYHEM_CHEAT, HOOK_PHONE_PICK_UP_CB, HOOK_PHONE_PUT_DOWN_CB];
