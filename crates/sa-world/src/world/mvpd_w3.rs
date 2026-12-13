//! WRITER-MVP-D (helper-world) WORLD ports, batch `mvpd-world-3`: occlusion, area clearing and the per-frame
//! managers. Ported from the 1.0 US bytes (the exe wins over gta-reversed).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use super::common::{ftol32, g, rd, wr, x};

use crate::bindings::placeable_get_matrix;
use sa_core::bindings::matrix_mul_vec;
use crate::bindings::placeable_allocate_matrix;
use sa_stream::bindings::simple_transform_update_matrix;
use crate::bindings::call_is_point_behind_occluder as occluder_is_point_behind;
use crate::bindings::call_is_point_within_occlusion_area as occluder_is_point_within_area;
use crate::bindings::entity_get_bound_centre_534290 as entity_get_bound_centre;
use sa_core::bindings::calc_screen_coors_71da00 as calc_screen_coors_wh;
use sa_core::views::Vector;
use sa_core::shared_globals::CUTSCENE_PROCESSING;
use sa_core::rdata::ONE_THOUSAND_SIX_HUNDRED;
use sa_core::rdata::FOUR_AND_A_HALF;
use crate::globals::DN_BALANCE;
use sa_core::gameinit::DISABLED;
use sa_core::shared_globals;
use sa_core::shared_globals::ENTRY_EXIT_QUAD_TREE;
use crate::globals::MP_ACTIVE;
use crate::world::escalators::SJ_ACTIVE;
use crate::world::escalators::SJ_TIMER;
use sa_core::shared_globals::CURRENT_STORED_VALUE;
use crate::globals::NUM_ACTIVE_OCCLUDERS;
orig! {
    /// `CalcScreenCoors(const CVector&, CVector*)` (0x71DAB0, cdecl)
    fn calc_screen_coors(i: GPtr<u8>, o: GPtr<u8>) -> u8 = cdecl 0x71DAB0 => unported;
}

/// The model's collision model (`CModelInfo::ms_modelInfoPtrs[model]` +0x14).
fn col_model(e: GPtr<u8>) -> GPtr<u8> {
    let entity = Entity::from(e);
    let mi = g::<GPtr<u8>>(0xA9B0C8 + 4 * entity.model_index().read() as i16 as isize as usize).read();
    rd::<GPtr<u8>>(mi, 0x14)
}

/// The inlined `GetMatrix`: allocates and fills the matrix from the simple transform when there is none.
pub fn ensure_matrix(e: GPtr<u8>) -> GPtr<u8> {
    if rd::<GPtr<u8>>(e, 0x14).is_null() {
        placeable_allocate_matrix(e.into());
        simple_transform_update_matrix(e.byte_add(4), rd::<GPtr<u8>>(e, 0x14));
    }
    rd::<GPtr<u8>>(e, 0x14)
}

/// One corner test: the corner on screen, inside the occluder's area and behind it.
fn corner_hidden(occ: GPtr<u8>, p: &mut [f32; 3]) -> bool {
    let mut q = [0f32; 3];
    if calc_screen_coors(GPtr::from_raw(p).cast(), GPtr::from_raw(&mut q).cast()) == 0 {
        return false;
    }
    if occluder_is_point_within_area(occ, q[0], q[1], 0.0) == 0 {
        return false;
    }
    occluder_is_point_behind(occ, p[0], p[1], p[2], 0.0) != 0
}

/// `matrix * v` into a fresh vector.
fn transform(m: GPtr<u8>, mut v: [f32; 3]) -> [f32; 3] {
    let mut out = [0f32; 3];
    let r = matrix_mul_vec(GPtr::from_raw(&mut out).cast(), m, GPtr::from_raw(&mut v).cast());
    [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)]
}

/// `CEntity::IsEntityOccluded()` (0x71FAE0, bool in AL): with active occluders (`NumActiveOccluders` 0xC73CC0,
/// 0xAC-byte `ActiveOccluders` at 0xC78610) and the bound centre on screen, the screen radius is `sphere radius
/// * max(w, h) * 0x858C20`. An occluder nearer than the centre's depth minus the radius (`int16` +0x78) hides
/// the entity when the centre's screen circle is within its area and the centre is behind it; otherwise, when
/// the centre point is within its area, the bounding box corners min, max, (min.x, max.y, max.z) and (max.x,
/// min.y, min.z) must all be hidden (all four are transformed; later tests are skipped once one fails); then
/// boxes not larger than 60 in x or y or not larger than 0x858CA4 in z are occluded, else (min.x, min.y,
/// max.z) and (max.x, min.y, max.z) must be hidden too.
#[hook(addr = 0x71FAE0, conv = thiscall, name = "CEntity::IsEntityOccluded", this = "CEntity", expect = "81 EC AC 00 00 00",
       route = "L2", hazards = "none")]
pub fn entity_is_entity_occluded(this: Entity) -> u8 {
    let mut c = [0f32; 3];
    entity_get_bound_centre(this.into(), GPtr::from_raw(&mut c).cast());
    let n = || NUM_ACTIVE_OCCLUDERS.get();
    if n() == 0 {
        return 0;
    }
    let mut s = [0f32; 3];
    let (mut w, mut h) = (0f32, 0f32);
    if u8::from(calc_screen_coors_wh(
        GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(&mut c).cast()),
        GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(&mut s).cast()),
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(&mut w).cast()),
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(&mut h).cast()),
    )) == 0
    {
        return 0;
    }
    let m = if x(w).fcom(x(h)).test_any(0x41) { h } else { w };
    let r = x(rd::<f32>(col_model(this.into()), 0x24)).fmul_m(m).fmul_m(NINE_TENTHS.get()).to_f32();
    let mut i = 0;
    while i < n() {
        let occ = GPtr::<u8>::from_addr(0xC78610 + 0xAC * i as usize);
        i += 1;
        let col = col_model(this.into());
        let depth = x(s[2]).fsub_m(rd::<f32>(col, 0x24));
        if X87::from_i32(rd::<i16>(occ, 0x78) as i32).fcom(depth).test_parity(5) {
            continue;
        }
        if occluder_is_point_within_area(occ, s[0], s[1], r) != 0
            && occluder_is_point_behind(occ, c[0], c[1], c[2], rd::<f32>(col, 0x24)) != 0
        {
            return 1;
        }
        if occluder_is_point_within_area(occ, s[0], s[1], 0.0) == 0 {
            continue;
        }
        let cv = |o: isize| rd::<f32>(col_model(this.into()), o);
        // min, max, (min.x, max.y, max.z), (max.x, min.y, min.z): every corner is transformed, the test
        // stops at the first one that is not hidden
        let mut ok = true;
        for (a, b, c) in [(0, 4, 8), (0xC, 0x10, 0x14), (0, 0x10, 0x14), (0xC, 4, 8)] {
            let mut p = transform(ensure_matrix(this.into()), [cv(a), cv(b), cv(c)]);
            if ok {
                ok = corner_hidden(occ, &mut p);
            }
        }
        if !ok {
            continue;
        }
        let col = col_model(this.into());
        let sixty = x(SIXTY.get());
        let big_x = !x(rd::<f32>(col, 0xC)).fsub_m(rd::<f32>(col, 0)).fcom(sixty).test_any(0x41);
        if !big_x && x(rd::<f32>(col, 0x10)).fsub_m(rd::<f32>(col, 4)).fcom(sixty).test_any(0x41) {
            return 1;
        }
        if x(rd::<f32>(col, 0x14)).fsub_m(rd::<f32>(col, 8)).fcom(x(THIRTY.get())).test_any(0x41) {
            return 1;
        }
        let mut p = transform(placeable_get_matrix(this.into()), [cv(0), cv(4), cv(0x14)]);
        let ok = corner_hidden(occ, &mut p);
        let mut p = transform(placeable_get_matrix(this.into()), [cv(0xC), cv(4), cv(0x14)]);
        if ok && corner_hidden(occ, &mut p) {
            return 1;
        }
    }
    0
}

use crate::bindings::car_ctrl_is_this_vehicle_interesting;
use crate::bindings::explosion_remove_all_explosions_in_area;
use crate::bindings::extinguish_all_car_fires_in_area as world_extinguish_all_car_fires_in_area;
use crate::bindings::fire_extinguish_point as fire_manager_extinguish_point;
use crate::bindings::garages_store_car_in_nearest_impounding_garage;
use crate::bindings::membership_is_follower;
use crate::bindings::ped_can_be_deleted;
use crate::bindings::ped_groups_get_peds_group;
use crate::bindings::population_remove_ped;
use crate::bindings::remove_all_projectiles as projectile_info_remove_all_projectiles;
use crate::bindings::remove_from_interesting_vehicle_list as car_ctrl_remove_from_interesting_vehicle_list;
use crate::bindings::vehicle_can_be_deleted;
use crate::bindings::vehicle_remove_passenger;
use crate::bindings::entity_clean_up_old_reference;
use sa_core::bindings::find_player_ped;
use sa_stream::bindings::ped_is_player;
use crate::bindings::garages_is_point_within_hide_out_garage;
use crate::bindings::remove_from_moving_list;
use crate::bindings::object_delete_all_temp_objects_in_area;
orig! {
    /// entity virtual +0xC (`Remove`)
    fn v_remove(e: GPtr<u8>) = thiscall vslot 0xC => unported;
    /// entity virtual +0x0 (scalar deleting destructor)
    fn v_delete(e: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CShadows::TidyUpShadows()` (0x707770, cdecl)
    fn shadows_tidy_up_shadows() = cdecl 0x707770 => unported;
    /// `CPickups::RemoveUnnecessaryPickups(const CVector&, float)` (0x4563A0, cdecl)
    fn pickups_remove_unnecessary_pickups(p: GPtr<u8>, r: f32) = cdecl 0x4563A0 => unported;
}

use crate::world::common::entity_pos as ent_pos;

/// `r * r > dx * dx + dy * dy` in the original order (`(pos.x - p.x)^2 + (pos.y - p.y)^2` summed as `x + y`
/// after squaring y first); NaN is outside.
fn within_2d(pos: GPtr<u8>, p: GPtr<u8>, r: f32) -> bool {
    let vector = Vector::from(p);
    let a = x(rd::<f32>(pos, 4)).fsub_m(vector.y().read());
    let b = x(rd::<f32>(pos, 0)).fsub_m(vector.x().read());
    let s = b.fmul(b).fadd(a.fmul(a));
    !x(r).fmul_m(r).fcom(s).test_any(0x41)
}

/// `CWorld::ClearExcitingStuffFromArea(const CVector& point, float radius, bool removeProjectilesAndShadows)`
/// (0x56A0D0, cdecl): removes (`CPopulation::RemovePed`) deletable non-player peds within the 2D radius that
/// are not followers of the player's group; deletes vehicles within it that carry no follower, are not the
/// player's last vehicle (`player +0x584`) of class 5, are not flagged `+0x428 & 8`, can be deleted and are not
/// in a hide-out garage (driver and passengers removed, interesting cars impounded and dropped from the list,
/// `Remove`, off the moving list, deleted); then temp objects, fires, car fires and explosions in the area are
/// cleared, optionally all projectiles and shadows, and unnecessary pickups removed. Both pool counts are read
/// once.
#[hook(addr = 0x56A0D0, conv = cdecl, name = "CWorld::ClearExcitingStuffFromArea", expect = "83 EC 1C E9 77 6F E9 FF",
       route = "L2", hazards = "heap-writes",
       note = "the vehicle pool pointer is read through an obfuscated SecuROM fragment (0x40104F)")]
pub fn world_clear_exciting_stuff_from_area(point: GPtr<u8>, r: f32, projectiles: u8) {
    let vector = Vector::from(point);
    let vehs = g::<GPtr<u8>>(0xB74494).read();
    let peds = g::<GPtr<u8>>(0xB74490).read();
    let live = |pool: GPtr<u8>, i: i32, size: isize| -> Option<GPtr<u8>> {
        if (rd::<u8>(rd::<GPtr<u8>>(pool, 4), i as isize) as i8) < 0 {
            return None;
        }
        let e = rd::<GPtr<u8>>(pool, 0).byte_add(size * i as isize);
        if e.is_null() { None } else { Some(e) }
    };
    let n = rd::<i32>(peds, 8);
    for i in 0..n.max(0) {
        let Some(p) = live(peds, i, 0x7C4) else { continue };
        if ped_is_player(p) != 0 || ped_can_be_deleted(p) == 0 || !within_2d(ent_pos(p), point, r) {
            continue;
        }
        let grp = GPtr::from_addr(ped_groups_get_peds_group(GPtr::<u8>::addr(find_player_ped(-1)) as u32) as usize);
        if !grp.is_null() && membership_is_follower(grp.byte_add(8), p) != 0 {
            continue;
        }
        population_remove_ped(p);
    }
    let n = rd::<i32>(vehs, 8);
    'veh: for i in 0..n.max(0) {
        let Some(v) = live(vehs, i, 0xA18) else { continue };
        let grp = GPtr::from_addr(ped_groups_get_peds_group(GPtr::<u8>::addr(find_player_ped(-1)) as u32) as usize);
        let mut j = 0;
        while j < rd::<u8>(v, 0x488) as i32 {
            let pass = rd::<GPtr<u8>>(v, 0x464 + 4 * j as isize);
            if !pass.is_null() && !grp.is_null() && membership_is_follower(grp.byte_add(8), pass) != 0 {
                continue 'veh;
            }
            j += 1;
        }
        if v == rd::<GPtr<u8>>(find_player_ped(-1), 0x584) && rd::<u32>(v, 0x590) == 5 {
            continue;
        }
        if !within_2d(ent_pos(v), point, r) || rd::<u8>(v, 0x428) & 8 != 0 || vehicle_can_be_deleted(v) == 0 {
            continue;
        }
        if garages_is_point_within_hide_out_garage(ent_pos(v)) != 0 {
            continue;
        }
        let driver = rd::<GPtr<u8>>(v, 0x460);
        if !driver.is_null() {
            population_remove_ped(driver);
            let d = rd::<GPtr<u8>>(v, 0x460);
            if !d.is_null() {
                entity_clean_up_old_reference(d.into(), v.byte_add(0x460));
            }
            wr::<u32>(v, 0x460, 0);
        }
        let mut j = 0;
        while j < rd::<u8>(v, 0x488) as i32 {
            let pass = rd::<GPtr<u8>>(v, 0x464 + 4 * j as isize);
            if !pass.is_null() {
                vehicle_remove_passenger(v, pass);
                population_remove_ped(pass);
            }
            j += 1;
        }
        if car_ctrl_is_this_vehicle_interesting(v) != 0 {
            garages_store_car_in_nearest_impounding_garage(v);
        }
        car_ctrl_remove_from_interesting_vehicle_list(v);
        v_remove(v);
        let t = rd::<u8>(v, 0x36) & 7;
        if t > 1 && t < 5 {
            remove_from_moving_list(v);
        }
        v_delete(v, 1);
    }
    let (px, py, pz) = (vector.x().read(), vector.y().read(), vector.z().read());
    object_delete_all_temp_objects_in_area(px, py, pz, r);
    let (px, py, pz) = (vector.x().read(), vector.y().read(), vector.z().read());
    fire_manager_extinguish_point(GPtr::from_addr(0xB71F80), px, py, pz, r);
    let (px, py, pz) = (vector.x().read(), vector.y().read(), vector.z().read());
    world_extinguish_all_car_fires_in_area(px, py, pz, r);
    let (px, py, pz) = (vector.x().read(), vector.y().read(), vector.z().read());
    explosion_remove_all_explosions_in_area(px, py, pz, r);
    if projectiles != 0 {
        projectile_info_remove_all_projectiles();
        shadows_tidy_up_shadows();
    }
    pickups_remove_unnecessary_pickups(point, r);
}

use sa_stream::bindings::clock_get_is_time_in_range;
use crate::bindings::flush_single as single_list_flush;
use crate::bindings::is_coop_game_going_on as game_logic_is_coop_game_going_on;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::quad_tree_get_all_matching_rect;
use crate::bindings::camera_is_sphere_visible_m as camera_is_sphere_visible;
use crate::bindings::markers_place_marker_cone;
orig! {
    /// `CQuadTreeNode::GetAllMatching(const CVector2D&, CPtrListSingleLink&)` (0x552930, `ret 8`)
    fn quad_tree_get_all_matching_vec(t: GPtr<u8>, v: GPtr<u8>, l: GPtr<u8>) = thiscall 0x552930 => unported;
    /// `CEntryExit::TransitionFinished(CPed*)` (0x4404A0, `ret 4`)
    fn entry_exit_transition_finished(ee: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x4404A0 => unported;
    /// `CEntryExit::IsInArea(const CVector&)` (0x43E460, `ret 4`)
    fn entry_exit_is_in_area(ee: GPtr<u8>, p: GPtr<u8>) -> u8 = thiscall 0x43E460 => unported;
    /// `CEntryExit::TransitionStarted(CPed*)` (0x43FFD0, `ret 4`)
    fn entry_exit_transition_started(ee: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x43FFD0 => unported;
}

/// The camera position the original reads (`TheCamera` entity +0x30 when set, else 0xB6F02C).
pub fn cam_position() -> GPtr<u8> {
    let e = CAM_ENTITY.get();
    if e.is_null() { GPtr::from_addr(0xB6F02C) } else { e.byte_add(0x30) }
}

/// `CEntryExitManager::Update()` (0x440D10, cdecl, SEH frame for the local lists).
///
/// Markers are blocked during cutscene processing (0xB5F852), with pad 0 +0x10E set, in a coop game, in
/// replay playback or with 0x96A7C8 set. In state 0 (0x96A7CC) the entry-exits in the camera rect (camera
/// position plus `0xB6F9AC/0xB6F9B0 * k`, +-k, `k` = 0x858CA4) of the quad tree 0x96A7D0 that are enabled
/// (+0x31 bit 6), whose area matches (linked +0x38 ones in the current area 0xB72914, unlinked ones outside it),
/// visible (camera matrices 0xB6FA74 or, with 0xB6F998, 0xB6FABC, radius 1), not blocked, in their time range
/// (+0x34/+0x35) and within the 2D distance limit 0x859600 (squared) get a marker cone at their centre
/// (z + 1). Then a running transition (0x96A7D4) is finished, or the player's (vehicle's) position starts the
/// transition of the first enabled entry-exit containing it (unless blocked); with none found, state 3 becomes
/// 4 and any other state 0.
#[hook(addr = 0x440D10, conv = cdecl, name = "CEntryExitManager::Update", expect = "64 A1 00 00 00 00",
       route = "L2", hazards = "heap-writes",
       note = "the original's SEH frame only guards the local lists' destructors")]
pub fn entry_exit_manager_update() {
    let blocked = CUTSCENE_PROCESSING.get() != 0
        || rd::<u16>(pad_get_pad(0), 0x10E) != 0
        || game_logic_is_coop_game_going_on() != 0
        || REPLAY_MODE.get() == 1
        || DISABLED.get() != 0;
    let tree = || ENTRY_EXIT_QUAD_TREE.get();
    let cam_obj = GPtr::<u8>::from_addr(0xB6F028);
    if (EXIT_ENTER_STATE.get() as u32) == 0 {
        let mut list: u32 = 0;
        let k = THIRTY.get();
        let y = x(g::<f32>(0xB6F9B0).read()).fmul_m(k);
        let v0 = x(g::<f32>(0xB6F9AC).read()).fmul_m(k).to_f32();
        let cp = cam_position();
        let y = y.fadd_m(rd::<f32>(cp, 4));
        let xx = x(v0).fadd_m(rd::<f32>(cp, 0));
        let mut rect = [xx.fsub_m(k).to_f32(), y.fadd_m(k).to_f32(), xx.fadd_m(k).to_f32(), y.fsub_m(k).to_f32()];
        let lp = GPtr::from_raw(&mut list).cast::<u8>();
        quad_tree_get_all_matching_rect(tree(), GPtr::from_raw(&mut rect).cast(), lp);
        let mut node = GPtr::<u8>::from_addr(list as usize);
        while !node.is_null() {
            let ee = rd::<GPtr<u8>>(node, 0);
            node = rd::<GPtr<u8>>(node, 4);
            if rd::<u8>(ee, 0x31) & 0x40 == 0 {
                continue;
            }
            let linked = rd::<u32>(ee, 0x38) != 0;
            let here = rd::<u8>(ee, 0x32) as u32 == (CURR_AREA.get() as u32);
            if linked != here {
                continue;
            }
            let half = HALF.get();
            let mut s = [
                x(rd::<f32>(ee, 0x10)).fadd_m(rd::<f32>(ee, 8)).fmul_m(half).to_f32(),
                x(rd::<f32>(ee, 0x14)).fadd_m(rd::<f32>(ee, 0xC)).fmul_m(half).to_f32(),
                rd::<f32>(ee, 0x18),
            ];
            let sp = GPtr::from_raw(&mut s).cast::<u8>();
            if camera_is_sphere_visible(cam_obj, sp, 1.0, GPtr::from_addr(0xB6FA74)) == 0
                && (CAMERA_MIRROR_ACTIVE.get() == 0
                    || camera_is_sphere_visible(cam_obj, sp, 1.0, GPtr::from_addr(0xB6FABC)) == 0)
            {
                continue;
            }
            if blocked || clock_get_is_time_in_range(rd::<u8>(ee, 0x34) as u32, rd::<u8>(ee, 0x35) as u32) == 0 {
                continue;
            }
            let cp = cam_position();
            let a = x(rd::<f32>(sp, 4)).fsub_m(rd::<f32>(cp, 4));
            let b = x(rd::<f32>(sp, 0)).fsub_m(rd::<f32>(cp, 0));
            if b.fmul(b).fadd(a.fmul(a)).fcom(x(ONE_THOUSAND_SIX_HUNDRED.get())).test_parity(5) {
                continue;
            }
            wr::<f32>(sp, 8, x(rd::<f32>(sp, 8)).fadd_m(ONE.get()).to_f32());
            markers_place_marker_cone(ee, sp, 2.0, 0xFF, 0xFF, 0, 0xFF, 0x400, 1.0, 5, 0);
        }
        single_list_flush(lp);
    }
    let ped = find_player_ped(-1);
    let cur = MP_ACTIVE.ptr().cast::<GPtr<u8>>();
    if !cur.read().is_null() {
        if entry_exit_transition_finished(cur.read(), ped) != 0 {
            cur.write(GPtr::NULL);
        }
        return;
    }
    let mut list: u32 = 0;
    let src = if rd::<u32>(ped, 0x46C) & 0x100 != 0 { rd::<GPtr<u8>>(ped, 0x58C) } else { ped };
    let pos = ent_pos(src);
    let mut p = [rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8)];
    let mut xy = [p[0], p[1]];
    let lp = GPtr::from_raw(&mut list).cast::<u8>();
    quad_tree_get_all_matching_vec(tree(), GPtr::from_raw(&mut xy).cast(), lp);
    let mut found = false;
    let mut node = GPtr::<u8>::from_addr(list as usize);
    while !node.is_null() {
        let ee = rd::<GPtr<u8>>(node, 0);
        if entry_exit_is_in_area(ee, GPtr::from_raw(&mut p).cast()) != 0 && rd::<u8>(ee, 0x31) & 0x40 != 0 {
            found = true;
            if !blocked && entry_exit_transition_started(ee, ped) != 0 {
                cur.write(ee);
                single_list_flush(lp);
                return;
            }
        }
        node = rd::<GPtr<u8>>(node, 4);
    }
    if !found {
        let st = shared_globals::EXIT_ENTER_STATE.ptr().cast::<u32>();
        st.write(if st.read() == 3 { 4 } else { 0 });
    }
    single_list_flush(lp);
}

use crate::bindings::add_big_message_q as messages_add_big_message_q;
use crate::bindings::camera_set_cam_position_for_fixed_mode;
use crate::bindings::pick_random_passenger as vehicle_pick_random_passenger;
use sa_core::bindings::camera_restore_with_jump_cut;
use sa_core::bindings::find_player_vehicle;
use crate::bindings::stats_increment_stat;
use sa_core::bindings::text_get;
use sa_core::bindings::vector_magnitude;
use crate::bindings::add_big_message_with_number as messages_add_big_message_with_number;
use crate::bindings::camera_take_control;
use crate::bindings::get_vehicle_appearance as vehicle_get_vehicle_appearance;
use crate::bindings::ped_say;
use sa_core::bindings::audio_report_frontend_event as audio_report_frontend_audio_event;
use sa_core::bindings::hud_set_help_message;
orig! {
    /// `thunk_FUN_0156acc0(int32)` (0x49C3B0, `ret 4`): the stunt-jump pool's slot `i`
    fn stunt_jump_pool_at(pool: GPtr<u8>, i: i32) -> GPtr<u8> = thiscall 0x49C3B0 => unported;
    /// `CBoundingBox::IsPointWithin(const CVector&)` (0x49C300, `ret 4`)
    fn bounding_box_is_point_within(b: GPtr<u8>, p: GPtr<u8>) -> u8 = thiscall 0x49C300 => unported;
}

/// `_ftol(timestep * 0.02 * 1000)`: the frame time in ms.
fn frame_ms() -> i32 {
    ftol32(x(TIME_STEP.get()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()))
}

/// `CStuntJumpManager::Update()` (0x49C490, cdecl): nothing without a pool or in replay playback. State 0
/// (jumps enabled 0xA9A890): the player driving his own airborne vehicle (+0xB9 = 0, not appearance 3/4/5, speed
/// `|move| * 0x858B40 >= 0x858BA4`) inside a jump's start box (pool slots by `thunk_FUN_0156acc0`, all 256
/// visited) starts it: state 1, timer 0, reward flag clear, first-time stat 0x90, time scale 0.3, fixed camera
/// at the jump's +0x30 and `TakeControl(vehicle, 15, 2, 1)`. State 1: landing (+0xB9 set after 100 ms) or
/// failing (player info +0xDC, out of the vehicle, wrecked status, +0x42B bit 6 or +0x40 bit 8) moves to
/// state 2 with the timer restarted; the landing box (+0x18) sets the reward flag; passing 1000 ms makes a random
/// passenger say 0x25. State 2: after 300 ms the camera is restored (time scale 1); a first rewarded jump marks
/// +0x40, counts it (stat 0x91), pays `+0x3C` (10000 for the last one) into the player's money (+0xB8) with
/// frontend sound 0x2B and messages; then state 0 and no active jump.
#[hook(addr = 0x49C490, conv = cdecl, name = "CStuntJumpManager::Update", expect = "A1 88 A8 A9 00",
       route = "L2", hazards = "heap-writes")]
pub fn stunt_jump_manager_update() {
    if POOL_STUNT_JUMPS.get().is_null() || REPLAY_MODE.get() == 1 {
        return;
    }
    let ped = find_player_ped(-1);
    let pinfo = GPtr::<u8>::from_addr(0xB7CD98 + 0x190 * PLAYER_IN_FOCUS.get() as usize);
    let veh = rd::<GPtr<u8>>(ped, 0x58C);
    let state = SJ_STATE.ptr();
    let active = SJ_ACTIVE.ptr().cast::<GPtr<u8>>();
    let timer = SJ_TIMER.ptr().cast::<i32>();
    let text = GPtr::<u8>::from_addr(0xC1B340);
    let cam = GPtr::<u8>::from_addr(0xB6F028);
    match state.read() {
        0 => {
            if SJ_ENABLED.get() == 0
                || rd::<u8>(pinfo, 0xDC) != 0
                || rd::<u32>(ped, 0x46C) & 0x100 == 0
                || veh.is_null()
                || vehicle_get_vehicle_appearance(veh) == 4
                || rd::<GPtr<u8>>(veh, 0x460) != ped
                || vehicle_get_vehicle_appearance(veh) == 5
                || vehicle_get_vehicle_appearance(veh) == 3
                || rd::<u8>(veh, 0xB9) != 0
            {
                return;
            }
            let sp = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(veh.byte_add(0x44)))).fmul_m(FIFTY.get());
            if !sp.fcom(x(TWENTY.get())).test_parity(5) {
                return;
            }
            let mut pool = POOL_STUNT_JUMPS.get();
            for i in 0..0x100 {
                if (rd::<u8>(rd::<GPtr<u8>>(pool, 4), i as isize) as i8) < 0 {
                    continue;
                }
                let jump = stunt_jump_pool_at(pool, i);
                if bounding_box_is_point_within(jump, ent_pos(veh)) == 0 {
                    continue;
                }
                state.write(1);
                active.write(jump);
                timer.write(0);
                SJ_HIT_REWARD.set(0);
                if rd::<u8>(jump, 0x41) == 0 {
                    wr::<u8>(jump, 0x41, 1);
                    stats_increment_stat(0x90, 1.0);
                }
                let mut up = [0f32; 3];
                TIME_SCALE.set(f32::from_bits(0x3E99_999A));
                camera_set_cam_position_for_fixed_mode(cam, active.read().byte_add(0x30), GPtr::from_raw(&mut up).cast());
                camera_take_control(cam, veh, 0xF, 2, 1);
                pool = POOL_STUNT_JUMPS.get();
            }
        }
        1 => {
            let a = active.read();
            if a.is_null() {
                state.write(0);
                return;
            }
            let mut fail = false;
            let landed = rd::<u8>(veh, 0xB9) != 0 && timer.read() >= 100;
            if !landed {
                if rd::<u8>(pinfo, 0xDC) != 0 {
                    fail = true;
                }
                if rd::<u32>(ped, 0x46C) & 0x100 == 0 {
                    fail = true;
                }
                if rd::<u8>(veh, 0x36) & 0xF8 == 0x28 || rd::<u8>(veh, 0x42B) & 0x40 != 0 || rd::<u32>(veh, 0x40) & 0x100 != 0 {
                    fail = true;
                }
                if bounding_box_is_point_within(a.byte_add(0x18), ent_pos(veh)) != 0 {
                    SJ_HIT_REWARD.set(1);
                }
            }
            let old = if landed || fail {
                state.write(2);
                0
            } else {
                timer.read()
            };
            let now = old.wrapping_add(frame_ms());
            timer.write(now);
            if now > 1000 && old <= 1000 && !find_player_vehicle(-1, 0).is_null() {
                let p = vehicle_pick_random_passenger(find_player_vehicle(-1, 0));
                if !p.is_null() {
                    ped_say(p, 0x25, 0, 1.0, 0, 0, 0);
                }
            }
        }
        2 => {
            let t = timer.read().wrapping_add(frame_ms());
            timer.write(t);
            if t < 0x12C {
                return;
            }
            TIME_SCALE.set(1.0);
            camera_restore_with_jump_cut(cam);
            let a = active.read();
            if SJ_HIT_REWARD.get() != 0 && rd::<u8>(a, 0x40) == 0 {
                wr::<u8>(a, 0x40, 1);
                let done = SJ_NUM_COMPLETED.ptr().cast::<i32>();
                done.write(done.read().wrapping_add(1));
                stats_increment_stat(0x91, 1.0);
                let reward = if done.read() == SJ_NUM_JUMPS.get() { 10000 } else { rd::<i32>(active.read(), 0x3C) };
                wr::<i32>(pinfo, 0xB8, rd::<i32>(pinfo, 0xB8).wrapping_add(reward));
                audio_report_frontend_audio_event(GPtr::from_addr(0xB6BC90), 0x2B, 0.0, 1.0);
                let s = text_get(text, GPtr::from_addr(0x85A57C));
                if !s.is_null() {
                    messages_add_big_message_q(s, 0x1388, 4);
                }
                if (SJ_NUM_COMPLETED.get() as i32) == SJ_NUM_JUMPS.get() {
                    let s = text_get(text, GPtr::from_addr(0x85A574));
                    if !s.is_null() {
                        hud_set_help_message(s, 0, 0, 0);
                    }
                }
                let s = text_get(text, GPtr::from_addr(0x85A56C));
                if !s.is_null() {
                    messages_add_big_message_with_number(s, 0x1770, 5, reward as u32, -1i32 as u32, -1i32 as u32, -1i32 as u32, -1i32 as u32, -1i32 as u32);
                }
            }
            state.write(0);
            active.write(GPtr::NULL);
        }
        _ => {}
    }
}

use crate::bindings::interior_group_exit;
use sa_core::bindings::list_add_item;
use sa_core::bindings::list_remove_head;
use sa_core::bindings::list_remove_item;
use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
orig! {
    /// task virtual +0x10 (`GetTaskType`)
    fn v_task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `InteriorManager_c::GetVisibleEffects(InteriorEffectInfo_t*, int32 max)` (0x598D80, `ret 8`)
    fn interior_manager_get_visible_effects(m: GPtr<u8>, buf: GPtr<u8>, max: i32) -> i32 = thiscall 0x598D80 => unported;
    /// `InteriorManager_c::PruneVisibleEffects(InteriorEffectInfo_t*, int32 n, int32 max, float dist)` (0x598A60)
    fn interior_manager_prune_visible_effects_o(m: GPtr<u8>, buf: GPtr<u8>, n: i32, max: i32, d: f32) = thiscall 0x598A60 => crate::world::mvpd_w3::interior_manager_prune_visible_effects;
    /// `InteriorGroup_c::Init(CEntity*, int32)` (0x5947E0, `ret 8`)
    fn interior_group_init(gr: GPtr<u8>, e: GPtr<u8>, id: i32) = thiscall 0x5947E0 => unported;
    /// `Interior_c::Init(C2dEffect*)` (0x593BF0, `ret 4`)
    fn interior_init(i: GPtr<u8>, fx: GPtr<u8>) = thiscall 0x593BF0 => unported;
    /// `InteriorGroup_c::AddInterior(Interior_c*)` (0x594840, `ret 4`)
    fn interior_group_add_interior(gr: GPtr<u8>, i: GPtr<u8>) = thiscall 0x594840 => unported;
    /// `InteriorGroup_c::Setup()` (0x595320)
    fn interior_group_setup(gr: GPtr<u8>) = thiscall 0x595320 => unported;
    /// `InteriorGroup_c::Update()` (0x5968E0)
    fn interior_group_update(gr: GPtr<u8>) = thiscall 0x5968E0 => unported;
}

/// One `InteriorEffectInfo_t` (0x50 bytes): entity +0, effect count +4, effects +8 (8), ids +0x28 (8), squared
/// distance +0x48, pruned flag +0x4C.
const IEI: isize = 0x50;

/// `InteriorManager_c::Update()` (0x598F50, bool in AL): nothing (false) while disabled (+0x4750). In an interior
/// (player ped area +0x2F) with interiors enabled (+0x4751) and an active task other than 0x2C5, up to 32 visible
/// effects are gathered and pruned (max 8 effects, 20 units). Active groups (+0x428C) no longer matching an
/// unpruned visible effect (entity and the first effect's +0x11 id) exit and go back to the free list (+0x4298);
/// each unpruned visible effect without a group gets one (`Init(entity, id)`, +0x30 from +0x473C) with one
/// interior per effect from the free interiors (+0x3CA0): seed `_ftol(z*y*x of the entity position) + id`,
/// effect +0x10 at +0x14, area, group; then `Setup` and the time stamp +0x4754. Returns whether any interior was
/// created, after updating every active group.
#[hook(addr = 0x598F50, conv = thiscall, name = "InteriorManager_c::Update", this = "InteriorManager_c", expect = "81 EC 24 0A 00 00",
       route = "L2", hazards = "heap-writes")]
pub fn interior_manager_update(this: GPtr<u8>) -> u8 {
    if rd::<u8>(this, 0x4750) != 0 {
        return 0;
    }
    let mut created = 0u8;
    let mut buf = [0u8; 0xA00];
    let fx = GPtr::from_raw(&mut buf).cast::<u8>();
    let mut n = 0;
    let ped = find_player_ped(-1);
    if rd::<u8>(ped, 0x2F) != 0 && rd::<u8>(this, 0x4751) != 0 {
        let tm = rd::<GPtr<u8>>(ped, 0x47C).byte_add(4);
        if !task_manager_get_active_task(tm).is_null() {
            let t = task_manager_get_active_task(rd::<GPtr<u8>>(ped, 0x47C).byte_add(4));
            if v_task_get_type(t) != 0x2C5 {
                n = interior_manager_get_visible_effects(this, fx, 0x20);
            }
        }
    }
    interior_manager_prune_visible_effects_o(this, fx, n, 8, 20.0);
    let active = this.byte_add(0x428C);
    let free_groups = this.byte_add(0x4298);
    let matches = |gr: GPtr<u8>, e: GPtr<u8>| {
        rd::<GPtr<u8>>(gr, 8) == rd::<GPtr<u8>>(e, 0) && rd::<u8>(gr, 0xD) == rd::<u8>(rd::<GPtr<u8>>(e, 8), 0x11)
    };
    let mut gr = rd::<GPtr<u8>>(active, 0);
    while !gr.is_null() {
        let next = rd::<GPtr<u8>>(gr, 4);
        let keep = (0..n).any(|k| {
            let e = fx.byte_add(IEI * k as isize);
            matches(gr, e) && rd::<u8>(e, 0x4C) == 0
        });
        if !keep {
            interior_group_exit(gr);
            list_remove_item(active, gr);
            list_add_item(free_groups, gr);
        }
        gr = next;
    }
    for j in 0..n.max(0) {
        let e = fx.byte_add(IEI * j as isize);
        if rd::<u8>(e, 0x4C) != 0 {
            continue;
        }
        let mut found = false;
        let mut gr = rd::<GPtr<u8>>(active, 0);
        while !gr.is_null() {
            if matches(gr, e) {
                found = true;
            }
            gr = rd::<GPtr<u8>>(gr, 4);
        }
        if found {
            continue;
        }
        let gr = list_remove_head(free_groups);
        let ent = rd::<GPtr<u8>>(e, 0);
        interior_group_init(gr, ent, rd::<u8>(rd::<GPtr<u8>>(e, 8), 0x11) as i8 as i32);
        wr::<u32>(gr, 0x30, rd::<u32>(this, 0x473C));
        list_add_item(active, gr);
        let cnt = rd::<i32>(e, 4);
        for i in 0..cnt.max(0) {
            let intr = list_remove_head(this.byte_add(0x3CA0));
            if intr.is_null() {
                continue;
            }
            let p = ent_pos(ent);
            let seed = ftol32(x(rd::<f32>(p, 8)).fmul_m(rd::<f32>(p, 4)).fmul_m(rd::<f32>(p, 0)));
            let f = rd::<GPtr<u8>>(e, 8 + 4 * i as isize);
            wr::<GPtr<u8>>(intr, 0x14, f.byte_add(0x10));
            wr::<i32>(intr, 8, seed.wrapping_add(rd::<i32>(e, 0x28 + 4 * i as isize)));
            wr::<u32>(intr, 0x10, rd::<u8>(ent, 0x2F) as u32);
            wr::<GPtr<u8>>(intr, 0xC, gr);
            interior_init(intr, f);
            interior_group_add_interior(gr, intr);
            created = 1;
        }
        interior_group_setup(gr);
        wr::<u32>(this, 0x4754, TIME_MS.get());
    }
    let mut gr = rd::<GPtr<u8>>(active, 0);
    while !gr.is_null() {
        interior_group_update(gr);
        gr = rd::<GPtr<u8>>(gr, 4);
    }
    created
}

/// `InteriorManager_c::PruneVisibleEffects(InteriorEffectInfo_t*, int32 n, int32 max, float dist)` (0x598A60,
/// `ret 0x10`): when the effects' total count exceeds `max`, each entry's +0x48 becomes the smallest squared 2D
/// camera distance of its effects (`entity matrix * effect`, from 1e8), the entries are sorted ascending by it
/// (exchange sort, whole 0x50-byte swaps, ordered `<`) and entries are taken while the running count stays
/// within `max` and their distance is not above `dist^2` (f32); the rest are flagged (+0x4C).
#[hook(addr = 0x598A60, conv = thiscall, name = "InteriorManager_c::PruneVisibleEffects", this = "InteriorManager_c", expect = "55 8B EC 83 E4 F8",
       route = "L2", hazards = "none")]
pub fn interior_manager_prune_visible_effects(_this: GPtr<u8>, fx: GPtr<u8>, n: i32, max: i32, dist: f32) {
    let max_sq = x(dist).fmul_m(dist).to_f32();
    let e = |k: i32| fx.byte_add(IEI * k as isize);
    let total = (0..n.max(0)).fold(0i32, |a, k| a.wrapping_add(rd::<i32>(e(k), 4)));
    if total <= max {
        return;
    }
    for k in 0..n.max(0) {
        let ek = e(k);
        wr::<u32>(ek, 0x48, 0x4CBE_BC20);
        let mut i = 0;
        while i < rd::<i32>(ek, 4) {
            let ent = rd::<GPtr<u8>>(ek, 0);
            if rd::<GPtr<u8>>(ent, 0x14).is_null() {
                placeable_allocate_matrix(ent.into());
                simple_transform_update_matrix(ent.byte_add(4), rd::<GPtr<u8>>(ent, 0x14));
            }
            let mut out = [0f32; 3];
            let r = matrix_mul_vec(GPtr::from_raw(&mut out).cast(), rd::<GPtr<u8>>(ent, 0x14), rd::<GPtr<u8>>(ek, 8 + 4 * i as isize));
            let (px, py) = (rd::<f32>(r, 0), rd::<f32>(r, 4));
            let cp = cam_position();
            let a = x(rd::<f32>(cp, 0)).fsub_m(px);
            let b = x(rd::<f32>(cp, 4)).fsub_m(py);
            let s = b.fmul(b).fadd(a.fmul(a));
            if !s.fcom(x(rd::<f32>(ek, 0x48))).test_parity(5) {
                wr::<f32>(ek, 0x48, s.to_f32());
            }
            i += 1;
        }
    }
    for i in 0..(n - 1).max(0) {
        for j in i + 1..n {
            if !x(rd::<f32>(e(j), 0x48)).fcom(x(rd::<f32>(e(i), 0x48))).test_parity(5) {
                for w in 0..0x14isize {
                    let t = rd::<u32>(e(i), 4 * w);
                    wr::<u32>(e(i), 4 * w, rd::<u32>(e(j), 4 * w));
                    wr::<u32>(e(j), 4 * w, t);
                }
            }
        }
    }
    let mut acc = 0i32;
    for k in 0..n.max(0) {
        let ek = e(k);
        let s = rd::<i32>(ek, 4).wrapping_add(acc);
        if s <= max && !x(rd::<f32>(ek, 0x48)).fcom(x(max_sq)).test_parity(0x41) {
            acc = s;
        } else {
            wr::<u8>(ek, 0x4C, 1);
        }
    }
}

use sa_core::bindings::general_random_int_in_range as general_get_random_number_in_range_int;
use sa_core::bindings::list_get_num_items;
use sa_core::bindings::vector_normalise;
use crate::bindings::world_remove;
use crate::bindings::camera_is_sphere_visible as camera_is_sphere_visible_r;
orig! {
    /// `CWaterLevel::GetWaterDepth(const CVector&, float* depth, float* level, float* bed)` (0x6EA960, cdecl)
    fn water_level_get_water_depth(p: GPtr<u8>, depth: GPtr<u8>, level: GPtr<u8>, bed: GPtr<u8>) -> u8 = cdecl 0x6EA960 => unported;
    /// `WaterCreatureManager_c::GetRandomWaterCreatureId()` (0x6E4040)
    fn wcm_get_random_water_creature_id(m: GPtr<u8>) -> i32 = thiscall 0x6E4040 => unported;
    /// `WaterCreatureManager_c::CanAddWaterCreatureAtPos(int32, CVector)` (0x6E4510, `ret 0x10`)
    fn wcm_can_add_water_creature_at_pos(m: GPtr<u8>, id: i32, x: f32, y: f32, z: f32) -> u8 = thiscall 0x6E4510 => unported;
    /// `WaterCreature_c::Init(int32 type, CVector* pos, WaterCreature_c* leader, float level, float depth)` (0x6E4160)
    fn water_creature_init(w: GPtr<u8>, id: i32, pos: GPtr<u8>, leader: GPtr<u8>, level: f32, depth: f32) -> u8 = thiscall 0x6E4160 => unported;
    /// `WaterCreature_c::Update(float)` (0x6E4670, `ret 4`)
    fn water_creature_update(w: GPtr<u8>, dt: f32) = thiscall 0x6E4670 => unported;
}

/// `rand() * (1/32768) * 2 - 1` at a call site.
fn rand_signed(site: u32) -> f32 {
    let r = sa_core::orig::at_site(site, sa_core::crt::rand);
    let v = X87::from_i32(r).fmul_m(ONE_OVER_32767.get());
    v.fadd(v).fsub_m(ONE.get()).to_f32()
}

/// `WaterCreatureManager_c::Update(float timeStep)` (0x6E4F10, `ret 4`): when the player's stat byte
/// (`player data +0x8E`) is above 50, more than 1000 ms passed since +0x1A18 and free creatures (+0x1A00) exist,
/// a spawn is tried (time stamp first): a random horizontal direction (normalised) scaled by `rand * 15 + 25`
/// from the camera, not visible (radius 3), over water deeper than 0x863214, of a random creature type that may
/// be added there; `GetRandomNumberInRange(info.min, info.max)` creatures (at most the free count, info table
/// 0x8D3698, 0x2C bytes) are initialised (the first is the leader; a failed one ends the loop and goes back
/// to the free list). Then every active creature (+0x1A0C) updates, and those flagged (+0xD) move from the
/// global manager's active list (0xC1F93C) to its free list (0xC1F930), their object is removed from the world
/// and deleted, and the counter 0xBB4A70 decremented.
#[hook(addr = 0x6E4F10, conv = thiscall, name = "WaterCreatureManager_c::Update",
       expect = "83 EC 48 53 55 56 57", route = "L2", hazards = "heap-writes")]
pub fn water_creature_manager_update(this: GPtr<u8>, dt: f32) {
    let free = this.byte_add(0x1A00);
    let stat = rd::<u8>(rd::<GPtr<u8>>(find_player_ped(0), 0x480), 0x8E);
    'spawn: {
        if stat <= 0x32 {
            break 'spawn;
        }
        let now = TIME_MS.get() as i32;
        if now.wrapping_sub(rd::<i32>(this, 0x1A18)) <= 1000 || (list_get_num_items(free) as i32) <= 0 {
            break 'spawn;
        }
        wr::<i32>(this, 0x1A18, now);
        let mut v = [rand_signed(0x6E4F78), 0.0, 0.0];
        v[1] = rand_signed(0x6E4F97);
        let vp = GPtr::from_raw(&mut v).cast::<u8>();
        vector_normalise(vp.cast::<[f32;3]>());
        let r = sa_core::orig::at_site(0x6E4FC7, sa_core::crt::rand);
        let s = X87::from_i32(r)
            .fmul_m(ONE_OVER_32767.get())
            .fmul_m(FIFTEEN.get())
            .fadd_m(TWENTY_FIVE.get());
        for k in 0..3isize {
            wr::<f32>(vp, 4 * k, s.fmul_m(rd::<f32>(vp, 4 * k)).to_f32());
        }
        let cp = cam_position();
        for k in 0..3isize {
            wr::<f32>(vp, 4 * k, x(rd::<f32>(vp, 4 * k)).fadd_m(rd::<f32>(cp, 4 * k)).to_f32());
        }
        if camera_is_sphere_visible_r(GPtr::from_addr(0xB6F028), vp, 3.0) != 0 {
            break 'spawn;
        }
        let (mut depth, mut level) = (0f32, 0f32);
        if water_level_get_water_depth(vp, GPtr::from_raw(&mut depth).cast(), GPtr::from_raw(&mut level).cast(), GPtr::NULL) == 0 {
            break 'spawn;
        }
        if x(depth).fcom(x(FOUR_AND_A_HALF.get())).test_any(0x41) {
            break 'spawn;
        }
        let id = wcm_get_random_water_creature_id(this);
        if wcm_can_add_water_creature_at_pos(this, id, rd::<f32>(vp, 0), rd::<f32>(vp, 4), rd::<f32>(vp, 8)) == 0 {
            break 'spawn;
        }
        let info = GPtr::<u8>::from_addr((0x8D3698 + 0x2C * id as isize) as usize);
        let mut num = general_get_random_number_in_range_int(rd::<u8>(info, 4) as i32, rd::<u8>(info, 5) as i32);
        if (list_get_num_items(free) as i32) < num {
            num = list_get_num_items(free) as i32;
        }
        let mut leader = GPtr::<u8>::NULL;
        let mut i = 0;
        while i < num {
            let wc = list_remove_head(this.byte_add(0x1A00));
            if water_creature_init(wc, id, vp, leader, level, depth) != 0 {
                list_add_item(this.byte_add(0x1A0C), wc);
            } else {
                num = i;
                list_add_item(this.byte_add(0x1A00), wc);
            }
            if leader.is_null() {
                leader = wc;
            }
            i += 1;
        }
    }
    let mut wc = rd::<GPtr<u8>>(this, 0x1A0C);
    while !wc.is_null() {
        let next = rd::<GPtr<u8>>(wc, 4);
        water_creature_update(wc, dt);
        wc = next;
    }
    let mut wc = rd::<GPtr<u8>>(this, 0x1A0C);
    while !wc.is_null() {
        let next = rd::<GPtr<u8>>(wc, 4);
        if rd::<u8>(wc, 0xD) != 0 {
            list_remove_item(GPtr::from_addr(0xC1F93C), wc);
            list_add_item(GPtr::from_addr(0xC1F930), wc);
            world_remove(rd::<GPtr<u8>>(wc, 8));
            let o = rd::<GPtr<u8>>(wc, 8);
            if !o.is_null() {
                v_delete(o, 1);
            }
            wr::<u32>(wc, 8, 0);
            let c = NO_TEMP_OBJECTS.ptr();
            c.write(c.read().wrapping_sub(1));
        }
        wc = next;
    }
}

use crate::bindings::ped_shoulder_bone_rotation;
use crate::bindings::realtime_shadow_do_shadow_this_frame as shadow_manager_do_shadow_this_frame;
use crate::bindings::shadows_store_shadow_for_ped_object;
use sa_core::bindings::entity_update_rp_hanim as entity_update_rp_h_anim;
use sa_rwcore::bindings::frame_get_ltm as rw_frame_get_ltm;
use sa_core::bindings::get_first_atomic;
use sa_core::bindings::matrix_assign;
use crate::bindings::matrix_dtor;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as rp_h_anim_hierarchy_get_matrix_array;
use sa_rwcore::bindings::rp_skin_geometry_get_skin;
use sa_stream::bindings::get_anim_hierarchy_from_clump;
use crate::bindings::physical_process_control;
use crate::bindings::world_process_vertical_line;
use sa_core::bindings::matrix_ctor_rw;
use crate::views::CutsceneObject;
use crate::world::common::ANIM_BLEND_CLUMP_OFFSET;
use crate::world::common::CAMERA_MIRROR_ACTIVE;
use crate::world::common::CAM_ENTITY;
use crate::world::cworld::PLAYER_IN_FOCUS;
use crate::world::escalators::POOL_STUNT_JUMPS;
use crate::world::escalators::SJ_ENABLED;
use crate::world::escalators::SJ_HIT_REWARD;
use crate::world::escalators::SJ_NUM_JUMPS;
use crate::world::object::NO_TEMP_OBJECTS;
use crate::world::replay_playback::REPLAY_MODE;
use sa_core::rdata::FIFTEEN;
use sa_core::rdata::FIFTY;
use sa_core::rdata::FIVE;
use sa_core::rdata::HALF;
use sa_core::rdata::HUNDRED;
use sa_core::rdata::NINE_TENTHS;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::rdata::ONE_TENTH;
use sa_core::rdata::ONE_THIRTIETH;
use sa_core::rdata::SIXTY;
use sa_core::rdata::THIRTY;
use sa_core::rdata::THOUSAND;
use sa_core::rdata::TWENTY;
use sa_core::rdata::TWENTY_FIVE;
use sa_core::timer::TIME_MS;
use sa_core::timer::TIME_SCALE;
use sa_core::timer::TIME_STEP;
use sa_core::view::View;
use sa_core::views::Entity;
use sa_core::views::EntityFlags;
use crate::world::escalators::SJ_STATE;
use crate::world::entryexit::EXIT_ENTER_STATE;
use crate::world::escalators::SJ_NUM_COMPLETED;
use sa_core::game::CURR_AREA;

/// The attached cutscene object's matrix (`+0x17C` bone index on the `+0x180` entity's hierarchy, or `+0x17C`
/// as an RW frame whose LTM is used), assigned through a temporary `CMatrix(RwMatrix*, false)`.
fn cutscene_object_attach_matrix(this: CutsceneObject, with_anim_update: bool) {
    let mut tmp = [0u32; 0x12];
    let t = GPtr::from_raw(&mut tmp).cast::<u8>();
    let owner = this.attachment_object().get();
    let rw = if !owner.is_null() {
        if with_anim_update {
            entity_update_rp_h_anim(owner.into());
        }
        let h = get_anim_hierarchy_from_clump(this.attachment_object().get().rw_object().read());
        rp_h_anim_hierarchy_get_matrix_array(h).byte_add((this.attach_bone().read() as i32).wrapping_shl(6) as isize)
    } else {
        rw_frame_get_ltm(this.attach_to_frame().read().into())
    };
    matrix_ctor_rw(t, rw, 0);
    matrix_assign(this.matrix().get().ptr(), t);
    matrix_dtor(t);
}

/// `CCutsceneObject::ProcessControl()` (0x5B1B90, SEH frame for the temporary matrix): an object attached to a
/// bone (+0x17C and +0x180) whose `+0x1C` bit 6 is clear only sets it. Otherwise `CPhysical::ProcessControl`;
/// attached objects follow the bone (`UpdateRpHAnim` of the owner, bit 6 cleared) or frame. Free objects convert
/// their move speed to units per frame (`* 100` below a time step of 0.01, else `/ timestep`), zero it when
/// `+0x40` has bit 0x2000 or 0x20, else integrate the offset +0x190 by `timestep * speed` and place the matrix at
/// `+0x190 + +0x184`.
#[hook(addr = 0x5B1B90, conv = thiscall, name = "CCutsceneObject::ProcessControl", this = "CCutsceneObject",
       expect = "64 A1 00 00 00 00", route = "L2", hazards = "heap-writes")]
pub fn cutscene_object_process_control(this: CutsceneObject) {
    if this.attach_bone().read() != 0 && this.attachment_object().is_some() {
        let f = this.flags().read().bits();
        if (f >> 6) & 1 == 0 {
            this.flags().write(EntityFlags::from_bits_retain(f | 0x40));
            return;
        }
    }
    physical_process_control(this.into());
    if this.attach_bone().read() != 0 {
        let attached = this.attachment_object().is_some();
        cutscene_object_attach_matrix(this, true);
        if attached {
            this.flags().write(EntityFlags::from_bits_retain(this.flags().read().bits() & !0x40));
        }
        return;
    }
    let ts = TIME_STEP.get();
    if !x(ts).fcom(x(ONE_HUNDREDTH.get())).test_parity(5) {
        let k = HUNDRED.get();
        for o in [0x44, 0x48, 0x4C] {
            wr::<f32>(this.ptr(), o, x(rd::<f32>(this.ptr(), o)).fmul_m(k).to_f32());
        }
    } else {
        let k = x(ONE.get()).fdiv_m(ts);
        for o in [0x44, 0x48, 0x4C] {
            wr::<f32>(this.ptr(), o, k.fmul_m(rd::<f32>(this.ptr(), o)).to_f32());
        }
    }
    let fl = this.physical_flags().read().bits();
    if fl & 0x2000 != 0 || fl & 0x20 != 0 {
        this.move_speed().z().write(f32::from_bits(0));
        this.move_speed().y().write(f32::from_bits(0));
        this.move_speed().x().write(f32::from_bits(0));
        return;
    }
    let ts = TIME_STEP.get();
    let dx = x(ts).fmul_m(this.move_speed().x().read());
    let dy = x(ts).fmul_m(this.move_speed().y().read());
    let dz = x(ts).fmul_m(this.move_speed().z().read()).to_f32();
    this.force().x().write(dx.fadd_m(this.force().x().read()).to_f32());
    this.force().y().write(dy.fadd_m(this.force().y().read()).to_f32());
    this.force().z().write(x(dz).fadd_m(this.force().z().read()).to_f32());
    let px = x(this.force().x().read()).fadd_m(this.world_position().x().read()).to_f32();
    let py = x(this.force().y().read()).fadd_m(this.world_position().y().read()).to_f32();
    let pz = x(this.force().z().read()).fadd_m(this.world_position().z().read()).to_f32();
    this.matrix().get().pos().x().write(px);
    this.matrix().get().pos().y().write(py);
    this.matrix().get().pos().z().write(pz);
}

/// `CCutsceneObject::PreRender()` (0x5B1E00, SEH frame for the temporary matrices): attached objects take the
/// bone / frame matrix (as `ProcessControl`, without the owner's anim update) and skinned clumps copy the anim
/// data's root position into the geometry's morph target bounding-sphere centre; clumps update their RpHAnim;
/// the real-time shadow is requested, objects without +0x134 store a ped-object shadow with the current
/// `CTimeCycle` shadow values (index 0xB79FD0), model 1 rotates its shoulder bones (`+0x1C |= 0x800000`); a
/// building-only vertical line from `pos + 0.5` down to `pos.z + 0.5 - 0x858C80` blends the hit's lighting
/// (DN balance 0x8D12C0, factor `timestep * 0x858B1C`) into +0x12C.
#[hook(addr = 0x5B1E00, conv = thiscall, name = "CCutsceneObject::PreRender", this = "CCutsceneObject",
       expect = "64 A1 00 00 00 00", route = "L2", hazards = "heap-writes")]
pub fn cutscene_object_pre_render(this: CutsceneObject) {
    if this.attach_bone().read() != 0 {
        cutscene_object_attach_matrix(this, false);
        let clump = this.rw_object().read();
        if rd::<u8>(clump, 0) == 2 {
            let a = get_first_atomic(clump);
            if !a.is_null() && !GPtr::<u8>::from_addr(rp_skin_geometry_get_skin(rd::<GPtr<u8>>(a, 0x18)) as usize).is_null() {
                let a = get_first_atomic(clump);
                let data = rd::<GPtr<u8>>(clump, ANIM_BLEND_CLUMP_OFFSET.get() as isize);
                let src = rd::<GPtr<u8>>(rd::<GPtr<u8>>(data, 0x10), 0x10).byte_add(0x10);
                let dst = rd::<GPtr<u8>>(rd::<GPtr<u8>>(a, 0x18), 0x5C).byte_add(4);
                wr::<u32>(dst, 0, rd::<u32>(src, 0));
                wr::<u32>(dst, 4, rd::<u32>(src, 4));
                wr::<u32>(dst, 8, rd::<u32>(src, 8));
            }
        }
    }
    if rd::<u8>(this.rw_object().read(), 0) == 2 {
        entity_update_rp_h_anim(this.into());
    }
    shadow_manager_do_shadow_this_frame(GPtr::from_addr(0xC40350), this.into());
    if this.shadow_data().bits().read() == 0 {
        let i = 4 * CURRENT_STORED_VALUE.get() as usize;
        let t = |a: usize| g::<u32>(a + i).read();
        shadows_store_shadow_for_ped_object(this.into(), t(0xB79E90), t(0xB79E50), t(0xB79F90), t(0xB79F50), t(0xB79F10), t(0xB79ED0));
    }
    if (this.model_index().read() as i16) == 1 {
        ped_shoulder_bone_rotation(this.rw_object().read());
        this.flags().write(EntityFlags::from_bits_retain(this.flags().read().bits() | 0x80_0000));
    }
    let p = ent_pos(this.into());
    let mut o = [rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8)];
    o[2] = x(o[2]).fadd_m(HALF.get()).to_f32();
    let z = x(o[2]).fsub_m(FIVE.get()).to_f32();
    let mut cp = [0u8; 0x2C];
    let mut hit = 0u32;
    let cpp = GPtr::from_raw(&mut cp).cast::<u8>();
    if world_process_vertical_line(GPtr::from_raw(&mut o).cast(), z, cpp, GPtr::from_raw(&mut hit).cast(), 1, 0, 0, 0, 0, 0, GPtr::NULL) == 0 {
        return;
    }
    let l = rd::<u8>(cpp, 0x25);
    let b = x(DN_BALANCE.get());
    let t = x(TIME_STEP.get()).fmul_m(ONE_TENTH.get());
    let kf = ONE_THIRTIETH.get();
    let one = ONE.get();
    let day = X87::from_i32((l & 0xF) as i32).fmul_m(kf).fmul(x(one).fsub(b));
    let night = X87::from_i32((l >> 4) as i32).fmul_m(kf).fmul(b);
    let lt = day.fadd(night).fmul(t);
    let keep = x(one).fsub(t).fmul_m(this.contact_surface_brightness().read());
    this.contact_surface_brightness().write(lt.fadd(keep).to_f32());
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_ENTITY_IS_ENTITY_OCCLUDED, HOOK_WORLD_CLEAR_EXCITING_STUFF_FROM_AREA, HOOK_ENTRY_EXIT_MANAGER_UPDATE, HOOK_STUNT_JUMP_MANAGER_UPDATE, HOOK_INTERIOR_MANAGER_UPDATE, HOOK_INTERIOR_MANAGER_PRUNE_VISIBLE_EFFECTS, HOOK_WATER_CREATURE_MANAGER_UPDATE, HOOK_CUTSCENE_OBJECT_PROCESS_CONTROL, HOOK_CUTSCENE_OBJECT_PRE_RENDER];
