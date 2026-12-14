//! Every `#[hook]` of this crate, in a fixed order (sa-hook appends them to its table after
//! `sa_core::hooks::ALL` and `sa_stream::hooks::ALL`, in this order), and every module's globals.

use sa_core::abi::HookReg;
use sa_core::mem::GlobalDesc;

use crate::collision;
use crate::physical;
use crate::world;

/// Every module's registrations, in this order.
pub const MODULES: &[&[HookReg]] = &[
    collision::surface::HOOKS,
    collision::data::HOOKS,
    collision::prim::HOOKS,
    collision::accel::HOOKS,
    collision::misc::HOOKS,
    // PORT-WORLD part 1
    world::cheat::HOOKS,
    world::world_shutdown::HOOKS,
    world::remote_request::HOOKS,
    world::preset_views::HOOKS,
    world::data_callbacks::HOOKS,
    world::zones::HOOKS,
    world::cworld::HOOKS,
    world::entryexit::HOOKS,
    world::escalators::HOOKS,
    world::gamelogic::HOOKS,
    world::garages::HOOKS,
    world::garage_update::HOOKS,
    world::garage_count_cars::HOOKS,
    world::garage_slide_door::HOOKS,
    world::object_damage::HOOKS,
    world::misc::HOOKS,
    world::pickups::HOOKS,
    world::pickups_money::HOOKS,
    world::pickups_money_effects::HOOKS,
    world::pickups_close_coors::HOOKS,
    world::pickup_effects::HOOKS,
    world::replay_playback::HOOKS,
    world::replay_peds::HOOKS,
    world::replay_frame::HOOKS,
    world::restart::HOOKS,
    world::shopping::HOOKS,
    world::statics::HOOKS,
    world::stats::HOOKS,
    physical::base::HOOKS,
    physical::forces::HOOKS,
    physical::collide::HOOKS,
    physical::spring::HOOKS,
    physical::attach::HOOKS,
    physical::friction::HOOKS,
    physical::attach::HOOKS_2,
    physical::attach::HOOKS_3,
    physical::buoyancy::HOOKS,
    physical::buoyancy::HOOKS_2,
    physical::buoyancy::HOOKS_3,
    physical::buoyancy_boat::HOOKS,
    physical::buoyancy_splash::HOOKS,
    // PORT-WORLD-2
    world::statics2::HOOKS,
    world::entity::HOOKS,
    world::object::HOOKS,
    world::hand_object::HOOKS,
    world::cworld2::HOOKS,
    world::misc2::HOOKS,
    // WRITER-MVP-A (unverified batches)
    world::mvpa1::HOOKS,
    world::mvpa_math::HOOKS,
    world::mvpa2::HOOKS,
    // WRITER-MVP-C (unverified batches)
    collision::mvpc_coll1::HOOKS,
    world::mvpc_world1::HOOKS,
    world::mvpc_world2::HOOKS,
    world::mvpe_ent1::HOOKS,
    collision::mvpe_tempcol::HOOKS,
    collision::mvpe_coll1::HOOKS,
    physical::mvpe_phys1::HOOKS,
    world::mvpb_world::HOOKS,
    world::mvpb_world2::HOOKS,
    collision::mvpb_coll::HOOKS,
    world::mvpb_stats::HOOKS,
    world::mvpb_world3::HOOKS,
    world::entity_prerender::HOOKS,
    world::entity_lights::HOOKS,
    world::tree_wind::HOOKS,
    world::object_collision::HOOKS,
    world::x87_leaves::HOOKS,
    world::replay_vehicle_block::HOOKS,
    collision::camera_collision_scan::HOOKS,
    collision::col_box_assign::HOOKS,
    collision::sphere_cast::HOOKS,
    collision::col_point_assign::HOOKS,
    collision::col_sphere_edge::HOOKS,
    collision::col_sphere_sphere::HOOKS,
    collision::col_models::HOOKS,
    physical::friction_attach::HOOKS,
    world::mvpd_w1::HOOKS,
    collision::mvpd_coll::HOOKS,
    world::mvpd_w2::HOOKS,
    world::mvpd_w3::HOOKS,
    world::mvpd_w4::HOOKS,
    world::mvpd_w5::HOOKS,
    world::object_data::HOOKS,
    world::zone_create::HOOKS,
    world::static_matrix::HOOKS,
    world::garage_add::HOOKS,
    world::entry_exit_add::HOOKS,
    // PORT-VEH-3 (unverified batches world3-*)
    world::entry_exit_stack::HOOKS,
    world::game_logic_time::HOOKS,
    world::stats_travel::HOOKS,
    world::interior_group_update::HOOKS,
    world::world_refs_creatures::HOOKS,
    world::world_explosion::HOOKS,
    world::entry_exit_teleport::HOOKS,
    world::pickup_goodies::HOOKS,
    world::interior_info::HOOKS,
    world::interior_shop_units::HOOKS,
    world::interior_init::HOOKS,
    world::object_fire_damage::HOOKS,
    world::game_logic_resurrection::HOOKS,
    // WRITER-WORLD (world5-*)
    world::break_object::HOOKS,
    world::water_creature::HOOKS,
    world::cheat_player_toggles::HOOKS,
    world::furniture_hand_object_mines::HOOKS,
    // PORT-VEH-4
    world::entry_exit_transition::HOOKS,
    // WRITER-WORLD-2 (world6-*)
    world::explosion_sector_list::HOOKS,
    world::interior_wall_fillers::HOOKS,
    world::ground_z_for_coord::HOOKS,
    world::protected_world_queries::HOOKS,
    physical::pair_collision::HOOKS,
    world::garage_tidy_up_close::HOOKS,
    world::interior_group_paths::HOOKS,
    // WRITER-WORLD-2 (world6-*)
    world::interior_group_setup::HOOKS,
    world::interior_shop_furnishing::HOOKS,
    world::interior_effects_visible::HOOKS,
    world::interior_reset_tiles::HOOKS,
    world::interior_exit_points::HOOKS,
    world::cheat_clothes_themes::HOOKS,
    world::interior_place_furniture::HOOKS,
    world::garage_car_blocking::HOOKS,
    world::garage_slide_door_closed::HOOKS,
    world::garage_store_cars::HOOKS,
    world::interior_furnish_lookup::HOOKS,
    world::furniture_lists::HOOKS,
    world::world_small_actions::HOOKS,
    world::interior_room_items::HOOKS,
    world::interior_room_furnish::HOOKS,
    world::stats_records::HOOKS,
    world::garage_checks::HOOKS,
    world::entity_sector_check::HOOKS,
    world::cheat_misc_toggles::HOOKS,
    world::cheat_weapons::HOOKS,
    world::interior_corner_tiles::HOOKS,
    world::world_static_fire::HOOKS,
    world::interior_closest_info::HOOKS,
    world::pickup_collectables::HOOKS,
    world::interior_bounding_box::HOOKS,
    world::office_edge_desks::HOOKS,
    world::world_peds_fire::HOOKS,
    world::world_clear_cars::HOOKS,
    world::frontier_a_t10::HOOKS,
    world::frontier_a_t12::HOOKS,
    world::object_sam_site::HOOKS,
    world::object_train_crossing::HOOKS,
    world::frontier_c::HOOKS,
    crate::generated::HOOKS,
    // SAVE-1
    world::save_blocks::HOOKS,
    world::stats_strings::HOOKS,
    world::entry_exit_ambient_peds::HOOKS,
    // FRONTIER-2 turn 2, lane B
    world::frontier_b2::HOOKS,
    world::frontier_b2b::HOOKS,
    world::frontier_c::HOOKS3,
    world::frontier_b3::HOOKS,
    world::replay_setup::HOOKS,
    world::frontier_c::HOOKS6,
];

/// Every module's globals (initial values checked against the exe image by a test).
pub const GLOBALS: &[&[GlobalDesc]] = &[
    collision::surface::GLOBALS,
    collision::data::GLOBALS,
    collision::prim::GLOBALS,
    collision::accel::GLOBALS,
    collision::misc::GLOBALS,
    // PORT-WORLD part 1
    world::cheat::GLOBALS,
    world::world_shutdown::GLOBALS,
    world::preset_views::GLOBALS,
    world::remote_request::GLOBALS,
    world::data_callbacks::GLOBALS,
    world::common::GLOBALS,
    world::zones::GLOBALS,
    world::cworld::GLOBALS,
    world::entryexit::GLOBALS,
    world::escalators::GLOBALS,
    world::gamelogic::GLOBALS,
    world::garages::GLOBALS,
    world::misc::GLOBALS,
    world::pickups::GLOBALS,
    world::restart::GLOBALS,
    world::shopping::GLOBALS,
    world::stats::GLOBALS,
    physical::shared::GLOBALS,
    physical::base::GLOBALS,
    physical::forces::GLOBALS,
    physical::collide::GLOBALS,
    physical::attach::GLOBALS,
    physical::attach::GLOBALS_SPEED,
    physical::buoyancy::GLOBALS,
    // PORT-WORLD-2
    world::statics2::GLOBALS,
    world::entity::GLOBALS,
    world::object::GLOBALS,
    world::cworld2::GLOBALS,
    world::misc2::GLOBALS,
    world::replay_playback::GLOBALS,
    crate::globals::GLOBALS,
    crate::collision::mvpe_coll1::GLOBALS,
    crate::world::mvpd_w4::GLOBALS,
    crate::world::break_object::GLOBALS,
    crate::world::entity_prerender::GLOBALS,
    crate::world::object_sam_site::GLOBALS,
    crate::physical::buoyancy_boat::GLOBALS,
    crate::physical::buoyancy_splash::GLOBALS,
    crate::world::entry_exit_transition::GLOBALS,
    crate::world::mvpd_w5::GLOBALS,
    crate::world::replay_frame::GLOBALS,
    crate::world::mvpa1::GLOBALS,
    crate::world::mvpd_w1::GLOBALS,
    crate::world::stats_strings::GLOBALS,
    crate::world::stats_travel::GLOBALS,
    crate::world::mvpb_stats::GLOBALS,
    crate::world::entity_lights::GLOBALS,
    crate::world::interior_wall_fillers::GLOBALS,
    crate::world::interior_shop_furnishing::GLOBALS,
    crate::world::frontier_a_t10::GLOBALS,
    crate::world::explosion_sector_list::GLOBALS,
];

use sa_core::hooks::total;

use sa_core::hooks::concat;

#[allow(clippy::large_const_arrays)]
const ALL_ARRAY: [HookReg; total(MODULES)] = concat(MODULES);

/// All registrations of this crate (the concatenation of [`MODULES`]).
pub const ALL: &[HookReg] = &ALL_ARRAY;

pub const COUNT: usize = ALL.len();

// Host tests use Rust-owned memory; a phase A build cannot run them.
#[cfg(all(test, not(sa_phase_a)))]
mod tests {
    use sa_testkit::{count_hooks, exe_size};
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;
    
    use std::vec::Vec;

    /// Phase B/C storage starts with the original image's initial values (checked when the exe is
    /// available: `$SA_GTA_EXE` or `~/sa-engine/re/gta/1.0-US/gta_sa.exe`).
    #[test]
    fn global_initial_values_match_the_exe() {
        sa_testkit::check_global_initial_values(GLOBALS);
    }

    /// No global of this crate overlaps another one of this crate or one of sa-core's / sa-stream's (a
    /// global declared twice would be two separate statics in phases B/C). Sizes are the exe's
    /// (32-bit).
    #[test]
    fn globals_are_declared_once_across_crates() {
        let mine: Vec<(u32, u32, &str)> = GLOBALS
            .iter()
            .flat_map(|l| l.iter())
            .map(|g| (g.addr, g.addr + exe_size(g) as u32, g.name))
            .collect();
        let core: Vec<(u32, u32, &str)> = sa_core::hooks::GLOBALS
            .iter()
            .chain(sa_stream::hooks::GLOBALS.iter())
            .flat_map(|l| l.iter())
            .map(|g| (g.addr, g.addr + exe_size(g) as u32, g.name))
            .collect();
        let mut bad = Vec::new();
        for (i, a) in mine.iter().enumerate() {
            for b in mine[i + 1..].iter().chain(core.iter()) {
                if !(a.1 <= b.0 || b.1 <= a.0) {
                    bad.push(std::format!("{} @ {:#x} overlaps {} @ {:#x}", a.2, a.0, b.2, b.0));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Every `#[hook(` in the sources is in `ALL`; addresses are unique, also against sa-core's and
    /// sa-stream's.
    #[test]
    fn list_is_complete_and_unique() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert_eq!(
            count_hooks(&dir),
            COUNT,
            "a #[hook] is missing from a module's HOOKS"
        );
        let addrs: BTreeSet<u32> = ALL.iter().map(|h| h.addr).collect();
        assert_eq!(addrs.len(), COUNT);
        for h in sa_core::hooks::ALL.iter().chain(sa_stream::hooks::ALL.iter()) {
            assert!(
                !addrs.contains(&h.addr),
                "{} hooked by sa-core / sa-stream too",
                h.name
            );
        }
        for h in ALL {
            #[cfg(not(target_arch = "x86"))]
            assert_eq!((h.entry)(), 0, "no shims off x86");
            assert_eq!((h.calls)(), 0);
        }
    }
}
