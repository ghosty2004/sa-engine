//! Cars (`CAutomobile`), quad bikes and monster trucks: the leaf part (getters, door queries, taxi
//! lights, horn counter, suspension reset, wheel width, Teleport). Ported from the 1.0 US bytes;
//! gta-reversed `Automobile.cpp` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_core::view::View;
use sa_math::x87::X87;
use sa_world::views::HandlingFlags;

use crate::bike2::StackMatrix;
use crate::common::{b, entity_get_col_model, rd, vehicle_model_info, wr, x};
use crate::rdata::{ONE_AND_A_HALF_8710CC};
use sa_core::rdata::{HALF, ONE_AND_ONE_TENTH, ONE_AND_A_QUARTER, ZERO, THIRTEEN_TWENTIETHS, FOUR_FIFTHS};
use crate::views::{Automobile, AutomobileFlags, MonsterTruck, QuadBike};
use sa_core::bindings::matrix_attach;
use sa_world::bindings::{col_sphere_set, matrix_dtor};

pub use sa_world::bindings::world_add;
pub use sa_world::bindings::world_remove;
pub use sa_world::bindings::set_orientation;
orig! {
    /// virtual `CVehicle::IsDoorMissing(eDoors)` (vtable +0x98)
    pub fn v_is_door_missing(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x98 => unported;
    /// virtual `CVehicle::GetDooorAngleOpenRatio(eDoors)` (vtable +0x78), float in ST0
    pub fn v_get_door_angle_open_ratio(v: GPtr<u8>, d: u32) -> f64 = thiscall vslot 0x78 => unported;
    /// virtual `CVehicle::IsDoorReady(eDoors)` (vtable +0x80)
    pub fn v_is_door_ready(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x80 => unported;
    /// virtual `CVehicle::IsDoorFullyOpen(eDoors)` (vtable +0x88)
    pub fn v_is_door_fully_open(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x88 => unported;
    /// virtual `CVehicle::IsDoorClosed(eDoors)` (vtable +0x90)
    pub fn v_is_door_closed(v: GPtr<u8>, d: u32) -> u8 = thiscall vslot 0x90 => unported;
    /// virtual `CAutomobile::ResetSuspension()` (vtable +0x10C)
    pub fn v_reset_suspension(v: GPtr<u8>) = thiscall vslot 0x10C => unported;
}

sa_core::globals! {
    list GLOBALS;
    pub static ALL_TAXI_LIGHTS @ 0xC1BFD0: u8 = 0;
    /// A model's wheel width is this fraction of its wheel size.
    pub static WHEEL_SIZE_TO_WIDTH @ 0x87111C: f32 = f32::from_bits(0x3EB6_DB6E);
}

const DOOR_MISSING: u8 = 4;
const MODEL_STALLION: u16 = 0x1B7;
const MODEL_COMET: u16 = 0x1E0;
const MODEL_TRACTOR: u16 = 0x213;
const MODEL_COMBINE: u16 = 0x214;
const MODEL_KART: u16 = 0x23B;
const SURFACE_RUBBER: u32 = 0x43;

/// The wheel frames (`eCarNodes`).
const CAR_WHEEL_RF: usize = 2;
const CAR_WHEEL_RM: usize = 3;
const CAR_WHEEL_RB: usize = 4;
const CAR_WHEEL_LF: usize = 5;
const CAR_WHEEL_LM: usize = 6;
const CAR_WHEEL_LB: usize = 7;

const FRONT_WHEEL_WIDTH: HandlingFlags = HandlingFlags::WHEEL_F_NARROW2
    .union(HandlingFlags::WHEEL_F_NARROW)
    .union(HandlingFlags::WHEEL_F_WIDE)
    .union(HandlingFlags::WHEEL_F_WIDE2);
const REAR_WHEEL_WIDTH: HandlingFlags = HandlingFlags::WHEEL_R_NARROW2
    .union(HandlingFlags::WHEEL_R_NARROW)
    .union(HandlingFlags::WHEEL_R_WIDE)
    .union(HandlingFlags::WHEEL_R_WIDE2);

/// The `...U32` door-flag variants: components 8..11 are doors 3, 5, 2, 4 (byte table 0x6A63CC and its
/// copies), 18 is the constant case, others the default.
fn door_of_flag(flag: u32) -> Result<u32, bool> {
    match flag.wrapping_sub(8) {
        0 => Ok(3),
        1 => Ok(5),
        2 => Ok(2),
        3 => Ok(4),
        10 => Err(true),
        _ => Err(false),
    }
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A2460, conv = thiscall, name = "CAutomobile::ClearHeliOrientation", expect = "C7 81 54 09 00 00 00 00 80 BF", this = "CAutomobile")]
    pub fn clear_heli_orientation(self) {
        self.forced_orientation().write(-1.0);
    }

    /// The angle is copied as raw bits (the middle part is at 0x40765C).
    #[hook(addr = 0x6A2450, conv = thiscall, name = "CAutomobile::SetHeliOrientation", expect = "8B 44 24 04 90", this = "CAutomobile")]
    pub fn set_heli_orientation(self, angle: u32) {
        self.forced_orientation().write(f32::from_bits(angle));
    }

    #[hook(addr = 0x6A3850, conv = thiscall, name = "CAutomobile::IsRoomForPedToLeaveCar", expect = "B0 01 C2 08 00", this = "CAutomobile")]
    pub fn is_room_for_ped_to_leave_car(self, _door: u32, _offset: u32) -> u8 {
        1
    }

    #[hook(addr = 0x6A44C0, conv = thiscall, name = "CAutomobile::KnockPedOutCar", expect = "8B 44 24 0C C2 0C 00", this = "CAutomobile")]
    pub fn knock_ped_out_car(self, _weapon: u32, _door: u32, ped: GPtr<u8>) -> GPtr<u8> {
        ped
    }

    #[hook(addr = 0x6A62A0, conv = thiscall, name = "CAutomobile::GetNumContactWheels", expect = "0F B6 81 60 09 00 00", this = "CAutomobile")]
    pub fn get_num_contact_wheels(self) -> u32 {
        u32::from(self.num_contact_wheels().read())
    }

    #[hook(addr = 0x6A2F70, conv = thiscall, name = "CAutomobile::GetAllWheelsOffGround", expect = "8A 81 61 09 00 00", this = "CAutomobile")]
    pub fn get_all_wheels_off_ground(self) -> u8 {
        b(self.num_drive_wheels_on_ground().read() == 0)
    }

    #[hook(addr = 0x6A62B0, conv = thiscall, name = "CAutomobile::GetHeightAboveRoad", expect = "D9 81 98 08 00 00", this = "CAutomobile")]
    pub fn get_height_above_road(self) -> f32 {
        self.front_height_above_road().read()
    }

    #[hook(addr = 0x6A3760, conv = cdecl, name = "CAutomobile::SetAllTaxiLights", expect = "8A 44 24 04 A2 D0 BF C1 00")]
    pub fn set_all_taxi_lights(on: u32) {
        ALL_TAXI_LIGHTS.set(on as u8);
    }

    #[hook(addr = 0x6A3740, conv = thiscall, name = "CAutomobile::SetTaxiLight", expect = "8A 81 68 08 00 00", this = "CAutomobile")]
    pub fn set_taxi_light(self, on: u32) {
        let mut flags = self.automobile_flags().read();
        flags.set(AutomobileFlags::TAXI_LIGHT, on as u8 & 1 != 0);
        self.automobile_flags().write(flags);
    }

    /// No range check.
    #[hook(addr = 0x6A2250, conv = thiscall, name = "CAutomobile::IsComponentPresent", expect = "8B 44 24 04 8B 94 81 48 06 00 00", this = "CAutomobile")]
    pub fn is_component_present(self, component: i32) -> u8 {
        b(!self.car_nodes().at(component as usize).read().is_none())
    }

    #[hook(addr = 0x6A29A0, conv = thiscall, name = "CAutomobile::ReduceHornCounter", expect = "8B 81 14 05 00 00", this = "CAutomobile")]
    pub fn reduce_horn_counter(self) {
        let count = self.horn_counter().read();
        if count != 0 {
            self.horn_counter().write(count - 1);
        }
    }

    #[hook(addr = 0x6A3030, conv = thiscall, name = "CAutomobile::RemoveRefsToVehicle", expect = "8B 54 24 04 8D 81 E8 08 00 00", this = "CAutomobile")]
    pub fn remove_refs_to_vehicle(self, entity: GPtr<u8>) {
        for slot in self.wheel_collision_entity().iter() {
            if slot.read() == entity {
                slot.write(None);
            }
        }
    }

    /// The four stores per wheel in this order.
    #[hook(addr = 0x6A2AE0, conv = thiscall, name = "CAutomobile::ResetSuspension", expect = "8D 81 F4 07 00 00", this = "CAutomobile")]
    pub fn reset_suspension(self) {
        for wheel in 0..4 {
            self.wheels_suspension_compression().at(wheel).write(1.0);
            self.wheel_counts().at(wheel).write(0.0);
            self.wheel_rotation().at(wheel).write(0.0);
            self.wheel_states().at(wheel).write(0);
        }
    }

    /// ST0 passed through.
    #[hook(addr = 0x6A2270, conv = thiscall, name = "CAutomobile::GetDooorAngleOpenRatio", expect = "8B 44 24 04 8D 84 40 B7 00 00 00", this = "CAutomobile")]
    pub fn get_door_angle_open_ratio(self, door: u32) -> X87 {
        self.doors().at(door as usize).get_angle_open_ratio()
    }

    /// `setne al` over the door's answer.
    #[hook(addr = 0x6A2310, conv = thiscall, name = "CAutomobile::IsDoorClosed", expect = "8B 44 24 04 8D 84 40 B7 00 00 00", this = "CAutomobile")]
    pub fn is_door_closed(self, door: u32) -> u8 {
        b(self.doors().at(door as usize).is_closed() != 0)
    }

    /// Compares AL only.
    #[hook(addr = 0x6A2330, conv = thiscall, name = "CAutomobile::IsDoorMissing", expect = "8B 44 24 04 50", this = "CAutomobile")]
    pub fn is_door_missing(self, door: u32) -> u8 {
        b(self.damage_manager().get_door_status(door as i32) as u8 == DOOR_MISSING)
    }

    /// Closed, or missing (through the virtual call).
    #[hook(addr = 0x6A2290, conv = thiscall, name = "CAutomobile::IsDoorReady", expect = "56 57 8B 7C 24 0C", this = "CAutomobile")]
    pub fn is_door_ready(self, door: u32) -> u8 {
        if self.doors().at(door as usize).is_closed() != 0 {
            return 1;
        }
        if v_is_door_missing(self.into(), door) != 0 { 1 } else { 0 }
    }

    /// Fully open, or missing (through the virtual call).
    #[hook(addr = 0x6A22D0, conv = thiscall, name = "CAutomobile::IsDoorFullyOpen", expect = "56 57 8B 7C 24 0C", this = "CAutomobile")]
    pub fn is_door_fully_open(self, door: u32) -> u8 {
        if self.doors().at(door as usize).is_fully_open() != 0 {
            return 1;
        }
        if v_is_door_missing(self.into(), door) != 0 { 1 } else { 0 }
    }

    /// A tail call of the virtual `IsDoorReady`; flag 18 is true, others false.
    #[hook(addr = 0x6A6350, conv = thiscall, name = "CAutomobile::IsDoorReadyU32", expect = "8B 54 24 04 83 C2 F8", this = "CAutomobile")]
    pub fn is_door_ready_u32(self, flag: u32) -> u8 {
        match door_of_flag(flag) {
            Ok(door) => v_is_door_ready(self.into(), door),
            Err(c) => b(c),
        }
    }

    #[hook(addr = 0x6A63E0, conv = thiscall, name = "CAutomobile::IsDoorFullyOpenU32", expect = "8B 54 24 04 83 C2 F8", this = "CAutomobile")]
    pub fn is_door_fully_open_u32(self, flag: u32) -> u8 {
        match door_of_flag(flag) {
            Ok(door) => v_is_door_fully_open(self.into(), door),
            Err(_) => 0,
        }
    }

    #[hook(addr = 0x6A6470, conv = thiscall, name = "CAutomobile::IsDoorClosedU32", expect = "8B 54 24 04 83 C2 F8", this = "CAutomobile")]
    pub fn is_door_closed_u32(self, flag: u32) -> u8 {
        match door_of_flag(flag) {
            Ok(door) => v_is_door_closed(self.into(), door),
            Err(_) => 0,
        }
    }

    #[hook(addr = 0x6A6500, conv = thiscall, name = "CAutomobile::IsDoorMissingU32", expect = "8B 54 24 04 83 C2 F8", this = "CAutomobile")]
    pub fn is_door_missing_u32(self, flag: u32) -> u8 {
        match door_of_flag(flag) {
            Ok(door) => v_is_door_missing(self.into(), door),
            Err(c) => b(c),
        }
    }

    #[hook(addr = 0x6A62C0, conv = thiscall, name = "CAutomobile::GetDooorAngleOpenRatioU32", expect = "8B 44 24 04 D9 05 50 8B 85 00", this = "CAutomobile")]
    pub fn get_door_angle_open_ratio_u32(self, flag: u32) -> X87 {
        match door_of_flag(flag) {
            Ok(door) => X87::from_f64_exact(v_get_door_angle_open_ratio(self.into(), door)),
            Err(_) => x(ZERO.get()),
        }
    }

    /// A Comet or Stallion with both extras.
    #[hook(addr = 0x6A2350, conv = thiscall, name = "CAutomobile::IsOpenTopCar", expect = "66 8B 41 22 66 3D E0 01", this = "CAutomobile")]
    pub fn is_open_top_car(self) -> u8 {
        let model = self.model_index().read();
        let extras = self.extras().at(0).read() != 0 && self.extras().at(1).read() != 0;
        b((model == MODEL_COMET || model == MODEL_STALLION) && extras)
    }

    /// The model's front or rear wheel size scaled to a width, then by the first narrow / wide wheel flag
    /// of that axle and by 1.5 for the kart. Left in ST0.
    #[hook(addr = 0x6A6090, conv = thiscall, name = "CAutomobile::FindWheelWidth", expect = "8A 54 24 04 84 D2", this = "CAutomobile")]
    pub fn find_wheel_width(self, rear: u32) -> X87 {
        let rear = rear as u8 != 0;
        let model = self.model_index().read() as i16;
        let info = vehicle_model_info(i32::from(model));
        let size = if rear { info.wheel_size_rear() } else { info.wheel_size_front() };
        let mut width = x(size.read()).fmul_m(WHEEL_SIZE_TO_WIDTH.get());
        let flags = self.handling_flags().read();
        let factor = |narrow2, narrow, wide, wide2| {
            if flags.contains(narrow2) {
                Some(THIRTEEN_TWENTIETHS.get())
            } else if flags.contains(narrow) {
                Some(FOUR_FIFTHS.get())
            } else if flags.contains(wide) {
                Some(ONE_AND_ONE_TENTH.get())
            } else if flags.contains(wide2) {
                Some(ONE_AND_A_QUARTER.get())
            } else {
                None
            }
        };
        let f = if rear {
            if flags.intersects(REAR_WHEEL_WIDTH) {
                factor(HandlingFlags::WHEEL_R_NARROW2, HandlingFlags::WHEEL_R_NARROW, HandlingFlags::WHEEL_R_WIDE, HandlingFlags::WHEEL_R_WIDE2)
            } else {
                None
            }
        } else if flags.intersects(FRONT_WHEEL_WIDTH) {
            factor(HandlingFlags::WHEEL_F_NARROW2, HandlingFlags::WHEEL_F_NARROW, HandlingFlags::WHEEL_F_WIDE, HandlingFlags::WHEEL_F_WIDE2)
        } else {
            None
        };
        if let Some(f) = f {
            width = width.fmul_m(f);
        }
        if model as u16 == MODEL_KART {
            width = width.fmul_m(ONE_AND_A_HALF_8710CC.get());
        }
        width
    }

    /// The middle part is at 0x40A498.
    #[hook(addr = 0x6A3580, conv = thiscall, name = "CAutomobile::FixTyre", expect = "8B 44 24 04 6A 00", this = "CAutomobile")]
    pub fn fix_tyre(self, wheel: u32) {
        self.damage_manager().set_wheel_status(wheel as i32, 0);
    }

    /// The position is copied as raw bits. The original zeroes its own argument slots on the way;
    /// callers do not reuse them.
    #[hook(addr = 0x6A9CA0, conv = thiscall, name = "CAutomobile::Teleport", expect = "56 8B F1 56 E8 D7 95 EB FF", this = "CAutomobile")]
    pub fn teleport(self, px: u32, py: u32, pz: u32, reset_rotation: u32) {
        world_remove(self.into());
        if let Some(matrix) = self.matrix().read() {
            matrix.pos().x().write(f32::from_bits(px));
            self.matrix().get().pos().y().write(f32::from_bits(py));
            self.matrix().get().pos().z().write(f32::from_bits(pz));
        } else {
            let pos = self.placement().posn();
            pos.x().write(f32::from_bits(px));
            pos.y().write(f32::from_bits(py));
            pos.z().write(f32::from_bits(pz));
        }
        if reset_rotation as u8 != 0 {
            set_orientation(self.into(), 0.0, 0.0, 0.0);
        }
        for speed in [self.move_speed(), self.turn_speed()] {
            speed.x().write(0.0);
            speed.y().write(0.0);
            speed.z().write(0.0);
        }
        v_reset_suspension(self.into());
        world_add(self.into());
    }

    /// The tractor, combine and kart have none (false); otherwise the wheel model takes the car's bounding
    /// sphere and box and one rubber sphere per wheel frame, centred on the frame, with half the model's
    /// wheel size as radius (the middle pair only when both middle frames exist). `GetColModel` runs before
    /// the model test, the collision data pointer is read before it, the sphere is copied before the box.
    /// The collision model and data have no views yet.
    #[hook(addr = 0x6A3060, conv = thiscall, name = "CAutomobile::SetUpWheelColModel", expect = "6A FF 68 E8 7E 84 00",
           this = "CAutomobile", unverified = "frontier2-6-r", route = "L2", hazards = "heap-writes",
           note = "pistol shot at a car (CWorld::ProcessLineOfSight with car tyres)")]
    pub fn set_up_wheel_col_model(self, wheel_col: GPtr<u8>) -> u8 {
        let info = vehicle_model_info(i32::from(self.model_index().read() as i16));
        let col_model = entity_get_col_model(self.into());
        let model = self.model_index().read();
        let col_data = rd::<GPtr<u8>>(wheel_col, 0x2C);
        if model == MODEL_TRACTOR || model == MODEL_COMBINE || model == MODEL_KART {
            return 0;
        }
        for k in 0..4 {
            wr::<u32>(wheel_col, 0x18 + 4 * k, rd::<u32>(col_model, 0x18 + 4 * k));
        }
        for k in 0..6 {
            wr::<u32>(wheel_col, 4 * k, rd::<u32>(col_model, 4 * k));
        }
        let mut mat = StackMatrix::new();
        let mp = mat.ptr();
        let spheres = rd::<GPtr<u8>>(col_data, 8);
        let nodes = self.car_nodes();
        let wheel = |i: isize, node: usize, rear: bool, piece: u32| {
            // the frame's modelling matrix
            matrix_attach(mp, nodes.at(node).get().modelling().ptr(), 0);
            let size = if rear { info.wheel_size_rear() } else { info.wheel_size_front() };
            let radius = x(size.read()).fmul_m(HALF.get()).to_f32();
            col_sphere_set(spheres.byte_add(0x14 * i), radius.to_bits(), mp.byte_add(0x30).cast(), SURFACE_RUBBER, piece, 0xFF);
        };
        wheel(0, CAR_WHEEL_LF, false, 0xD);
        wheel(1, CAR_WHEEL_LB, true, 0xF);
        wheel(2, CAR_WHEEL_RF, false, 0xE);
        wheel(3, CAR_WHEEL_RB, true, 0x10);
        if !nodes.at(CAR_WHEEL_LM).read().is_none() && !nodes.at(CAR_WHEEL_RM).read().is_none() {
            wheel(4, CAR_WHEEL_LM, true, 0xF);
            wheel(5, CAR_WHEEL_RM, true, 0x10);
            wr::<u16>(col_data, 0, 6);
        } else {
            wr::<u16>(col_data, 0, 4);
        }
        matrix_dtor(mp);
        1
    }
}

#[hook]
impl QuadBike {
    #[hook(addr = 0x6CDC90, conv = thiscall, name = "CQuadBike::GetRideAnimData", expect = "8D 81 8C 09 00 00", this = "CQuadBike")]
    pub fn get_ride_anim_data(self) -> GPtr<u8> {
        self.ride_anim_data().ptr()
    }
}

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C7D20, conv = thiscall, name = "CMonsterTruck::SetUpWheelColModel", expect = "32 C0 C2 04 00", this = "CMonsterTruck")]
    pub fn set_up_wheel_col_model(self, _col: u32) -> u8 {
        0
    }

    #[hook(addr = 0x6C7D30, conv = thiscall, name = "CMonsterTruck::BurstTyre", expect = "32 C0 C2 08 00", this = "CMonsterTruck")]
    pub fn burst_tyre(self, _tyre: u32, _effects: u32) -> u8 {
        0
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_SET_UP_WHEEL_COL_MODEL,
    HOOK_AUTOMOBILE_CLEAR_HELI_ORIENTATION,
    HOOK_AUTOMOBILE_SET_HELI_ORIENTATION,
    HOOK_AUTOMOBILE_IS_ROOM_FOR_PED_TO_LEAVE_CAR,
    HOOK_AUTOMOBILE_KNOCK_PED_OUT_CAR,
    HOOK_AUTOMOBILE_GET_NUM_CONTACT_WHEELS,
    HOOK_AUTOMOBILE_GET_ALL_WHEELS_OFF_GROUND,
    HOOK_AUTOMOBILE_GET_HEIGHT_ABOVE_ROAD,
    HOOK_AUTOMOBILE_SET_ALL_TAXI_LIGHTS,
    HOOK_AUTOMOBILE_SET_TAXI_LIGHT,
    HOOK_AUTOMOBILE_IS_COMPONENT_PRESENT,
    HOOK_AUTOMOBILE_REDUCE_HORN_COUNTER,
    HOOK_AUTOMOBILE_REMOVE_REFS_TO_VEHICLE,
    HOOK_AUTOMOBILE_RESET_SUSPENSION,
    HOOK_AUTOMOBILE_GET_DOOR_ANGLE_OPEN_RATIO,
    HOOK_AUTOMOBILE_IS_DOOR_CLOSED,
    HOOK_AUTOMOBILE_IS_DOOR_MISSING,
    HOOK_AUTOMOBILE_IS_DOOR_READY,
    HOOK_AUTOMOBILE_IS_DOOR_FULLY_OPEN,
    HOOK_AUTOMOBILE_IS_DOOR_READY_U32,
    HOOK_AUTOMOBILE_IS_DOOR_FULLY_OPEN_U32,
    HOOK_AUTOMOBILE_IS_DOOR_CLOSED_U32,
    HOOK_AUTOMOBILE_IS_DOOR_MISSING_U32,
    HOOK_AUTOMOBILE_GET_DOOR_ANGLE_OPEN_RATIO_U32,
    HOOK_AUTOMOBILE_IS_OPEN_TOP_CAR,
    HOOK_AUTOMOBILE_FIND_WHEEL_WIDTH,
    HOOK_AUTOMOBILE_FIX_TYRE,
    HOOK_AUTOMOBILE_TELEPORT,
    HOOK_QUAD_BIKE_GET_RIDE_ANIM_DATA,
    HOOK_MONSTER_TRUCK_SET_UP_WHEEL_COL_MODEL,
    HOOK_MONSTER_TRUCK_BURST_TYRE,
];
