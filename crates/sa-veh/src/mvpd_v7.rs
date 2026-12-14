//! Random train and plane generation, vehicle
//! lights, the `CAutomobile` constructor and wheel particles. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::views::{HandlingData, HandlingModelFlags};
use crate::rdata::{MINUS_ONE_THOUSAND_SEVEN_HUNDRED_FIFTY, THOUSAND_870FCC, TWO_THOUSAND_TWO_HUNDRED_TWENTY_TWO, THREE_TWENTIETHS_870FD8};
use sa_core::rdata::{PI_OVER_180, HALF, ONE_EIGHTH, ONE_OVER_32767, SIX, TWENTY, ONE_HUNDREDTH, ONE_TENTH};
use sa_core::view::View;
use crate::views::Automobile;
use sa_core::views::PhysicalFlags;
use sa_world::views::{Vehicle, VehicleKind};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;
use sa_world::world::common::{cam_pos, find_player_coors, find_player_vehicle};

use crate::common::{f32_of, ftol32, g, jp5, rand_at, rd, wr, x, xi};
use sa_core::bindings::{get_atan_of_xy, world_get_is_line_of_sight_clear};
use sa_world::bindings::{check_camera_collision_buildings_call, col_sphere_set, world_clear_scan_codes as clear_scan_codes};

use crate::bindings::audio_initialise;
use crate::bindings::bouncing_panel_set_panel;
use crate::bindings::dm_reset_damage_status as reset_damage_status;
use sa_world::bindings::dm_set_door_status as set_door_status;
use crate::bindings::event_danger_ctor;
use crate::bindings::event_danger_dtor;
use crate::bindings::find_maximum_speed_to_stop_at_stations;
use crate::bindings::get_flying_pointer;
use crate::bindings::vehicle_ctor;
use crate::bindings::vehicle_set_model_index;
use sa_world::bindings::entity_register_reference as register_reference;
use sa_core::bindings::matrix_attach;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_translate;
use sa_core::bindings::matrix_update_rw;
use sa_stream::bindings::set_model_is_deletable;
use sa_core::bindings::set_model_txd_is_deletable;
use sa_stream::bindings::streaming_request_model as request_model;
use sa_world::bindings::world_remove;
use sa_stream::bindings::choose_vehicle_colour;
use sa_stream::bindings::fill_frame_array;
use sa_stream::bindings::get_first_object;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::event_group_add;
use crate::bindings::is_law_enforcement_vehicle;
use sa_world::bindings::is_player_on_a_mission;
use sa_pop::bindings::join_car_with_road_system;
use sa_world::bindings::la_riots_active_here;
use sa_core::bindings::matrix_ctor_rw;
use sa_world::bindings::ped_groups_get_peds_group as get_peds_group;
use sa_world::bindings::player_get_wanted_level as get_wanted_level;
use crate::bindings::heli_ctor;
use crate::bindings::plane_ctor;
use sa_world::bindings::world_add;
use sa_pop::bindings::find_tunnel_attributes_for_coors;
use sa_world::bindings::add_vehicle_upgrade;
use crate::bindings::create_mission_train;
use crate::bindings::get_vehicle_appearance;
use sa_world::bindings::group_intelligence_add_event as pgi_add_event;
use sa_world::bindings::placeable_set_posn as set_posn;
use crate::bindings::plane_set_gear_up as set_gear_up;
use crate::bindings::set_train_speed;
use sa_world::bindings::set_velocity;
use crate::bindings::vehicle_41bdd0 as set_engine_on;
use crate::bindings::vehicle_new;
use sa_world::bindings::vehicle_pool_get_at;
use sa_core::bindings::find_player_ped;
orig! {
    fn entity_vdelete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
    fn count_planes_and_helis() -> i32 = cdecl 0x6CCA50 => crate::heli::count_planes_and_helis;
    fn are_we_in_no_plane_zone() -> u8 = cdecl 0x6CCAA0 => unported;
    fn are_we_in_no_big_plane_zone() -> u8 = cdecl 0x6CCBB0 => unported;
    /// ; the bool is pushed as a whole stack dword
    fn find_plane_creation_coors(coors: GPtr<f32>, target: GPtr<f32>, orientation: GPtr<f32>, height: GPtr<f32>, big: u32) = cdecl 0x6CD090 => find_plane_creation_coors_port;
    /// The matrix of a heading (`sin`/`cos` of the argument, no roll or pitch)
    fn set_heading_matrix(v: GPtr<u8>, heading: f32) = thiscall 0x6C4130 => unported;
    fn find_unsuspecting_target_ped(px: f32, py: f32, pz: f32, qx: f32, qy: f32, qz: f32) -> GPtr<u8> = cdecl 0x566DA0 => unported;
    fn find_unsuspecting_target_car(px: f32, py: f32, pz: f32, qx: f32, qy: f32, qz: f32) -> GPtr<u8> = cdecl 0x566C90 => sa_world::world::cworld2::find_unsuspecting_target_car;
}
use crate::bindings::automobile_setup_suspension_lines as setup_suspension_lines;

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::hypot_x87 as hyp;
use sa_world::views::Ped;
use sa_core::shared_globals::CUTSCENE_PROCESSING;
use crate::heli::PLANE_GEN;
use crate::train2::NUM_TRACK_NODES;
use crate::train2::TRACK_NODES;
// `CTrain` generation state (0xC37FFC..0xC38068).
const GEN_TRACK: usize = 0xC3_7FFC;
const GEN_CONFIG: usize = 0xC3_8000;
const GEN_DIRECTION: usize = 0xC3_8004;
const GEN_NODE: usize = 0xC3_8008;
const GEN_STATUS: usize = 0xC3_800C;
const GEN_CONFIG_COUNTER: usize = 0xC3_8064;
const STATION_NEARBY: usize = 0xC3_8068;
const STATION_COORS: usize = 0x8D_48F8;
const TRAIN_CONFIGS: usize = 0x8D_44F8;

fn track_nodes(track: i32) -> GPtr<u8> {
    g::<GPtr<u8>>((TRACK_NODES.ptr().addr() as i32 + 4 * track) as u32 as usize).read()
}

fn num_track_nodes(track: i32) -> i32 {
    g::<i32>((NUM_TRACK_NODES.ptr().addr() as i32 + 4 * track) as u32 as usize).read()
}

/// Steps the generation node one place in the direction `dir` (wrapping) and returns the new node's
/// 2D distance from `(cx, cy)` (stored f32 `dx`, x87 `dy`), as the two search loops at 0x6F7EF3 /
/// 0x6F80A6 do.
fn step_node(track: i32, nodes: GPtr<u8>, dir: bool, cx: f32, cy: f32) -> X87 {
    let mut n = g::<i32>(GEN_NODE).read();
    if dir {
        n -= 1;
        g::<i32>(GEN_NODE).write(n);
        if n < 0 {
            n += num_track_nodes(track);
            g::<i32>(GEN_NODE).write(n);
        }
    } else {
        n = (n + 1) % num_track_nodes(track);
        g::<i32>(GEN_NODE).write(n);
    }
    let node = nodes.byte_add(10 * n as isize);
    let px = xi(i32::from(rd::<i16>(node, 0))).fmul_m(ONE_EIGHTH.get());
    let py = xi(i32::from(rd::<i16>(node, 2))).fmul_m(ONE_EIGHTH.get());
    let dx = f32_of(px.fsub_m(cx));
    let dy = py.fsub_m(cy);
    hyp(x(dx), dy)
}

/// Then once per `time / 1` (station nearby: generation radius 100) or `time / 950` (radius 70)
/// period:
///
/// `rand() & 1` is the direction; a node closer than 170 is stepped until it is not (the node
/// before the last step is kept); config = counter = `(counter + 1) % 8`, status 1, and the kept
/// node is written back only when the final distance is above 220. When the first node is already
/// at least 170 away the "kept node" is the stale z integer the original left in that stack slot
/// (kept: original bug). Otherwise, with status 0 and weather region 2 (0xC81314): track 1 at a
/// random node within the radius, the same direction/step search (the stepped node stays), and
/// status 1 with config `8 + rand() % 2` when the final distance is below 220.
#[hook(addr = 0x6F7900, conv = cdecl, name = "CTrain::DoTrainGenerationAndRemoval", expect = "B8 F1 19 76 05",
       route = "L2", hazards = "x87-transcendental,heap-writes",
       recs = "driving",
       note = "fsqrt distances; deletes trains and creates them through CreateMissionTrain (pool and heap); writes +0x3D0 of the new train")]
pub fn train_do_generation_and_removal() {
    let prev = PREV_TIME_MS.get();
    let now = TIME_MS.get();
    if now / 3000 != prev / 3000 {
        g::<u8>(STATION_NEARBY).write(0);
        for i in 0..6 {
            let st = g::<f32>(STATION_COORS + 12 * i);
            let mut buf = [0f32; 3];
            let p = find_player_coors(GPtr::from_raw(buf.as_mut_ptr()), -1);
            let dx = x(st.read()).fsub_m(p.read());
            let dy = x(st.byte_add(4).read()).fsub_m(p.byte_add(4).read());
            if !jp5(hyp(dx, dy), x(60.0)) {
                g::<u8>(STATION_NEARBY).write(1);
            }
        }
    }
    let (period, radius) = if g::<u8>(STATION_NEARBY).read() != 0 { (1u32, 100.0f32) } else { (950, 70.0) };
    if PREV_TIME_MS.get() / period == TIME_MS.get() / period {
        return;
    }
    let pool = g::<GPtr<u8>>(0xB7_4494).read();
    let mut front_seen = false;
    let mut idx = rd::<i32>(pool, 8);
    while idx != 0 {
        idx -= 1;
        if rd::<GPtr<i8>>(pool, 4).byte_add(idx as isize).read() < 0 {
            continue;
        }
        let t = rd::<GPtr<u8>>(pool, 0).byte_add(0xA18 * idx as isize);
        if t.is_null() || rd::<i32>(t, 0x594) != 6 {
            continue;
        }
        let fl = rd::<u8>(t, 0x5B8);
        if fl & 8 == 0 || fl & 0x20 != 0 {
            continue;
        }
        front_seen = true;
        let mut far = true;
        let mut c = t;
        while !c.is_null() {
            let m = rd::<GPtr<u8>>(c, 0x14);
            let pos = if m.is_null() { c.byte_add(4) } else { m.byte_add(0x30) };
            let cam = cam_pos();
            let dx = f32_of(x(cam.read()).fsub_m(rd::<f32>(pos, 0)));
            let dy = f32_of(x(cam.byte_add(4).read()).fsub_m(rd::<f32>(pos, 4)));
            if c == find_player_vehicle(-1, 0) || !jp5(hyp(x(dx), x(dy)), x(220.0)) {
                far = false;
            }
            c = rd::<GPtr<u8>>(c, 0x5D4);
        }
        if far {
            let mut c = t;
            loop {
                let next = rd::<GPtr<u8>>(c, 0x5D4);
                world_remove(c);
                entity_vdelete(c, 1);
                if next.is_null() {
                    break;
                }
                c = next;
            }
        }
    }
    if DISABLE_RANDOM_TRAINS.get() != 0 {
        return;
    }
    match g::<u32>(GEN_STATUS).read() {
        1 => gen_status_1(),
        0 if !front_seen => gen_status_0(radius),
        _ => {}
    }
}

fn gen_status_1() {
    let models = |cfg: i32| g::<i32>((TRAIN_CONFIGS as i32 + 64 * cfg) as u32 as usize);
    let mut cfg = g::<i32>(GEN_CONFIG).read();
    let mut m = models(cfg);
    if m.read() != 0 {
        let mut loaded = true;
        while m.read() != 0 {
            let id = m.read();
            if g::<u8>((0x8E_4CD0 + 20 * id) as u32 as usize).read() != 1 {
                request_model(id, 8);
                cfg = g::<i32>(GEN_CONFIG).read();
                loaded = false;
            }
            m = m.byte_add(4);
        }
        if !loaded {
            return;
        }
    }
    let cam = cam_pos();
    let (cx, cy) = (cam.read(), cam.byte_add(4).read());
    let track = g::<i32>(GEN_TRACK).read();
    let node_idx = g::<i32>(GEN_NODE).read();
    let node = track_nodes(track).byte_add(10 * node_idx as isize);
    let px = xi(i32::from(rd::<i16>(node, 0))).fmul_m(ONE_EIGHTH.get());
    let py = xi(i32::from(rd::<i16>(node, 2))).fmul_m(ONE_EIGHTH.get());
    let dx = f32_of(px.fsub_m(cx));
    let dy = py.fsub_m(cy);
    if !le(dy.fmul(dy).fadd(x(dx).fmul_m(dx)).fsqrt(), x(60.0)) {
        let mut first = [GPtr::<u8>::NULL];
        let dir = g::<u8>(GEN_DIRECTION).read();
        create_mission_train(0.0, 0.0, 0.0, dir, cfg as u32, GPtr::from_raw(first.as_mut_ptr()), GPtr::NULL, node_idx, track, 0);
        let speed = if g::<i32>(GEN_TRACK).read() == 0 {
            let mut s = rand_at(0x6F_7C46) % 30;
            let n = track_nodes(g::<i32>(GEN_TRACK).read()).byte_add(10 * g::<i32>(GEN_NODE).read() as isize);
            let px = xi(i32::from(rd::<i16>(n, 0))).fmul_m(ONE_EIGHTH.get());
            let py = xi(i32::from(rd::<i16>(n, 2))).fmul_m(ONE_EIGHTH.get());
            s += 15;
            let dx = f32_of(px.fsub_m(TWO_THOUSAND_TWO_HUNDRED_TWENTY_TWO.get()));
            let dy = py.fsub_m(MINUS_ONE_THOUSAND_SEVEN_HUNDRED_FIFTY.get());
            if !jp5(dy.fmul(dy).fadd(x(dx).fmul_m(dx)).fsqrt(), x(300.0)) {
                s /= 2;
            }
            s
        } else {
            rand_at(0x6F_7CD0) % 7 + 7
        };
        let t = first[0];
        let mut max = [0f32];
        find_maximum_speed_to_stop_at_stations(t, GPtr::from_raw(max.as_mut_ptr()));
        let fs = xi(speed);
        if !jp5(fs, x(max[0])) {
            max[0] = f32_of(fs);
        }
        set_train_speed(t, max[0]);
        wr::<u8>(t, 0x3D0, speed as u8);
        cfg = g::<i32>(GEN_CONFIG).read();
    }
    let mut m = models(cfg);
    while m.read() != 0 {
        set_model_is_deletable(m.read());
        set_model_txd_is_deletable(m.read());
        m = m.byte_add(4);
    }
    g::<u32>(GEN_STATUS).write(0);
}

fn gen_status_0(radius: f32) {
    let cam = cam_pos();
    let (cx, cy) = (cam.read(), cam.byte_add(4).read());
    g::<i32>(GEN_TRACK).write(0);
    let n = rand_at(0x6F_7DB3) % num_track_nodes(0);
    g::<i32>(GEN_NODE).write(n);
    let node = track_nodes(0).byte_add(10 * n as isize);
    let zi = i32::from(rd::<i16>(node, 4));
    let nx = f32_of(xi(i32::from(rd::<i16>(node, 0))).fmul_m(ONE_EIGHTH.get()));
    let ny = f32_of(xi(i32::from(rd::<i16>(node, 2))).fmul_m(ONE_EIGHTH.get()));
    let nz = f32_of(xi(zi).fmul_m(ONE_EIGHTH.get()));
    let d = hyp(x(nx).fsub_m(cx), x(ny).fsub_m(cy));
    let mut dist = f32_of(d);
    let mut take = false;
    if !jp5(d, x(radius)) {
        let mut buf = [0f32; 3];
        let p = find_player_coors(GPtr::from_raw(buf.as_mut_ptr()), -1);
        take = !le(x(nz).fadd_m(SIX.get()), x(p.byte_add(8).read()));
        if !take {
            let mut buf2 = [0f32; 3];
            let p = find_player_coors(GPtr::from_raw(buf2.as_mut_ptr()), -1);
            let (px, py, pz) = (p.read(), p.byte_add(4).read(), p.byte_add(8).read());
            take = find_tunnel_attributes_for_coors(px, py, pz) & 0x880 != 0
                || find_tunnel_attributes_for_coors(nx, ny, nz) & 0x800 == 0;
        }
    }
    if take {
        let dir = rand_at(0x6F_7EC0) & 1 != 0;
        g::<u8>(GEN_DIRECTION).write(u8::from(dir));
        // the stale `fild` temporary (the node's z integer) unless the search loop runs
        let mut kept = zi;
        if !jp5(x(dist), x(170.0)) {
            let track = g::<i32>(GEN_TRACK).read();
            let nodes = track_nodes(track);
            loop {
                kept = g::<i32>(GEN_NODE).read();
                let d = step_node(track, nodes, dir, cx, cy);
                dist = f32_of(d);
                if jp5(d, x(170.0)) {
                    break;
                }
            }
        }
        let c = (g::<i32>(GEN_CONFIG_COUNTER).read() + 1) % 8;
        g::<u32>(GEN_STATUS).write(1);
        g::<i32>(GEN_CONFIG_COUNTER).write(c);
        g::<i32>(GEN_CONFIG).write(c);
        if !le(x(dist), x(220.0)) {
            g::<i32>(GEN_NODE).write(kept);
        }
        return;
    }
    if g::<u32>(GEN_STATUS).read() != 0 || (WEATHER_REGION.get() as u16) != 2 {
        return;
    }
    g::<i32>(GEN_TRACK).write(1);
    let n = rand_at(0x6F_7FFE) % num_track_nodes(1);
    g::<i32>(GEN_NODE).write(n);
    let node = track_nodes(1).byte_add(10 * n as isize);
    let px = xi(i32::from(rd::<i16>(node, 0))).fmul_m(ONE_EIGHTH.get());
    let py = xi(i32::from(rd::<i16>(node, 2))).fmul_m(ONE_EIGHTH.get());
    let dx = f32_of(px.fsub_m(cx));
    let dy = py.fsub_m(cy);
    let d = hyp(x(dx), dy);
    let mut dist = f32_of(d);
    if jp5(d, x(radius)) {
        return;
    }
    let dir = rand_at(0x6F_8073) & 1 != 0;
    g::<u8>(GEN_DIRECTION).write(u8::from(dir));
    if !jp5(x(dist), x(170.0)) {
        let track = g::<i32>(GEN_TRACK).read();
        let nodes = track_nodes(track);
        loop {
            let d = step_node(track, nodes, dir, cx, cy);
            dist = f32_of(d);
            if jp5(d, x(170.0)) {
                break;
            }
        }
    }
    if jp5(x(dist), x(220.0)) {
        return;
    }
    g::<u32>(GEN_STATUS).write(1);
    g::<i32>(GEN_CONFIG).write(rand_at(0x6F_814C) % 2 + 8);
}

// `CPlane` generation state.
const PLANE_GEN_MODEL: usize = 0xC1_CAD8;
const PLANE_GEN_TIME: usize = 0xC1_CAE0;

use sa_world::world::garage_update::now as time_ms;
fn plane_gen_set(model: u32) {
    g::<u32>(PLANE_GEN_MODEL).write(model);
    PLANE_GEN.ptr().cast::<u32>().write(1);
}

/// The player's vehicle exists and `GetVehicleAppearance` is 3 or 5 (`FindPlayerVehicle(-1, false)`
/// re-called before every test).
fn player_in_air_appearance() -> bool {
    if find_player_vehicle(-1, 0).is_null() {
        return false;
    }
    get_vehicle_appearance(find_player_vehicle(-1, 0).into()) == 3 || get_vehicle_appearance(find_player_vehicle(-1, 0).into()) == 5
}

use sa_world::world::common::entity_pos as ent_pos;
use crate::automobile::ALL_TAXI_LIGHTS;
use crate::heli::PLANE_GEN_ACTIVE;
use crate::views::AutomobileFlags;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::PREV_TIME_MS;
use sa_core::timer::TIME_MS;
use sa_pop::popcycle::CURRENT_ZONE_IS_GANG_AREA;
use sa_world::views::VehicleFlags;
use sa_world::world::cworld::CURRENT_SCAN_CODE;
use crate::train::DISABLE_RANDOM_TRAINS;
use sa_core::game::CURR_AREA;
use sa_stream::modelinfo::vehicle::NEW_WEATHER_TYPE;
use sa_stream::modelinfo::vehicle::OLD_WEATHER_TYPE;
use sa_world::world::common::WEATHER_REGION;

/// Model 497 (police Maverick): `FindPlaneCreationCoors(&pos, &target, &heading, &height, false)`,
/// a `CHeli(model, 1)` (operator new 0xA18; a null result is used as is), `SetPosn`, the heading
/// matrix (0x6C4130), `JoinCarWithRoadSystem`, status 3 (+0x36 low bits kept), +0x84C = 0.22,
/// `CWorld::Add`; then +0x9B0 = height, mission 0x26, +0x9B4 = heading, +0x9A8 = height, velocity
/// `(cos, sin, 0) * 2/3`, +0x42C |= 0x40, +0x4A6 = 255, +0x3D0 = 50, engine on; `rand() % 2`: 1 =
/// `FindUnsuspectingTargetPed(pos, player)`: target +0x41C (mission 0x27 first),
/// `RegisterReference`, +0x988 |= 2, +0x3DB |= 0xA0, and a `CEventDanger(heli, 200)` (+0xE = 1505)
/// to the ped's group intelligence when it has a group whose +0x2D0 != 1, else (+0xE = 911) to the
/// ped's event group (`Add(ev, false)`) unless the ped is a player, +0x484 == 2 or +0x598 == 6; 0 =
/// `FindUnsuspectingTargetCar` likewise (target written before the mission) without event. Other
/// models (577/592 are big; the bool is pushed as the dword whose low byte replaced the plane
/// count's): a `CPlane` (0xA04), +0x9A4 = heading, the same set-up without +0x84C, +0x9B4/+0x9B8 =
/// heading, +0x9B0/+0x9A8 = height, mission 0x24, velocity `(cos, sin, 0) * 2/3`, +0x42C |= 0x40,
/// +0x4A6 = 150 (small and not 520) else 360 (big: +0x1C bit 0 cleared); 520 (Hydra): mission 0x3B,
/// +0x86C = 0; `SetGearUp`, engine on (the original passes the `this` ECX SetGearUp preserved), the
/// model made deletable.
#[hook(addr = 0x6CD2F0, conv = cdecl, name = "CPlane::DoPlaneGenerationAndRemoval", expect = "64 A1 00 00 00 00",
       route = "L2", hazards = "x87-transcendental,heap-writes",
       recs = "driving",
       note = "fsin/fcos of the heading; creates a heli or plane (pool, heap); a CEventDanger on the stack is copied into the ped/group event queues; the original's SEH frame (operator new + ctor) is not reproduced")]
pub fn plane_do_generation_and_removal() {
    if FRAME_COUNTER.get() & 0x1F != 0x1E || PLANE_GEN_ACTIVE.get() == 0 {
        return;
    }
    let count = count_planes_and_helis();
    match PLANE_GEN.ptr().cast::<u32>().read() {
        0 => plane_gen_status_0(count),
        1 => plane_gen_status_1(count),
        _ => {}
    }
}

fn plane_gen_status_1(count: i32) {
    let model = g::<i32>(PLANE_GEN_MODEL).read();
    if g::<u8>((0x8E_4CD0 + 20 * model) as u32 as usize).read() != 1 {
        request_model(model, 8);
        return;
    }
    let k = f32::from_bits(0x3F2A_AAAB);
    let mut heading = [0f32];
    let mut height = [0f32];
    let mut pos = [0f32; 3];
    let mut target = [0f32; 3];
    let hp = GPtr::from_raw(heading.as_mut_ptr());
    let fp = GPtr::from_raw(height.as_mut_ptr());
    if model == 0x1F1 {
        find_plane_creation_coors(GPtr::from_raw(pos.as_mut_ptr()), GPtr::from_raw(target.as_mut_ptr()), hp, fp, 0);
        let mem = vehicle_new(0xA18);
        let h = if mem.is_null() { GPtr::NULL } else { heli_ctor(mem, g::<i32>(PLANE_GEN_MODEL).read(), 1) };
        set_posn(h, GPtr::from_raw(pos.as_mut_ptr()));
        set_heading_matrix(h, heading[0]);
        join_car_with_road_system(h);
        let st = (rd::<u8>(h, 0x36) & 7) | 0x18;
        wr::<u32>(h, 0x84C, 0x3E61_47AE);
        wr::<u8>(h, 0x36, st);
        world_add(h);
        let c = x(heading[0]).fcos();
        wr::<f32>(h, 0x9B0, height[0]);
        wr::<u8>(h, 0x3BA, 0x26);
        wr::<f32>(h, 0x9B4, heading[0]);
        wr::<f32>(h, 0x9A8, height[0]);
        let vy = f32_of(x(heading[0]).fsin().fmul_m(k));
        let vx = f32_of(c.fmul_m(k));
        set_velocity(h, vx.to_bits(), vy.to_bits(), 0);
        wr::<u8>(h, 0x42C, rd::<u8>(h, 0x42C) | 0x40);
        wr::<u16>(h, 0x4A6, 0xFF);
        wr::<u8>(h, 0x3D0, 0x32);
        set_engine_on(h, 1);
        let mut pc = [0f32; 3];
        match rand_at(0x6C_D490) % 2 {
            0 => {
                let pos = ent_pos(h);
                let p = find_player_coors(GPtr::from_raw(pc.as_mut_ptr()), -1);
                let (qx, qy, qz) = (p.read(), p.byte_add(4).read(), p.byte_add(8).read());
                let car = find_unsuspecting_target_car(rd(pos, 0), rd(pos, 4), rd(pos, 8), qx, qy, qz);
                if !car.is_null() {
                    let slot = h.byte_add(0x41C);
                    wr::<GPtr<u8>>(slot, 0, car);
                    wr::<u8>(h, 0x3BA, 0x27);
                    register_reference(car.into(), slot);
                    wr::<u8>(h, 0x988, rd::<u8>(h, 0x988) | 2);
                    wr::<u8>(h, 0x3DB, rd::<u8>(h, 0x3DB) | 0xA0);
                }
            }
            1 => {
                let pos = ent_pos(h);
                let p = find_player_coors(GPtr::from_raw(pc.as_mut_ptr()), -1);
                let (qx, qy, qz) = (p.read(), p.byte_add(4).read(), p.byte_add(8).read());
                let ped = find_unsuspecting_target_ped(rd(pos, 0), rd(pos, 4), rd(pos, 8), qx, qy, qz);
                if !ped.is_null() {
                    let slot = h.byte_add(0x41C);
                    wr::<u8>(h, 0x3BA, 0x27);
                    wr::<GPtr<u8>>(slot, 0, ped);
                    register_reference(ped.into(), slot);
                    wr::<u8>(h, 0x988, rd::<u8>(h, 0x988) | 2);
                    wr::<u8>(h, 0x3DB, rd::<u8>(h, 0x3DB) | 0xA0);
                    // the CEventDanger the original builds at esp+0x58 (0x1C bytes below its SEH record)
                    let mut ev = [0u32; 7];
                    let evp = GPtr::<u32>::from_raw(ev.as_mut_ptr()).cast::<u8>();
                    let grp = GPtr::from_addr(get_peds_group(ped.addr() as u32) as usize);
                    if !grp.is_null() && rd::<u8>(grp, 0x2D0) != 1 {
                        event_danger_ctor(evp, h, 200.0);
                        wr::<u16>(evp, 0xE, 0x5E1);
                        pgi_add_event(grp.byte_add(0x30), evp);
                        event_danger_dtor(evp);
                    } else if ped_is_player(ped) == 0 && Ped::from(ped).created_by().read() != 2 && Ped::from(ped).ped_type().read() != 6 {
                        event_danger_ctor(evp, h, 200.0);
                        let intel = Ped::from(ped).intelligence().read();
                        wr::<u16>(evp, 0xE, 0x38F);
                        event_group_add(intel.byte_add(0x68), evp, 0);
                        event_danger_dtor(evp);
                    }
                }
            }
            _ => {}
        }
    } else {
        let big = model == 0x241 || model == 0x250;
        let arg = (count as u32 & !0xFF) | u32::from(big);
        find_plane_creation_coors(GPtr::from_raw(pos.as_mut_ptr()), GPtr::from_raw(target.as_mut_ptr()), hp, fp, arg);
        let mem = vehicle_new(0xA04);
        let p = if mem.is_null() { GPtr::NULL } else { plane_ctor(mem, g::<i32>(PLANE_GEN_MODEL).read(), 1) };
        set_posn(p, GPtr::from_raw(pos.as_mut_ptr()));
        wr::<f32>(p, 0x9A4, heading[0]);
        set_heading_matrix(p, heading[0]);
        join_car_with_road_system(p);
        wr::<u8>(p, 0x36, (rd::<u8>(p, 0x36) & 7) | 0x18);
        world_add(p);
        let s = x(heading[0]).fsin();
        wr::<f32>(p, 0x9B4, heading[0]);
        wr::<f32>(p, 0x9B0, height[0]);
        wr::<u8>(p, 0x3BA, 0x24);
        wr::<f32>(p, 0x9B8, heading[0]);
        wr::<f32>(p, 0x9A8, height[0]);
        let vy = f32_of(s.fmul_m(k));
        let vx = f32_of(x(heading[0]).fcos().fmul_m(k));
        set_velocity(p, vx.to_bits(), vy.to_bits(), 0);
        wr::<u8>(p, 0x42C, rd::<u8>(p, 0x42C) | 0x40);
        if !big && g::<u32>(PLANE_GEN_MODEL).read() != 0x208 {
            wr::<u16>(p, 0x4A6, 0x96);
        } else {
            wr::<u16>(p, 0x4A6, 0x168);
            if big {
                wr::<u32>(p, 0x1C, rd::<u32>(p, 0x1C) & !1);
            }
        }
        if g::<u32>(PLANE_GEN_MODEL).read() == 0x208 {
            wr::<u8>(p, 0x3BA, 0x3B);
            wr::<u16>(p, 0x86C, 0);
        }
        set_gear_up(p.into());
        set_engine_on(p, 1);
        set_model_is_deletable(g::<i32>(PLANE_GEN_MODEL).read());
        set_model_txd_is_deletable(g::<i32>(PLANE_GEN_MODEL).read());
    }
    g::<u32>(PLANE_GEN_TIME).write(time_ms());
    PLANE_GEN.ptr().cast::<u32>().write(0);
}

fn plane_gen_status_0(count: i32) {
    if (CURR_AREA.get() as u32) != 0 || count >= 5 || are_we_in_no_plane_zone() != 0 || CUTSCENE_PROCESSING.get() != 0 {
        g::<u32>(PLANE_GEN_TIME).write(time_ms());
        return;
    }
    if get_wanted_level(find_player_ped(-1)) > 3
        && !find_player_vehicle(-1, 0).is_null()
        && (rd::<i32>(find_player_vehicle(-1, 0), 0x594) == 4 || rd::<i32>(find_player_vehicle(-1, 0), 0x594) == 3)
        && rd::<u16>(find_player_vehicle(-1, 0), 0x22) != 0x241
        && rd::<u16>(find_player_vehicle(-1, 0), 0x22) != 0x250
        && time_ms() > g::<u32>(PLANE_GEN_TIME).read().wrapping_add(60_000)
    {
        let pool = g::<GPtr<u8>>(0xB7_4494).read();
        let mut i = rd::<i32>(pool, 8);
        let mut hydras = 0;
        while i != 0 {
            i -= 1;
            let v = vehicle_pool_get_at(pool, i as u32);
            if !v.is_null() && rd::<u8>(v, 0x3BA) == 0x3B {
                hydras += 1;
            }
        }
        if hydras < 1 || (hydras < 2 && get_wanted_level(find_player_ped(-1)) > 4) {
            plane_gen_set(0x208);
        }
    }
    if count >= 1 || PLANE_GEN.ptr().cast::<u32>().read() != 0 {
        return;
    }
    let sandstorm = || (OLD_WEATHER_TYPE.get() as u16) == 0x13 || (NEW_WEATHER_TYPE.get() as u16) == 0x13;
    let region = WEATHER_REGION.get() as u16;
    if (region == 0 || region == 4) && !sandstorm() {
        if !player_in_air_appearance() && time_ms() > g::<u32>(PLANE_GEN_TIME).read().wrapping_add(120_000) {
            let m = match rand_at(0x6C_D9FF) & 7 {
                3 | 4 => 0x200,
                5 | 6 => 0x1FF,
                _ => 0x1DC,
            };
            plane_gen_set(m);
            return;
        }
        if PLANE_GEN.ptr().cast::<u32>().read() != 0 {
            return;
        }
    }
    if CURRENT_ZONE_IS_GANG_AREA.get() != 0 {
        if is_player_on_a_mission() == 0 && time_ms() > g::<u32>(PLANE_GEN_TIME).read().wrapping_add(350_000) {
            plane_gen_set(0x1F1);
            return;
        }
        if PLANE_GEN.ptr().cast::<u32>().read() != 0 {
            return;
        }
    }
    if la_riots_active_here() != 0 {
        plane_gen_set(0x1F1);
        return;
    }
    if PLANE_GEN.ptr().cast::<u32>().read() != 0 {
        return;
    }
    let region = WEATHER_REGION.get() as u16;
    if region == 0 || region == 4 || CURRENT_ZONE_IS_GANG_AREA.get() != 0 || sandstorm() {
        return;
    }
    if time_ms() <= g::<u32>(PLANE_GEN_TIME).read().wrapping_add(200_000) || are_we_in_no_big_plane_zone() != 0 || player_in_air_appearance() {
        return;
    }
    plane_gen_set(if rand_at(0x6C_DB9C) & 1 != 0 { 0x250 } else { 0x241 });
}

#[hook]
impl Automobile {
    /// Model -2: the frame +0x65C's first object's flag byte cleared and the frame +0x650 matrix
    /// translated to (x + 0.1, 0, z) of the frame +0x65C matrix (two stack `CMatrix`es; the y the
    /// original stores is never used); RHINO: +0x40 |= 0x840000.
    #[hook(addr = 0x6B0A90, conv = thiscall, name = "CAutomobile::Constructor", this = "CAutomobile", expect = "6A FF E9 56 73 D5 FF",
           route = "L2", hazards = "heap-writes",
           recs = "driving",
           note = "constructs into pool memory (operator new by the caller); SEH frame not reproduced")]
    pub fn constructor(self, mi: u32, created_by: u32, setup_susp: u8) -> GPtr<u8> {
        vehicle_ctor(self.into(), created_by);
        self.vtable().write(0x0087_1120);
        reset_damage_status(self.ptr().byte_add(0x5A0));
        self.damage_manager().wheel_damage_effect().write(f32::from_bits(0x3F00_0000));
        for k in 0..0x24isize {
            wr::<u32>(self.ptr(), 0x5B8 + 4 * k, 0);
        }
        for k in 0..3isize {
            self.panels().at(k as usize).frame_id().write(0xFFFF);
        }
        for k in 0..6isize {
            wr::<u32>(self.ptr(), 0x70C + 4 * k, 0);
        }
        let mip = crate::common::model_info(mi as i32);
        let hid = i32::from(rd::<i16>(mip, 0x4A));
        self.sub_kind().write(VehicleKind::from_raw(0_i32));
        self.kind().write(VehicleKind::from_raw(0_i32));
        self.burn_timer().write(0.0);
        wr::<u16>(self.ptr(), 0x86A, 0);
        let mut c = self.automobile_flags().read().bits();
        c = if ALL_TAXI_LIGHTS.get() != 0 { c | 1 } else { c & 0xFE };
        self.automobile_flags().write(AutomobileFlags::from_bits_retain(c));
        self.automobile_flags().write(AutomobileFlags::from_bits_retain((c & 1) | 0x30));
        vehicle_set_model_index(self.into(), mi);
        for k in 0..0x19isize {
            self.car_nodes().at(k as usize).clear();
        }
        fill_frame_array(self.rw_object().read(), self.ptr().byte_add(0x648));
        let hd = GPtr::<u8>::from_addr(0xC2_B9DC + 0xE0 * (hid as u32 & 0xFF) as usize);
        Vehicle::from(self).handling_data().write(hd);
        let hf = rd::<u32>(hd, 0xD0);
        self.handling_flags_int_value().write((hf) as i32);
        if hf & 0x1_0000 != 0 && rand_at(0x6B_0BC9) & 3 == 0 {
            add_vehicle_upgrade(self.into(), u32::from(g::<u16>(0x8C_D76C).read()) as i32);
        }
        let fp = get_flying_pointer(GPtr::from_addr(0xC2_B9C8), hid as u32);
        Vehicle::from(self).flying_handling_data().write(fp);
        self.brake_count().write(f32::from_bits(g::<u32>(0x87_0FD4).read()));
        self.gas_pedal_audio_revs().write(0.0);
        self.intertia_value1().write(0.0);
        self.intertia_value2().write(0.0);
        choose_vehicle_colour(mip, self.ptr().byte_add(0x434), self.ptr().byte_add(0x435), self.ptr().byte_add(0x436), self.ptr().byte_add(0x437), 1);
        let f = rd::<u8>(self.ptr(), 0x429) & 0xF0;
        wr::<u8>(self.ptr(), 0x429, f);
        let hd = Vehicle::from(self).handling_data().read();
        if rd::<u8>(hd, 0xCC) & 1 != 0 {
            wr::<u8>(self.ptr(), 0x429, f | 1);
        }
        if rd::<u8>(hd, 0xCC) & 8 != 0 {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_BIG);
        }
        if rd::<u8>(hd, 0xCC) & 2 != 0 {
            self.vehicle_flags().byte_insert(VehicleFlags::IS_BUS);
        }
        if rd::<u8>(hd, 0xCC) & 4 != 0 {
            self.vehicle_flags().byte_insert(VehicleFlags::LOW_VEHICLE);
        }
        const NEG_04PI: u32 = 0xBFA0_D97C;
        const POS_04PI: u32 = 0x3FA0_D97C;
        const NEG_HALF_PI: u32 = 0xBFC9_0FDB;
        const POS_HALF_PI: u32 = 0x3FC9_0FDB;
        let wide = self.vehicle_flags().byte_intersects(VehicleFlags::IS_BUS);
        self.doors().at(2).axis().write(2);
        self.doors().at(2).closed_angle().write(0.0);
        self.doors().at(2).dirn().write(0x14);
        if wide {
            self.doors().at(2).open_angle().write(f32::from_bits(NEG_HALF_PI));
            self.doors().at(3).open_angle().write(f32::from_bits(POS_HALF_PI));
        } else {
            self.doors().at(2).open_angle().write(f32::from_bits(NEG_04PI));
            self.doors().at(3).open_angle().write(f32::from_bits(POS_04PI));
        }
        self.doors().at(3).closed_angle().write(0.0);
        self.doors().at(3).axis().write(2);
        self.doors().at(3).dirn().write(0x14);
        if self.model_index().read() == 0x1B0 {
            for off in [0x618isize, 0x61C, 0x624, 0x628, 0x630, 0x634, 0x63C, 0x640] {
                wr::<u32>(self.ptr(), off, 0x3F80_0000);
            }
            wr::<u8>(get_first_object(self.car_nodes().at(6).read().into()), 2, 0);
            wr::<u8>(get_first_object(self.car_nodes().at(3).read().into()), 2, 0);
        } else {
            let wide = self.vehicle_flags().byte_intersects(VehicleFlags::IS_VAN);
            self.doors().at(4).axis().write(2);
            self.doors().at(4).closed_angle().write(0.0);
            if wide {
                self.doors().at(4).open_angle().write(f32::from_bits(NEG_HALF_PI));
                self.doors().at(4).dirn().write(0x10);
                self.doors().at(5).open_angle().write(f32::from_bits(POS_HALF_PI));
                self.doors().at(5).dirn().write(0x13);
            } else {
                self.doors().at(4).open_angle().write(f32::from_bits(NEG_04PI));
                self.doors().at(4).dirn().write(0x14);
                self.doors().at(5).open_angle().write(f32::from_bits(POS_04PI));
                self.doors().at(5).dirn().write(0x14);
            }
            self.doors().at(5).closed_angle().write(0.0);
            self.doors().at(5).axis().write(2);
        }
        let hd = Vehicle::from(self).handling_data().read();
        let bonnet_up = rd::<u8>(hd, 0xCC) & 0x10 != 0;
        self.doors().at(0).axis().write(0);
        self.doors().at(0).closed_angle().write(0.0);
        if bonnet_up {
            self.doors().at(0).open_angle().write(f32::from_bits(0xBF71_463B));
            self.doors().at(0).dirn().write(0x24);
        } else {
            self.doors().at(0).open_angle().write(f32::from_bits(0x3F71_463B));
            self.doors().at(0).dirn().write(0x21);
        }
        let mf = rd::<u32>(Vehicle::from(self).handling_data().read(), 0xCC);
        if mf & 0x20 != 0 {
            self.doors().at(1).open_angle().write(f32::from_bits(NEG_04PI));
            self.doors().at(1).dirn().write(0x15);
        } else if mf & 0x40 != 0 {
            self.doors().at(1).open_angle().write(f32::from_bits(POS_HALF_PI));
            self.doors().at(1).dirn().write(0x12);
        } else {
            self.doors().at(1).open_angle().write(f32::from_bits(0xBF71_463B));
            self.doors().at(1).dirn().write(0x14);
        }
        self.doors().at(1).closed_angle().write(0.0);
        self.doors().at(1).axis().write(0);
        if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::NO_DOORS) {
            let dm = self.ptr().byte_add(0x5A0);
            for door in 2..6 {
                set_door_status(dm, door as u32, 4);
            }
        }
        for k in 0..6isize {
            let cst = THREE_TWENTIETHS_870FD8.get();
            let neg = f32_of(x(cst).fchs());
            let r = rand_at(0x6B_0EBB);
            let t = xi(r).fmul_m(ONE_OVER_32767.get());
            let v = x(cst).fsub_m(neg).fmul(t).fadd_m(neg);
            self.door_rotation().at(k as usize).write(f32_of(v));
        }
        let model = self.model_index().read();
        if model == 0x20D && self.car_nodes().at(21).bits().read() != 0 && (self.panels().at(0).frame_id().read() as i16) == -1 {
            bouncing_panel_set_panel(self.ptr().byte_add(0x6AC), 0x15, 2, 0x3F80_0000);
        } else if model == 0x213 && self.car_nodes().at(17).bits().read() != 0 && (self.panels().at(0).frame_id().read() as i16) == -1 {
            bouncing_panel_set_panel(self.ptr().byte_add(0x6AC), 0x11, 1, 0x3F80_0000);
        }
        if (self.handling_flags_int_value().read() as u32) & 0x1000_0000 != 0 {
            let model = self.model_index().read();
            self.swinging_chassis().door_state().write(1);
            let v = g::<f32>(match model {
                0x256 | 0x1A3 => 0x85_8B10,
                0x199 => 0x85_8C58,
                _ => 0x85_8B38,
            })
            .read();
            self.swinging_chassis().axis().write(2);
            let a = x(core::f32::consts::PI).fmul(x(v));
            self.swinging_chassis().dirn().write(0xC4);
            self.swinging_chassis().open_angle().write(f32_of(a));
            self.swinging_chassis().closed_angle().write(f32_of(x(v).fmul_m(-core::f32::consts::PI)));
        } else if self.model_index().read() == 0x220 {
            self.swinging_chassis().open_angle().write(f32::from_bits(0x3EA0_D97C));
            self.swinging_chassis().closed_angle().write(f32::from_bits(0xBEA0_D97C));
            self.swinging_chassis().axis().write(2);
            self.swinging_chassis().dirn().write(0x184);
            self.swinging_chassis().door_state().write(1);
        }
        for k in 0..3isize {
            wr::<u32>(self.ptr(), 0x8B4 + 4 * k, 0);
        }
        for k in 0..3isize {
            wr::<u32>(self.ptr(), 0x8C0 + 4 * k, 0);
        }
        let hd = Vehicle::from(self).handling_data().read();
        self.mass().write(f32::from_bits(rd::<u32>(hd, 4)));
        self.turn_mass().write(f32::from_bits(rd::<u32>(hd, 0xC)));
        for k in 0..3isize {
            wr::<u32>(self.ptr(), 0xA4 + 4 * k, rd::<u32>(hd, 0x14 + 4 * k));
        }
        self.elasticity().write(f32::from_bits(0x3D4C_CCCD));
        self.buoyancy_constant().write(f32::from_bits(rd::<u32>(hd, 0x24)));
        let sub = rd::<f32>(hd, 0x10);
        if !x(sub).fcom(x(ONE_HUNDREDTH.get())).test_any(0x41) {
            self.air_resistance().write(f32_of(x(sub).fdiv_m(THOUSAND_870FCC.get()).fmul_m(HALF.get())));
        } else {
            self.air_resistance().write(f32::from_bits(rd::<u32>(hd, 0x10)));
        }
        for off in [0x8ACisize, 0x8A8, 0x870, 0x874, 0x494, 0x49C, 0x4A0, 0x928, 0x964, 0x8B0] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.misc_component_angle().write(0);
        self.misc_component_angle_prev().write(0);
        for i in 0..4isize {
            for k in 0..3isize {
                wr::<u32>(self.ptr(), 0x8F8 + 12 * i + 4 * k, 0);
            }
            let w = 4 * i;
            wr::<u32>(self.ptr(), 0x8E8 + w, 0);
            wr::<u32>(self.ptr(), 0x7D4 + w, 0x3F80_0000);
            wr::<u32>(self.ptr(), 0x7E4 + w, 0x3F80_0000);
            wr::<u32>(self.ptr(), 0x7F4 + w, 0);
            wr::<u32>(self.ptr(), 0x828 + w, 0);
            wr::<u32>(self.ptr(), 0x848 + w, 0);
            wr::<u32>(self.ptr(), 0x858 + w, 0);
            wr::<u32>(self.ptr(), 0x968 + w, 0);
            wr::<u32>(self.ptr(), 0x810 + w, 0);
            wr::<u8>(self.ptr(), 0x820 + i, 0);
        }
        self.num_contact_wheels().write(0);
        self.num_drive_wheels_on_ground().write(0);
        self.num_drive_wheels_on_ground_last_frame().write(0);
        self.front_height_above_road().write(0.0);
        self.rear_height_above_road().write(0.0);
        self.car_traction().write(1.0);
        self.tire_temperature().write(1.0);
        if setup_susp != 0 {
            setup_suspension_lines(self.into());
        }
        self.info().status().set(2);
        self.num_passengers().write(0);
        if (self.door_lock().read() as u32) == 1 && is_law_enforcement_vehicle(self.into()) != 0 {
            self.door_lock().write(5);
        }
        let model = self.model_index().read();
        self.doom_vertical_rotation().write(0.0);
        self.doom_horizontal_rotation().write(f32::from_bits(0x3D4C_CCCD));
        self.prop_rotate().write(0.0);
        self.forced_orientation().write(f32::from_bits(0xBF80_0000));
        self.harvester_particle_counter().write(0);
        self.right_door_open_for_drive_bys().write(0.0);
        self.left_door_open_for_drive_bys().write(0.0);
        if model == 0xFFFE {
            wr::<u8>(get_first_object(self.car_nodes().at(5).read().into()), 2, 0);
            if self.model_index().read() == 0xFFFE {
                let mut m1 = [0u32; 18];
                let mut m2 = [0u32; 18];
                let p1 = GPtr::<u32>::from_raw(m1.as_mut_ptr()).cast::<u8>();
                let p2 = GPtr::<u32>::from_raw(m2.as_mut_ptr()).cast::<u8>();
                wr::<u32>(p1, 0x40, 0);
                wr::<u32>(p1, 0x44, 0);
                matrix_attach(p1, self.car_nodes().at(2).get().modelling().ptr(), 0);
                matrix_ctor_rw(p2, self.car_nodes().at(5).get().modelling().ptr(), 0);
                let px = f32_of(x(rd::<f32>(p2, 0x30)).fadd_m(ONE_TENTH.get()));
                matrix_set_translate(p1, f32::from_bits(px.to_bits()), f32::from_bits(0), f32::from_bits(rd::<u32>(p2, 0x38)));
                matrix_update_rw(p1);
                matrix_dtor(p2);
                matrix_dtor(p1);
            }
        } else if model == 0x1B0 {
            self.physical_flags().update(|f| f | PhysicalFlags::BULLET_PROOF | PhysicalFlags::EXPLOSION_PROOF);
        }
        self.exhaust_nitro_fx_system().at(0).write(GPtr::NULL);
        self.exhaust_nitro_fx_system().at(1).write(GPtr::NULL);
        audio_initialise(self.ptr().byte_add(0x138), self.into());
        self.heli_dust_fx_time_const().write(0.0);
        self.fire_particle_counter().write(0);
        self.into()
    }
}

const CAM_FWD: usize = 0xB6F9AC;

/// Distance / height 340 / 200 for a big plane, else 140 / 25. Up to 50 tries (a counter stepping
/// 10 up to 500): a random angle `(rand() % 360) * 0.017453292` puts the start `dist` away from the
/// player (`FindPlayerCoors`), at height `(rand() & 15) + counter + height` (written to `*height`
/// and added to the start's z); the target is the player's position plus the camera's forward row
/// times `(rand() & 31) + 20`, raised by `*height`; the orientation is `GetATanOfXY(target -
/// start)` (from the unrounded x87 sums). The try is kept when the line from the start to `2 *
/// target - start` hits a building, or when it is clear and `CheckCameraCollisionBuildings(start.x,
/// start.y, …)` with a radius-15 sphere at the start finds nothing. At the end `*height` and the
/// target's z get 20 more. The box argument of CheckCameraCollisionBuildings is an uninitialised
/// local the callee never reads (zero here).
#[hook(addr = 0x6CD090, conv = cdecl, name = "CPlane::FindPlaneCreationCoors", expect = "81 EC 80 00 00 00",
       route = "L2", hazards = "x87-transcendental",
       note = "rand sites 0x6CD103 / 0x6CD140 / 0x6CD19E; FCOS / FSIN of the angle")]
pub fn find_plane_creation_coors_port(coors: GPtr<f32>, target: GPtr<f32>, orientation: GPtr<f32>, height: GPtr<f32>, big: u32) {
    let (dist, base_height) = if big as u8 != 0 { (340.0f32, 200.0f32) } else { (140.0f32, 25.0f32) };
    let at = |p: GPtr<f32>, i: isize| rd::<f32>(p.cast(), 4 * i);
    let put = |p: GPtr<f32>, i: isize, v: f32| wr::<f32>(p.cast(), 4 * i, v);
    let player = |out: GPtr<f32>| {
        let mut buf = [0f32; 3];
        let p = find_player_coors(GPtr::from_raw(buf.as_mut_ptr()), -1);
        for i in 0..3 {
            put(out, i, at(p, i));
        }
    };
    let mut counter = 0i32;
    while counter < 500 {
        let r = rand_at(0x6CD103) % 360;
        let angle = f32_of(xi(r).fmul_m(PI_OVER_180.get()));
        player(coors);
        let h = rand_at(0x6CD140) & 0xF;
        put(height, 0, f32_of(xi(h).fadd(xi(counter)).fadd_m(base_height)));
        put(coors, 0, f32_of(x(angle).fcos().fmul_m(dist).fadd_m(at(coors, 0))));
        put(coors, 1, f32_of(x(angle).fsin().fmul_m(dist).fadd_m(at(coors, 1))));
        put(coors, 2, f32_of(x(at(coors, 2)).fadd_m(at(height, 0))));
        player(target);
        let k = xi(rand_at(0x6CD19E) & 0x1F).fadd_m(TWENTY.get());
        let fwd = g::<f32>(CAM_FWD);
        let fx = x(fwd.read()).fmul(k);
        let ty = f32_of(x(fwd.byte_add(4).read()).fmul(k));
        let tz = f32_of(x(fwd.byte_add(8).read()).fmul(k));
        let sx = fx.fadd_m(at(target, 0));
        put(target, 0, f32_of(sx));
        let sy = x(ty).fadd_m(at(target, 1));
        put(target, 1, f32_of(sy));
        let sz = x(tz).fadd_m(at(target, 2));
        put(target, 2, f32_of(sz));
        put(target, 2, f32_of(sz.fadd_m(at(height, 0))));
        let ay = f32_of(sy.fsub_m(at(coors, 1)));
        let ax = f32_of(sx.fsub_m(at(coors, 0)));
        put(orientation, 0, get_atan_of_xy(ax, ay) as f32);
        let code = CURRENT_SCAN_CODE.ptr();
        let dx = x(at(target, 0)).fsub_m(at(coors, 0));
        let dy = x(at(target, 1)).fsub_m(at(coors, 1));
        let dz = f32_of(x(at(target, 2)).fsub_m(at(coors, 2)));
        let mut end = [
            f32_of(dx.fadd_m(at(target, 0))),
            f32_of(dy.fadd_m(at(target, 1))),
            f32_of(x(dz).fadd_m(at(target, 2))),
        ];
        if code.read() == 0xFFFF {
            clear_scan_codes();
            code.write(1);
        } else {
            code.write(code.read() + 1);
        }
        let mut sphere = [0u32; 5];
        let sp: GPtr<u8> = GPtr::from_raw(sphere.as_mut_ptr()).cast();
        col_sphere_set(sp, 15.0f32.to_bits(), coors.cast(), 0, 0, 0xFF);
        let endp: GPtr<u8> = GPtr::from_raw(end.as_mut_ptr()).cast();
        if world_get_is_line_of_sight_clear(coors.cast(), endp, 1, 0, 0, 0, 0, 0, 0) != 0 {
            let mut bbox = [0u32; 7];
            let (iy, ix) = (ftol32(x(at(coors, 1))), ftol32(x(at(coors, 0))));
            if check_camera_collision_buildings_call(ix, iy, GPtr::from_raw(bbox.as_mut_ptr()).cast(), sp, sp, sp) == 0 {
                break;
            }
        }
        counter += 10;
    }
    put(height, 0, f32_of(x(at(height, 0)).fadd_m(TWENTY.get())));
    put(target, 2, f32_of(x(at(target, 2)).fadd_m(TWENTY.get())));
}

pub const HOOKS: &[HookReg] = &[HOOK_FIND_PLANE_CREATION_COORS_PORT, HOOK_TRAIN_DO_GENERATION_AND_REMOVAL, HOOK_PLANE_DO_GENERATION_AND_REMOVAL, HOOK_AUTOMOBILE_CONSTRUCTOR];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
