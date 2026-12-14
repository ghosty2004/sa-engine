//! WRITER-NATIVE (batch `native-20`): `CInterestingEvents::ScanForNearbyEntities` (0x605A30), unreversed in
//! gta-reversed. Ported from the 1.0 US bytes; x87 arithmetic follows the original's instruction order.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_core::bindings::find_player_ped;
use sa_core::bindings::vector_normalise_and_mag;
use sa_world::bindings::world_clear_scan_codes;
use sa_world::bindings::crt_floor as floor;
use crate::bindings::interesting_events_add;
use crate::views::InterestingEvents;
use sa_core::views::Vector;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::FRAME_COUNTER;
use sa_core::mvpb_app::INTERESTING_EVENTS_FLAGS;
use sa_world::views::Ped;

/// `CWorld::ms_aRepeatSectors` (0xB992B8, 16 x 16 x 3 lists)
const REPEAT_SECTORS: usize = 0xB9_92B8;
/// `CWorld::ms_nCurrentScanCode` (0xB7CD78)
const SCAN_CODE: usize = 0xB7_CD78;

/// `ftol(floor(double(v * [0x858B38] + [0x858B34])))` (the double of the x87 register).
fn sector_of(v: X87) -> i32 {
    let k = rdata::ONE_FIFTIETH.get();
    let b = rdata::SIXTY.get();
    ftol32(X87::from_f64_exact(floor(v.fmul_m(k).fadd_m(b).to_f64())))
}

use sa_world::world::common::entity_pos as pos;
use sa_core::rdata;

/// The next scan code (`ClearScanCodes` and 1 after 0xFFFF), stored.
fn next_scan_code() -> u16 {
    let c = g::<u16>(SCAN_CODE).read();
    let n = if c < 0xFFFF {
        c + 1
    } else {
        world_clear_scan_codes();
        1
    };
    g::<u16>(SCAN_CODE).write(n);
    n
}

/// `CInterestingEvents::ScanForNearbyEntities()` (0x605A30, thiscall).
///
/// Only when enabled (byte 0xC0B184 bit 0) and at least 500 ms after the last scan (+0x134). Once per frame
/// (+0x130): the look direction +0x148 = `player - active camera source` with z = 0, normalised (the player's
/// forward vector when its length is exactly 0), and the scan centre +0x13C = player + direction * radius
/// (+0x138). The repeat sectors around the centre (`centre -/+ radius`, clamped to [0, 119]) are walked with a
/// new scan code (also given to the player): peds not in state 0x37 add an event for themselves or their
/// vehicle (cop 6 -> type 5, 0x14 -> 6, 0x16 -> 4, gangs 7..16 -> 7); vehicles without bit 29 of +0x40, with a
/// driver and a siren state +0x3B9 other than 0 / 6 add type 0xE.
#[hook(addr = 0x605A30, conv = thiscall, name = "CInterestingEvents::ScanForNearbyEntities",
       expect = "55 8B EC 83 E4 F8 83 EC 28",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "CRT floor; scan codes; adds interesting events")]
pub fn interesting_events_scan_for_nearby_entities(this: GPtr<u8>) {
    let interesting_events = InterestingEvents::from(this);
    if INTERESTING_EVENTS_FLAGS.get() & 1 == 0 {
        return;
    }
    let now = g::<u32>(0xB7_CB84).read();
    if now.wrapping_sub(interesting_events.last_scan_time_update().read()) < 0x1F4 {
        return;
    }
    interesting_events.last_scan_time_update().write(now);
    let player = find_player_ped(-1);
    let frame = FRAME_COUNTER.get();
    if interesting_events.current_frame_counter().read() != frame {
        interesting_events.current_frame_counter().write(frame);
        let active = u32::from(CAMERA_ACTIVE_CAM.get());
        let src = GPtr::<f32>::from_addr((0xB6_F338 + active * 0x238) as usize);
        let s = [src.read(), src.wrapping_index(1).read(), src.wrapping_index(2).read()];
        let pp = pos(player);
        let dir = this.byte_add(0x148);
        Vector::from(dir).x().write(x(rd::<f32>(pp, 0)).fsub_m(s[0]).to_f32());
        Vector::from(dir).y().write(x(rd::<f32>(pp, 4)).fsub_m(s[1]).to_f32());
        Vector::from(dir).z().write(x(rd::<f32>(pp, 8)).fsub_m(s[2]).to_f32());
        interesting_events.vec148().z().write(0.0);
        let mag = X87::from_f64_exact(vector_normalise_and_mag(dir).to_f64());
        if !mag.fcom(x(0.0)).test_parity(0x44) {
            let fwd = GPtr::<u8>::from(Ped::from(player).matrix().read()).byte_add(0x10);
            for o in [0, 4, 8] {
                wr::<u32>(dir, o, rd::<u32>(fwd, o));
            }
        }
        let r = x(interesting_events.radius().read());
        let tx = r.fmul_m(Vector::from(dir).x().read()).to_f32();
        let ty = r.fmul_m(Vector::from(dir).y().read()).to_f32();
        let tz = r.fmul_m(Vector::from(dir).z().read());
        let pp = pos(player);
        interesting_events.center().x().write(x(tx).fadd_m(rd::<f32>(pp, 0)).to_f32());
        interesting_events.center().y().write(x(ty).fadd_m(rd::<f32>(pp, 4)).to_f32());
        interesting_events.center().z().write(tz.fadd_m(rd::<f32>(pp, 8)).to_f32());
    }
    let r = interesting_events.radius().read();
    let (cx, cy) = (interesting_events.center().x().read(), interesting_events.center().y().read());
    let x0 = sector_of(x(cx).fsub_m(r)).max(0);
    let y0 = sector_of(x(cy).fsub_m(r)).max(0);
    let x1 = sector_of(x(r).fadd_m(cx)).min(0x77);
    let y1 = sector_of(x(r).fadd_m(cy)).min(0x77);
    let code = next_scan_code();
    Ped::from(player).scan_code().write(code);
    let ie: GPtr<u8> = GPtr::from_addr(0xC0_B058);
    for yy in y0..=y1 {
        for xx in x0..=x1 {
            let sector = REPEAT_SECTORS + ((((yy & 0xF) << 4) + (xx & 0xF)) as usize) * 12;
            let mut node = g::<GPtr<u8>>(sector + 4).read();
            while !node.is_null() {
                let e = rd::<GPtr<u8>>(node, 0);
                node = rd::<GPtr<u8>>(node, 4);
                let cur = g::<u16>(SCAN_CODE).read();
                if rd::<u16>(e, 0x2C) == cur {
                    continue;
                }
                wr::<u16>(e, 0x2C, cur);
                if rd::<u32>(e, 0x530) == 0x37 {
                    continue;
                }
                let v = rd::<GPtr<u8>>(e, 0x58C);
                let target = if rd::<u32>(e, 0x46C) & 0x100 != 0 && !v.is_null() { v } else { e };
                let ty = match rd::<i32>(e, 0x598) {
                    6 => 5,
                    0x14 => 6,
                    0x16 => 4,
                    7..=0x10 => 7,
                    _ => continue,
                };
                interesting_events_add(ie, ty, target);
            }
            let mut node = g::<GPtr<u8>>(sector).read();
            while !node.is_null() {
                let e = rd::<GPtr<u8>>(node, 0);
                node = rd::<GPtr<u8>>(node, 4);
                let cur = g::<u16>(SCAN_CODE).read();
                if rd::<u16>(e, 0x2C) == cur {
                    continue;
                }
                wr::<u16>(e, 0x2C, cur);
                if rd::<u32>(e, 0x40) & 0x2000_0000 != 0 || rd::<u32>(e, 0x460) == 0 {
                    continue;
                }
                let siren = rd::<u8>(e, 0x3B9);
                if siren == 0 || siren == 6 {
                    continue;
                }
                interesting_events_add(ie, 0xE, e);
            }
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_INTERESTING_EVENTS_SCAN_FOR_NEARBY_ENTITIES];
