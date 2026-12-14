//! `CBike` (0x814 bytes) and `CBmx`: the leaf part (virtual overrides that return constants or one
//! field, horn counter, Fix, RemoveRefsToVehicle). Ported from the 1.0 US bytes; gta-reversed
//! `Bike.cpp` / `Bmx.cpp` as reading aids. `bool` results set only AL (callers test AL).

use sa_core::rdata::{HALF, SEVEN_HUNDREDTHS, THREE_TWENTIETHS};
use crate::views::{BikeFlags};
use sa_core::view::View;
use crate::views::{Bike};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{b, rd, wr, x};
use sa_core::bindings::rw_matrix_transform;
use sa_world::bindings::col_sphere_set;
use sa_world::views::VehicleFlags;
use sa_stream::views::ColModel;


orig! {
    pub fn v_play_car_horn(v: GPtr<u8>) = thiscall vslot 0xD8 => unported;
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B58A0, conv = thiscall, name = "CBike::GetNumContactWheels", expect = "0F B6 81 04 08 00 00", this = "CBike")]
    pub fn get_num_contact_wheels(self) -> u32 {
        u32::from(self.no_of_contact_wheels().read())
    }

    #[hook(addr = 0x6B6790, conv = thiscall, name = "CBike::GetAllWheelsOffGround", expect = "8A 81 05 08 00 00", this = "CBike")]
    pub fn get_all_wheels_off_ground(self) -> u8 {
        b(self.num_drive_wheels_on_ground().read() == 0)
    }

    #[hook(addr = 0x6B58B0, conv = thiscall, name = "CBike::GetHeightAboveRoad", expect = "D9 81 90 07 00 00", this = "CBike")]
    pub fn get_height_above_road(self) -> f32 {
        self.height_above_road().read()
    }

    #[hook(addr = 0x6B58C0, conv = thiscall, name = "CBike::GetRideAnimData", expect = "8D 81 40 06 00 00", this = "CBike")]
    pub fn get_ride_anim_data(self) -> GPtr<u8> {
        self.ptr().byte_add(0x640)
    }

    /// True (AL).
    #[hook(addr = 0x6B58E0, conv = thiscall, name = "CBike::IsDoorReady", expect = "B0 01 C2 04 00", this = "CBike")]
    pub fn is_door_ready(self, _a: u32) -> u8 {
        1
    }

    /// False (AL).
    #[hook(addr = 0x6B58F0, conv = thiscall, name = "CBike::IsDoorFullyOpen", expect = "32 C0 C2 04 00", this = "CBike")]
    pub fn is_door_fully_open(self, _a: u32) -> u8 {
        0
    }

    /// False (AL).
    #[hook(addr = 0x6B5900, conv = thiscall, name = "CBike::IsDoorClosed", expect = "32 C0 C2 04 00", this = "CBike")]
    pub fn is_door_closed(self, _a: u32) -> u8 {
        0
    }

    /// True (AL).
    #[hook(addr = 0x6B5910, conv = thiscall, name = "CBike::IsDoorMissing", expect = "B0 01 C2 04 00", this = "CBike")]
    pub fn is_door_missing(self, _a: u32) -> u8 {
        1
    }

    /// True (AL).
    #[hook(addr = 0x6B5920, conv = thiscall, name = "CBike::IsDoorReadyU32", expect = "B0 01 C2 04 00", this = "CBike")]
    pub fn is_door_ready_u32(self, _a: u32) -> u8 {
        1
    }

    /// False (AL).
    #[hook(addr = 0x6B5930, conv = thiscall, name = "CBike::IsDoorFullyOpenU32", expect = "32 C0 C2 04 00", this = "CBike")]
    pub fn is_door_fully_open_u32(self, _a: u32) -> u8 {
        0
    }

    /// False (AL).
    #[hook(addr = 0x6B5940, conv = thiscall, name = "CBike::IsDoorClosedU32", expect = "32 C0 C2 04 00", this = "CBike")]
    pub fn is_door_closed_u32(self, _a: u32) -> u8 {
        0
    }

    /// True (AL).
    #[hook(addr = 0x6B5950, conv = thiscall, name = "CBike::IsDoorMissingU32", expect = "B0 01 C2 04 00", this = "CBike")]
    pub fn is_door_missing_u32(self, _a: u32) -> u8 {
        1
    }

    #[hook(addr = 0x6B7270, conv = thiscall, name = "CBike::IsRoomForPedToLeaveCar", expect = "B0 01 C2 08 00", this = "CBike")]
    pub fn is_room_for_ped_to_leave_car(self, _door: u32, _offset: u32) -> u8 {
        1
    }

    /// Returns the ped (EAX).
    #[hook(addr = 0x6B5F40, conv = thiscall, name = "CBike::KnockOffRider", expect = "8B 44 24 0C C2 10 00", this = "CBike")]
    pub fn knock_off_rider(self, _weapon: u32, _dir: u32, ped: GPtr<u8>, _gun: u32) -> GPtr<u8> {
        ped
    }

    #[hook(addr = 0x6B8940, conv = thiscall, name = "CBike::FindWheelWidth", expect = "D9 05 CC 8F 85 00", this = "CBike")]
    pub fn find_wheel_width(self, _rear: u32) -> f32 {
        THREE_TWENTIETHS.get()
    }

    /// `m_aBikeNodes[comp] != null` (+0x5A0, no range check).
    #[hook(addr = 0x6B59E0, conv = thiscall, name = "CBike::IsComponentPresent", expect = "8B 44 24 04 8B 94 81 A0 05 00 00", this = "CBike")]
    pub fn is_component_present(self, comp: i32) -> u8 {
        b(rd::<u32>(self.ptr(), (comp as isize).wrapping_mul(4).wrapping_add(0x5A0)) != 0)
    }

    #[hook(addr = 0x6B7130, conv = thiscall, name = "CBike::PlayHornIfNecessary", expect = "F6 81 DB 03 00 00 03", this = "CBike")]
    pub fn play_horn_if_necessary(self) {
        if self.auto_pilot().car_ctrl_flags().read().bits() & 3 != 0 {
            v_play_car_horn(self.into());
        }
    }

    #[hook(addr = 0x6B5F90, conv = thiscall, name = "CBike::ReduceHornCounter", expect = "8B 81 14 05 00 00", this = "CBike")]
    pub fn reduce_horn_counter(self) {
        let c = self.horn_counter().read();
        if c != 0 {
            self.horn_counter().write(c - 1);
        }
    }

    #[hook(addr = 0x6B7050, conv = thiscall, name = "CBike::Fix", expect = "80 A1 2A 04 00 00 FE", this = "CBike")]
    pub fn fix(self) {
        self.vehicle_flags().byte_remove(VehicleFlags::IS_DAMAGED);
        self.bike_flags().update(|f| f.difference(BikeFlags::ENGINE_ON_FIRE));
        self.wheel_status().at(0).write(0);
        self.wheel_status().at(1).write(0);
    }

    #[hook(addr = 0x6B67B0, conv = thiscall, name = "CBike::RemoveRefsToVehicle", expect = "8B 54 24 04 8D 81 C0 07 00 00", this = "CBike")]
    pub fn remove_refs_to_vehicle(self, e: u32) {
        for k in 0..4 {
            if self.ground_physical_ptrs().at(k as usize).bits().read() == e {
                self.ground_physical_ptrs().at(k as usize).clear();
            }
        }
    }

    /// The model info pointer is written over the argument's stack slot (not reproduced: never
    /// read).
    #[hook(addr = 0x6B67E0, conv = thiscall, name = "CBike::SetUpWheelColModel", expect = "83 EC 50 53 8B D9",
           this = "CBike", route = "L2", hazards = "heap-writes",
           note = "shootcar scenario: a bike next to the shot line")]
    pub fn set_up_wheel_col_model(self, wheel_col: GPtr<u8>) -> u8 {
        let col_model = ColModel::from(wheel_col);
        let mi = crate::common::model_info(i32::from(self.model_index().read() as i16));
        let stop = self.bike_nodes().at(1).read();
        let cd = col_model.col_data().get();
        let cm = crate::common::entity_get_col_model(self.into());
        for k in 0..4 {
            wr::<u32>(wheel_col, 0x18 + 4 * k, rd::<u32>(cm, 0x18 + 4 * k));
        }
        for k in 0..6 {
            wr::<u32>(wheel_col, 4 * k, rd::<u32>(cm, 4 * k));
        }
        let wheel = |frame_off: isize, size: isize, slot: isize, piece: u32| {
            let frame = rd::<GPtr<u8>>(self.ptr(), frame_off);
            let mut m = [0u32; 16];
            let mp: GPtr<u8> = GPtr::from_raw(m.as_mut_ptr()).cast();
            for k in 0..16 {
                wr::<u32>(mp, 4 * k, rd::<u32>(frame, 0x10 + 4 * k));
            }
            let mut p = rd::<GPtr<u8>>(frame, 4);
            while !p.is_null() {
                rw_matrix_transform(mp, p.byte_add(0x10), 2);
                p = rd::<GPtr<u8>>(p, 4);
                if p == stop {
                    break;
                }
            }
            let mut c = [rd::<u32>(mp, 0x30), rd::<u32>(mp, 0x34), rd::<u32>(mp, 0x38)];
            let r = x(rd::<f32>(mi, size)).fmul_m(HALF.get()).to_f32();
            col_sphere_set(GPtr::<u8>::from(cd.spheres().read()).byte_add(slot), r.to_bits(), GPtr::from_raw(c.as_mut_ptr()), 0x43, piece, 0xFF);
        };
        wheel(0x5B0, 0x40, 0, 0xD);
        wheel(0x5B4, 0x44, 0x14, 0xF);
        cd.num_spheres().write(2);
        1
    }

    #[hook(addr = 0x6BF9B0, conv = thiscall, name = "CBmx::SetUpWheelColModel", expect = "32 C0 C2 04 00", this = "CBmx")]
    pub fn bmx_set_up_wheel_col_model(self, _col: u32) -> u8 {
        0
    }

    #[hook(addr = 0x6BF9C0, conv = thiscall, name = "CBmx::BurstTyre", expect = "32 C0 C2 08 00", this = "CBmx")]
    pub fn bmx_burst_tyre(self, _tyre: u32, _effects: u32) -> u8 {
        0
    }

    #[hook(addr = 0x6C0550, conv = thiscall, name = "CBmx::FindWheelWidth", expect = "D9 05 A8 8C 85 00", this = "CBmx")]
    pub fn bmx_find_wheel_width(self, _rear: u32) -> f32 {
        SEVEN_HUNDREDTHS.get()
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_BIKE_SET_UP_WHEEL_COL_MODEL,
    HOOK_BIKE_GET_NUM_CONTACT_WHEELS,
    HOOK_BIKE_GET_ALL_WHEELS_OFF_GROUND,
    HOOK_BIKE_GET_HEIGHT_ABOVE_ROAD,
    HOOK_BIKE_GET_RIDE_ANIM_DATA,
    HOOK_BIKE_IS_DOOR_READY,
    HOOK_BIKE_IS_DOOR_FULLY_OPEN,
    HOOK_BIKE_IS_DOOR_CLOSED,
    HOOK_BIKE_IS_DOOR_MISSING,
    HOOK_BIKE_IS_DOOR_READY_U32,
    HOOK_BIKE_IS_DOOR_FULLY_OPEN_U32,
    HOOK_BIKE_IS_DOOR_CLOSED_U32,
    HOOK_BIKE_IS_DOOR_MISSING_U32,
    HOOK_BIKE_IS_ROOM_FOR_PED_TO_LEAVE_CAR,
    HOOK_BIKE_KNOCK_OFF_RIDER,
    HOOK_BIKE_FIND_WHEEL_WIDTH,
    HOOK_BIKE_IS_COMPONENT_PRESENT,
    HOOK_BIKE_PLAY_HORN_IF_NECESSARY,
    HOOK_BIKE_REDUCE_HORN_COUNTER,
    HOOK_BIKE_FIX,
    HOOK_BIKE_REMOVE_REFS_TO_VEHICLE,
    HOOK_BIKE_BMX_SET_UP_WHEEL_COL_MODEL,
    HOOK_BIKE_BMX_BURST_TYRE,
    HOOK_BIKE_BMX_FIND_WHEEL_WIDTH,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
