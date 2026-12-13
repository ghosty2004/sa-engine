//! `CInterestingEvents::Add` (0x602590, batch `writerq-ai-3`): records an event a ped may look at. Not reversed in
//! gta-reversed; ported from the 1.0 US bytes (the first test sits in the protection fragment 0x401F31). Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::vector_normalise_and_mag;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use crate::views::InterestingEventsFlags;
use crate::views::InterestingEvents;
use sa_core::views::Vector;

/// `TheCamera.ActiveCam` (byte)
const ACTIVE_CAM: usize = 0xB6F081;
/// `TheCamera.Cams[0]` (0x238 bytes each; the source position first)
const CAMS: usize = 0xB6F338;
/// `CTimer::m_FrameCounter`
const FRAME_COUNTER: usize = 0xB7CB4C;
/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;

use sa_world::world::common::entity_pos as pos_of;

/// `CInterestingEvents::Add(EType type, CEntity* entity)` (0x602590, thiscall, `ret 8`). x87. Nothing when disabled
/// (+0x12C bit 0 clear) or without an entity. cam = the active camera's source. Once per frame (+0x130 vs
/// `m_FrameCounter`): dir (+0x148) = (f32(p.x - cam.x), f32(p.y - cam.y), 0) (z computed and overwritten) with p the player's position,
/// `NormaliseAndMag`; a zero length takes the player's forward vector instead; centre (+0x13C) = (f32(f32(r*dir.x) +
/// p.x), f32(f32(r*dir.y) + p.y), f32(r*dir.z + p.z)) with r = +0x138. The entity must lie within r of the centre in
/// 2D ((dy² + dx²) not above r², register values), and with +0x12C bit 1 in front of the camera plane (dir·e -
/// ((cam.y*dir.y + cam.z*dir.z) + cam.x*dir.x) not below 0), and be visible from the camera (`GetIsLineOfSightClear`,
/// buildings and see-through). Slot choice over the 8 slots (+0 type, +4 time, +8 entity, stride 0xC): an empty
/// entity (type and entity zeroed) or type 0 takes it; else a slot whose priority (+0x60[type]) is not above the
/// event's, or whose time + duration (+0x7E[type], word) has passed, is taken when the event type's next time
/// (+0xB8[type]) has passed and the slot is not the one being looked at (+0x154). The old entity reference is cleaned,
/// the slot = (type, now, entity) with a reference registered, and +0xB8[type] = now (+ half the duration with +0x12C
/// bit 3).
#[hook(addr = 0x602590, conv = thiscall, name = "CInterestingEvents::Add", expect = "83 EC 2C 56 8B F1",
       route = "L2", hazards = "none",
       recs = "grove-walk", note = "the first test (+0x12C bit 0) is in the protection fragment 0x401F31")]
pub fn interesting_events_add(this: GPtr<u8>, ty: i32, entity: GPtr<u8>) {
    let interesting_events = InterestingEvents::from(this);
    if !interesting_events.flags().read().contains(InterestingEventsFlags::B1) || entity.is_null() {
        return;
    }
    let cam = GPtr::<u8>::from_addr(CAMS + usize::from(g::<u8>(ACTIVE_CAM).read()) * 0x238);
    let mut c = [rd::<f32>(cam, 0), rd::<f32>(cam, 4), rd::<f32>(cam, 8)];
    let frame = g::<u32>(FRAME_COUNTER).read();
    if interesting_events.current_frame_counter().read() != frame {
        interesting_events.current_frame_counter().write(frame);
        let player = find_player_ped(-1);
        let pp = pos_of(player);
        let dir = this.byte_add(0x148);
        Vector::from(dir).x().write(x(rd::<f32>(pp, 0)).fsub_m(c[0]).to_f32());
        Vector::from(dir).y().write(x(rd::<f32>(pp, 4)).fsub_m(c[1]).to_f32());
        Vector::from(dir).z().write(0.0);
        let mag = X87::from_f64_exact(vector_normalise_and_mag(dir).to_f64());
        if !mag.fcom(X87::zero()).test_parity(0x44) {
            let f = rd::<GPtr<u8>>(player, 0x14).byte_add(0x10);
            for k in 0..3 {
                wr::<u32>(dir, 4 * k, rd::<u32>(f, 4 * k));
            }
        }
        let r = x(interesting_events.radius().read());
        let rx = r.fmul_m(Vector::from(dir).x().read()).to_f32();
        let ry = r.fmul_m(Vector::from(dir).y().read()).to_f32();
        let rz = r.fmul_m(Vector::from(dir).z().read());
        let pp = pos_of(player);
        interesting_events.center().x().write(x(rx).fadd_m(rd::<f32>(pp, 0)).to_f32());
        interesting_events.center().y().write(x(ry).fadd_m(rd::<f32>(pp, 4)).to_f32());
        interesting_events.center().z().write(rz.fadd_m(rd::<f32>(pp, 8)).to_f32());
    }
    let r = x(interesting_events.radius().read());
    let r2 = r.fmul(r);
    let ep = pos_of(entity);
    let a = x(interesting_events.center().x().read()).fsub_m(rd::<f32>(ep, 0));
    let b = x(interesting_events.center().y().read()).fsub_m(rd::<f32>(ep, 4));
    if !b.fmul(b).fadd(a.fmul(a)).fcom(r2).test_any(0x41) {
        return;
    }
    if interesting_events.flags().read().contains(InterestingEventsFlags::B2) {
        let d = |o: isize| rd::<f32>(this, 0x148 + o);
        let dd = x(c[1])
            .fmul_m(d(4))
            .fadd(x(c[2]).fmul_m(d(8)))
            .fadd(x(c[0]).fmul_m(d(0)))
            .fchs();
        let s = x(d(8))
            .fmul_m(rd::<f32>(ep, 8))
            .fadd(x(d(4)).fmul_m(rd::<f32>(ep, 4)))
            .fadd(x(d(0)).fmul_m(rd::<f32>(ep, 0)))
            .fadd(dd);
        if !s.fcom(X87::zero()).test_parity(0x05) {
            return;
        }
    }
    if world_get_is_line_of_sight_clear(
        GPtr::from_raw(c.as_mut_ptr()).cast(),
        pos_of(entity),
        1,
        0,
        0,
        0,
        0,
        1,
        0,
    ) == 0
    {
        return;
    }
    let prio = i32::from(rd::<u8>(this, ty as isize + 0x60));
    let now = g::<u32>(TIME_MS).read();
    let type_ready = now > rd::<u32>(this, 0xB8 + 4 * ty as isize);
    let watched = i32::from(interesting_events.interesting_event().read());
    for i in 0..8 {
        let slot = this.byte_add(0xC * i as isize);
        let st = rd::<i32>(slot, 0);
        let expired =
            now > u32::from(rd::<u16>(this, 0x7E + 2 * st as isize)).wrapping_add(rd::<u32>(slot, 4));
        let take = if rd::<u32>(slot, 8) == 0 {
            wr::<u32>(slot, 0, 0);
            wr::<u32>(slot, 8, 0);
            true
        } else if st == 0 {
            true
        } else {
            (prio >= i32::from(rd::<u8>(this, st as isize + 0x60)) || expired) && type_ready && watched != i
        };
        if !take {
            continue;
        }
        let old = rd::<GPtr<u8>>(slot, 8);
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.byte_add(8));
        }
        wr::<i32>(slot, 0, ty);
        wr::<GPtr<u8>>(slot, 8, entity);
        wr::<u32>(slot, 4, now);
        entity_register_reference(entity.into(), slot.byte_add(8));
        let next = if interesting_events.flags().read().contains(InterestingEventsFlags::B8) {
            (u32::from(rd::<u16>(this, 0x7E + 2 * ty as isize)) >> 1).wrapping_add(now)
        } else {
            now
        };
        wr::<u32>(this, 0xB8 + 4 * ty as isize, next);
        return;
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_INTERESTING_EVENTS_ADD];
