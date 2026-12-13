//! `CAutomobile::SetRandomDamage(bool)` (0x6A2530), reached when the car generator / population code creates a
//! damaged parked or ambient car. Ported from the 1.0 US bytes; gta-reversed `Automobile.cpp`
//! as a reading aid (its `FIX_BUGS` variant differs). Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::automobile2::{dm_get_door_status, dm_get_panel_status, dm_set_door_status, node_from_door_call, node_from_panel_call, set_component_visibility};
use crate::common::{ftol32, model_info, rand_at, rand_frac, rd, xi};

use crate::bindings::dm_set_panel_status;
use sa_world::views::Vehicle;
use sa_core::rdata::THREE;
use sa_core::rdata::SIX;
use sa_core::rdata::FOUR;
use sa_core::rdata::MINUS_THREE;

fn random_below(site: u32, m: Option<f32>) -> i32 {
    let f = rand_frac(rand_at(site));
    ftol32(match m {
        Some(m) => f.fmul_m(m),
        None => f,
    })
}

/// The `n`-th (0-based) entry of `picked[..limit]` that is still 0, as the original's search loop
/// finds it: the index starts at -1 and stops at `limit` when fewer entries are free (unreached:
/// `n` is below the free count).
fn nth_unpicked(picked: &[u8], limit: i32, n: i32) -> i32 {
    let (mut found, mut i) = (-1i32, -1i32);
    if n > -1 {
        while i < limit {
            let v = picked[(i + 1) as usize];
            i += 1;
            if v == 0 {
                found += 1;
            }
            if found >= n {
                break;
            }
        }
    }
    i
}

fn damageable(car: Vehicle, node: i32) -> bool {
    let vs = rd::<GPtr<u8>>(model_info(i32::from(car.model_index().read() as i16)), 0x5C);
    rd::<u32>(vs, 0x310) & (1u32 << (node as u32 & 31)) != 0
}

/// Doors: pick `rand * (6 - i)` (the first pick directly, later ones as the n-th unpicked door),
/// and a door with status 0 whose node the model marks damageable gets status 2 and its frame
/// `SetComponentVisibility(.., 2)`; every pick is marked. Panels: pick the n-th unpicked panel of 7
/// (`rand * (4 - j)`), panels 2, 3 and 4 pre-marked; an undamaged damageable panel gets status 1
/// and visibility 2.
#[hook(addr = 0x6A2530, conv = thiscall, name = "CAutomobile::SetRandomDamage", expect = "83 EC 1C 53 55 33 C0",
       route = "L2", hazards = "none", recs = "grove-walk,driving")]
pub fn set_random_damage(car: GPtr<u8>, remove_stuff: u32) {
    let mut doors = [0u8; 8];
    let mut panels = [0u8; 8];
    for (i, p) in panels.iter_mut().enumerate().take(7) {
        *p = u8::from(matches!(i, 2..=4));
    }
    let (n_doors, n_panels) = if remove_stuff as u8 != 0 {
        let d = random_below(0x6A2576, Some(SIX.get()));
        if d == 0 {
            (d, 1 - random_below(0x6A25A1, Some(MINUS_THREE.get())))
        } else {
            (d, random_below(0x6A25D1, Some(FOUR.get())))
        }
    } else {
        let d = random_below(0x6A25F1, None);
        if d == 0 { (d, 1) } else { (d, random_below(0x6A2620, None)) }
    };
    let dm = car.byte_add(0x5A0);
    let mut i = 0;
    while i < n_doors {
        let r = rand_frac(rand_at(0x6A2655)).fmul(xi(6 - i));
        let n = ftol32(r);
        let door = if i == 0 { n } else { nth_unpicked(&doors, 6, n) };
        let node = (node_from_door_call(door as u32) as u32) as i32;
        if dm_get_door_status(dm.into(), door) == 0 && damageable(car.into(), node) {
            dm_set_door_status(dm, door as u32, 2);
            set_component_visibility(car, rd::<GPtr<u8>>(car, 0x648 + 4 * node as isize), 2);
        }
        i += 1;
        doors[door as usize & 7] = 1;
    }
    let mut left = n_panels;
    let mut mult = 4;
    while left > 0 {
        let r = rand_frac(rand_at(0x6A2735)).fmul(xi(mult));
        let panel = nth_unpicked(&panels, 7, ftol32(r));
        let node = (node_from_panel_call(panel as u32) as u32) as i32;
        if dm_get_panel_status(dm, panel as u32) == 0 && damageable(car.into(), node) {
            dm_set_panel_status(dm.into(), panel as u32, 1);
            set_component_visibility(car, rd::<GPtr<u8>>(car, 0x648 + 4 * node as isize), 2);
        }
        panels[panel as usize & 7] = 1;
        mult -= 1;
        left -= 1;
    }
}

/// For each door 0..5 and each panel 0..6 but 2 and 3 whose node frame (+0x648) exists: with
/// `randomness` and `_ftol(rand * 3) == 0` (rand sites 0x6A2827 / 0x6A28EC) it is knocked off (door
/// status 4 / panel status 3, the frame hidden: visibility 0); otherwise an undamaged one the model
/// marks damageable gets door status 2 / panel status 1 and visibility 2.
#[hook(addr = 0x6A27F0, conv = thiscall, name = "CAutomobile::SetTotalDamage", expect = "51 53 55 56 57 8B F1 33 FF",
       unverified = "frontier2-b16", route = "L2", hazards = "none")]
pub fn set_total_damage(car: GPtr<u8>, randomness: u32) {
    let dm = car.byte_add(0x5A0);
    let random = randomness as u8 != 0;
    let frame = |node: i32| rd::<GPtr<u8>>(car, 0x648 + 4 * node as isize);
    for door in 0..6u32 {
        let node = (node_from_door_call(door) as u32) as i32;
        if frame(node).is_null() {
            continue;
        }
        if random && random_below(0x6A2827, Some(THREE.get())) == 0 {
            dm_set_door_status(dm, door, 4);
            set_component_visibility(car, frame(node), 0);
        } else if dm_get_door_status(dm.into(), door as i32) == 0 && damageable(car.into(), node) {
            dm_set_door_status(dm, door, 2);
            set_component_visibility(car, frame(node), 2);
        }
    }
    for panel in (0..7u32).filter(|p| !matches!(p, 2 | 3)) {
        let node = (node_from_panel_call(panel) as u32) as i32;
        if frame(node).is_null() {
            continue;
        }
        if random && random_below(0x6A28EC, Some(THREE.get())) == 0 {
            dm_set_panel_status(dm.into(), panel, 3);
            set_component_visibility(car, frame(node), 0);
        } else if dm_get_panel_status(dm, panel) == 0 && damageable(car.into(), node) {
            dm_set_panel_status(dm.into(), panel, 1);
            set_component_visibility(car, frame(node), 2);
        }
    }
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_SET_RANDOM_DAMAGE, HOOK_SET_TOTAL_DAMAGE];
