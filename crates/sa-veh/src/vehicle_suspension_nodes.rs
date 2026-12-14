//! Model-node setup, component positions, suspension resets and the
//! monster truck's suspension extension, the car pitch/roll/in-air queries and the heading matrix
//! helper. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use sa_world::views::Vehicle;
use crate::rdata::{WHEEL_EXTENSION_RATE};
use sa_core::rdata::{FIFTY_SEVEN_POINT_295776, MINUS_ONE};
use sa_core::views::{MatrixLink};
use crate::views::{Automobile, Bike, Boat, MonsterTruck, Trailer, Train};
use sa_core::views::{Placeable};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{b, rd, wr, x};

use crate::bindings::vehicle_set_model_index;
use sa_rwcore::bindings::frame_get_ltm as rw_frame_get_ltm;
use sa_stream::bindings::fill_frame_array;
use crate::bindings::automobile_reset_suspension;
use crate::bindings::call_extend_suspension;
use sa_core::timer::TIME_STEP;
use sa_core::view::View;
orig! {
    fn printf2(fmt: u32, a: i32, c: i32) -> i32 = cdecl 0x821982 => unported;
    fn automobile_pccc(car: GPtr<u8>, apply_speed: u32) = thiscall 0x6A29C0 => crate::views::Automobile::process_control_collision_check_port;
}

/// + `fnstsw ax` + `test ah, mask` + `jp` taken.
#[inline]
fn jp(a: X87, m: f32, mask: u8) -> bool {
    a.fcom(x(m)).test_parity(mask)
}

fn setup_nodes(this: Vehicle, off: isize, n: isize) {
    for k in 0..n {
        wr::<u32>(this.ptr(), off + 4 * k, 0);
    }
    fill_frame_array(this.rw_object().read(), this.ptr().byte_add(off));
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A0770, conv = thiscall, name = "CAutomobile::SetupModelNodes", this = "CAutomobile",
           expect = "8B D1 56 57 8D B2 48 06 00 00",
           route = "L2", hazards = "heap-writes",
           note = "FillFrameArray writes the node array through the clump's frame plugin")]
    pub fn setup_model_nodes(self) {
        setup_nodes(self.into(), 0x648, 0x19);
    }
}

#[hook]
impl Boat {
    #[hook(addr = 0x6F01A0, conv = thiscall, name = "CBoat::SetupModelNodes", this = "CBoat",
           expect = "8B D1 56 57 8D B2 B0 05 00 00",
           route = "L2", hazards = "heap-writes")]
    pub fn setup_model_nodes(self) {
        setup_nodes(self.into(), 0x5B0, 0xC);
    }
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A6590, conv = thiscall, name = "CAutomobile::SetModelIndex", this = "CAutomobile",
           expect = "8B 44 24 04 56",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn set_model_index(self, mi: u32) {
        vehicle_set_model_index(self.into(), mi);
        setup_nodes(self.into(), 0x648, 0x19);
    }
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B8970, conv = thiscall, name = "CBike::SetModelIndex", this = "CBike",
           expect = "8B 44 24 04 56",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn set_model_index(self, mi: u32) {
        vehicle_set_model_index(self.into(), mi);
        setup_nodes(self.into(), 0x5A0, 0xA);
    }
}

#[hook]
impl Boat {
    #[hook(addr = 0x6F1140, conv = thiscall, name = "CBoat::SetModelIndex", this = "CBoat",
           expect = "8B 44 24 04 56",
           route = "L2", hazards = "heap-writes")]
    pub fn set_model_index(self, mi: u32) {
        vehicle_set_model_index(self.into(), mi);
        setup_nodes(self.into(), 0x5B0, 0xC);
    }
}

#[hook]
impl Train {
    #[hook(addr = 0x6F5530, conv = thiscall, name = "CTrain::SetModelIndex", this = "CTrain",
           expect = "8B 44 24 04 56",
           route = "L2", hazards = "heap-writes", recs = "driving")]
    pub fn set_model_index(self, mi: u32) {
        vehicle_set_model_index(self.into(), mi);
        setup_nodes(self.into(), 0x668, 0x11);
    }
}

fn copy_ltm_pos(node: GPtr<u8>, out: GPtr<u8>) {
    let ltm = rw_frame_get_ltm(node);
    for k in 0..3 {
        wr::<u32>(out, 4 * k, rd::<u32>(ltm, 0x30 + 4 * k));
    }
}

#[hook]
impl Boat {
    /// No null check and no range check (as the original).
    #[hook(addr = 0x6F01D0, conv = thiscall, name = "CBoat::GetComponentWorldPosition", this = "CBoat",
           expect = "8B 44 24 04 8B 8C 81 B0 05 00 00",
           route = "L2", hazards = "none")]
    pub fn get_component_world_position(self, comp: i32, out: GPtr<u8>) {
        let node = rd::<GPtr<u8>>(self.ptr(), 0x5B0 + (comp as isize) * 4);
        copy_ltm_pos(node, out);
    }
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B5990, conv = thiscall, name = "CBike::GetComponentWorldPosition", this = "CBike",
           expect = "8B 54 24 04 8B 84 91 A0 05 00 00",
           route = "L2", hazards = "none")]
    pub fn get_component_world_position(self, comp: i32, out: GPtr<u8>) {
        let node = rd::<GPtr<u8>>(self.ptr(), 0x5A0 + (comp as isize) * 4);
        if node.is_null() {
            printf2(0x0087_146C, i32::from(self.model_index().read() as i16), comp);
            return;
        }
        copy_ltm_pos(node, out);
    }
}

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C7D40, conv = thiscall, name = "CMonsterTruck::ResetSuspension", this = "CMonsterTruck",
           expect = "56 8B F1 E8 98 AD FD FF",
           route = "L2", hazards = "none")]
    pub fn reset_suspension(self) {
        automobile_reset_suspension(self.into());
        for k in 0..4 {
            self.wheel_position().at(k as usize).bits().write(self.suspension_line_length().at(k as usize).bits().read());
            self.field_988().at(k as usize).write(1.0);
        }
    }
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B6740, conv = thiscall, name = "CBike::ResetSuspension", this = "CBike",
           expect = "8D 81 0C 08 00 00",
           route = "L2", hazards = "none", recs = "driving")]
    pub fn reset_suspension(self) {
        for k in 0..2 {
            self.wheel_pitch_angles().at(k as usize).write(0.0);
            self.wheel_states().at(k as usize).write(0);
        }
        for k in 0..4 {
            self.wheel_ratios().at(k as usize).write(1.0);
            self.wheel_counts().at(k as usize).write(0.0);
        }
    }
}

#[hook]
impl Trailer {
    /// `CAutomobile::ResetSuspension`, the two support ratios (+0x9E0, +0x9E4) = 1.0, and +0x9EC =
    /// 0 when towed (+0x4C4) with +0x9EC above -1000 (or NaN), else 1.0.
    #[hook(addr = 0x6CEE50, conv = thiscall, name = "CTrailer::ResetSuspension", this = "CTrailer",
           expect = "56 8B F1 E8 88 3C FD FF",
           route = "L2", hazards = "none")]
    pub fn reset_suspension(self) {
        automobile_reset_suspension(self.into());
        self.support_ratios().at(0).write(1.0);
        self.support_ratios().at(1).write(1.0);
        if self.towing_vehicle().bits().read() != 0 && !x(self.trailer_towed_ratio().read()).fcom(x(-1000.0)).test_any(0x41) {
            self.trailer_towed_ratio().write(0.0);
            return;
        }
        self.trailer_towed_ratio().write(1.0);
    }
}

pub fn monster_truck_extend_suspension_port(this: GPtr<u8>) {
    let monster_truck = MonsterTruck::from(this);
    for k in 0..4isize {
        let o = 0x838 + 4 * k;
        let v = x(TIME_STEP.get())
            .fmul_m(monster_truck.suspension_radius().read())
            .fmul_m(WHEEL_EXTENSION_RATE.get())
            .fsubr_m(rd::<f32>(this, o))
            .to_f32();
        wr::<f32>(this, o, v);
        if !jp(x(v), rd::<f32>(this, o + 0x50), 0x05) {
            wr::<u32>(this, o, rd::<u32>(this, o + 0x50));
        } else if !x(v).fcom(x(rd::<f32>(this, o + 0x40))).test_any(0x41) {
            wr::<u32>(this, o, rd::<u32>(this, o + 0x40));
        }
        monster_truck.wheels_suspension_compression().at(k as usize).write(1.0);
    }
}

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C7D80, conv = thiscall, name = "CMonsterTruck::ExtendSuspension", this = "CMonsterTruck",
           expect = "51 56 8D 91 38 08 00 00",
           route = "L2", hazards = "none")]
    pub fn extend_suspension(self) {
        monster_truck_extend_suspension_port(self.into());
    }

    #[hook(addr = 0x6C8330, conv = thiscall, name = "CMonsterTruck::ProcessControlCollisionCheck", this = "CMonsterTruck",
           expect = "56 8B F1 E8 48 FA FF FF",
           route = "L2", hazards = "heap-writes",
           note = "the automobile collision check processes the world's collisions")]
    pub fn process_control_collision_check(self, apply_speed: u32) {
        call_extend_suspension(self.into());
        automobile_pccc(self.into(), apply_speed);
        for k in 0..4isize {
            let r = 0x7D4 + 4 * k;
            if jp(x(rd::<f32>(self.ptr(), r)), 1.0, 0x05) {
                wr::<u32>(self.ptr(), r, 0x3F80_0000);
            } else {
                let o = 0x878 + 4 * k;
                let a = x(rd::<f32>(self.ptr(), o)).fsub_m(rd::<f32>(self.ptr(), o - 0x40));
                let d = x(rd::<f32>(self.ptr(), o)).fsub_m(rd::<f32>(self.ptr(), o + 0x10));
                wr::<f32>(self.ptr(), r, a.fdiv(d).to_f32());
            }
        }
    }
}

fn tilt(this: Automobile, a: isize, c: isize, z: isize) -> X87 {
    let m = this.matrix().get();
    let fa = x(rd::<f32>(m.ptr(), a));
    let fc = x(rd::<f32>(m.ptr(), c));
    let mut s = fa.fmul(fa).fadd(fc.fmul(fc)).fsqrt();
    if !jp(x(m.up().z().read()), 0.0, 0x05) {
        s = s.fmul_m(MINUS_ONE.get());
    }
    x(rd::<f32>(m.ptr(), z)).fpatan(s)
}

#[hook]
impl Automobile {
    /// `atan2(forward.z, ±|forward.xy|)` in radians (ST0), negative horizontal length when the car
    /// is upside down (up.z < 0).
    #[hook(addr = 0x6A6050, conv = thiscall, name = "CAutomobile::GetCarPitch", this = "CAutomobile",
           expect = "8B 49 14 D9 41 14",
           route = "L2", hazards = "x87-transcendental")]
    pub fn get_car_pitch(self) -> X87 {
        tilt(self, 0x10, 0x14, 0x18)
    }

    /// `atan2(right.z, ±|right.xy|) * 57.295776` in degrees (ST0).
    #[hook(addr = 0x6A6010, conv = thiscall, name = "CAutomobile::GetCarRoll", this = "CAutomobile",
           expect = "8B 49 14 D9 41 04",
           route = "L2", hazards = "x87-transcendental")]
    pub fn get_car_roll(self) -> X87 {
        tilt(self, 0x0, 0x4, 0x8).fmul_m(FIFTY_SEVEN_POINT_295776.get())
    }
}

/// (`CPlaceable`, used by the heli/plane generation): the matrix of a heading, right = (sin, -cos,
/// 0), forward = (cos, sin, 0), up.z = 1 (up.xy and the z of right/forward = 0; the position
/// untouched).
#[hook(addr = 0x6C4130, conv = thiscall, name = "FUN_006c4130", this = "CPlaceable",
       expect = "D9 44 24 04 8B 41 14",
       route = "L2", hazards = "x87-transcendental")]
pub fn set_heading_matrix(this: Placeable, heading: f32) {
    let m: MatrixLink = this.matrix().get();
    let s = x(heading).fsin();
    for o in [0x8, 0x18, 0x20, 0x24] {
        wr::<u32>(m.into(), o, 0);
    }
    m.up().z().write(1.0);
    m.right().x().write(s.to_f32());
    let c = x(heading).fcos();
    m.right().y().write(c.fchs().to_f32());
    m.forward().x().write(c.to_f32());
    m.forward().y().write(s.to_f32());
}

#[hook]
impl Automobile {
    /// True with physical flag 0x2000 set; false with flag 0x100; false when any wheel ratio
    /// (+0x7D4..) is below 1.0; else true when any move-speed component is non-zero (or NaN).
    #[hook(addr = 0x6A6140, conv = thiscall, name = "CAutomobile::IsInAir", this = "CAutomobile",
           expect = "8B 41 40 F6 C4 20",
           route = "L2", hazards = "none")]
    pub fn is_in_air(self) -> u8 {
        let f = self.physical_flags().read().bits();
        if f & 0x2000 != 0 {
            return 1;
        }
        if f & 0x100 != 0 {
            return 0;
        }
        for k in 0..4isize {
            // jnp: exactly one of C0/C2 = below 1.0
            if !jp(x(self.wheels_suspension_compression().at(k as usize).read()), 1.0, 0x05) {
                return 0;
            }
        }
        if jp(x(self.move_speed().x().read()), 0.0, 0x44) || jp(x(self.move_speed().y().read()), 0.0, 0x44) {
            return 1;
        }
        b(jp(x(self.move_speed().z().read()), 0.0, 0x44))
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_SETUP_MODEL_NODES,
    HOOK_BOAT_SETUP_MODEL_NODES,
    HOOK_AUTOMOBILE_SET_MODEL_INDEX,
    HOOK_BIKE_SET_MODEL_INDEX,
    HOOK_BOAT_SET_MODEL_INDEX,
    HOOK_TRAIN_SET_MODEL_INDEX,
    HOOK_BOAT_GET_COMPONENT_WORLD_POSITION,
    HOOK_BIKE_GET_COMPONENT_WORLD_POSITION,
    HOOK_MONSTER_TRUCK_RESET_SUSPENSION,
    HOOK_BIKE_RESET_SUSPENSION,
    HOOK_TRAILER_RESET_SUSPENSION,
    HOOK_MONSTER_TRUCK_EXTEND_SUSPENSION,
    HOOK_MONSTER_TRUCK_PROCESS_CONTROL_COLLISION_CHECK,
    HOOK_AUTOMOBILE_GET_CAR_PITCH,
    HOOK_AUTOMOBILE_GET_CAR_ROLL,
    HOOK_SET_HEADING_MATRIX,
    HOOK_AUTOMOBILE_IS_IN_AIR,
];
