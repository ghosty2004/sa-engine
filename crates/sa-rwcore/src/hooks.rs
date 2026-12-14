//! Every `#[hook]` of this crate, in a fixed order (sa-hook appends them to its table after
//! `sa_hud::hooks::ALL`, in this order), and every module's globals.

use sa_core::abi::HookReg;
use sa_core::mem::GlobalDesc;

use crate::{
    atomic, camera, clump, engine, frame, geometry, im3d, light, material, matrix, memory, mesh, plugin,
    stream, texture, vector, videomode,
};
use crate::{
    core5, d3d9cam, d3d9dev, d3d9inst, d3d9light, d3d9misc, d3d9native, d3d9node, d3d9pipe, d3d9state, d3d9vb,
    d3d9vsgen, d3d9vsmat, im2d, image, image2, matfx, raster, skin,
};

/// Every module's registrations, in this order.
pub const MODULES: &[&[HookReg]] = &[
    vector::HOOKS,
    matrix::HOOKS,
    memory::HOOKS,
    frame::HOOKS,
    plugin::HOOKS,
    stream::HOOKS,
    texture::HOOKS,
    material::HOOKS,
    geometry::HOOKS,
    atomic::HOOKS,
    clump::HOOKS,
    camera::HOOKS,
    im3d::HOOKS,
    engine::HOOKS,
    mesh::HOOKS,
    crate::tristrip::HOOKS,
    crate::trilist_mesh::HOOKS,
    crate::skin_geometry_dtor::HOOKS,
    crate::atomic_world_sync::HOOKS,
    light::HOOKS,
    videomode::HOOKS,
    crate::rxpipeline::HOOKS,
    crate::rx_execute::HOOKS,
    crate::d3d9_mesh_instance::HOOKS,
    crate::d3d9_skin_node::HOOKS,
    crate::d3d9_skin_blend::HOOKS,
    crate::d3d9_skin_blend_x87::HOOKS,
    crate::d3d9_skin_vs::HOOKS,
    crate::d3d9_im3d_render::HOOKS,
    crate::imagemod::HOOKS,
    crate::worldplugin::HOOKS,
    crate::anim::HOOKS,
    crate::worldcreate::HOOKS,
    d3d9state::HOOKS,
    d3d9dev::HOOKS,
    d3d9vb::HOOKS,
    d3d9pipe::HOOKS,
    d3d9misc::HOOKS,
    im2d::HOOKS,
    raster::HOOKS,
    image::HOOKS,
    skin::HOOKS,
    matfx::HOOKS,
    d3d9light::HOOKS,
    d3d9vsmat::HOOKS,
    d3d9node::HOOKS,
    d3d9native::HOOKS,
    d3d9cam::HOOKS,
    image2::HOOKS,
    core5::HOOKS,
    d3d9inst::HOOKS,
    crate::rxcompile::HOOKS,
    crate::anisot::HOOKS,
    crate::d3d9sys::HOOKS,
    crate::d3d9rast::HOOKS,
    crate::d3d9rastrender::HOOKS,
    crate::clumpstream::HOOKS,
    d3d9vsgen::HOOKS,
    crate::bmp_read::HOOKS,
    crate::hanim_stream::HOOKS,
    crate::matfx_stream::HOOKS,
    crate::skin_stream::HOOKS,
    crate::rw_helpers::HOOKS,
    crate::hanim_hierarchy::HOOKS,
    crate::hanim_update::HOOKS,
    crate::generated::HOOKS,
    crate::rt_quat::HOOKS,
    crate::d3d9_destroy_instance::HOOKS,
    crate::d3d9_skin_vs_begin::HOOKS,
    // FRONTIER-2 lane B
    crate::frontier_b::HOOKS,
    // FRONTIER-2 turn 2, lane B
    crate::frontier_b2::HOOKS,
    crate::frontier_c::HOOKS,
    crate::raster_to_image::HOOKS,
    crate::rgba_to_pixel::HOOKS,
    crate::png_write::HOOKS,
    crate::matfx_env::HOOKS,
    crate::matfx_dual::HOOKS,
    crate::matfx_bump::HOOKS,
    crate::palquant::HOOKS,
    crate::dds::HOOKS,
    crate::rt_png::HOOKS,
    crate::v3d_transform::HOOKS,
    crate::world_callbacks::HOOKS,
    crate::anim_keyframes::HOOKS,
];

/// Every module's globals (initial values checked against the exe image by a test).
pub const GLOBALS: &[&[GlobalDesc]] = &[
    vector::GLOBALS,
    matrix::GLOBALS,
    memory::GLOBALS,
    frame::GLOBALS,
    plugin::GLOBALS,
    stream::GLOBALS,
    texture::GLOBALS,
    material::GLOBALS,
    geometry::GLOBALS,
    atomic::GLOBALS,
    clump::GLOBALS,
    camera::GLOBALS,
    im3d::GLOBALS,
    engine::GLOBALS,
    mesh::GLOBALS,
    light::GLOBALS,
    videomode::GLOBALS,
    crate::rxpipeline::GLOBALS,
    crate::imagemod::GLOBALS,
    crate::worldplugin::GLOBALS,
    crate::anim::GLOBALS,
    crate::worldcreate::GLOBALS,
    d3d9state::GLOBALS,
    d3d9dev::GLOBALS,
    d3d9vb::GLOBALS,
    d3d9pipe::GLOBALS,
    d3d9misc::GLOBALS,
    im2d::GLOBALS,
    raster::GLOBALS,
    image::GLOBALS,
    skin::GLOBALS,
    crate::d3d9_skin_node::GLOBALS,
    crate::d3d9_mesh_instance::GLOBALS,
    crate::rx_execute::GLOBALS,
    crate::d3d9_skin_blend::GLOBALS,
    crate::frontier_b::GLOBALS,
    matfx::GLOBALS,
    d3d9light::GLOBALS,
    d3d9vsmat::GLOBALS,
    d3d9node::GLOBALS,
    d3d9native::GLOBALS,
    d3d9cam::GLOBALS,
    image2::GLOBALS,
    core5::GLOBALS,
    d3d9inst::GLOBALS,
    crate::rxcompile::GLOBALS,
    crate::common::GLOBALS,
    crate::d3d9sys::GLOBALS,
    crate::d3d9rast::GLOBALS,
    crate::d3d9rastrender::GLOBALS,
    crate::raster_copy::GLOBALS,
    crate::clumpstream::GLOBALS,
    crate::palquant::GLOBALS,
    d3d9vsgen::GLOBALS,
    crate::bmp_read::GLOBALS,
    crate::anisot::GLOBALS,
];

use sa_core::hooks::total;

use sa_core::hooks::concat;

#[allow(clippy::large_const_arrays)]
const ALL_ARRAY: [HookReg; total(MODULES)] = concat(MODULES);

/// All registrations of this crate (the concatenation of [`MODULES`]).
pub const ALL: &[HookReg] = &ALL_ARRAY;

/// Every module's `#[native]` registrations (phase B entries of ports that cannot be hooked in
/// phase A); `sa_ports::NATIVES` lists each of these.
pub const NATIVE_MODULES: &[&[sa_core::abi::NativeReg]] = &[
    engine::NATIVES,
    crate::frontier_b::NATIVES,
    crate::worldplugin::NATIVES,
    crate::raster::NATIVES,
    crate::memory::NATIVES,
    crate::d3d9sys::NATIVES,
    crate::d3d9rast::NATIVES,
    crate::raster_copy::NATIVES,
    crate::raster_to_image::NATIVES,
    crate::rgba_to_pixel::NATIVES,
];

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

    /// No global of this crate overlaps another one of this crate or one of sa-core's / sa-stream's /
    /// sa-world's / sa-pop's.
    #[test]
    fn globals_are_declared_once_across_crates() {
        let mine: Vec<(u32, u32, &str)> = GLOBALS
            .iter()
            .flat_map(|l| l.iter())
            .map(|g| (g.addr, g.addr + exe_size(g) as u32, g.name))
            .collect();
        let others: Vec<(u32, u32, &str)> = sa_core::hooks::GLOBALS
            .iter()
            .chain(sa_stream::hooks::GLOBALS.iter())
            .chain(sa_world::hooks::GLOBALS.iter())
            .chain(sa_pop::hooks::GLOBALS.iter())
            .chain(sa_script::hooks::GLOBALS.iter())
            .chain(sa_weapon::hooks::GLOBALS.iter())
            .chain(sa_ped::hooks::GLOBALS.iter())
            .chain(sa_input::hooks::GLOBALS.iter())
            .chain(sa_anim::hooks::GLOBALS.iter())
            .chain(sa_veh::hooks::GLOBALS.iter())
            .chain(sa_hud::hooks::GLOBALS.iter())
            .flat_map(|l| l.iter())
            .map(|g| (g.addr, g.addr + exe_size(g) as u32, g.name))
            .collect();
        let mut bad = Vec::new();
        for (i, a) in mine.iter().enumerate() {
            for b in mine[i + 1..].iter().chain(others.iter()) {
                if !(a.1 <= b.0 || b.1 <= a.0) {
                    bad.push(std::format!("{} @ {:#x} overlaps {} @ {:#x}", a.2, a.0, b.2, b.0));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// Every `#[hook(` in the sources is in `ALL`; addresses are unique, also against the other crates.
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
        for h in sa_core::hooks::ALL
            .iter()
            .chain(sa_stream::hooks::ALL.iter())
            .chain(sa_world::hooks::ALL.iter())
            .chain(sa_pop::hooks::ALL.iter())
            .chain(sa_script::hooks::ALL.iter())
            .chain(sa_weapon::hooks::ALL.iter())
            .chain(sa_ped::hooks::ALL.iter())
            .chain(sa_input::hooks::ALL.iter())
            .chain(sa_anim::hooks::ALL.iter())
            .chain(sa_veh::hooks::ALL.iter())
            .chain(sa_hud::hooks::ALL.iter())
        {
            assert!(!addrs.contains(&h.addr), "{} hooked by another crate too", h.name);
        }
        for h in ALL {
            #[cfg(not(target_arch = "x86"))]
            assert_eq!((h.entry)(), 0, "no shims off x86");
            assert_eq!((h.calls)(), 0);
        }
    }
}
