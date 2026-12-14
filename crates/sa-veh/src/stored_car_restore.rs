//! `CStoredCar::RestoreCar` (0x447E40) and the hideout garage's
//! `RestoreCarsForThisHideOut` (0x448550, a `.HOODLUM` stub to 0x156D8D0), reached near CJ's garage right after
//! start-in-world. Ported from the 1.0 US bytes; x87 arithmetic follows the original's instruction order.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::common::{g, rd, wr, xi};

use sa_stream::bindings::streaming_request_model;
use sa_world::bindings::world_add;
use sa_stream::bindings::has_vehicle_upgrade_loaded as streaming_has_vehicle_upgrade_loaded;
use sa_stream::bindings::request_vehicle_upgrade as streaming_request_vehicle_upgrade;
use sa_world::bindings::set_remap as vehicle_set_remap;
use crate::bindings::vehicle_new;
use crate::bindings::automobile_ctor;
use sa_core::bindings::bike_ctor;
use sa_core::bindings::bmx_ctor;
use sa_core::bindings::boat_ctor;
use crate::bindings::heli_ctor;
use crate::bindings::stored_car_restore_car;
use sa_core::bindings::monster_truck_ctor;
use crate::bindings::plane_ctor;
use sa_core::bindings::quad_bike_ctor;
use sa_core::bindings::trailer_ctor;
use crate::bindings::vehicle_setup_upgrades_after_load;
use sa_world::views::StoredCar;

/// The original writes +0x614 of a null bike when the pool is full.
#[hook(addr = 0x447E40, conv = thiscall, name = "CStoredCar::RestoreCar",
       expect = "6A FF 68 93 79 83 00",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "creates a vehicle (pools)")]
pub fn stored_car_restore(this: GPtr<u8>) -> GPtr<u8> {
    let stored_car = StoredCar::from(this);
    let mi = u32::from(stored_car.model_index().read());
    streaming_request_model(mi as i32, 8);
    for k in 0..15 {
        let u = stored_car.car_mods().at(k as usize).read();
        if u != -1 {
            streaming_request_vehicle_upgrade(i32::from(u), 0);
        }
    }
    let mi = u32::from(stored_car.model_index().read());
    if g::<u8>(0x8E_4CD0 + (mi as usize) * 20).read() != 1 {
        return GPtr::NULL;
    }
    for k in 0..15 {
        let u = stored_car.car_mods().at(k as usize).read();
        if u != -1 && streaming_has_vehicle_upgrade_loaded(i32::from(u)) == 0 {
            return GPtr::NULL;
        }
    }
    g::<u8>(0x8A_6459).write(rd::<u8>(this, 0x38));
    g::<u8>(0x8A_6458).write(rd::<u8>(this, 0x37));
    let mi = u32::from(stored_car.model_index().read());
    let info = g::<GPtr<u8>>(0xA9_B0C8 + (mi as usize) * 4).read();
    let make = |size: u32, f: &dyn Fn(GPtr<u8>) -> GPtr<u8>| {
        let v = vehicle_new(size);
        if v.is_null() { v } else { f(v) }
    };
    let mi = u32::from(stored_car.model_index().read());
    let veh = match rd::<u32>(info, 0x3C).wrapping_sub(1) {
        0 => make(0x99C, &|v| monster_truck_ctor(v, mi as i32, 1)),
        1 => make(0x9BC, &|v| quad_bike_ctor(v, mi as i32, 1)),
        2 => make(0xA18, &|v| heli_ctor(v, mi as i32, 1)),
        3 => make(0xA04, &|v| plane_ctor(v, mi as i32, 1)),
        4 => make(0x7E8, &|v| boat_ctor(v, mi as i32, 1)),
        8 | 9 => {
            let v = if rd::<u32>(info, 0x3C) == 9 {
                make(0x814, &|v| bike_ctor(v, mi as i32, 1))
            } else {
                make(0x838, &|v| bmx_ctor(v, mi as i32, 1))
            };
            wr::<u8>(v, 0x614, rd::<u8>(v, 0x614) | 0x10);
            v
        }
        10 => make(0x9F4, &|v| trailer_ctor(v, mi as i32, 1)),
        _ => make(0x988, &|v| automobile_ctor(v.into(), (mi as i32) as u32, 1, 1)),
    };
    let m = rd::<GPtr<u8>>(veh, 0x14);
    if !m.is_null() {
        wr::<u32>(m, 0x30, stored_car.posn().x().bits().read());
        wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 0x34, stored_car.posn().y().bits().read());
        wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 0x38, stored_car.posn().z().bits().read());
    } else {
        wr::<u32>(veh, 4, stored_car.posn().x().bits().read());
        wr::<u32>(veh, 8, stored_car.posn().y().bits().read());
        wr::<u32>(veh, 0xC, stored_car.posn().z().bits().read());
    }
    let k = f32::from_bits(0x3C23_D70A);
    let a = xi(i32::from(stored_car.packed_forward_x().read() as i8)).fmul_m(k);
    let b = xi(i32::from(stored_car.packed_forward_y().read() as i8)).fmul_m(k);
    let c = xi(i32::from(stored_car.packed_forward_z().read() as i8)).fmul_m(k);
    let mat = |o: isize, v: f32| wr::<f32>(rd::<GPtr<u8>>(veh, 0x14), o, v);
    mat(0x10, a.to_f32());
    mat(0x14, b.to_f32());
    mat(0x18, c.to_f32());
    mat(0, b.to_f32());
    mat(4, a.fchs().to_f32());
    wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 8, 0);
    wr::<u8>(veh, 0x36, (rd::<u8>(veh, 0x36) & 7) | 0x20);
    wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 0x20, 0);
    wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 0x24, 0);
    wr::<u32>(rd::<GPtr<u8>>(veh, 0x14), 0x28, 0x3F80_0000);
    let b42a = rd::<u8>(veh, 0x42A);
    wr::<u32>(veh, 0x460, 0);
    wr::<u8>(veh, 0x1D2, stored_car.radio_station().read());
    wr::<u32>(veh, 0x38C, stored_car.handling_flags().read());
    wr::<u8>(veh, 0x428, rd::<u8>(veh, 0x428) & 0x7F);
    wr::<u8>(veh, 0x42A, b42a | 2);
    wr::<u32>(veh, 0x4F8, 1);
    if rd::<u32>(veh, 0x590) == 0 {
        let l = rd::<u8>(veh, 0x4A8);
        wr::<u8>(veh, 0x4A8, (l & !7) | (stored_car.bomb_type().read() & 7));
    }
    let fl = stored_car.stored_car_flags().read();
    let or40 = |v: u32| wr::<u32>(veh, 0x40, rd::<u32>(veh, 0x40) | v);
    if fl & 1 != 0 {
        or40(0x40000);
    }
    if fl & 2 != 0 {
        or40(0x80000);
    }
    if fl & 4 != 0 {
        or40(0x80_0000);
    }
    if fl & 8 != 0 {
        or40(0x10_0000);
    }
    if fl & 0x10 != 0 {
        or40(0x20_0000);
    }
    if fl & 0x20 != 0 {
        wr::<u8>(veh, 0x42E, rd::<u8>(veh, 0x42E) | 0x10);
        wr::<u8>(veh, 0x1BE, 1);
    }
    if fl & 0x40 != 0 {
        wr::<u32>(veh, 0x38C, rd::<u32>(veh, 0x38C) | 0x20000);
    }
    if fl & 0x80 != 0 {
        wr::<u32>(veh, 0x38C, rd::<u32>(veh, 0x38C) | 0x80000);
    }
    for k in 0..15 {
        wr::<u16>(veh, 0x43A + 2 * k, stored_car.car_mods().at(k as usize).read() as u16);
    }
    vehicle_setup_upgrades_after_load(veh.into());
    vehicle_set_remap(veh, i32::from(stored_car.paint_job().read() as i8));
    wr::<u8>(veh, 0x428, rd::<u8>(veh, 0x428) & 0xEF);
    wr::<u8>(veh, 0x48A, stored_car.nitro_boosts().read());
    wr::<u8>(veh, 0x434, stored_car.primary_color().read());
    wr::<u8>(veh, 0x435, stored_car.secondary_color().read());
    wr::<u8>(veh, 0x436, stored_car.tertiary_color().read());
    wr::<u8>(veh, 0x42F, rd::<u8>(veh, 0x42F) | 4);
    wr::<u8>(veh, 0x437, stored_car.quaternary_color().read());
    veh
}

#[hook(addr = 0x448550, conv = thiscall, name = "thunk_FUN_0156d8d0",
       expect = "E9 7B 53 12 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "the entry is a jmp to the .HOODLUM body 0x156D8D0")]
pub fn restore_cars_for_this_hideout(_this: GPtr<u8>, cars: GPtr<u8>) -> u8 {
    for i in 0..4 {
        let car = cars.byte_add(0x40 * i);
        if rd::<u16>(car, 0x12) == 0 {
            continue;
        }
        let v = stored_car_restore_car(car);
        if v.is_null() {
            continue;
        }
        wr::<u8>(v, 0x42D, rd::<u8>(v, 0x42D) & 0xDF);
        world_add(v);
        wr::<u16>(car, 0x12, 0);
    }
    u8::from((0..4).all(|i| rd::<u16>(cars.byte_add(0x40 * i), 0x12) == 0))
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_STORED_CAR_RESTORE, HOOK_RESTORE_CARS_FOR_THIS_HIDEOUT];
