//! The single registry of engine-crate ports (`#[hook]` registrations), in hook-table order.
//!
//! sa-hook's table, its callers test, sa-oracle's `hook_preserve` and the L1 preserve test all read
//! [`ALL`], so a new port crate is registered by adding its dependency in Cargo.toml and one line to
//! [`CRATES`] (append at the end: the order is the table order). Nothing else changes.
#![no_std]

use sa_core::abi::HookReg;

/// Every port crate's registrations, in table order. Append new crates at the end.
pub const CRATES: &[&[HookReg]] = &[
    sa_core::hooks::ALL,
    sa_stream::hooks::ALL,
    sa_world::hooks::ALL,
    sa_pop::hooks::ALL,
    sa_script::hooks::ALL,
    sa_weapon::hooks::ALL,
    sa_ped::hooks::ALL,
    sa_input::hooks::ALL,
    sa_anim::hooks::ALL,
    sa_veh::hooks::ALL,
    sa_hud::hooks::ALL,
    sa_cam::hooks::ALL,
    sa_ai::hooks::ALL,
    sa_audio::hooks::ALL,
    sa_rwcore::hooks::ALL,
    sa_render::hooks::ALL,
];

/// Every port crate's `globals!` lists, by crate (one owner per original address across all of them).
pub const GLOBALS: &[(&str, &[&[sa_core::mem::GlobalDesc]])] = &[
    ("sa-core", sa_core::hooks::GLOBALS),
    ("sa-stream", sa_stream::hooks::GLOBALS),
    ("sa-world", sa_world::hooks::GLOBALS),
    ("sa-pop", sa_pop::hooks::GLOBALS),
    ("sa-script", sa_script::hooks::GLOBALS),
    ("sa-weapon", sa_weapon::hooks::GLOBALS),
    ("sa-ped", sa_ped::hooks::GLOBALS),
    ("sa-input", sa_input::hooks::GLOBALS),
    ("sa-anim", sa_anim::hooks::GLOBALS),
    ("sa-veh", sa_veh::hooks::GLOBALS),
    ("sa-hud", sa_hud::hooks::GLOBALS),
    ("sa-cam", sa_cam::hooks::GLOBALS),
    ("sa-ai", sa_ai::hooks::GLOBALS),
    ("sa-audio", sa_audio::hooks::GLOBALS),
    ("sa-rwcore", sa_rwcore::hooks::GLOBALS),
    ("sa-render", sa_render::hooks::GLOBALS),
];

use sa_core::hooks::total;

/// Number of port registrations over all crates.
pub const COUNT: usize = total(CRATES);

const fn concat<const N: usize>(parts: &[&[HookReg]]) -> [HookReg; N] {
    let mut out = [parts[0][0]; N];
    let (mut k, mut i) = (0, 0);
    while i < parts.len() {
        let mut j = 0;
        while j < parts[i].len() {
            out[k] = parts[i][j];
            k += 1;
            j += 1;
        }
        i += 1;
    }
    assert!(k == N);
    out
}

#[allow(clippy::large_const_arrays)]
const ALL_ARRAY: [HookReg; COUNT] = concat(CRATES);

/// Every port crate's `#[native]` registrations (phase B entries of ports that cannot be hooked in
/// phase A, `sa_core::abi::NativeReg`), as lists of module lists. Append a crate's list when it
/// gets one.
pub const NATIVES: &[&[&[sa_core::abi::NativeReg]]] = &[
    &[sa_core::hooks::NATIVES],
    &[sa_core::general::math_natives::NATIVES],
    &[sa_stream::hooks::NATIVES],
    &[sa_input::hooks::NATIVES],
    &[sa_anim::hooks::NATIVES],
    sa_rwcore::hooks::NATIVE_MODULES,
    sa_render::hooks::NATIVE_MODULES,
    sa_hud::hooks::NATIVE_MODULES,
    sa_audio::hooks::NATIVE_MODULES,
    &[sa_ai::std6_natives::NATIVES],
    &[sa_ai::std7_natives::NATIVES],
    &[sa_ai::std11_natives::NATIVES],
    &[sa_ai::writerq_natives::NATIVES],
    &[sa_anim::std6_natives::NATIVES],
    &[sa_audio::std6_natives::NATIVES],
    &[sa_cam::std6_natives::NATIVES],
    &[sa_cam::idlecam_set_target::NATIVES],
    &[sa_core::std6_natives::NATIVES],
    &[sa_core::std7_natives::NATIVES],
    &[sa_core::std7_natives::LONE_RET_NATIVES],
    &[sa_core::static_inits::NATIVES, sa_core::static_init_kinds::NATIVES_MISC, sa_core::trivial_ctors::NATIVES, sa_core::short_entry_natives::NATIVES],
    &[sa_input::std6_natives::NATIVES],
    &[sa_stream::std6_natives::NATIVES],
    &[sa_world::std6_natives::NATIVES],
    &[sa_world::std7_natives::NATIVES],
    &[sa_world::std12_natives::NATIVES],
    &[sa_world::world::frontier_c::NATIVES],
    &[sa_world::world::game_logic_time::NATIVES],
    &[sa_veh::wake_locks_component_rotation::NATIVES],
    &[sa_veh::vehicle_tail_calls::NATIVES],
    &[sa_veh::vehicle_stub_natives::NATIVES],
    &[sa_veh::train::NATIVES],
    &[sa_veh::frontier_b4_heli::NATIVES],
    &[sa_script::entry_exit_flag::NATIVES],
    &[sa_pop::pathfind::NATIVES],
    &[sa_pop::car_ai_reason_to_stop::NATIVES],
    &[sa_pop::carctrl5::NATIVES],
    &[sa_ai::group_list_loops::NATIVES],
    &[sa_pop::police_ai::NATIVES],
    &[sa_render::posteffects_switches::NATIVES],
    &[sa_pop::carctrl4::NATIVES],
    &[sa_ai::hassle_vehicle_track_entity::NATIVES],
    &[sa_ai::seek::NATIVES],
    &[sa_ai::police_pursuit::NATIVES],
    &[sa_ai::car_set_ped_out_native::NATIVES],
    &[sa_audio::radio_queue_tracks_native::NATIVES],
    &[sa_ai::fight_choose_attack_natives::NATIVES],
    &[sa_veh::vehicle2::NATIVES],
    &[sa_ai::fight_ground_target::NATIVES],
    &[sa_ai::short_body_natives::NATIVES],
    &[sa_ai::event_dtors::NATIVES],
    // FRONTIER-2 lane B
    &[sa_pop::carctrl2::NATIVES],
    &[sa_ped::frontier_b_natives::NATIVES],
    &[sa_ped::player_target::NATIVES],
    &[sa_pop::clip_orientation::NATIVES],
    &[sa_ai::frontier_c_dtors::NATIVES],
    // FRONTIER-2 turn 2, lane B
    &[sa_pop::frontier_b2::NATIVES],
    // FRONTIER-2 turn 2, lane C
    &[sa_ai::frontier_c::NATIVES],
    &[sa_pop::frontier_c_natives::NATIVES],
    // FRONTIER-2 turn 2 lane A
    &[sa_ai::frontier_a::NATIVES],
    &[sa_ai::frontier_a_subtasks::NATIVES],
    // FRONTIER-2 turn 8 lane A
    &[sa_ai::frontier_a_t8::NATIVES],
];

/// Every `#[native]` registration of every crate.
pub fn natives() -> impl Iterator<Item = &'static sa_core::abi::NativeReg> {
    NATIVES.iter().flat_map(|c| c.iter()).flat_map(|m| m.iter())
}

/// All port registrations, concatenated in [`CRATES`] order.
pub const ALL: &[HookReg] = &ALL_ARRAY;

#[cfg(test)]
mod tests {
    extern crate std;
    use std::collections::BTreeSet;
    use std::path::Path;
    use std::string::{String, ToString};
    use std::vec::Vec;

    use super::{ALL, GLOBALS, natives};

    /// The crates whose globals the workspace-wide one-owner check does not cover yet.
    const NOT_YET: &[&str] = &["sa-rwcore"];

    /// No two `globals!` entries of the port crates share a byte of the original image: each address has
    /// one owner, the other crates import it or name a field of it (`global_parts!`).
    #[test]
    fn globals_have_one_owner() {
        let lists: Vec<&[sa_core::mem::GlobalDesc]> =
            GLOBALS.iter().filter(|(c, _)| !NOT_YET.contains(c)).flat_map(|(_, l)| l.iter().copied()).collect();
        sa_testkit::check_globals_declared_once(&lists, &[]);
    }

    /// The `addr = 0x...` of every `#[native(` attribute (any path) under `dir`.
    fn native_addrs(dir: &Path, out: &mut Vec<(u32, String)>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                native_addrs(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                for l in std::fs::read_to_string(&p).unwrap().lines() {
                    let l = l.trim_start();
                    if !(l.starts_with("#[") && l.contains("native(addr")) {
                        continue;
                    }
                    let a = l.split("addr = 0x").nth(1).unwrap().split(|c: char| !c.is_ascii_hexdigit()).next();
                    out.push((u32::from_str_radix(a.unwrap(), 16).unwrap(), p.display().to_string()));
                }
            }
        }
    }

    /// Every `#[native]` of the port crates reaches [`natives`] (or is a hooked address): a missing
    /// list entry leaves the port out of phase B's registry, where nothing else can run it.
    #[test]
    fn every_native_is_registered() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut found = Vec::new();
        for c in ["sa-core", "sa-stream", "sa-world", "sa-pop", "sa-script", "sa-weapon", "sa-ped", "sa-input",
            "sa-anim", "sa-veh", "sa-hud", "sa-cam", "sa-ai", "sa-audio", "sa-rwcore", "sa-render"]
        {
            native_addrs(&crates.join(c).join("src"), &mut found);
        }
        let known: BTreeSet<u32> = natives().map(|n| n.addr).chain(ALL.iter().map(|h| h.addr)).collect();
        let missing: Vec<_> = found.iter().filter(|(a, _)| !known.contains(a)).collect();
        assert!(missing.is_empty(), "#[native]s in no NATIVES list reaching sa_ports::natives(): {missing:#x?}");
    }
}
