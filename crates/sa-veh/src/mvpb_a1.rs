//! Vehicle functions on the MVP call path. Ported from
//! the 1.0 US bytes; gta-reversed and docs/re/specs/VEH as reading aids. Where they differ, the bytes
//! win.

use crate::views::HandlingData;
use sa_world::views::HandlingFlags;
use crate::rdata::{MINUS_ONE_THOUSAND_SEVENTY_THREE, MINUS_SIX_HUNDRED_SEVENTY_FIVE};
use sa_core::rdata::{FIFTY, FIVE_HUNDRED, FORTY, HALF, MINUS_HALF, ONE, ONE_OVER_500};
use sa_core::view::View;
use sa_world::views::Ped;
use crate::views::{Automobile, Train};
use sa_core::views::Physical;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;

use crate::common::{f32_of, g, model_info, rand_at, rd, wr, x};

use crate::bindings::audio_set_radio_bass_setting;
use sa_core::bindings::task_new;
use sa_world::bindings::add_ped_in_car;
use sa_world::bindings::car_drive_ctor;
use sa_world::bindings::get_ped_flag as ped_type_get_ped_flag;
use sa_world::bindings::set_ped_in_as_driver_ctor as set_in_as_driver_ctor;
use sa_world::bindings::set_ped_in_as_driver_dtor as set_in_as_driver_dtor;
use sa_world::bindings::set_ped_in_as_driver_process_ped as set_in_as_driver_process_ped;
use sa_world::bindings::set_ped_in_as_passenger_ctor as set_in_as_passenger_ctor;
use sa_world::bindings::set_ped_in_as_passenger_dtor as set_in_as_passenger_dtor;
use sa_world::bindings::set_ped_in_as_passenger_process_ped as set_in_as_passenger_process_ped;
use sa_world::bindings::tm_set_task;
use sa_stream::bindings::find_other_upgrade;
use sa_world::bindings::car_drive_wander_ctor;
use crate::bindings::car_enter_exit_compute_passenger_index_from_car_door as compute_passenger_index_from_car_door;
use crate::bindings::get_replacement_upgrade;
use sa_world::bindings::get_upgrade;
use sa_world::bindings::nitrous_control;
use sa_world::bindings::ped_say;
use sa_pop::bindings::population_remove_ped as remove_ped;
use sa_world::bindings::set_as_acquaintance as acquaintance_set;
use crate::bindings::vehicle_remove_passenger as remove_passenger;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_core::timer::TIME_STEP;
use sa_world::views::VehicleFlags2;
orig! {
    fn add_replacement_upgrade(v: GPtr<u8>, model: i32, node: u32) = thiscall 0x6D3830 => crate::frontier_b2_veh::vehicle_add_replacement_upgrade;
    fn add_upgrade(v: GPtr<u8>, model: i32, node: u32) = thiscall 0x6DFA20 => unported;
    fn set_vehicle_upgrade_flags_call(v: GPtr<u8>, model: i32, kind: u32, out: GPtr<i32>) -> u8 = thiscall 0x6D30E0 => set_vehicle_upgrade_flags;
    fn has_car_stopped_because_of_light_call(a: GPtr<u8>) -> u8 = thiscall 0x44D520 => crate::views::Automobile::has_car_stopped_because_of_light_port;
    fn play_car_horn_virtual(v: GPtr<u8>) = thiscall vslot 0xD8 => unported;
    pub(crate) fn flying_control(v: GPtr<u8>, model: u32, a: f32, b: f32, c: f32, d: f32) = thiscall 0x6D85F0 => crate::flying_control::vehicle_flying_control;
}

use sa_world::world::common::task_manager;
use crate::views::TrainFlags;
use sa_world::views::AutoPilotCarCtrlFlags;
use sa_stream::modelinfo::vehicle::LINKED_UPGRADES;
use crate::train2::TOTAL_TRACK_LENGTH;

fn set_respect(of: GPtr<u8>, with: GPtr<u8>) {
    if rd::<u8>(of, 0x484) != 2 {
        let bits = ped_type_get_ped_flag(rd::<u32>(with, 0x598) as i32);
        acquaintance_set(of.byte_add(0x4E0), 0, bits);
    }
}

/// As driver: a stack `CTaskSimpleCarSetPedInAsDriver(veh, null)` with the warp flag (+0x18) set is
/// run on the ped and destroyed, then a new `CTaskComplexCarDriveWander(veh, (int8) veh+0x3B9,
/// (float) (uint8) veh+0x3D0)` gets byte +0x1C = 1 (written even when the allocation failed, as
/// compiled) and becomes the primary task (slot 3). As passenger: the passenger index is computed
/// first; a stack `CTaskSimpleCarSetPedInAsPassenger(veh, door, null)` with the warp flag (+0x1C)
/// is run; for a bike (+0x590 == 9) a new `CTaskComplexCarDrive(veh)` with +0x1C = 0 becomes the
/// primary task; then the mutual respect acquaintance with the driver (+0x460) and with the
/// passengers +0x464[0..index] (each direction skipped for mission peds); the stack task is
/// destroyed last.
#[hook(addr = 0x650280, conv = cdecl, name = "CCarEnterExit::SetPedInCarDirect", expect = "90 E9 6C 65 DB FF",
       route = "L2", hazards = "heap-writes,entry-protection-read",
       note = "the original stores the cruise speed into its own bool argument slot (esp+0x10) before the fild; the port does not")]
pub fn set_ped_in_car_direct(ped: GPtr<u8>, veh: GPtr<u8>, door: i32, as_driver: u8) -> u8 {
    let vehicle = Vehicle::from(veh);
    if as_driver != 0 {
        let mut task = [0u32; 8];
        let t = GPtr::from_raw(task.as_mut_ptr()).cast::<u8>();
        set_in_as_driver_ctor(t, veh, GPtr::NULL);
        wr::<u8>(t, 0x18, 1);
        set_in_as_driver_process_ped(t, ped);
        let mut wander = task_new(0x24);
        if !wander.is_null() {
            let speed = vehicle.auto_pilot().cruise_speed().read() as f32;
            let style = vehicle.auto_pilot().car_driving_style().read() as i8 as i32;
            wander = car_drive_wander_ctor(wander, veh, style as u32, speed);
        }
        wr::<u8>(wander, 0x1C, 1);
        tm_set_task(task_manager(ped.into()), wander, 3, 0);
        set_in_as_driver_dtor(t);
        return 1;
    }
    let index = compute_passenger_index_from_car_door(veh, (door as u32) as i32);
    let mut task = [0u32; 8];
    let t = GPtr::from_raw(task.as_mut_ptr()).cast::<u8>();
    set_in_as_passenger_ctor(t, veh, door as u32, GPtr::NULL);
    wr::<u8>(t, 0x1C, 1);
    set_in_as_passenger_process_ped(t, ped);
    if vehicle.kind().raw().read() as u32 == 9 {
        let mut drive = task_new(0x24);
        if !drive.is_null() {
            drive = car_drive_ctor(drive, veh);
        }
        wr::<u8>(drive, 0x1C, 0);
        tm_set_task(task_manager(ped.into()), drive, 3, 0);
    }
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if !driver.is_null() {
        set_respect(ped, driver);
    }
    let driver = GPtr::<u8>::from(vehicle.driver().read());
    if !driver.is_null() {
        set_respect(driver, ped);
    }
    let mut i = 0;
    while i < index {
        let other = rd::<GPtr<u8>>(veh, 0x464 + 4 * i as isize);
        if !other.is_null() {
            set_respect(ped, other);
            set_respect(other, ped);
        }
        i += 1;
    }
    set_in_as_passenger_dtor(t);
    1
}

/// Copies the two stack vectors into a local and re-pushes them to
/// `CPhysical::ApplyTurnForce(force, point)` with the same `this`.
#[hook(addr = 0x65DA70, conv = thiscall, name = "FUN_0065da70", this = "CPhysical", expect = "83 EC 18 8B 44 24 28",
       route = "L2", hazards = "none", note = "UNK-game (a CPhysical helper) kept in sa-veh; callers include CVehicle::AddPassenger")]
pub fn physical_apply_turn_force_copy(this: Physical, force: CVector, point: CVector) {
    apply_turn_force(this.into(), force, point);
}

/// Else `CPopulation::AddPedInCar(this, false, gang, seat, male, criminal)`; the new ped is kept as
/// is when its ped type (+0x598) is 6, 7..=16, 18 or 19, or 20 with gang in 14..=23. Otherwise,
/// when the driver (+0x460) has the same model (+0x22, sign-extended) it is removed
/// (`RemovePassenger` + `CPopulation:: RemovePed`) and null returned; else the passengers before
/// `seat` are scanned and the first one (non-null, not the ped) with the same model removes the new
/// ped the same way (the scan goes on with a null ped).
#[hook(addr = 0x6D1AA0, conv = thiscall, name = "CVehicle::SetupPassenger", this = "CVehicle", expect = "55 8B 6C 24 08 56 57",
       route = "L2", hazards = "heap-writes",
       note = "the original stores the new ped's model index into its own seat argument slot (entry esp+4); the port does not")]
pub fn setup_passenger(this: Vehicle, seat: i32, gang: i32, male: u8, criminal: u8) -> GPtr<u8> {
    let existing = rd::<GPtr<u8>>(this.ptr(), 0x464 + 4 * seat as isize);
    if !existing.is_null() {
        return existing;
    }
    let mi = this.model_index().read();
    if (mi == 0x1A4 || mi == 0x1B6 || mi == 0x199) && seat == 0 {
        remove_passenger(this, GPtr::<u8>::from(this.passengers().at(0).read()));
        return GPtr::NULL;
    }
    let mut ped = add_ped_in_car(this.into(), 0, gang, seat as u32, male as u32, criminal as u32);
    let model = Ped::from(ped).model_index().read() as i16 as i32;
    let pt = Ped::from(ped).ped_type().read();
    if pt == 0x12 || pt == 0x13 || pt == 6 || (7..=0x10).contains(&pt) || (pt == 0x14 && (0xE..=0x17).contains(&gang)) {
        return ped;
    }
    let driver: Ped = this.driver().get();
    if !driver.is_null() && (driver.model_index().read() as i16) as i32 == model {
        remove_passenger(this, ped);
        remove_ped(ped);
        return GPtr::NULL;
    }
    let mut i = 0;
    while i < seat {
        let p = rd::<GPtr<u8>>(this.ptr(), 0x464 + 4 * i as isize);
        if !p.is_null() && !ped.is_null() && p != ped && rd::<i16>(p, 0x22) as i32 == model {
            remove_passenger(this, ped);
            remove_ped(ped);
            ped = GPtr::NULL;
        }
        i += 1;
    }
    ped
}

/// EAX = the entry index, or -1 when the count is 0 or nothing matches.
#[hook(addr = 0x6F2D30, conv = thiscall, name = "CSpecialPlateHandler::Find", this = "CSpecialPlateHandler", expect = "56 8B 74 24 0C C6 06 00",
       route = "L2", hazards = "none")]
pub fn special_plate_find(this: Physical, id: i32, out: GPtr<u8>) -> i32 {
    out.write(0);
    if this.last_collision_posn().y().read().to_bits() == 0 {
        return -1;
    }
    for i in 0..0xF {
        let e = this.ptr().byte_add(i as isize * 0x10);
        if rd::<i32>(e, 0) == id {
            let mut k = 0;
            loop {
                let c = rd::<u8>(e, 4 + k);
                wr::<u8>(out, k, c);
                k += 1;
                if c == 0 {
                    break;
                }
            }
            return i;
        }
    }
    -1
}

fn upgrade_node(mi: GPtr<u8>) -> (u32, bool) {
    let f = u32::from(rd::<u16>(mi, 0x12));
    ((f >> 10) & 0x1F, f & 0x100 != 0)
}

/// The entry's own argument slot is the "replaced upgrade" local (set to -1, then by
/// `SetVehicleUpgradeFlags`, or by `GetReplacementUpgrade`/`GetUpgrade`); its final value is
/// returned in EAX. Otherwise `GetUpgrade(node)` + `AddUpgrade(model, node)`.
#[hook(addr = 0x6E3290, conv = thiscall, name = "CVehicle::AddVehicleUpgrade", this = "CVehicle", expect = "53 8B 5C 24 08 56",
       route = "L2", hazards = "heap-writes",
       note = "the original keeps the replaced upgrade in its own argument slot (entry esp+4) and leaves it there; the port uses a local")]
pub fn add_vehicle_upgrade(this: Vehicle, model: i32) -> i32 {
    let mut replaced = [-1i32; 1];
    let rp = GPtr::from_raw(replaced.as_mut_ptr());
    let mi = model_info(model);
    let (node, _) = upgrade_node(mi);
    let mut upgrade = model;
    if set_vehicle_upgrade_flags_call(this.into(), model, node, rp) == 0 {
        let linked = find_other_upgrade(LINKED_UPGRADES.ptr().cast::<u8>(), model as i16) as u16 as i16 as i32;
        let (node, repl) = upgrade_node(mi);
        if repl {
            rp.write((get_replacement_upgrade(this.into(), node) as u32) as i32);
            add_replacement_upgrade(this.into(), model, node);
            if node == 2 {
                let own = model_info((this.model_index().read() as i16) as i32);
                this.wheel_scale().write(f32::from_bits(rd::<u32>(own, 0x40)));
                add_replacement_upgrade(this.into(), model, 5);
                add_replacement_upgrade(this.into(), model, 4);
                add_replacement_upgrade(this.into(), model, 7);
                if (this.sub_kind().read().into_raw() as u32) == 0 {
                    if model == i32::from(g::<u16>(0x8CD758).read()) {
                        this.handling_flags_int_value().write(((this.handling_flags_int_value().read() as u32) | 0x10_0000) as i32);
                    } else if !HandlingData::from(this.handling_data().read()).handling_flags().read().contains(HandlingFlags::OFFROAD_ABILITY) {
                        this.handling_flags_int_value().write(((this.handling_flags_int_value().read() as u32) & 0xFFEF_FFFF) as i32);
                    }
                }
            }
        } else {
            rp.write(get_upgrade(this.into(), node) as i32);
            add_upgrade(this.into(), model, node);
        }
        if linked != -1 {
            let (n2, r2) = upgrade_node(model_info(linked));
            if r2 {
                add_replacement_upgrade(this.into(), linked, n2);
            } else {
                add_upgrade(this.into(), linked, n2);
            }
        }
    }
    for i in 0..15 {
        let off = 0x43A + 2 * i;
        let slot = rd::<u16>(this.ptr(), off);
        let r = rp.read();
        if slot as i16 as i32 == r {
            wr::<u16>(this.ptr(), off, 0xFFFF);
            wr::<u16>(this.ptr(), off, upgrade as u16);
            upgrade = -1;
        } else if slot == 0xFFFF {
            wr::<u16>(this.ptr(), off, upgrade as u16);
            upgrade = -1;
        }
    }
    rp.read()
}

/// Node 15 (nitro) on an automobile (+0x590 == 0): the amount (2, 5 for MI 0x8CD764, 10 for MI
/// 0x8CD768; the original builds it in the low byte of its node argument slot and pushes that whole
/// dword) goes to `NitrousControl`, `replaced = MI 0x8CD760` when nitro bit 0x80000 was set;
/// returns whether the own vehicle struct's upgrade 15 parent (+0x2B0) is negative. Otherwise
/// false.
#[hook(addr = 0x6D30E0, conv = thiscall, name = "CVehicle::SetVehicleUpgradeFlags", this = "CVehicle", expect = "8B 44 24 08 83 F8 10 56",
       route = "L2", hazards = "heap-writes",
       note = "node 15: the original writes the nitro amount byte into its own node argument slot (entry esp+8); the port does not")]
pub fn set_vehicle_upgrade_flags(this: Vehicle, model: i32, node: u32, out: GPtr<i32>) -> u8 {
    match node {
        0x10 => {
            if (this.handling_flags_int_value().read() as u32) & 0x2_0000 != 0 {
                out.write(model);
            }
            this.handling_flags_int_value().write(((this.handling_flags_int_value().read() as u32) | 0x2_0000) as i32);
            this.fake_physics().write(0);
            this.move_speed().z().write(0.0);
            1
        }
        0x11 => {
            if rd::<u8>(this.ptr(), 0x1D3) != 0 || this.vehicle_flags2().byte_intersects(VehicleFlags2::UPGRADED_STEREO) {
                out.write(model);
                return 1;
            }
            let bass = rd::<u8>(this.ptr(), 0x1BE);
            if bass == 1 {
                return 1;
            }
            if bass == 0 {
                wr::<u8>(this.ptr(), 0x1BE, 1);
            } else if bass == 2 {
                wr::<u8>(this.ptr(), 0x1BE, 0);
            }
            audio_set_radio_bass_setting(g::<u8>(0xB6BC90), u32::from(rd::<u8>(this.ptr(), 0x1BE)));
            this.vehicle_flags2().byte_insert(VehicleFlags2::UPGRADED_STEREO);
            1
        }
        0xF if (this.kind().read().into_raw() as u32) == 0 => {
            let amount = if model == i32::from(g::<u16>(0x8CD764).read()) {
                5
            } else if model == i32::from(g::<u16>(0x8CD768).read()) {
                10
            } else {
                2
            };
            if (this.handling_flags_int_value().read() as u32) & 0x8_0000 != 0 {
                out.write(i32::from(g::<u16>(0x8CD760).read()));
            }
            nitrous_control(this.into(), (node & 0xFFFF_FF00) as i32 | amount);
            let mi = model_info((this.model_index().read() as i16) as i32);
            u8::from(rd::<i32>(rd::<GPtr<u8>>(mi, 0x5C), 0x2B0) < 0)
        }
        _ => 0,
    }
}

#[hook(addr = 0x6D1180, conv = thiscall, name = "CVehicle::CanBeDeleted", this = "CVehicle", expect = "8A 81 85 04 00 00",
       route = "L2", hazards = "none")]
pub fn can_be_deleted(this: Vehicle) -> u8 {
    if this.num_getting_in().read() != 0 || this.getting_out_flags().read() != 0 {
        return 0;
    }
    let ok = |p: GPtr<u8>| {
        if rd::<u8>(p, 0x484) == 2 {
            return false;
        }
        let st = rd::<u32>(p, 0x530);
        st == 0x32 || st == 0x37
    };
    let driver: Ped = this.driver().get();
    if !driver.is_null() && !ok(driver.into()) {
        return 0;
    }
    for i in 0..8 {
        let p = rd::<GPtr<u8>>(this.ptr(), 0x464 + 4 * i);
        if !p.is_null() && !ok(p) {
            return 0;
        }
    }
    match this.created_by().read() {
        2 | 4 => 0,
        _ => 1,
    }
}

#[hook]
impl Train {
    /// With `hi = total * 0.5`, `lo = total * -0.5` (x87 stack) and the direction bit (+0x5B8 bit
    /// 6), each of the 6 stations' `StationDist - railDistance (+0x5A8) ± 40` is wrapped into (lo,
    /// hi] by the track length (re-read), taken when ahead (> 0 forward; < 0 backward, negated) and
    /// below the minimum. Then `*out` = `(1 - (500 - min) * 0.002) * 50` when min < 500, else
    /// 100000; returns min < 5.
    #[hook(addr = 0x6F5BA0, conv = thiscall, name = "CTrain::FindMaximumSpeedToStopAtStations", this = "CTrain", expect = "51 57 8B 7C 24 0C",
           route = "L2", hazards = "none")]
    pub fn find_maximum_speed_to_stop_at_stations(self, out: GPtr<f32>) -> u8 {
        out.write(50.0);
        let mut min = 10000.0f32;
        if (self.track_id().read() as u8) != 0 {
            return 0;
        }
        let total = || TOTAL_TRACK_LENGTH.ptr().cast::<f32>().read();
        let hi = x(total()).fmul_m(HALF.get());
        let lo = x(total()).fmul_m(MINUS_HALF.get());
        let fwd = self.train_flags().byte_intersects(TrainFlags::CLOCKWISE_DIRECTION);
        for s in 0..6usize {
            let mut d = x(g::<f32>(0xC38034 + 4 * s).read()).fsub_m(self.current_rail_distance().read());
            d = if fwd { d.fadd_m(FORTY.get()) } else { d.fsub_m(FORTY.get()) };
            if !d.fcom(hi).test_any(0x41) {
                loop {
                    d = d.fsub_m(total());
                    if d.fcom(hi).test_any(0x41) {
                        break;
                    }
                }
            }
            while !d.fcom(lo).test_parity(0x05) {
                d = d.fadd_m(total());
            }
            let zero = x(0.0);
            let cand = if fwd {
                !d.fcom(zero).test_any(0x41)
            } else if !d.fcom(zero).test_parity(0x05) {
                d = d.fchs();
                true
            } else {
                false
            };
            if cand && !d.fcom(x(min)).test_parity(0x05) {
                min = f32_of(d);
            }
        }
        if !x(min).fcom(x(FIVE_HUNDRED.get())).test_parity(0x05) {
            out.write(f32_of(x(FIVE_HUNDRED.get()).fsub_m(min).fmul_m(ONE_OVER_500.get()).fsubr_m(ONE.get()).fmul_m(FIFTY.get())));
        } else {
            out.write(100000.0);
        }
        u8::from(!x(min).fcom(x(5.0)).test_parity(0x05))
    }
}

/// The camera position (`[0xB6F03C] + 0x30`, else 0xB6F02C) copied; true when `sqrt(dz² + dy² +
/// dx²)` (that order, x87) to (-1073, -675, 50) is < 200, or it lies strictly inside x (-2743,
/// -2626) y (1300, 2200) or x (-1668, -1122) y (541, 1118).
#[hook(addr = 0x6CCAA0, conv = cdecl, name = "CPlane::AreWeInNoPlaneZone", expect = "A1 3C F0 B6 00 83 EC 0C",
       route = "L2", hazards = "x87-transcendental")]
pub fn are_we_in_no_plane_zone() -> u8 {
    let cam = sa_world::world::common::cam_pos();
    let (px, py, pz) = (cam.read(), cam.wrapping_index(1).read(), cam.wrapping_index(2).read());
    let dx = x(px).fsub_m(MINUS_ONE_THOUSAND_SEVENTY_THREE.get());
    let dy = x(py).fsub_m(MINUS_SIX_HUNDRED_SEVENTY_FIVE.get());
    let dz = x(pz).fsub_m(FIFTY.get());
    let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
    if !d.fcom(x(200.0)).test_parity(0x05) {
        return 1;
    }
    let gt = |v: f32, c: f32| !x(v).fcom(x(c)).test_any(0x41);
    let lt = |v: f32, c: f32| !x(v).fcom(x(c)).test_parity(0x05);
    if gt(px, -2743.0) && lt(px, -2626.0) && gt(py, 1300.0) && lt(py, 2200.0) {
        return 1;
    }
    u8::from(gt(px, -1668.0) && lt(px, -1122.0) && gt(py, 541.0) && lt(py, 1118.0))
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A3770, conv = thiscall, name = "CAutomobile::PlayCarHorn", this = "CAutomobile", expect = "56 8B F1 66 8B 86 5C 04 00 00",
           route = "L2", hazards = "heap-writes,entry-protection-read")]
    pub fn play_car_horn(self) {
        let alarm = self.alarm_state().read();
        if alarm != 0 && alarm != 0xFFFF && self.info().status().get() != 5 {
            return;
        }
        if self.horn_counter().read() != 0 {
            return;
        }
        let t = self.car_horn_timer().read() as u8;
        if t != 0 {
            self.car_horn_timer().write((t - 1) as i8);
            return;
        }
        let timer = ((rand_at(0x6A37B5) as u8) & 0x7F).wrapping_sub(0x6A);
        self.car_horn_timer().write((timer) as i8);
        let r = timer & 7;
        let driver: Ped = self.driver().get();
        if r < 2 {
            self.horn_counter().write(0x2D);
        } else if r < 4 {
            if !driver.is_null() && self.auto_pilot().car_ctrl_flags().read().contains(AutoPilotCarCtrlFlags::HONK_AT_CAR) {
                ped_say(driver.into(), 0x16, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            }
            self.horn_counter().write(0x2D);
        } else if !driver.is_null() {
            ped_say(driver.into(), 0x16, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
        }
    }

    /// With honk-at-car/ped (+0x3DB & 3) and not `HasCarStoppedBecauseOfLight()`: the virtual
    /// `PlayCarHorn` (vtable +0xD8, tail jump).
    #[hook(addr = 0x6A3820, conv = thiscall, name = "CAutomobile::PlayHornIfNecessary", this = "CAutomobile", expect = "56 8B F1 F6 86 DB 03 00 00 03",
           route = "L2", hazards = "none")]
    pub fn play_horn_if_necessary(self) {
        if self.auto_pilot().car_ctrl_flags().read().bits() & 3 != 0 && has_car_stopped_because_of_light_call(self.into()) == 0 {
            play_car_horn_virtual(self.into());
        }
    }
}

fn path_nodes(area: u32) -> u32 {
    g::<u32>(0x96F854 + 4 * area as usize).read()
}

/// One link scan of `CAutomobile::HasCarStoppedBecauseOfLight`: over the links of node `addr`
/// (`{area, node}` dword), a link equal to `(want_area, want_node)` whose navi link's node has a
/// traffic light state (+0xC & 3) gives true.
fn link_has_light(addr: u32, want_area: impl Fn() -> u16, want_node: impl Fn() -> u16) -> bool {
    let area = addr & 0xFFFF;
    let node = |a: u32| path_nodes(a & 0xFFFF).wrapping_add((a >> 16).wrapping_mul(0x1C));
    if g::<u8>(node(addr) as usize + 0x18).read() & 0xF == 0 {
        return false;
    }
    let links = g::<u32>(0x96FA94 + 4 * area as usize).read();
    let mut i: i32 = 0;
    loop {
        let base = g::<i16>(node(addr) as usize + 0x10).read() as i32;
        let k = base.wrapping_add(i) as u32;
        let link = links.wrapping_add(k.wrapping_mul(4));
        if g::<u16>(link as usize).read() == want_area() && g::<u16>(link as usize + 2).read() == want_node() {
            let base = g::<i16>(node(addr) as usize + 0x10).read() as i32;
            let navi_links = g::<u32>(0x96FDF4 + 4 * area as usize).read();
            let k = base.wrapping_add(i) as u32;
            let nav = u32::from(g::<u16>(navi_links.wrapping_add(k.wrapping_mul(2)) as usize).read());
            let na = nav >> 10;
            if path_nodes(na) != 0 {
                let navi = g::<u32>(0x96F974 + 4 * na as usize).read();
                if g::<u8>(navi.wrapping_add((nav & 0x3FF) * 0xE) as usize + 0xC).read() & 3 != 0 {
                    return true;
                }
            }
        }
        i += 1;
        if i >= i32::from(g::<u8>(node(addr) as usize + 0x18).read() & 0xF) {
            return false;
        }
    }
}

#[hook]
impl Automobile {
    #[hook(addr = 0x44D520, conv = thiscall, name = "CAutomobile::HasCarStoppedBecauseOfLight", this = "CAutomobile", expect = "E9 9B 14 12 01",
           route = "L2", hazards = "none")]
    pub fn has_car_stopped_because_of_light(self) -> u8 {
        let st = self.info().status().get();
        if st != 2 && st != 3 {
            return 0;
        }
        let cur = rd::<u32>(self.ptr(), 0x390);
        if path_nodes(cur & 0xFFFF) == 0 || path_nodes(u32::from(self.auto_pilot().starting_route_node().area_id().read())) == 0 {
            return 0;
        }
        if link_has_light(cur, || self.auto_pilot().starting_route_node().area_id().read(), || self.auto_pilot().starting_route_node().node_id().read()) {
            return 1;
        }
        if self.auto_pilot().ending_route_node().area_id().read() == 0xFFFF {
            return 0;
        }
        let end = rd::<u32>(self.ptr(), 0x398);
        if path_nodes(end & 0xFFFF) == 0 {
            return 0;
        }
        let cur_area = self.auto_pilot().current_address().area_id().read();
        u8::from(link_has_light(end, || cur_area, || self.auto_pilot().current_address().node_id().read()))
    }

    /// For status 0, 8 or 3 (+0x36 >> 3) with the flying-cars cheat (0x969160), a moving car
    /// (`|moveSpeed|` > 0, x87 sqrt of x² + y² + z²) and `CTimer::ms_fTimeStep` > 0:
    /// `FlyingControl(3, -9999.99, -9999.99, -9999.99, -9999.99)`.
    #[hook(addr = 0x6A8500, conv = thiscall, name = "CAutomobile::ProcessFlyingCarStuff", this = "CAutomobile", expect = "8A 41 36 C0 E8 03 84 C0",
           route = "L2", hazards = "x87-transcendental")]
    pub fn process_flying_car_stuff(self) {
        let st = self.info().status().get();
        if st != 0 && st != 8 && st != 3 {
            return;
        }
        if g::<u8>(0x969160).read() == 0 {
            return;
        }
        let z = x(self.move_speed().z().read());
        let y = x(self.move_speed().y().read());
        let xx = x(self.move_speed().x().read());
        let m = xx.fmul(xx).fadd(y.fmul(y)).fadd(z.fmul(z)).fsqrt();
        if m.fcom(x(0.0)).test_any(0x41) {
            return;
        }
        if x(TIME_STEP.get()).fcom(x(0.0)).test_any(0x41) {
            return;
        }
        let v = f32::from_bits(0xC61C_3FF6);
        flying_control(self.into(), 3, v, v, v, v);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_SET_PED_IN_CAR_DIRECT,
    HOOK_PHYSICAL_APPLY_TURN_FORCE_COPY,
    HOOK_SETUP_PASSENGER,
    HOOK_SPECIAL_PLATE_FIND,
    HOOK_ADD_VEHICLE_UPGRADE,
    HOOK_SET_VEHICLE_UPGRADE_FLAGS,
    HOOK_CAN_BE_DELETED,
    HOOK_TRAIN_FIND_MAXIMUM_SPEED_TO_STOP_AT_STATIONS,
    HOOK_ARE_WE_IN_NO_PLANE_ZONE,
    HOOK_AUTOMOBILE_PLAY_CAR_HORN,
    HOOK_AUTOMOBILE_PLAY_HORN_IF_NECESSARY,
    HOOK_AUTOMOBILE_HAS_CAR_STOPPED_BECAUSE_OF_LIGHT,
    HOOK_AUTOMOBILE_PROCESS_FLYING_CAR_STUFF,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
