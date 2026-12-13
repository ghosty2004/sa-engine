//! `CTaskComplexGoToCarDoorAndStandStill::ControlSubTask` (0x64A820, batch `std14-ai-2`). Ported from the 1.0 US
//! bytes (gta-reversed as a reading aid). Unverified (docs/verify/HOWTO.md).
//!
//! Layout used: +8 sub-task, +0xC vehicle, +0x14 as driver, +0x18 move state, +0x34 target door, +0x38 target
//! position, +0x44 the target door fixed (no new nearest-door search).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::car_door_create_sub_task as create_sub_task;
use crate::bindings::car_door_is_vehicle_in_range as is_vehicle_in_range;
use sa_world::bindings::car_enter_exit_get_position_to_open_car_door as get_position_to_open_car_door;
use crate::bindings::go_to_point_update_point;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::get_nearest_car_door;
use sa_world::bindings::path_to_door_blocked;
use sa_world::bindings::vector_magnitude_sqr as vector_magnitude;
use sa_world::bindings::vector_sub;
use crate::bindings::get_nearest_car_passenger_door;
orig! {
    /// `CTaskComplex::CreateFirstSubTask` (vtable +0x24)
    fn v_create_first_sub_task(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x24 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

use sa_core::field::vec3_ptr as vp;
use crate::views::TaskComplexGoToCarDoorAndStandStill;
use sa_core::view::View;
use sa_world::views::Ped;
use sa_world::views::PedFlags3;
use sa_world::views::Vehicle;
use sa_core::rdata::ZERO_POINT_010000001_AT_86EC40;
impl TaskComplexGoToCarDoorAndStandStill {
    fn set_target(self, p: [u32; 3]) {
        for (k, c) in p.iter().enumerate() {
            wr::<u32>(self.ptr(), 0x38 + 4 * k as isize, *c);
        }
    }
}

fn door_pos(this: GPtr<u8>) -> [u32; 3] {
    let mut p = [0u32; 3];
    get_position_to_open_car_door(vp(&mut p), rd::<GPtr<u8>>(this, 0xC), rd::<u32>(this, 0x34) as i32);
    p
}

#[hook]
impl TaskComplexGoToCarDoorAndStandStill {
    /// `CTaskComplexGoToCarDoorAndStandStill::ControlSubTask(CPed*)` (0x64A820, `ret 4`). Null without a vehicle. A
    /// non-cop ped facing a player driver in ped state 0x3F stands still (0xCB). By the sub-task: 0x33C / 0xCA / 0xCB /
    /// 0x32A keep it (the target refreshed from the target door); 0x389 (route): out of range → stand still, a free
    /// path → go to the point (0x384), otherwise the first sub-task again once the door moved more than 0.01 from the
    /// target; 0x384 (go to point): out of range → stand still; a fixed door (+0x44) or a new nearest door (driver:
    /// `GetNearestCarDoor`; passenger: `GetNearestCarPassengerDoor(1, 1, 1)`) updates the point (move state +0x18,
    /// radius 0); none: drivers stand still, passengers try `GetNearestCarPassengerDoor(1, 0, 1)` and wait for the door
    /// (0x33C) or stand still; these 0x384 results set ped +0x474 bit 31. Other sub-tasks give null.
    #[hook(addr = 0x64A820, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::ControlSubTask", expect = "83 EC 48 56 8B F1 8B 46 0C",
           route = "L2", hazards = "uninit-locals", recs = "enter-car",
           note = "the failed nearest-door searches leave the door position in the output local, as the original's stack slot holds it")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let v = self.vehicle().get().ptr();
        if v.is_null() {
            return GPtr::NULL;
        }
        if ped.ped_type().read() as u32 != 6 {
            let d = GPtr::<u8>::from(Vehicle::from(v).driver().read());
            if !d.is_null()
                && ped_is_player(d) != 0
                && rd::<u32>(GPtr::<u8>::from(self.vehicle().get().driver().read()), 0x530) == 0x3F
            {
                return create_sub_task(self.ptr(), 0xCB, ped.ptr());
            }
        }
        match v_task_type(self.sub_task().get().ptr()) {
            0x33C | 0xCA | 0xCB | 0x32A => {
                if self.target_door().read() as u32 != 0 {
                    let p = door_pos(self.ptr());
                    self.set_target(p);
                }
                self.sub_task().get().ptr()
            }
            0x389 => {
                let mut p = door_pos(self.ptr());
                if is_vehicle_in_range(self.ptr(), ped.ptr()) == 0 {
                    self.set_target(p);
                    return create_sub_task(self.ptr(), 0xCB, ped.ptr());
                }
                if path_to_door_blocked(ped.ptr(), self.vehicle().get().ptr(), vp(&mut p)) == 0 {
                    self.set_target(p);
                    return create_sub_task(self.ptr(), 0x384, ped.ptr());
                }
                let mut d = [0u32; 3];
                vector_sub(vp(&mut d), self.target_pt().ptr(), vp(&mut p));
                let len = X87::from_f64_exact(vector_magnitude(vp(&mut d)).to_f64());
                if len.fcom(x(ZERO_POINT_010000001_AT_86EC40.get())).test_any(0x41) {
                    return self.sub_task().get().ptr();
                }
                self.set_target(p);
                v_create_first_sub_task(self.ptr(), ped.ptr())
            }
            0x384 => {
                let p = door_pos(self.ptr());
                let r = self.point_control(ped.ptr(), p);
                ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() | 0x8000_0000));
                r
            }
            _ => GPtr::NULL,
        }
    }
}

impl TaskComplexGoToCarDoorAndStandStill {
    /// The go-to-point branch (0x64AA04..0x64ABCA) before the ped flag.
    fn point_control(self, ped: GPtr<u8>, p: [u32; 3]) -> GPtr<u8> {
        if is_vehicle_in_range(self.ptr(), ped) == 0 {
            self.set_target(p);
            return create_sub_task(self.ptr(), 0xCB, ped);
        }
        let v = self.vehicle().get().ptr();
        if self.target_seat().read() as u32 != 0 {
            let p2 = door_pos(self.ptr());
            self.set_target(p2);
            let st = self.sub_task().get().ptr();
            go_to_point_update_point(st, self.target_pt().ptr(), f32::from_bits(self.target_radius().bits().read()), 0);
            return self.sub_task().get().ptr();
        }
        let mut out = p;
        let mut door = 0u32;
        let dp = GPtr::from_raw(&raw mut door).cast::<u8>();
        let driver = self.is_driver().read();
        let ok = if driver {
            get_nearest_car_door(ped, v, vp(&mut out), dp)
        } else {
            get_nearest_car_passenger_door(ped, v, vp(&mut out), dp, 1, 1, 1)
        };
        if ok != 0 {
            let st = self.sub_task().get().ptr();
            self.set_target(out);
            self.target_door().write(door as i32);
            go_to_point_update_point(st, self.target_pt().ptr(), f32::from_bits(self.target_radius().bits().read()), 0);
            return st;
        }
        if driver {
            self.set_target(out);
            return create_sub_task(self.ptr(), 0xCB, ped);
        }
        if get_nearest_car_passenger_door(ped, self.vehicle().get().ptr(), vp(&mut out), dp, 1, 0, 1) != 0 {
            self.set_target(out);
            self.target_door().write(door as i32);
            return create_sub_task(self.ptr(), 0x33C, ped);
        }
        self.set_target(out);
        create_sub_task(self.ptr(), 0xCB, ped)
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_GO_TO_CAR_DOOR_AND_STAND_STILL_CONTROL_SUB_TASK];
