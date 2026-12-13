//! PORT-VEH-3 (batch `world3-3`, SA:MP-executed rows): `CGameLogic::RestorePlayerStuffDuringResurrection`,
//! the player respawn reset. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes
//! win).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use super::common::{g, rd, wr, x, xi};

use crate::bindings::camera_set_directly_behind;
use crate::bindings::car_ctrl_clear_interesting_vehicle_list;
use crate::bindings::clear_drunk_blur as mblur_clear_drunk_blur;
use crate::bindings::clothes_desc_set_texture_and_model;
use crate::bindings::fire_extinguish;
use crate::bindings::get_ped_type_acquaintances;
use crate::bindings::get_player_info as get_player_info_for_this_player_ped;
use crate::bindings::ped_restart_non_partial_anims;
use crate::bindings::ped_restore_heading_rate;
use crate::bindings::player_clear_weapon_target as player_ped_clear_weapon_target;
use crate::bindings::player_ped_clear_adrenaline;
use crate::bindings::player_ped_set_initial_state;
use crate::bindings::set_stat_value;
use crate::bindings::shopping_remove_loaded_shop;
use crate::bindings::water_find_nearest_water_and_flow as water_level_find_nearest_water_and_its_flow;
use sa_core::bindings::audio_zones_update;
use sa_core::bindings::camera_fade;
use sa_core::bindings::camera_restore_with_jump_cut;
use sa_core::bindings::camera_set_fade_colour;
use crate::bindings::clear_exciting_stuff_from_area;
use sa_core::bindings::clothes_rebuild_player;
use sa_core::bindings::clothes_rebuild_player_if_needed;
use crate::bindings::entity_clean_up_old_reference as clean_up_old_reference;
use sa_input::bindings::get_pad;
use sa_core::bindings::matrix_set_rotate_z_only;
use sa_core::bindings::player_info_make_player_safe;
use sa_core::bindings::player_ped_reset_sprint_energy;
use sa_core::bindings::post_effects_script_reset_for_effects;
use sa_core::bindings::references_remove_references_to_player;
use sa_core::bindings::stream_zone_models;
use sa_core::bindings::time_cycle_stop_extra_colour;
use crate::bindings::world_add;
use crate::bindings::world_remove;
use sa_stream::bindings::remove_buildings_not_in_area;
use crate::bindings::clear_space_for_mission_entity;
use crate::bindings::ped_audio_turn_off_jet_pack;
use crate::views::Ped;
use crate::views::PedFlags;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_core::views::EntityFlags;
use sa_core::views::PhysicalFlags;
use crate::world::entryexit::ENTRY_EXIT_STACK_POSN;
use crate::world::gamelogic::SKIP_STATE;
use sa_core::game::CURR_AREA;
use crate::globals::CAM_DIST_TO_WATER;
use crate::globals::WATER_ENABLE;
orig! {
    /// `CStats::UpdateStatsOnRespawn()` (0x55CFC0)
    fn stats_update_stats_on_respawn() = cdecl 0x55CFC0 => unported;
    /// `CWanted::Reset()` (0x562400)
    fn wanted_reset(w: GPtr<u8>) = thiscall 0x562400 => unported;
    /// virtual `CEntity::Teleport(CVector, bool)` (vtable +0x38)
    fn v_teleport(e: GPtr<u8>, px: u32, py: u32, pz: u32, reset_rot: u32) = thiscall vslot 0x38 => unported;
    /// `CGarages::PlayerArrestedOrDied()` (0x449E60)
    fn garages_player_arrested_or_died() = cdecl 0x449E60 => unported;
    /// `CHud::ResetWastedText()` (0x589070)
    fn hud_reset_wasted_text() = cdecl 0x589070 => unported;
    /// `CAudioEngine::StopPoliceScanner(uint8)` (0x507400) on `AudioEngine` (0xB6BC90)
    fn audio_engine_stop_police_scanner(e: GPtr<u8>, b: u32) = thiscall 0x507400 => unported;
}

/// `TheCamera` (0xB6F028).
const CAMERA: usize = 0xB6_F028;

/// `CGameLogic::RestorePlayerStuffDuringResurrection(CPlayerPed*, CVector pos, float headingDeg)`
/// (0x442060): after a death/arrest (game state 0x96A8A0 == 2: fade to black) the player is reset:
/// controls (pad 0 +0x10F bit 0), health = the slot's max health (+0x14F), armour 0, flags, drunk
/// blur, adrenaline, sprint, fire, jetpack audio, vehicle reference, wanted level, anims,
/// MakePlayerSafe(false, 10000), weapon target, initial state, acquaintances; teleported to `pos +
/// (0, 0, 1)` with the heading (degrees x 0.017453292), the area cleared, streaming/camera/garage/
/// stat/shop/hud/time-cycle state reset, clothes rebuilt, audio zones updated at `pos`.
#[hook(addr = 0x442060, conv = cdecl, name = "CGameLogic::RestorePlayerStuffDuringResurrection",
       expect = "A1 A0 A8 96 00",
       route = "split", hazards = "heap-writes",
       note = "streams zone models and removes buildings (file I/O, pools); the original keeps the heading in its first argument slot")]
pub fn restore_player_stuff_during_resurrection(player: Ped, px: u32, py: u32, pz: u32, heading: f32) {
    let cam: GPtr<u8> = GPtr::from_addr(CAMERA);
    if (SKIP_STATE.get() as u32) == 2 {
        camera_set_fade_colour(cam, 0, 0, 0);
        camera_fade(cam, 0.5, 1);
    }
    SKIP_STATE.set(0);
    let pad = get_pad(0);
    wr::<u8>(pad, 0x10F, rd::<u8>(pad, 0x10F) & 0xFE);
    // `test ah, 0x41; jp` not taken: exactly one of C0/C3 (health below or equal 0)
    if !x(player.health().read()).fcom(x(0.0)).test_parity(0x41) {
        stats_update_stats_on_respawn();
    }
    let info = get_player_info_for_this_player_ped(player.into());
    let flags46c = player.ped_flags().read().bits();
    let flags40 = player.physical_flags().read().bits();
    let pd = player.player_data().read();
    let max = rd::<u8>(info, 0x14F);
    let flags1c = Entity::from(player).flags().read().bits();
    player.physical_flags().write(PhysicalFlags::from_bits_retain(flags40 & 0xDFFF_FFFF));
    player.armour().write(f32::from_bits(0));
    player.health().write(xi(i32::from(max)).to_f32());
    Entity::from(player).flags().write(EntityFlags::from_bits_retain(flags1c | 0x80));
    player.death_time_ms().write(0);
    player.ped_flags().write(PedFlags::from_bits_retain(flags46c & 0xEFFF_FFFF));
    wr::<u8>(pd, 0x40, 0);
    wr::<u8>(player.player_data().read(), 0x41, 0);
    mblur_clear_drunk_blur();
    wr::<u8>(player.player_data().read(), 0x42, 0);
    player_ped_clear_adrenaline(player.into());
    player_ped_reset_sprint_energy(player.into());
    let fire = player.fire().read();
    if !fire.is_null() {
        fire.write(fire.read() & 0xFD);
        fire_extinguish(player.fire().read());
        player.fire().write(GPtr::NULL);
    }
    ped_audio_turn_off_jet_pack(player.ptr().byte_add(0x138));
    player.ped_flags().write(PedFlags::from_bits_retain(player.ped_flags().read().bits() & 0xFFFF_FEFF));
    let vref = player.ptr().byte_add(0x58C);
    let v = player.vehicle().get();
    if !v.is_null() {
        clean_up_old_reference(v.into(), vref.cast::<u8>());
    }
    player.vehicle().write(None);
    let pd = player.player_data().read();
    wanted_reset(if pd.is_null() { GPtr::from_addr(0) } else { rd::<GPtr<u8>>(pd, 0) });
    ped_restart_non_partial_anims(player.into());
    player_info_make_player_safe(info, 0, 10000.0);
    Entity::from(player).flags().write(EntityFlags::from_bits_retain(Entity::from(player).flags().read().bits() & 0xFFFF_F7FF));
    player_ped_clear_weapon_target(player.into());
    player_ped_set_initial_state(player.into(), 0);
    let acq = get_ped_type_acquaintances(player.ped_type().read() as u32);
    for k in 0..5isize {
        wr::<u32>(player.ptr(), 0x4E0 + 4 * k, rd::<u32>(acq, 4 * k));
    }
    car_ctrl_clear_interesting_vehicle_list();
    let y = x(f32::from_bits(py)).to_f32().to_bits();
    let z1 = x(f32::from_bits(pz)).fadd_m(1.0).to_f32().to_bits();
    v_teleport(player.into(), px, y, z1, 0);
    let h = x(heading).fmul_m(f32::from_bits(0x3C8E_FA35)).to_f32();
    for o in [0x44, 0x48, 0x4C] {
        wr::<u32>(player.ptr(), o, 0);
    }
    player.current_rotation().write(h);
    player.aiming_rotation().write(h);
    let m = player.matrix().get();
    if m.is_null() {
        player.placement().heading().write(h);
    } else {
        matrix_set_rotate_z_only(m.into(), f32::from_bits(h.to_bits()));
    }
    let mut pos = [px, py, pz];
    let pp: GPtr<u8> = GPtr::from_raw(&mut pos as *mut [u32; 3]).cast();
    clear_space_for_mission_entity(pp, player.into());
    clear_exciting_stuff_from_area(pp, 4000.0, 1);
    ped_restore_heading_rate(player.into());
    player.area_code().write(0);
    player.enex().write(GPtr::NULL);
    ENTRY_EXIT_STACK_POSN.set(0);
    CURR_AREA.set(0);
    g::<u8>(0xC0_FCB6).write(0);
    remove_buildings_not_in_area(0);
    camera_set_directly_behind(cam);
    camera_restore_with_jump_cut(cam);
    references_remove_references_to_player();
    garages_player_arrested_or_died();
    set_stat_value(0xB0, f32::from_bits(0));
    shopping_remove_loaded_shop();
    world_remove(player.into());
    world_add(player.into());
    hud_reset_wasted_text();
    stream_zone_models(pp);
    WATER_ENABLE.set(0);
    time_cycle_stop_extra_colour(0);
    post_effects_script_reset_for_effects();
    let cd = rd::<GPtr<u8>>(player.player_data().read(), 4);
    if rd::<u32>(cd, 0x24) != 0 {
        clothes_desc_set_texture_and_model(cd, 0, 0, 0x11);
        clothes_rebuild_player(player.into(), 0);
    } else {
        clothes_rebuild_player_if_needed(player.into());
    }
    audio_zones_update(1, pos[0], pos[1], pos[2]);
    audio_engine_stop_police_scanner(GPtr::from_addr(0xB6_BC90), 1);
    water_level_find_nearest_water_and_its_flow();
    CAM_DIST_TO_WATER.ptr().cast::<u32>().write(0x47C3_4FF3);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_RESTORE_PLAYER_STUFF_DURING_RESURRECTION];
