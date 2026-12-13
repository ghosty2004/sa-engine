//! `CEventHandler::ComputeVehicleOnFireResponse` and `ComputeSpecialResponse` (batch `intro-ai-3`). Ported from the
//! 1.0 US bytes (gta-reversed `EventHandler.cpp` as a reading aid; the bytes win). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::car_drive_mission_flee_scene_ctor;
use crate::bindings::compute_knock_off_bike_response;
use sa_world::bindings::leave_car_and_flee_ctor;
use crate::bindings::leave_car_and_wander_ctor;
use sa_world::bindings::smart_flee_point_ctor;
use crate::bindings::use_attractor_ctor;
use crate::bindings::use_attractor_run_ctor;
use crate::bindings::use_attractor_sprint_ctor;
use sa_pop::bindings::vehicle_is_driver;
use sa_core::bindings::find_player_ped;
use sa_world::bindings::arrest_ped_ctor;
use sa_world::bindings::die_ctor;
use sa_world::bindings::flee_entity_ctor;
use sa_world::bindings::kill_ped_on_foot_ctor;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use sa_world::bindings::smart_flee_entity_ctor;
use sa_world::bindings::leave_any_car_ctor;
use sa_world::bindings::leave_car_ctor;
use sa_world::views::Vehicle;
use crate::views::EventVehicleOnFire;
use crate::views::EventSpecial;
use crate::globals::FLEE_ENT_A;
use crate::globals::FLEE_ENT_B;
use crate::globals::FLEE_ENT_C;
use crate::globals::FLEE_TIME;
use sa_pop::globals::FLEE_PERIOD;

const FLEE_SAFE_DIST: usize = 0xC18CEC;
const FLEE_SHIFT: usize = 0xC18CF0;

use sa_core::field::gr32 as gu;

fn ped(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    GPtr::<u8>::from(event_handler.ped().read())
}

use sa_world::world::common::entity_pos as pos_ptr;
use crate::views::EventHandler;
use sa_core::view::View;
use sa_core::rdata;

fn new_task(size: u32, ctor: impl FnOnce(GPtr<u8>) -> GPtr<u8>) -> GPtr<u8> {
    let t = task_new(size);
    if t.is_null() { t } else { ctor(t) }
}

fn set(this: GPtr<u8>, t: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    event_handler.event_response_task().set_raw(t);
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeVehicleOnFireResponse` (0x4BB2E0): with the vehicle (+0x14). A wrecked vehicle (status
    /// byte +0x36 & 0xF8 == 0x28) or one whose health (+0x4C0) is not above 0 (x87; unordered counts as above) that the
    /// ped sits in: bike-like (+0x590 == 9 or +0x594 == 2) → `ComputeKnockOffBikeResponse(event, active, simplest)`;
    /// else `CTaskComplexDie(0, 0, 0xF, 4.0, 0, 0, 0, 0, 0)`. Otherwise by task: 0x2C0 → `CTaskComplexLeaveAnyCar(0,
    /// false, true)`; 0x2C2 → a sequence (a NULL sequence is used as the original does) of leave-any-car and
    /// `CTaskComplexSmartFleeEntity(vehicle, false, 15.0, <defaults>)`; 0x2C3 → a sequence of leave-any-car only; 0x38F →
    /// smart flee `(vehicle, false, 15.0, <defaults>)`; 0x38D → `CTaskComplexFleeEntity(vehicle, false, 15.0,
    /// <defaults>)`; 0x2D6 → as the driver of its own vehicle `CTaskComplexCarDriveMissionFleeScene(own vehicle)`, else
    /// smart flee from its own vehicle (+0x58C, possibly NULL, as the original). Others: nothing.
    #[hook(addr = 0x4bb2e0, conv = thiscall, name = "CEventHandler::ComputeVehicleOnFireResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_vehicle_on_fire_response(self, e: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) {
        let event_vehicle_on_fire = EventVehicleOnFire::from(e);
        let veh = GPtr::<u8>::from(event_vehicle_on_fire.vehicle().read());
        if veh.is_null() {
            return;
        }
        let dead = Vehicle::from(veh).info().status().get() == 5
            || !x(Vehicle::from(veh).health().read()).fcom(x(rdata::ZERO.get())).test_parity(0x41);
        if dead {
            let p = ped(self.ptr());
            if rd::<u32>(p, 0x46C) & 0x100 != 0 && rd::<GPtr<u8>>(p, 0x58C) == veh {
                if Vehicle::from(veh).kind().raw().read() == 9 || Vehicle::from(veh).sub_kind().raw().read() == 2 {
                    compute_knock_off_bike_response(self.ptr(), e, active, simplest);
                } else {
                    set(self.ptr(), new_task(0x28, |t| die_ctor(t, 0, 0, 0xF, f32::from_bits(0x4080_0000), f32::from_bits(0), 0, 0, 0, 0)));
                }
                return;
            }
        }
        let leave_any_car = || new_task(0x14, |t| leave_any_car_ctor(t, 0, 0, 1));
        match i32::from(event_vehicle_on_fire.task_id().read() as i16) {
            0x2C0 => set(self.ptr(), leave_any_car()),
            ty @ (0x2C2 | 0x2C3) => {
                let seq = new_task(0x40, sequence_ctor);
                let leave = leave_any_car();
                sequence_add_task(seq, leave);
                if ty == 0x2C3 {
                    set(self.ptr(), seq);
                    return;
                }
                let flee = new_task(0x40, |t| {
                    smart_flee_entity_ctor(t, veh, 0, f32::from_bits(0x4170_0000), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT))
                });
                sequence_add_task(seq, flee);
                set(self.ptr(), seq);
            }
            0x38F => set(self.ptr(), new_task(0x40, |t| {
                smart_flee_entity_ctor(t, veh, 0, f32::from_bits(0x4170_0000), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT))
            })),
            0x38D => set(self.ptr(), new_task(0x3C, |t| {
                flee_entity_ctor(t, veh, 0, 0x4170_0000, FLEE_ENT_A.get(), FLEE_ENT_B.get(), FLEE_ENT_C.get())
            })),
            0x2D6 => {
                let p = ped(self.ptr());
                let own = rd::<GPtr<u8>>(p, 0x58C);
                if !own.is_null() && vehicle_is_driver(own, p) != 0 {
                    set(self.ptr(), new_task(0x2C, |t| car_drive_mission_flee_scene_ctor(t, rd::<GPtr<u8>>(ped(self.ptr()), 0x58C))));
                } else {
                    set(self.ptr(), new_task(0x40, |t| {
                        let own = rd::<GPtr<u8>>(ped(self.ptr()), 0x58C);
                        smart_flee_entity_ctor(t, own, 0, f32::from_bits(gu(FLEE_SAFE_DIST)), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT))
                    }));
                }
            }
            _ => {}
        }
    }
}

fn player_pos() -> GPtr<u8> {
    pos_ptr(find_player_ped(-1))
}

#[hook]
impl EventHandler {
    /// `CEventHandler::ComputeSpecialResponse` (0x4BB800): by task (others: nothing): 200 / 0x451 → NULL; 0x102 / 0x105
    /// / 0x106 → the closest-free-scripted-attractor tasks; 0x2C0 → in a vehicle (+0x58C) `CTaskComplexLeaveCar(vehicle,
    /// 0, 0, true, false)`; 0x2C2 → `CTaskComplexLeaveCarAndFlee(vehicle, &playerPos, 0, 0, 0)`; 0x2C3 →
    /// `CTaskComplexLeaveCarAndWander(vehicle, 0, 0, true)` (the vehicle cases need one, else nothing); 0x2D6 →
    /// `CTaskComplexCarDriveMissionFleeScene(NULL)`; 0x38E → `CTaskComplexSmartFleePoint(&playerPos, false, 1000.0,
    /// 100000)`; 0x38F → smart flee from the player (defaults); 0x3E8 → `CTaskComplexKillPedOnFoot(player, -1, 0, 0, 0,
    /// true)`; 0x44D → `CTaskComplexArrestPed(player)`. The player (`FindPlayerPed(-1)`) is looked up after the allocation.
    #[hook(addr = 0x4bb800, conv = thiscall, name = "CEventHandler::ComputeSpecialResponse", expect = "64 A1 00 00 00 00",
           this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
    pub fn compute_special_response(self, e: GPtr<u8>, _active: GPtr<u8>, _simplest: GPtr<u8>) {
        let event_special = EventSpecial::from(e);
        let veh = || rd::<GPtr<u8>>(ped(self.ptr()), 0x58C);
        match i32::from(event_special.task_id().read() as i16) {
            200 | 0x451 => set(self.ptr(), GPtr::NULL),
            0x102 => set(self.ptr(), new_task(0x10, |t| use_attractor_ctor(t, 0))),
            0x105 => set(self.ptr(), new_task(0x10, use_attractor_run_ctor)),
            0x106 => set(self.ptr(), new_task(0x10, use_attractor_sprint_ctor)),
            0x2C0 => {
                if veh().is_null() {
                    return;
                }
                set(self.ptr(), new_task(0x34, |t| leave_car_ctor(t, veh(), 0, 0, 1, 0)));
            }
            0x2C2 => {
                if veh().is_null() {
                    return;
                }
                set(self.ptr(), new_task(0x28, |t| {
                    let pos = player_pos();
                    leave_car_and_flee_ctor(t, veh(), pos, 0, 0, 0)
                }));
            }
            0x2C3 => {
                if veh().is_null() {
                    return;
                }
                set(self.ptr(), new_task(0x1C, |t| leave_car_and_wander_ctor(t.into(), veh(), 0, 0, 1)));
            }
            0x2D6 => set(self.ptr(), new_task(0x2C, |t| car_drive_mission_flee_scene_ctor(t, GPtr::NULL))),
            0x38E => set(self.ptr(), new_task(0x44, |t| smart_flee_point_ctor(t, player_pos(), 0, 0x447A_0000, 100_000))),
            0x38F => set(self.ptr(), new_task(0x40, |t| {
                let player = find_player_ped(-1);
                smart_flee_entity_ctor(t, player, 0, f32::from_bits(gu(FLEE_SAFE_DIST)), FLEE_TIME.get(), FLEE_PERIOD.get(), gu(FLEE_SHIFT))
            })),
            0x3E8 => set(self.ptr(), new_task(0x38, |t| kill_ped_on_foot_ctor(t, find_player_ped(-1), -1, 0, 0, 0, 1))),
            0x44D => set(self.ptr(), new_task(0x24, |t| arrest_ped_ctor(t, find_player_ped(-1)))),
            _ => {}
        }
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_EVENT_HANDLER_COMPUTE_VEHICLE_ON_FIRE_RESPONSE, HOOK_EVENT_HANDLER_COMPUTE_SPECIAL_RESPONSE];
