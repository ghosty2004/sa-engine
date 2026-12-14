//! `CTaskSimpleSetPedAsAutoDriver::ProcessPed` (0x649020): the step that hands a car to its AI driver (a ped
//! that took a car at Grove Street ran it on the native walk after the frame-limiter toggle shifted the timing).
//! Ported from the 1.0 US bytes; gta-reversed `TaskSimpleSetPedAsAutoDriver.cpp` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_pop::bindings::join_car_with_road_system;
use sa_world::views::VehicleFlags2;
use sa_world::views::Vehicle;
use crate::views::TaskSimpleSetPedAsAutoDriver;

/// `CTaskSimpleSetPedAsAutoDriver::ProcessPed(CPed*)` (0x649020, thiscall, `ret 4`; the ped is unused). With the
/// vehicle at +8 (read again before every store, no NULL check): `CCarCtrl::JoinCarWithRoadSystem(vehicle)`; the
/// status bits of +0x36 become `STATUS_PHYSICS` (`(b & 7) | 0x18`); the autopilot's driving style +0x3BA = 1 and
/// cruise speed +0x3D0 = 10; vehicle flag +0x428 bit 0x10 (engine on) = !(+0x42D bit 0x2 (engine broken)).
/// Returns 1 (AL; the rest of EAX holds the vehicle pointer's upper bytes in the original).
#[hook(addr = 0x649020, conv = thiscall, name = "CTaskSimpleSetPedAsAutoDriver::ProcessPed", expect = "56 8B F1 8B 46 08",
       route = "L2", hazards = "heap-writes")]
pub fn set_ped_as_auto_driver_process_ped(this: GPtr<u8>, _ped: GPtr<u8>) -> u8 {
    let task_simple_set_ped_as_auto_driver = TaskSimpleSetPedAsAutoDriver::from(this);
    join_car_with_road_system(GPtr::<u8>::from(task_simple_set_ped_as_auto_driver.veh().read()));
    let veh = GPtr::<u8>::from(task_simple_set_ped_as_auto_driver.veh().read());
    wr::<u8>(veh, 0x36, (rd::<u8>(veh, 0x36) & 7) | 0x18);
    task_simple_set_ped_as_auto_driver.veh().get().auto_pilot().car_mission().write(1);
    task_simple_set_ped_as_auto_driver.veh().get().auto_pilot().cruise_speed().write(10);
    let veh = GPtr::<u8>::from(task_simple_set_ped_as_auto_driver.veh().read());
    let flags = rd::<u8>(veh, 0x428);
    if Vehicle::from(veh).vehicle_flags2().byte_intersects(VehicleFlags2::ENGINE_BROKEN) {
        wr::<u8>(veh, 0x428, flags & 0xEF);
    } else {
        wr::<u8>(veh, 0x428, flags | 0x10);
    }
    1
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_SET_PED_AS_AUTO_DRIVER_PROCESS_PED];
