//! Further AI loop bodies: group-command event checks, the interesting-events invalidation, the group's
//! furthest-member distance and two shutdown walks (PORT-AI-8). Ported from the 1.0 US bytes. Every call to
//! another catalogued function goes through `orig!` at the original address.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::membership_get_leader;
use sa_world::bindings::membership_get_member;
use crate::bindings::sequence_flush;
use sa_world::bindings::intel_find_task_by_type;
use sa_core::bindings::world_get_is_line_of_sight_clear as world_los_clear;
use crate::views::{EventLeaderExitedCarAsDriver, EventPlayerCommandToGroupAttack, PedGroup};
use sa_core::view::View;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::rdata;
use crate::views::InterestingEvents;
use sa_world::views::PedFlags3;
use sa_world::views::Ped;
orig! {
    /// `CEventPlayerCommandToGroup::AffectsPedGroup(CPedGroup*)` (0x4B24D0, `ret 4`; AL)
    fn player_command_to_group_affects(e: GPtr<u8>, g: GPtr<u8>) -> u8 = thiscall 0x4B24D0 => unported;
}

/// Drops the entity reference held in the slot (when set) and clears the slot.
fn drop_ref(slot: GPtr<u8>) {
    let e = rd::<GPtr<u8>>(slot, 0);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), slot.cast::<u8>());
        wr::<u32>(slot, 0, 0);
    }
}

/// The interesting-events destructor (`CInterestingEvents::Destructor`, 0x856880, cdecl; an `atexit` handler):
/// drops the entity references of the 8 events of the global instance (entity slots 0xC0B060, 12 bytes apart).
#[hook(addr = 0x856880, conv = cdecl, name = "CInterestingEvents::Destructor", expect = "56 57 BE 60 B0 C0 00",
       route = "split", hazards = "heap-writes")]
pub fn interesting_events_dtor() {
    for i in 0..8usize {
        drop_ref(g(0xC0B060 + 12 * i));
    }
}

/// `CTaskSequences::CleanUpForShutdown` (0x632DD0, cdecl): for the 64 sequences (0xC178F0, 0x40 bytes each)
/// clears the in-use byte (0xC17898 + i) and flushes the sequence.
#[hook(addr = 0x632DD0, conv = cdecl, name = "CTaskSequences::CleanUpForShutdown", expect = "56 57 33 FF BE F0 78 C1 00",
       route = "split", hazards = "heap-writes")]
pub fn task_sequences_clean_up_for_shutdown() {
    for i in 0..0x40usize {
        g::<u8>(0xC17898 + i).write(0);
        sequence_flush(g(0xC178F0 + 0x40 * i));
    }
}

#[hook]
impl EventPlayerCommandToGroupAttack {
    /// `CEventPlayerCommandToGroupAttack::AffectsPedGroup(CPedGroup*)` (0x4B2530, `ret 4`; AL): when the base check
    /// (`CEventPlayerCommandToGroup::AffectsPedGroup`) passes, true as soon as a set member of slots 0..6 lacks flag
    /// 0x20 of +0x474; false otherwise (the base's AL when it fails).
    #[hook(addr = 0x4B2530, conv = thiscall, name = "CEventPlayerCommandToGroupAttack::AffectsPedGroup", expect = "56 8B 74 24 08 56",
           route = "L2", hazards = "ax-al-return")]
    pub fn affects_ped_group(self, group: GPtr<u8>) -> u8 {
        let r = player_command_to_group_affects(self.ptr(), group);
        if r == 0 {
            return r;
        }
        for i in 0..7 {
            let m = membership_get_member(group.byte_add(8), i);
            if !m.is_null() && !Ped::from(m).ped_flags3().byte_intersects(PedFlags3::DOESNT_LISTEN_TO_PLAYER_GROUP_COMMANDS) {
                return 1;
            }
        }
        0
    }
}

#[hook]
impl EventLeaderExitedCarAsDriver {
    /// `CEventLeaderExitedCarAsDriver::AffectsPedGroup(CPedGroup*)` (0x4B0F80, `ret 4`; AL): true as soon as a set
    /// member of slots 0..6 sits in the leader's vehicle (+0x58C, in-vehicle flag bit 8 of +0x46C), or has task 0x2BC
    /// or 0x2CE; false otherwise.
    #[hook(addr = 0x4B0F80, conv = thiscall, name = "CEventLeaderExitedCarAsDriver::AffectsPedGroup", expect = "53 8B 5C 24 08 56",
           route = "L2", hazards = "ax-al-return")]
    pub fn affects_ped_group(self, group: GPtr<u8>) -> u8 {
        let m = group.byte_add(8);
        for i in 0..7 {
            let p = membership_get_member(m, i);
            if p.is_null() {
                continue;
            }
            if Ped::from(p).vehicle().bits().read() != 0 && Ped::from(p).ped_flags().read().bits() & 0x100 != 0 {
                let l = membership_get_leader(m);
                if Ped::from(p).vehicle().bits().read() == Ped::from(l).vehicle().bits().read() {
                    return 1;
                }
            }
            if GPtr::<u8>::addr(intel_find_task_by_type(Ped::from(p).intelligence().read(), 0x2BC)) as u32 != 0
                || GPtr::<u8>::addr(intel_find_task_by_type(Ped::from(p).intelligence().read(), 0x2CE)) as u32 != 0
            {
                return 1;
            }
        }
        0
    }
}

#[hook]
impl InterestingEvents {
    /// `CInterestingEvents::InvalidateEvent(const CInterestingEvent*)` (0x602960, `ret 4`): the matching one of the 8
    /// events (12 bytes each) gets time +4 = 0 and drops its entity (+8); a current event (+0x154) at that index is
    /// reset to -1.
    #[hook(addr = 0x602960, conv = thiscall, name = "CInterestingEvents::InvalidateEvent", expect = "53 8B D9 8B 4C 24 08",
           route = "L2", hazards = "heap-writes")]
    pub fn invalidate_event(self, ev: GPtr<u8>) {
        for i in 0..8 {
            let e = self.ptr().byte_add(12 * i);
            if e == ev {
                wr::<u32>(e, 4, 0);
                drop_ref(e.byte_add(8));
                if i32::from(self.interesting_event().read()) == i as i32 {
                    self.interesting_event().write(-1);
                }
                return;
            }
        }
    }

    /// `CInterestingEvents::InvalidateNonVisibleEvents` (0x6029C0): each event whose entity (+8) is not in the line of
    /// sight (buildings, see-through) of the active camera's source (0xB6F338 + 0x238 * [0xB6F081], a stack copy) is
    /// invalidated as by `InvalidateEvent` (the entity slot is zeroed even when the reference was empty).
    #[hook(addr = 0x6029C0, conv = thiscall, name = "CInterestingEvents::InvalidateNonVisibleEvents", expect = "83 EC 0C 0F B6 05 81 F0 B6 00",
           route = "L2", hazards = "heap-writes")]
    pub fn invalidate_non_visible_events(self) {
        let c = GPtr::<u8>::from_addr(usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238 + 0xB6F338);
        let mut cam = [rd::<u32>(c, 0), rd::<u32>(c, 4), rd::<u32>(c, 8)];
        for i in 0..8 {
            let slot = self.ptr().byte_add(8 + 12 * i);
            let e = rd::<GPtr<u8>>(slot, 0);
            if e.is_null() {
                continue;
            }
            let m = rd::<GPtr<u8>>(e, 0x14);
            let p = if m.is_null() { e.byte_add(4) } else { m.byte_add(0x30) };
            if world_los_clear(GPtr::from_raw(cam.as_mut_ptr()).cast(), p, 1, 0, 0, 0, 0, 1, 0) != 0 {
                continue;
            }
            wr::<u32>(slot, -4, 0);
            let e = rd::<GPtr<u8>>(slot, 0);
            if !e.is_null() {
                entity_clean_up_old_reference(e.into(), slot.cast::<u8>());
            }
            wr::<u32>(slot, 0, 0);
            if i32::from(self.interesting_event().read()) == i as i32 {
                self.interesting_event().write(-1);
            }
        }
    }
}

#[hook]
impl PedGroup {
    /// `CPedGroup::FindDistanceToFurthestMember` (0x5FB010; ST0): with a leader (+0x28) the largest distance from it
    /// to the 7 followers (+0xC; through an f32 slot; a NaN or equal distance also replaces the best), from 0.0;
    /// without a leader 0.0.
    #[hook(addr = 0x5FB010, conv = thiscall, name = "CPedGroup::FindDistanceToFurthestMember", expect = "51 D9 05 50 8B 85 00",
           route = "L2", hazards = "x87-transcendental")]
    pub fn find_distance_to_furthest_member(self) -> X87 {
        let mut best = x(rdata::ZERO.get());
        let leader = self.group_membership().members().at(7).get().ptr();
        if leader.is_null() {
            return best;
        }
        let pos = |e: GPtr<u8>| {
            let m = rd::<GPtr<u8>>(e, 0x14);
            if m.is_null() { e.byte_add(4) } else { m.byte_add(0x30) }
        };
        for i in 0..7isize {
            let m = GPtr::<u8>::from(self.group_membership().members().at(i as usize).read());
            if m.is_null() {
                continue;
            }
            let (a, b) = (pos(m), pos(leader));
            let dx = x(rd::<f32>(a, 0)).fsub_m(rd::<f32>(b, 0));
            let dy = x(rd::<f32>(a, 4)).fsub_m(rd::<f32>(b, 4));
            let dz = x(rd::<f32>(a, 8)).fsub_m(rd::<f32>(b, 8));
            let d = f32_of(dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy)).fsqrt());
            if best.fcom(x(d)).test_any(0x41) {
                best = x(d);
            }
        }
        best
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_INTERESTING_EVENTS_DTOR,
    HOOK_TASK_SEQUENCES_CLEAN_UP_FOR_SHUTDOWN,
    HOOK_EVENT_PLAYER_COMMAND_TO_GROUP_ATTACK_AFFECTS_PED_GROUP,
    HOOK_EVENT_LEADER_EXITED_CAR_AS_DRIVER_AFFECTS_PED_GROUP,
    HOOK_INTERESTING_EVENTS_INVALIDATE_EVENT,
    HOOK_INTERESTING_EVENTS_INVALIDATE_NON_VISIBLE_EVENTS,
    HOOK_PED_GROUP_FIND_DISTANCE_TO_FURTHEST_MEMBER,
];
