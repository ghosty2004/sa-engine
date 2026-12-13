//! `CEventAttractor::AffectsPed` (0x4AF4B0) and `CEventAttractor::IsEffectActive` (0x4AF460), batch `std11-ai-1`:
//! whether an attractor event reaches an ambient ped.
//! Ported from the 1.0 US bytes (gta-reversed as a reading aid; where it differs, the bytes are followed). Unverified
//! (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_core::bindings::general_random_int_in_range as random_in_range;
use sa_core::bindings::matrix_mul_vec as matrix_mul_vector;
use sa_core::bindings::ped_is_alive;
use sa_core::bindings::tm_get_active_task;
use sa_stream::bindings::find_player_wanted;
use sa_stream::bindings::get_2d_effect;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::intel_find_task_by_type;
use sa_world::bindings::ped_mi_can_be_created_at_this_attractor;
use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::ik_look_at;
use sa_anim::ik::G_IK_CHAIN_MAN;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::EventAttractor;
use sa_core::views::Entity;
orig! {
    /// `CEvent::GetEventType()` (vtable slot 4)
    fn event_get_type(e: GPtr<u8>) -> u32 = thiscall vslot 0x4 => unported;
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CWeather::IsRainy()` (0x4ABF50)
    fn weather_is_rainy() -> u8 = cdecl 0x4ABF50 => unported;
}


/// `CEventAttractor::AffectsPed(CPed*)` (0x4AF4B0, thiscall, `ret 4`). Not alive → 0. For an `EVENT_ATTRACTOR` (0x1B):
/// no entity (+0x18) or an inactive effect → 0. A `TASK_COMPLEX_BE_IN_COUPLE` (0x4BF) → 0. A cop (ped type 6) with an
/// `EVENT_ATTRACTOR`: wanted level (+0x2C) set, the effect not a script trigger (type 5) or the model not allowed at the
/// attractor (+0x38 name) → 0. An active task of type 0xE9 (`USE_EFFECT`) without `avoid_looking` (+0x1C) → 0; a
/// shelter (type 4) when it is not rainy → 0. `avoid_looking` → 1. A random 0..100 not below the effect's +0x35 → 0;
/// a second not below +0x36 → 1. Else, when the ped is not already looking, a look-at of 2000..4000 ms at the effect's
/// world position ("CEventAttractor", speed 0.25, blend 500, priority 3); returns 0 (also after the look-at).
///
/// Returns AL; EAX's upper bytes are callee residue in the original (not reproduced).
#[hook(addr = 0x4AF4B0, conv = thiscall, name = "CEventAttractor::AffectsPed", expect = "83 EC 0C 53 8B 5C 24 14",
       route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
pub fn event_attractor_affects_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let event_attractor = EventAttractor::from(this);
    if ped_is_alive(ped.ptr()) as u8 == 0 {
        return 0;
    }
    if event_get_type(this) == 0x1B && !event_attractor.entity().is_some() {
        return 0;
    }
    if event_get_type(this) == 0x1B && is_effect_active(GPtr::<u8>::from(event_attractor.entity().read()), event_attractor.f2d_effect().read()) == 0 {
        return 0;
    }
    if !intel_find_task_by_type(ped.intelligence().read(), 0x4BF).is_null() {
        return 0;
    }
    if ped.ped_type().read() as u32 == 6 && event_get_type(this) == 0x1B {
        if rd::<u32>(find_player_wanted(-1), 0x2C) != 0 {
            return 0;
        }
        let fx = event_attractor.f2d_effect().read();
        if rd::<u8>(fx, 0x34) != 5 {
            return 0;
        }
        if ped_mi_can_be_created_at_this_attractor(i32::from(ped.model_index().read() as i16), fx.byte_add(0x38)) == 0 {
            return 0;
        }
    }
    let active = tm_get_active_task(ped.intelligence().read().byte_add(4));
    if !active.is_null() && event_attractor.avoid_looking_at_attractor().read_raw() == 0 && task_get_type(active) == 0xE9 {
        return 0;
    }
    if rd::<u8>(event_attractor.f2d_effect().read(), 0x34) == 4 && weather_is_rainy() == 0 {
        return 0;
    }
    if event_attractor.avoid_looking_at_attractor().read_raw() != 0 {
        return 1;
    }
    if random_in_range(0, 100) >= i32::from(rd::<u8>(event_attractor.f2d_effect().read(), 0x35)) {
        return 0;
    }
    if random_in_range(0, 100) >= i32::from(rd::<u8>(event_attractor.f2d_effect().read(), 0x36)) {
        return 1;
    }
    let ik = G_IK_CHAIN_MAN.ptr().cast();
    if ik_is_looking(ik, ped.ptr()) != 0 {
        return 0;
    }
    let time = random_in_range(2000, 4000);
    let fx = event_attractor.f2d_effect().read();
    let m = placeable_get_matrix(GPtr::<u8>::from(event_attractor.entity().read()));
    let mut point = [0f32; 3];
    let pp: GPtr<u8> = GPtr::from_raw(point.as_mut_ptr()).cast();
    matrix_mul_vector(pp.cast::<u8>(), m, fx);
    ik_look_at(ik, GPtr::from_addr(0x85B1FC), ped.ptr(), GPtr::NULL, (time as u32) as i32, (-1i32 as u32) as i32, pp, 0, f32::from_bits(0x3E80_0000), 500, 3, 0);
    0
}

/// `CEventAttractor::IsEffectActive(CEntity* entity, const C2dEffectPedAttractor* fx)` (0x4AF460, cdecl): AL = 1 when
/// `fx` is one of the entity model's 2d effects (`Get2dEffect(i)` for i below the count byte +0xD) and its type byte
/// +0xC is 3, else 0 (EAX's upper bytes: `Get2dEffect`'s residue in the original, not reproduced).
#[hook(addr = 0x4AF460, conv = cdecl, name = "CEventAttractor::IsEffectActive", expect = "8B 4C 24 04 0F BF 51 22",
       route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
pub fn is_effect_active(entity: GPtr<u8>, fx: GPtr<u8>) -> u8 {
    let entity_view = Entity::from(entity);
    let mi = g::<GPtr<u8>>(0xA9B0C8 + (i32::from(entity_view.model_index().read() as i16) as isize * 4) as usize).read();
    let mut i = 0;
    while i < i32::from(rd::<u8>(mi, 0xD)) {
        let e = get_2d_effect(mi, i);
        if rd::<u8>(fx, 0xC) == 3 && fx == e {
            return 1;
        }
        i += 1;
    }
    0
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_ATTRACTOR_AFFECTS_PED, HOOK_IS_EFFECT_ACTIVE];
