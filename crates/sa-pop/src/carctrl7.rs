//! CCarCtrl script car creation: police chase, convoy (WRITER-POP-4, lead). Ported from the 1.0 US bytes;
//! gta-reversed and `docs/re/specs/POP/*.md` as reading aids.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{ftol32, g, jne_mask, model_info, rand_at, rand_frac, rd, wr, x, xi};


/// Globals owned by this module: none.
pub const GLOBALS: &[GlobalDesc] = &[];

/// `TheCamera` (0xB6F028).
const THE_CAMERA: usize = 0xB6F028;

use sa_world::bindings::add_police_car_occupants;
use sa_world::bindings::camera_is_sphere_visible;
use crate::bindings::choose_police_car_model;

use crate::bindings::get_position as node_get_position;
use crate::bindings::set_up_driver_and_passengers_for_vehicle;

use sa_world::bindings::entity_register_reference as register_reference;
use sa_core::bindings::task_new;
use sa_world::bindings::world_add;
use sa_world::bindings::automobile_place_on_road_properly;
use sa_world::bindings::bike_place_on_road_properly;
use sa_world::bindings::find_objects_kinda_colliding;
use crate::bindings::get_new_vehicle_call as get_new_vehicle_depending_on_car_model;
use sa_world::bindings::entity_get_is_on_screen;
use sa_core::bindings::matrix_assign;
use sa_world::bindings::acquaintance_ped_ctor as event_acquaintance_ped_ctor;
use sa_world::bindings::car_drive_wander_ctor as drive_wander_ctor;
use sa_world::bindings::event_acquaintance_ped_dtor;
use sa_world::bindings::event_group_add;
use sa_world::bindings::placeable_get_top_direction as get_top_direction;
use sa_world::bindings::placeable_set_posn as set_posn_v;
use sa_world::bindings::tm_set_task as set_task;
use sa_world::bindings::vector_mul_scalar as vec_mul;
use sa_world::bindings::vehicle_change_law_enforcer_state as change_law_enforcer_state;
use sa_world::bindings::world_process_vertical_line as process_vertical_line;
use sa_core::view::Value;
use sa_core::view::View;
use sa_world::views::{Vehicle, VehicleFlags, VehicleFlags2};
orig! {
    /// virtual slot 0 of a `CEntity`: the deleting destructor
    fn entity_delete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
    /// virtual slot 0xD4 of a `CVehicle`: `GetDistanceFromCentreOfMassToBaseOfModel()` (ST0)
    fn vehicle_base_distance(v: GPtr<u8>) -> f64 = thiscall vslot 0xD4 => unported;
}

/// `fld; fcom 0.0; test ah, 5; jp skip; fchs`: the absolute value as the bytes take it (NaN unchanged).
fn abs_jp(v: X87) -> X87 {
    if v.fcom(X87::zero()).test_parity(5) {
        v
    } else {
        v.fchs()
    }
}

/// The ground search both functions share: `ProcessVerticalLine` from `pos` up to 1000 (a hit sets the z), then
/// down to -1000 (a hit closer to `pos.z` than the current z wins, `|d|` by `abs_jp`, strict `<` by `jp`); the
/// start value is 1e9.
fn ground_z(pos: GPtr<f32>) -> f32 {
    let mut best = f32::from_bits(0x4E6E_6B28);
    let mut cp = [0f32; 11];
    let mut ent = [0u32];
    let cpp = GPtr::from_raw(cp.as_mut_ptr());
    let ep = GPtr::from_raw(ent.as_mut_ptr());
    if process_vertical_line(pos.cast::<u8>(), 1000.0, cpp.cast::<u8>(), ep.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
        best = cp[2];
    }
    if process_vertical_line(pos.cast::<u8>(), -1000.0, cpp.cast::<u8>(), ep.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
        let pz = pos.wrapping_index(2).read();
        let a = abs_jp(x(cp[2]).fsub_m(pz));
        let b = abs_jp(x(best).fsub_m(pz));
        if !a.fcom(b).test_parity(5) {
            best = cp[2];
        }
    }
    best
}

/// `FindObjectsKindaColliding(pos, r, true, &n, 2, NULL, vehicles and peds)`: the count.
fn colliding(pos: GPtr<f32>, r: f32) -> i16 {
    let mut n = [0i16; 2];
    find_objects_kinda_colliding(
        pos,
        r,
        1,
        GPtr::from_raw(n.as_mut_ptr()),
        2,
        GPtr::<u32>::cast::<u8>(GPtr::NULL),
        0,
        1,
        1,
        0,
        0,
    );
    n[0]
}

/// `CBike::` / `CAutomobile::PlaceOnRoadProperly` by +0x590 (`chase`: any non-bike is an automobile; convoy: only
/// type 0).
fn place_on_road(v: Vehicle, chase: bool) {
    let t = v.kind().read().into_raw() as u32;
    if t == 9 {
        bike_place_on_road_properly(v.into());
    } else if chase || t == 0 {
        automobile_place_on_road_properly(v.into());
    }
}

/// A `CTaskComplexCarDriveWander(v, 0, 10.0)` for the driver of `v` (slot 4; driver used unchecked).
fn drive_wander(v: Vehicle) {
    let t = task_new(0x24);
    let t = if t.is_null() {
        GPtr::NULL
    } else {
        drive_wander_ctor(t, v.into(), 0, 10.0)
    };
    let intel = v.driver().get().intelligence().read();
    set_task(intel.byte_add(4), t, 4, 0);
}

/// `CCarCtrl::CreatePoliceChase(CVehicle* target, int32 pedType, CNodeAddress node)` (0x42C2B0, SEH frame, AL),
/// from the bytes: unless `CPopCycle` 0xC0BC38 equals 0 (`test ah, 0x44; jnp`) or the ped type is 0xE..0x17, a
/// `ftol(rand16 / 32768 * 4)` (rand 0x42C2F8) other than 0 gives 0. A police model (`ChoosePoliceCarModel(1)`,
/// > -1, loaded) and a new vehicle of it (else 0); the node position; the ground z (`ground_z`, a vehicle at 1e9
/// exactly is kept, above is deleted: 0); z = base distance + ground. Deleted (0) when the target is off screen
/// and the spot (model bounding radius) visible, or when anything collides there. Else the target becomes status
/// 3, +0x3B9 = 2, +0x42E |= 8, cruise speed `ftol(speed + 10)`, move speed `top * speed * 0.02`, its occupants
/// (`SetUpDriverAndPassengersForVehicle(target, pedType, 2, 1, 1, 99)`) flagged 0x800 (+0x478); the cop car copies
/// its matrix, takes the position and move speed, status 3, +0x42C |= 1, law enforcer, added, put on the road,
/// gets police occupants, a wander task, an acquaintance event (vtable 0x858E68, type word 0x451) about the
/// target's driver, +0x4A6 = 0xFF, +0x42C |= 0x40; 1.
#[hook(addr = 0x42C2B0, conv = cdecl, name = "CCarCtrl::CreatePoliceChase", expect = "64 A1 00 00 00 00 D9 05",
       route = "split", hazards = "heap-writes",
       note = "script command; creates a police car and its crew")]
pub fn create_police_chase(target: Vehicle, ped_type: i32, node: u32) -> u8 {
    let nonzero = x(crate::popcycle::NUM_GANGS_CARS.get()).fcom(X87::zero()).test_parity(0x44);
    if nonzero && !(0xE..=0x17).contains(&ped_type) {
        let r = rand_at(0x42C2F8);
        if ftol32(rand_frac(r).fmul_m(4.0)) != 0 {
            return 0;
        }
    }
    let model = choose_police_car_model(1);
    if model <= -1 || g::<u8>(0x8E4CD0usize.wrapping_add(model.wrapping_mul(20) as usize)).read() != 1 {
        return 0;
    }
    let v = get_new_vehicle_depending_on_car_model(model, 1);
    if v.is_null() {
        return 0;
    }
    let nodes = g::<GPtr<u8>>(0x96F854 + (node & 0xFFFF) as usize * 4).read();
    let mut np = [0f32; 3];
    let r = node_get_position(
        nodes.byte_add(((node >> 16) * 0x1C) as isize),
        GPtr::from_raw(np.as_mut_ptr()),
    );
    let mut pos = [r.read(), r.wrapping_index(1).read(), r.wrapping_index(2).read()];
    let pp = GPtr::from_raw(pos.as_mut_ptr());
    let best = ground_z(pp);
    if !jne_mask(x(best), x(f32::from_bits(0x4E6E_6B28)), 0x41) {
        entity_delete(v, 1);
        return 0;
    }
    pp.wrapping_index(2).write(
        X87::from_f64_exact(vehicle_base_distance(v))
            .fadd_m(best)
            .to_f32(),
    );
    let radius = rd::<f32>(
        rd::<GPtr<u8>>(model_info(i32::from(Vehicle::from(v).model_index().read() as i16)), 0x14),
        0x24,
    );
    if entity_get_is_on_screen(target.into()) == 0 && camera_is_sphere_visible(g::<u8>(THE_CAMERA), pp.cast::<u8>(), radius) != 0
    {
        entity_delete(v, 1);
        return 0;
    }
    if colliding(pp, radius) != 0 {
        entity_delete(v, 1);
        return 0;
    }
    let speed = target.auto_pilot().cruise_speed().read();
    target.info().status().set(3);
    target.auto_pilot().car_driving_style().write(2);
    let ns = ftol32(xi(i32::from(speed)).fadd_m(10.0)) as u8;
    target.vehicle_flags2().byte_insert(VehicleFlags2::MAD_DRIVER);
    target.auto_pilot().cruise_speed().write(ns);
    let mut top = [0f32; 3];
    let t = get_top_direction(target.into(), GPtr::from_raw(top.as_mut_ptr()));
    let mut a = [0f32; 3];
    let a = GPtr::<u8>::cast::<f32>(vec_mul(GPtr::<f32>::cast::<u8>(GPtr::from_raw(a.as_mut_ptr())), t.cast::<u8>(), xi(i32::from(ns)).to_f32()));
    let mut b = [0f32; 3];
    let b = GPtr::<u8>::cast::<f32>(vec_mul(GPtr::<f32>::cast::<u8>(GPtr::from_raw(b.as_mut_ptr())), a.cast::<u8>(), f32::from_bits(0x3CA3_D70A)));
    for k in 0..3 {
        target
            .ptr().byte_add(0x44)
            .cast::<f32>()
            .wrapping_index(k)
            .write(b.wrapping_index(k).read());
    }
    set_up_driver_and_passengers_for_vehicle(target.into(), ped_type, 2, 1, 1, 0x63);
    matrix_assign(rd(v, 0x14), target.matrix().get().into());
    set_posn_v(v, pp);
    for k in 0..3 {
        let s = target.ptr().byte_add(0x44).cast::<u32>().wrapping_index(k).read();
        v.byte_add(0x44).cast::<u32>().wrapping_index(k).write(s);
    }
    wr::<u8>(v, 0x36, (rd::<u8>(v, 0x36) & 7) | 0x18);
    Vehicle::from(v).vehicle_flags2().byte_insert(VehicleFlags2::CREATED_AS_POLICE_VEHICLE);
    change_law_enforcer_state(v, 1);
    world_add(v);
    place_on_road(Vehicle::from(v), true);
    add_police_car_occupants(v, 1);
    let flag = |p: GPtr<u8>| wr::<u32>(p, 0x478, rd::<u32>(p, 0x478) | 0x800);
    flag(target.driver().get().into());
    let mut k = 0;
    while k < u32::from(target.max_passengers().read()) {
        let p = rd::<GPtr<u8>>(target.into(), 0x464 + 4 * k as isize);
        if !p.is_null() {
            flag(p);
        }
        k += 1;
    }
    drive_wander(Vehicle::from(v));
    let mut ev = [0u32; 8];
    let evp = GPtr::from_raw(ev.as_mut_ptr());
    event_acquaintance_ped_ctor(GPtr::<u8>::addr(evp.cast::<u8>()) as u32, GPtr::<u8>::addr(target.driver().get().into()) as u32);
    evp.write(0x0085_8E68);
    wr::<u16>(evp.cast(), 0xE, 0x451);
    let intel = rd::<GPtr<u8>>(GPtr::<u8>::from(Vehicle::from(v).driver().read()), 0x47C);
    event_group_add(intel.byte_add(0x68), evp.cast::<u8>(), 0);
    Vehicle::from(v).extended_removal_range().write(0xff);
    Vehicle::from(v).vehicle_flags2().byte_insert(VehicleFlags2::NEVER_USE_SMALLER_REMOVAL_RANGE);
    evp.write(0x0085_8E68);
    event_acquaintance_ped_dtor(evp);
    1
}

/// `CCarCtrl::CreateConvoy(CVehicle* lead, int32 pedType)` (0x42C740, SEH frame, AL), from the bytes: 2 cars, 3
/// when `ftol(rand16 / 32768 * 100) > 50` (rand 0x42C770); lead +0x45E = its +0x20 word. Car i (1-based k):
/// `GetNewVehicleDependingOnCarModel(lead model, 1)` placed `k * (2 * radius + 2.5)` behind the lead along its
/// forward axis (the z offset kept 80-bit, x / y stored f32), the ground z as in CreatePoliceChase (1e9 exactly
/// kept), then base distance + ground; deleted when anything collides. The first placed car also sets the lead
/// to status 3, +0x3B9 = 2 and move speed `speed * top * 0.02`. Each car copies the lead's matrix, move speed,
/// status, cruise speed, +0x3B9 / +0x3BA / +0x20 / +0x45E, +0x42B |= 8, added, on the road (bike or type 0),
/// `SetUpDriverAndPassengersForVehicle(car, pedType, 0, 1, 0, 99)`, a wander task, speed multiplier `lead - i`
/// (0 when negative, `jp` test), and +0x41C = the previous car (registered reference). Returns whether one was
/// made.
#[hook(addr = 0x42C740, conv = cdecl, name = "CCarCtrl::CreateConvoy", expect = "6A FF 68 9E 74 83 00 64",
       route = "split", hazards = "heap-writes",
       note = "script command; creates 2-3 cars with drivers")]
pub fn create_convoy(lead: Vehicle, ped_type: i32) -> u8 {
    let mut made = 0u8;
    let mut prev = lead;
    let r = rand_at(0x42C770);
    let n = ftol32(rand_frac(r).fmul_m(100.0));
    let radius = rd::<f32>(
        rd::<GPtr<u8>>(model_info(i32::from(lead.model_index().read() as i16)), 0x14),
        0x24,
    );
    lead.forced_random_route_seed().write((lead.random_seed().read()) as i16);
    let count = i32::from(n > 0x32) + 2;
    for i in 0..count {
        let v = Vehicle::from(get_new_vehicle_depending_on_car_model(i32::from(lead.model_index().read() as i16), 1));
        if v.is_null() {
            continue;
        }
        let m = lead.matrix().get();
        let k = xi(i + 1);
        let kz = k.fmul_m(m.forward().z().read());
        let ky = k.fmul_m(m.forward().y().read()).to_f32();
        let kx = k.fmul_m(m.forward().x().read()).to_f32();
        let s = x(radius).fadd(x(radius)).fadd_m(2.5).to_f32();
        let oz = kz.fmul_m(s);
        let oy = x(ky).fmul_m(s).to_f32();
        let ox = x(kx).fmul_m(s).to_f32();
        let lp: GPtr<f32> = if m.is_null() {
            lead.ptr().byte_add(4).cast()
        } else {
            m.ptr().byte_add(0x30).cast()
        };
        let mut pos = [
            x(lp.read()).fsub_m(ox).to_f32(),
            x(lp.wrapping_index(1).read()).fsub_m(oy).to_f32(),
            oz.fsubr_m(lp.wrapping_index(2).read()).to_f32(),
        ];
        let pp = GPtr::from_raw(pos.as_mut_ptr());
        let best = ground_z(pp);
        if !jne_mask(x(best), x(f32::from_bits(0x4E6E_6B28)), 0x41) {
            entity_delete(v.into(), 1);
            continue;
        }
        pp.wrapping_index(2).write(
            X87::from_f64_exact(vehicle_base_distance(v.into()))
                .fadd_m(best)
                .to_f32(),
        );
        if colliding(pp, radius) != 0 {
            entity_delete(v.into(), 1);
            continue;
        }
        if made == 0 {
            lead.info().status().set(3);
            let speed = xi(i32::from(lead.auto_pilot().cruise_speed().read())).to_f32();
            lead.auto_pilot().car_driving_style().write(2);
            let mut out = [0f32; 3];
            let t = get_top_direction(lead.into(), GPtr::from_raw(out.as_mut_ptr()));
            let c = f32::from_bits(0x3CA3_D70A);
            let mz = x(speed).fmul_m(t.wrapping_index(2).read());
            let my = x(speed).fmul_m(t.wrapping_index(1).read()).to_f32();
            let mx = x(speed).fmul_m(t.read()).to_f32();
            lead.move_speed().x().write(x(mx).fmul_m(c).to_f32());
            lead.move_speed().y().write(x(my).fmul_m(c).to_f32());
            lead.move_speed().z().write(mz.fmul_m(c).to_f32());
        }
        matrix_assign(v.matrix().get().into(), lead.matrix().get().into());
        let vm = v.matrix().get();
        if vm.is_null() {
            v.placement().posn().y().write(x(pos[1]).to_f32());
            v.placement().posn().x().write(pos[0]);
            v.placement().posn().z().write(x(pos[2]).to_f32());
        } else {
            vm.pos().x().write(pos[0]);
            v.matrix().get().pos().y().write(x(pos[1]).to_f32());
            v.matrix().get().pos().z().write(x(pos[2]).to_f32());
        }
        for k in 0..3 {
            let s = lead.ptr().byte_add(0x44).cast::<u32>().wrapping_index(k).read();
            v.ptr().byte_add(0x44).cast::<u32>().wrapping_index(k).write(s);
        }
        wr::<u8>(
            v.into(),
            0x36,
            v.info().kind().get() | (lead.info().status().get() << 3),
        );
        v.vehicle_flags().byte_insert(VehicleFlags::PART_OF_CONVOY);
        world_add(v.into());
        place_on_road(v, false);
        set_up_driver_and_passengers_for_vehicle(v.into(), ped_type, 0, 1, 0, 0x63);
        drive_wander(v);
        v.auto_pilot().cruise_speed().write(lead.auto_pilot().cruise_speed().read());
        let mult = xi(i).fsubr_m(lead.auto_pilot().speed().read());
        v.auto_pilot().speed().write(mult.to_f32());
        if !mult.fcom(X87::zero()).test_parity(5) {
            v.auto_pilot().speed().write(f32::from_bits(0));
        }
        v.auto_pilot().car_driving_style().write(lead.auto_pilot().car_driving_style().read());
        v.auto_pilot().car_mission().write(lead.auto_pilot().car_mission().read());
        v.random_seed().write(lead.random_seed().read());
        v.forced_random_route_seed().write((lead.forced_random_route_seed().read() as u16) as i16);
        v.auto_pilot().target_entity().set(prev);
        register_reference(prev.into(), v.ptr().byte_add(0x41C));
        prev = v;
        made = 1;
    }
    made
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_CREATE_POLICE_CHASE, HOOK_CREATE_CONVOY];
