//! Popping and fixing car parts (doors, panels, boot, bonnet) and the
//! plane / quad bike `Fix`. Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes
//! win).

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::rdata::{TWO_FIFTHS};
use sa_core::view::View;
use crate::views::{Automobile, Plane, QuadBike};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::common::{rd, wr, x};

use crate::bindings::audio_add_event_entity;
use sa_world::bindings::dm_get_panel_status;
use crate::bindings::dm_reset_damage_status;
use sa_world::bindings::dm_set_door_status;
use crate::bindings::dm_set_panel_status;
use sa_world::bindings::dm_set_wheel_status;
use sa_world::bindings::door_open;
use crate::bindings::set_component_visibility;
use crate::bindings::spawn_flying_component;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_translate;
use sa_core::bindings::matrix_update_rw;
use sa_rwcore::bindings::rp_clump_for_all_atomics;
use sa_core::bindings::matrix_ctor_rw;
use sa_core::bindings::matrix_set_rotate;
use crate::bindings::damage_get_door_status as dm_get_door_status;
use sa_world::views::VehicleFlags;

const DM: isize = 0x5A0;

fn node(car: GPtr<u8>, n: i32) -> GPtr<u8> {
    rd::<GPtr<u8>>(car, 0x648 + (n as isize) * 4)
}

#[hook]
impl Automobile {
    /// Nothing when the panel status is already 3; else, with the effect, a flying component (kind
    /// 0 for nodes 5 and 6, else 5), the panel status 3 and the node hidden.
    #[hook(addr = 0x6ADF80, conv = thiscall, name = "CAutomobile::PopPanel", this = "CAutomobile",
           expect = "53 55 8B 6C 24 10",
           route = "L2", hazards = "heap-writes",
           note = "SpawnFlyingComponent creates an object (pool, world lists)")]
    pub fn pop_panel(self, n: i32, panel: u32, effect: u8) {
        let dm = self.ptr().byte_add(DM);
        if dm_get_panel_status(dm, panel) as u8 == 3 {
            return;
        }
        if effect != 0 {
            let kind = if (5..=6).contains(&n) { 0 } else { 5 };
            spawn_flying_component(self.into(), n, kind);
        }
        dm_set_panel_status(dm.into(), panel, 3);
        set_component_visibility(self.into(), node(self.into(), n), 0);
    }

    #[hook(addr = 0x6ADEF0, conv = thiscall, name = "CAutomobile::PopDoor", this = "CAutomobile",
           expect = "53 55 8B 6C 24 10",
           route = "L2", hazards = "heap-writes",
           note = "SpawnFlyingComponent creates an object (pool, world lists)")]
    pub fn pop_door(self, n: i32, door: i32, effect: u8) {
        let dm = self.ptr().byte_add(DM);
        if dm_get_door_status(dm.into(), door) as u8 == 4 {
            return;
        }
        if effect != 0 {
            match n {
                0 => {
                    let obj = spawn_flying_component(self.into(), 0, 3);
                    audio_add_event_entity(self.ptr().byte_add(0x138), 0x5D, obj);
                }
                1 => {
                    spawn_flying_component(self.into(), 1, 4);
                }
                _ => {
                    spawn_flying_component(self.into(), n, 2);
                }
            }
        }
        dm_set_door_status(dm, door as u32, 4);
        set_component_visibility(self.into(), node(self.into(), n), 0);
    }
}

/// Reset the rotation of a node's modelling matrix (a stack `CMatrix` attached to `frame + 0x10`,
/// `SetTranslate` of its own position, `UpdateRW`).
fn reset_node_rotation(frame: GPtr<u8>) {
    let mut buf = [0u32; 0x12];
    let m: GPtr<u8> = GPtr::from_raw(&mut buf as *mut [u32; 0x12]).cast();
    matrix_ctor_rw(m, frame.byte_add(0x10), 0);
    matrix_set_translate(m, f32::from_bits(rd::<u32>(m, 0x30)), f32::from_bits(rd::<u32>(m, 0x34)), f32::from_bits(rd::<u32>(m, 0x38)));
    matrix_update_rw(m);
    matrix_dtor(m);
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A35A0, conv = thiscall, name = "CAutomobile::FixDoor", this = "CAutomobile",
           expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the node's RwFrame modelling matrix; the SEH frame is not reproduced")]
    pub fn fix_door(self, n: i32, door: i32) {
        if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::NO_DOORS) {
            return;
        }
        door_open(self.ptr().byte_add(0x5B8 + (door as isize) * 0x18), 0.0);
        dm_set_door_status(self.ptr().byte_add(DM), door as u32, 0);
        let f = node(self.into(), n);
        if f.is_null() {
            return;
        }
        set_component_visibility(self.into(), f, 1);
        reset_node_rotation(node(self.into(), n));
    }

    #[hook(addr = 0x6A3670, conv = thiscall, name = "CAutomobile::FixPanel", this = "CAutomobile",
           expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the node's RwFrame modelling matrix; the SEH frame is not reproduced")]
    pub fn fix_panel(self, n: i32, panel: u32) {
        dm_set_panel_status(self.ptr().byte_add(DM).into(), panel, 0);
        for k in 0..4isize {
            let o = 0x6AC + 0x20 * k;
            if i32::from(rd::<i16>(self.ptr(), o)) == n {
                wr::<u16>(self.ptr(), o, 0xFFFF);
            }
        }
        let f = node(self.into(), n);
        if f.is_null() {
            return;
        }
        set_component_visibility(self.into(), f, 1);
        reset_node_rotation(node(self.into(), n));
    }
}

/// Set door 1 (the boot, +0x5D0) to the angle at `this + angle_off` and rotate the boot node
/// (+0x68C, no null check) about the door's axis byte (+0x5DA), keeping its position.
fn set_boot_angle(this: Automobile, angle_off: isize) {
    this.doors().at(1).angle().write(f32::from_bits(rd::<u32>(this.ptr(), angle_off)));
    let mut buf = [0u32; 0x12];
    let m: GPtr<u8> = GPtr::from_raw(&mut buf as *mut [u32; 0x12]).cast();
    matrix_ctor_rw(m, this.car_nodes().at(17).get().modelling().ptr(), 0);
    // locals [esp+4..]: rot x/y/z (zeroed), the saved position x/y/z; the angle is stored with
    // `fstp [esp + axis*4 + 4]` after x/y were saved and before z is: axis 3/4 overwrite the saved
    // x/y, axis 5 is overwritten by z (axes above 5 hit other stack slots: not modelled, the
    // shipped data uses 0..2)
    let mut loc = [0u32, 0, 0, rd::<u32>(m, 0x30), rd::<u32>(m, 0x34), 0];
    let axis = this.doors().at(1).axis().read() as usize;
    if axis < loc.len() {
        loc[axis] = this.doors().at(1).angle().read().to_bits();
    }
    loc[5] = rd::<u32>(m, 0x38);
    matrix_set_rotate(m, f32::from_bits(loc[0]), f32::from_bits(loc[1]), f32::from_bits(loc[2]));
    for k in 0..3usize {
        let o = 0x30 + 4 * k as isize;
        wr::<f32>(m, o, x(rd::<f32>(m, o)).fadd_m(f32::from_bits(loc[3 + k])).to_f32());
    }
    matrix_update_rw(m);
    matrix_dtor(m);
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6AF910, conv = thiscall, name = "CAutomobile::PopBoot", this = "CAutomobile",
           expect = "64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the boot node's RwFrame modelling matrix; the SEH frame is not reproduced")]
    pub fn pop_boot(self) {
        let s = dm_get_door_status(self.ptr().byte_add(DM).into(), 1);
        if s == 0 || s == 2 {
            set_boot_angle(self, 0x5D0);
        }
    }

    #[hook(addr = 0x6AFA20, conv = thiscall, name = "CAutomobile::CloseBoot", this = "CAutomobile",
           expect = "6A FF 68 08 81 84 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the boot node's RwFrame modelling matrix; the SEH frame is not reproduced")]
    pub fn close_boot(self) {
        set_boot_angle(self, 0x5D4);
    }

    #[hook(addr = 0x6AA200, conv = thiscall, name = "CAutomobile::RemoveBonnetInPedCollision", this = "CAutomobile",
           expect = "53 56 8B F1 8B 86 88 06 00 00",
           route = "L2", hazards = "heap-writes",
           note = "SpawnFlyingComponent creates an object (pool, world lists)")]
    pub fn remove_bonnet_in_ped_collision(self) -> GPtr<u8> {
        if !self.car_nodes().at(16).is_some() {
            return GPtr::from_addr(0);
        }
        let dm = self.ptr().byte_add(DM);
        if dm_get_door_status(dm.into(), 0) != 1 && dm_get_door_status(dm.into(), 0) != 3 {
            return GPtr::from_addr(0);
        }
        let lim = x(self.doors().at(0).open_angle().read()).fmul_m(TWO_FIFTHS.get());
        if lim.fcom(x(self.doors().at(0).angle().read())).test_parity(0x05) {
            return GPtr::from_addr(0);
        }
        let obj = spawn_flying_component(self.into(), 0x10, 2);
        audio_add_event_entity(self.ptr().byte_add(0x138), 0x5D, obj);
        set_component_visibility(self.into(), self.car_nodes().at(16).read().into(), 0);
        dm_set_door_status(dm, 0, 4);
        obj
    }
}

#[hook]
impl Plane {
    #[hook(addr = 0x6CABB0, conv = thiscall, name = "CPlane::Fix", this = "CPlane",
           expect = "56 57 8B F9 8D B7 A0 05 00 00",
           route = "L2", hazards = "none")]
    pub fn fix(self) {
        let dm = self.ptr().byte_add(DM);
        dm_reset_damage_status(dm);
        if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::NO_DOORS) {
            for d in 2..6 {
                dm_set_door_status(dm, d as u32, 4);
            }
        }
        self.vehicle_flags().byte_remove(VehicleFlags::IS_DAMAGED);
    }
}

#[hook]
impl QuadBike {
    #[hook(addr = 0x6CE2B0, conv = thiscall, name = "CQuadBike::Fix", this = "CQuadBike",
           expect = "56 57 8B F9 8D B7 A0 05 00 00",
           route = "L2", hazards = "heap-writes",
           note = "the atomic callback writes the RpAtomic flags")]
    pub fn fix(self) {
        let dm = self.ptr().byte_add(DM);
        dm_reset_damage_status(dm);
        for d in 2..6 {
            dm_set_door_status(dm, d as u32, 4);
        }
        self.vehicle_flags().byte_remove(VehicleFlags::IS_DAMAGED);
        rp_clump_for_all_atomics(self.rw_object().read(), 0x004C_7790, GPtr::<u8>::addr(GPtr::from_addr(2)) as u32);
        for w in 0..4 {
            dm_set_wheel_status(dm, w, 0);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_POP_PANEL,
    HOOK_AUTOMOBILE_POP_DOOR,
    HOOK_AUTOMOBILE_FIX_DOOR,
    HOOK_AUTOMOBILE_FIX_PANEL,
    HOOK_AUTOMOBILE_POP_BOOT,
    HOOK_AUTOMOBILE_CLOSE_BOOT,
    HOOK_AUTOMOBILE_REMOVE_BONNET_IN_PED_COLLISION,
    HOOK_PLANE_FIX,
    HOOK_QUAD_BIKE_FIX,
];
