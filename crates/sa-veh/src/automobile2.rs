//! `CAutomobile` (0x988 bytes), its subclasses
//! (`CQuadBike`, `CMonsterTruck`, `CTrailer`) and the static `CDamageManager` node-index helpers.
//! Ported from the 1.0 US bytes; gta-reversed `Automobile.cpp` / `DamageManager.cpp` as reading aids.

use crate::views::{HandlingData, HandlingModelFlags};
use crate::rdata::{ONE_870FD0, ONE_AND_A_HALF_8710C4, QUARTER_8710B0, THREE_TWENTIETHS_8710BC, ONE_FIFTH_8710B8, THREE_TENTHS_871030, THREE_TENTHS_8710B4, THREE_TENTHS_8710C0, THREE_TENTHS_8710C8};
use sa_core::rdata::{ONE_OVER_32768, FORTY, HALF, MINUS_THREE_TENTHS, ONE, ONE_OVER_32767, ZERO, ONE_FIFTH, TWO_FIFTHS, SEVEN_TENTHS};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, g, jne_mask, model_info, rand_at, rd, wr, x, xi};
use sa_core::timer::TIME_STEP;
use sa_world::collision::surface::WET_ROADS;


pub use crate::bindings::audio_add_event_entity;
pub use crate::bindings::bouncing_panel_set_panel as bouncing_panel_set;
pub use sa_world::bindings::dm_get_panel_status;
pub use sa_world::bindings::dm_set_door_status;
pub use sa_world::bindings::door_open;
pub use sa_world::bindings::get_wheel_status as dm_get_wheel_status;
pub use crate::bindings::set_component_visibility;
pub use crate::bindings::spawn_flying_component;
pub use crate::bindings::vehicle_destructor;
pub use sa_rwcore::bindings::frame_get_ltm as rw_frame_get_ltm;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_set_rotate;
pub use sa_core::bindings::matrix_update_rw;
pub use sa_core::bindings::random_float_in_range as random_float;
pub use sa_core::bindings::rp_material_set_texture;
pub use sa_rwcore::bindings::rw_texture_destroy;
pub use sa_world::bindings::audio_add_event;
pub use sa_world::bindings::audio_terminate;
pub use sa_world::bindings::event_group_add;
pub use sa_world::bindings::event_sound_quiet_ctor;
pub use sa_world::bindings::event_sound_quiet_dtor;
pub use sa_world::bindings::fx_kill;
pub use sa_world::bindings::get_adhesion_group;
pub use sa_world::bindings::get_event_global_group;
pub use crate::bindings::automobile_destructor as destructor_call;
pub use crate::bindings::can_doors_be_damaged;
pub use crate::bindings::vehicle_delete;
pub use sa_rwcore::bindings::frame_for_all_objects as rw_frame_for_all_objects;
pub use sa_core::bindings::matrix_ctor_rw as matrix_ctor_attach;
pub use crate::bindings::damage_get_door_status as dm_get_door_status;
pub use crate::bindings::door_is_closed;
pub use crate::bindings::get_car_node_index_from_door as node_from_door_call;
pub use crate::bindings::node_from_panel as node_from_panel_call;
use sa_stream::views::VehicleModelInfo;
use sa_core::views::RpMaterial;
orig! {
    pub fn car_windscreen_shatters(v: GPtr<u8>, explode: u32) = cdecl 0x71C2B0 => unported;
}

/// CRT `floor` (0x8219F0, catalogue-excluded CRT) of the register value passed as a double.
fn x87_floor(v: X87) -> X87 {
    X87::from_f64_exact(sa_stream::modelinfo::vehicle::floor_f64(v.to_f64()))
}

fn forward_speed(v: GPtr<u8>) -> f32 {
    let automobile = Automobile::from(v);
    let fwd = GPtr::<u8>::from(automobile.matrix().read()).byte_add(0x10);
    let s = x(automobile.move_speed().z().read())
        .fmul_m(rd::<f32>(fwd, 8))
        .fadd(x(automobile.move_speed().y().read()).fmul_m(rd::<f32>(fwd, 4)))
        .fadd(x(automobile.move_speed().x().read()).fmul_m(rd::<f32>(fwd, 0)));
    f32::from_bits(f32_of(s).to_bits() & 0x7FFF_FFFF)
}

fn door_of(car: Automobile, d: u32) -> GPtr<u8> {
    car.ptr().byte_add((d.wrapping_mul(3).wrapping_add(0xB7)).wrapping_mul(8) as i32 as isize)
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6B1330, conv = thiscall, name = "CAutomobile::`scalar deleting destructor'", expect = "56 8B F1 E8 A8 4E FF FF", this = "CAutomobile")]
    pub fn scalar_deleting_destructor(self, flags: u32) -> GPtr<u8> {
        destructor_call(self.into());
        if flags & 1 != 0 {
            vehicle_delete(self.into());
        }
        self.into()
    }

    #[hook(addr = 0x6A61E0, conv = thiscall, name = "CAutomobile::Destructor", expect = "6A FF E9 CC BA D5 FF", this = "CAutomobile")]
    pub fn destructor(self) {
        self.vtable().write(0x0087_1120);
        for off in [0x57C, 0x978, 0x97C] {
            let fx = rd::<GPtr<u8>>(self.ptr(), off);
            if !fx.is_null() {
                fx_kill(fx);
                wr::<u32>(self.ptr(), off, 0);
            }
        }
        audio_terminate(self.ptr().byte_add(0x138));
        vehicle_destructor(self.into());
    }

    #[hook(addr = 0x6A2F00, conv = thiscall, name = "CAutomobile::CustomCarPlate_BeforeRenderingStart", expect = "8B 44 24 04 8B 40 24", this = "CAutomobile")]
    pub fn custom_car_plate_before_rendering_start(self, mi: GPtr<u8>) {
        let vehicle_model_info = VehicleModelInfo::from(mi);
        let mat = GPtr::<u8>::from(vehicle_model_info.plate_material().read());
        if mat.is_null() {
            return;
        }
        let tex = GPtr::<u8>::from(RpMaterial::from(mat).texture().read());
        wr::<u32>(tex, 0x54, rd::<u32>(tex, 0x54).wrapping_add(1));
        let plate = self.custom_car_plate().read();
        g::<u32>(0xC1BFD8).write(tex.addr() as u32);
        rp_material_set_texture(mat, plate.into());
    }

    #[hook(addr = 0x6A2F30, conv = thiscall, name = "CAutomobile::CustomCarPlate_AfterRenderingStop", expect = "8B 44 24 04 8B 40 24", this = "CAutomobile")]
    pub fn custom_car_plate_after_rendering_stop(self, mi: GPtr<u8>) {
        let vehicle_model_info = VehicleModelInfo::from(mi);
        let mat = GPtr::<u8>::from(vehicle_model_info.plate_material().read());
        if mat.is_null() {
            return;
        }
        rp_material_set_texture(mat, g::<GPtr<u8>>(0xC1BFD8).read());
        rw_texture_destroy(g::<GPtr<u8>>(0xC1BFD8).read());
        g::<u32>(0xC1BFD8).write(0);
    }

    /// The position row of the node's LTM when the node (+0x648, no range check) exists; else `out`
    /// untouched.
    #[hook(addr = 0x6A2210, conv = thiscall, name = "CAutomobile::GetComponentWorldPosition", expect = "8B 44 24 04 8B 84 81 48 06 00 00", this = "CAutomobile")]
    pub fn get_component_world_position(self, comp: i32, out: GPtr<u32>) {
        let node = rd::<GPtr<u8>>(self.ptr(), (comp as isize).wrapping_mul(4).wrapping_add(0x648));
        if node.is_null() {
            return;
        }
        let ltm = rw_frame_get_ltm(node);
        for k in 0..3 {
            out.byte_add(4 * k).write(rd::<u32>(ltm, 0x30 + 4 * k));
        }
    }
}

#[hook(addr = 0x6C26A0, conv = cdecl, name = "CDamageManager::GetCarNodeIndexFromPanel", expect = "8B 4C 24 04 83 C8 FF")]
pub fn get_car_node_index_from_panel(panel: u32) -> i32 {
    match panel {
        0 => 0xF,
        1 => 0xE,
        4 => 0x12,
        5 => 0xC,
        6 => 0xD,
        _ => -1,
    }
}

#[hook(addr = 0x6C26F0, conv = cdecl, name = "CDamageManager::GetCarNodeIndexFromDoor", expect = "8B 4C 24 04 83 C8 FF")]
pub fn get_car_node_index_from_door(door: u32) -> i32 {
    match door {
        0 => 0x10,
        1 => 0x11,
        2 => 0xA,
        3 => 8,
        4 => 0xB,
        5 => 9,
        _ => -1,
    }
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A29C0, conv = thiscall, name = "CAutomobile::ProcessControlCollisionCheck", expect = "6A FF 68 C8 7E 84 00", this = "CAutomobile")]
    pub fn process_control_collision_check(self, apply_speed: u32) {
        crate::bike2::control_collision_check(self.into(), apply_speed, 0x870FD0, 0x7D4);
    }
}

fn car_node(car: Automobile, node: i32) -> GPtr<u8> {
    rd::<GPtr<u8>>(car.ptr(), (node as isize).wrapping_mul(4).wrapping_add(0x648))
}

fn node_damageable(car: Automobile, node: i32) -> bool {
    let mi = model_info(i32::from(car.model_index().read() as i16));
    let vs = rd::<GPtr<u8>>(mi, 0x5C);
    rd::<u32>(vs, 0x310) & 1u32.wrapping_shl(node as u32) != 0
}

fn free_bouncing_panel(car: Automobile, node: i32) -> Result<isize, ()> {
    for k in 0..4isize {
        let id = car.panels().at(k as usize).frame_id().read();
        if id == 0xFFFF {
            return Ok(k);
        }
        if i32::from(id as i16) == node {
            return Err(());
        }
    }
    Err(())
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6B1350, conv = thiscall, name = "CAutomobile::SetBumperDamage", expect = "53 55 56 57 8B 7C 24 14", this = "CAutomobile")]
    pub fn set_bumper_damage(self, panel: u32, skip_flying: u32) {
        let status = dm_get_panel_status(self.ptr().byte_add(0x5A0), panel) as u8;
        let node = (node_from_panel_call(panel) as u32) as i32;
        let frame = car_node(self, node);
        if frame.is_null() || !node_damageable(self, node) {
            return;
        }
        match status {
            2 => {
                if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::BOUNCE_PANELS) {
                    return;
                }
                let Ok(k) = free_bouncing_panel(self, node) else {
                    return;
                };
                let r = rand_at(0x6B13F9);
                let v = xi(r)
                    .fmul_m(ONE_OVER_32767.get())
                    .fmul_m(MINUS_THREE_TENTHS.get())
                    .fsub_m(ONE_FIFTH.get());
                bouncing_panel_set(
                    self.ptr().byte_add(0x6AC + 0x20 * k),
                    node as u32,
                    0,
                    f32_of(v).to_bits(),
                );
            }
            1 => set_component_visibility(self.into(), frame, 2),
            3 => {
                if skip_flying as u8 == 0 {
                    spawn_flying_component(self.into(), node, 0);
                }
                set_component_visibility(self.into(), car_node(self, node), 0);
            }
            _ => {}
        }
    }

    /// Status 3: flying component (type 5), or with skipFlying the windscreen shatters (panel 4);
    /// visibility 0.
    #[hook(addr = 0x6B1480, conv = thiscall, name = "CAutomobile::SetPanelDamage", expect = "53 55 56 57 8B 7C 24 14", this = "CAutomobile")]
    pub fn set_panel_damage(self, panel: u32, skip_flying: u32) {
        let status = dm_get_panel_status(self.ptr().byte_add(0x5A0), panel) as u8;
        let node = (node_from_panel_call(panel) as u32) as i32;
        let frame = car_node(self, node);
        if frame.is_null() || !node_damageable(self, node) {
            return;
        }
        match status {
            2 => {
                if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::BOUNCE_PANELS) {
                    return;
                }
                if let Ok(k) = free_bouncing_panel(self, node)
                    && node != 0x12
                    && node != 0xF
                    && node != 0xE
                {
                    let r = random_float(f32::from_bits(0xBE4C_CCCD), f32::from_bits(0xBF00_0000)).to_f64();
                    let r = f32_of(X87::from_f64_exact(r));
                    bouncing_panel_set(self.ptr().byte_add(0x6AC + 0x20 * k), node as u32, 1, r.to_bits());
                }
                set_component_visibility(self.into(), car_node(self, node), 2);
            }
            1 => {
                if panel == 4 {
                    audio_add_event(self.ptr().byte_add(0x138), 0x5B, 0.0);
                }
                set_component_visibility(self.into(), car_node(self, node), 2);
            }
            3 => {
                if skip_flying as u8 == 0 {
                    spawn_flying_component(self.into(), node, 5);
                } else if panel == 4 {
                    car_windscreen_shatters(self.into(), 0);
                }
                set_component_visibility(self.into(), car_node(self, node), 0);
            }
            _ => {}
        }
    }

    /// With a node for the door: - doors that cannot be damaged (`CanDoorsBeDamaged` false) with
    /// status > 2: the boot (door 1) goes on below; doors 2..
    #[hook(addr = 0x6B1600, conv = thiscall, name = "CAutomobile::SetDoorDamage", expect = "6A FF 68 78 81 84 00", this = "CAutomobile")]
    pub fn set_door_damage(self, door: u32, skip_flying: u32) {
        let dm = self.ptr().byte_add(0x5A0);
        let mut status = dm_get_door_status(dm.into(), door as i32) as u8;
        let node = (node_from_door_call(door) as u32) as i32;
        if car_node(self, node).is_null() {
            return;
        }
        let boot = if can_doors_be_damaged(self.into()) == 0 && status > 2 && door != 0 {
            if door != 1 {
                door_open(door_of(self, door), 0.0);
                dm_set_door_status(dm, (door as i32) as u32, 2);
                return;
            }
            true
        } else {
            door == 1
        };
        if boot && (rd::<u8>(Vehicle::from(self).handling_data().read(), 0xCC) as i8) < 0 {
            if status == 1 {
                status = if node_damageable(self, node) { 2 } else { 4 };
            } else if status == 3 {
                status = 4;
            }
            dm_set_door_status(dm, 1, u32::from(status));
        }
        match status {
            2 => {
                if node_damageable(self, node) {
                    set_component_visibility(self.into(), car_node(self, node), 2);
                }
                let d = door_of(self, door);
                let angle = x(rd::<f32>(d, 0x10));
                if !angle.fcom(x(ZERO.get())).test_parity(0x44) {
                    return;
                }
                wr::<u32>(d, 0xC, 0);
                wr::<u32>(d, 0x10, 0);
                wr::<u32>(d, 0x14, 0);
                let mut m = crate::bike2::StackMatrix::new();
                let mp = m.ptr();
                matrix_ctor_attach(mp, car_node(self, node).byte_add(0x10), 0);
                let saved = [rd::<f32>(mp, 0x30), rd::<f32>(mp, 0x34), rd::<f32>(mp, 0x38)];
                matrix_set_rotate(mp, 0.0, 0.0, 0.0);
                for (k, s) in saved.into_iter().enumerate() {
                    let o = 0x30 + 4 * k as isize;
                    wr::<f32>(mp, o, f32_of(x(rd::<f32>(mp, o)).fadd_m(s)));
                }
                matrix_update_rw(mp);
                audio_add_event(self.ptr().byte_add(0x138), door.wrapping_add(0x54), 0.0);
                matrix_dtor(mp);
            }
            4 => {
                if skip_flying as u8 == 0 {
                    if door == 0 {
                        let obj = spawn_flying_component(self.into(), node, 3);
                        audio_add_event_entity(self.ptr().byte_add(0x138), 0x5D, obj);
                    } else {
                        spawn_flying_component(self.into(), node, if door == 1 { 4 } else { 2 });
                    }
                }
                set_component_visibility(self.into(), car_node(self, node), 0);
            }
            1 | 3 => {
                rw_frame_for_all_objects(car_node(self, node), 0x4C_7B90, GPtr::<u8>::addr(GPtr::from_addr(0x400)) as u32);
                if door == 0 {
                    self.doors().at(0).ang_vel().write(f32::from_bits(0x3E4C_CCCD));
                }
            }
            _ => {}
        }
    }
}

/// Built on the stack, added to the global event group, destroyed (OpenDoor's door sound events;
/// the object fits the original's 0x2C-byte slot).
pub(crate) fn add_sound_quiet_event(ped: GPtr<u8>, volume: f32) {
    let mut pos = [0u32; 3];
    let mut ev = [0u32; 11];
    let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
    event_sound_quiet_ctor(
        evp,
        ped,
        volume,
        0xFFFF_FFFF,
        GPtr::from_raw(pos.as_mut_ptr()).cast(),
    );
    let grp = get_event_global_group();
    event_group_add(grp, evp, 0);
    event_sound_quiet_dtor(evp);
}

#[hook]
impl Automobile {
    /// Was closed and the angle changed (+4 != +0xC, `test ah, 44h; jnp`):
    /// `SetAtomicFlagCB(0x400)`, with playSound audio event door + 0x4E and, with a ped, a quiet
    /// sound event (60.0). Finally the rotation vector gets the door angle (+0xC) on the door's
    /// axis (+0xA, unchecked: the original indexes its own stack; axes 3..23 land on the saved
    /// position / the matrix in the same order here, larger ones are not modelled), SetRotate, pos
    /// += saved, UpdateRW.
    #[hook(addr = 0x6A6AE0, conv = thiscall, name = "CAutomobile::OpenDoor", expect = "64 A1 00 00 00 00", this = "CAutomobile")]
    pub fn open_door(self, ped: GPtr<u8>, node: i32, door: u32, ratio: f32, play_sound: u32) {
        let frame = car_node(self, node);
        if frame.is_null() {
            return;
        }
        // the original's stack: rotation (3), saved position (3), CMatrix (0x48 bytes)
        let mut st = [0u32; 24];
        let base = GPtr::from_raw(st.as_mut_ptr()).cast::<u8>();
        let mp = base.byte_add(0x18);
        matrix_ctor_attach(mp, frame.byte_add(0x10), 0);
        for k in 0..3 {
            wr::<u32>(base, 0xC + 4 * k, rd::<u32>(mp, 0x30 + 4 * k));
        }
        let d = door_of(self, door);
        for k in 0..3 {
            wr::<u32>(base, 4 * k, 0);
        }
        let was_closed = door_is_closed(d.into()) != 0;
        if was_closed {
            rw_frame_for_all_objects(car_node(self, node), 0x4C_7BB0, GPtr::<u8>::addr(GPtr::from_addr(0x400)) as u32);
        }
        door_open(d, ratio);
        if was_closed {
            if x(rd::<f32>(d, 4)).fcom(x(rd::<f32>(d, 0xC))).test_parity(0x44) {
                rw_frame_for_all_objects(car_node(self, node), 0x4C_7B90, GPtr::<u8>::addr(GPtr::from_addr(0x400)) as u32);
                if play_sound as u8 != 0 {
                    audio_add_event(self.ptr().byte_add(0x138), door.wrapping_add(0x4E), 0.0);
                    if !ped.is_null() {
                        add_sound_quiet_event(ped, 60.0);
                    }
                }
            }
        } else if !x(ratio).fcom(x(ZERO.get())).test_parity(0x44) {
            let dm = self.ptr().byte_add(0x5A0);
            if dm_get_door_status(dm.into(), door as i32) == 1 {
                dm_set_door_status(dm, (door as i32) as u32, 0);
            } else if dm_get_door_status(dm.into(), door as i32) == 3 {
                dm_set_door_status(dm, (door as i32) as u32, 2);
            }
            if play_sound as u8 != 0 {
                audio_add_event(self.ptr().byte_add(0x138), door.wrapping_add(0x54), 0.0);
                if !ped.is_null() {
                    add_sound_quiet_event(ped, 120.0);
                }
            }
        }
        let axis = rd::<u8>(d, 0xA) as isize;
        let angle = f32_of(x(rd::<f32>(d, 0xC)));
        if axis < 24 {
            wr::<f32>(base, 4 * axis, angle);
        }
        let (rx, ry, rz) = (rd::<f32>(base, 0), rd::<f32>(base, 4), rd::<f32>(base, 8));
        matrix_set_rotate(mp, rx, ry, rz);
        for k in 0..3 {
            let o = 0x30 + 4 * k;
            wr::<f32>(
                mp,
                o,
                f32_of(x(rd::<f32>(mp, o)).fadd_m(rd::<f32>(base, 0xC + 4 * k))),
            );
        }
        matrix_update_rw(mp);
        matrix_dtor(mp);
    }

    /// The x87 stack order, f32 stores and the twice-called GetWheelStatus are kept.
    #[hook(addr = 0x6A47F0, conv = thiscall, name = "CAutomobile::DoBurstAndSoftGroundRatios", expect = "55 8B EC 83 E4 F8", this = "CAutomobile")]
    pub fn do_burst_and_soft_ground_ratios(self) {
        let mi = model_info(i32::from(self.model_index().read() as i16));
        let s = forward_speed(self.into());
        let one = ONE_870FD0.get();
        let dm = self.ptr().byte_add(0x5A0);
        for i in 0..4isize {
            let r_off = 0x7D4 + 4 * i;
            let comp = || {
                x(self.suspension_line_length().at(i as usize).read())
                    .fsub_m(self.suspension_spring_length().at(i as usize).read())
                    .fdiv_m(self.suspension_line_length().at(i as usize).read())
            };
            let surf = self.wheel_col_point().at(i as usize).surface_type_b().read();
            if dm_get_wheel_status(dm, (i as i32) as u32) == 2 {
                wr::<u32>(self.ptr(), r_off, ONE_870FD0.get().to_bits());
                continue;
            }
            if dm_get_wheel_status(dm, (i as i32) as u32) == 1 {
                let r = rand_at(0x6A4875);
                let a = xi(r & 0xFFFF).fmul_m(ONE_OVER_32768.get());
                let b = x(s).fmul_m(FORTY.get());
                let n = (b.ftol() as u32 & 0xFFFF) as i32 + 0x62;
                if (a.fmul(xi(n)).ftol() as u32 as i32) >= 100 {
                    continue;
                }
                let v = comp()
                    .fmul_m(QUARTER_8710B0.get())
                    .fadd_m(rd::<f32>(self.ptr(), r_off));
                wr::<f32>(self.ptr(), r_off, f32_of(v));
                if !jne_mask(v, x(one), 0x41) {
                    wr::<u32>(self.ptr(), r_off, ONE_870FD0.get().to_bits());
                }
                continue;
            }
            if !x(rd::<f32>(self.ptr(), r_off)).fcom(x(one)).test_parity(0x05)
                && get_adhesion_group(
                    GPtr::from_addr(0xB7_9538),
                    u32::from(self.wheel_col_point().at(i as usize).surface_type_b().read()),
                ) == 4
                && self.model_index().read() != 0x1B0
            {
                let hf = self.handling_flags_int_value().read() as u32;
                let k = if hf & 0x20_0000 != 0 {
                    THREE_TWENTIETHS_8710BC.get()
                } else if hf & 0x10_0000 != 0 {
                    ONE_FIFTH_8710B8.get()
                } else {
                    THREE_TENTHS_8710B4.get()
                };
                let m = SEVEN_TENTHS.get();
                let q = x(s)
                    .fdiv_m(THREE_TENTHS_871030.get())
                    .fmul_m(m)
                    .fsubr_m(ONE.get());
                let q = q.fsub(x(WET_ROADS.get()).fmul_m(m));
                let floor_q = TWO_FIFTHS.get();
                let q = if jne_mask(x(floor_q), q, 0x41) {
                    q
                } else {
                    x(floor_q)
                };
                let pq = comp().fmul(q);
                let v = x(k).fmul(pq).fadd_m(rd::<f32>(self.ptr(), r_off));
                wr::<f32>(self.ptr(), r_off, f32_of(v));
                if !jne_mask(v, x(one), 0x41) {
                    wr::<u32>(self.ptr(), r_off, ONE_870FD0.get().to_bits());
                }
                continue;
            }
            if x(rd::<f32>(self.ptr(), r_off))
                .fcom(x(ONE.get()))
                .test_parity(0x05)
                || surf != 0xB2
            {
                continue;
            }
            let w = rd::<f32>(mi, if i == 0 || i == 2 { 0x40 } else { 0x44 });
            let mut w2 = x(w)
                .fmul_m(HALF.get())
                .fdivr_m(ONE_AND_A_HALF_8710C4.get());
            let c8 = THREE_TENTHS_8710C8.get();
            if !jne_mask(x(s), x(c8), 0x41) {
                w2 = w2.fmul(x(s).fdiv_m(c8));
            }
            let t = f32_of(x(ONE.get()).fdiv(w2));
            let x1 = self.wheel_rotation().at(i as usize).read();
            let a = x(t).fmul_m(x1);
            let sa = f32_of(a);
            let f1 = f32_of(x87_floor(a).fsubr_m(sa));
            let x2 = self.wheel_speed().at(i as usize).read();
            let b = x(TIME_STEP.get()).fmul_m(x2).fadd_m(x1).fmul_m(t);
            let tb = f32_of(b);
            let f2 = x87_floor(b).fsubr_m(tb);
            let zero = x(ZERO.get());
            let reduce = if !jne_mask(x(x2), zero, 0x41) && !f2.fcom(x(f1)).test_parity(0x05) {
                true
            } else if x(x2).fcom(zero).test_parity(0x05) {
                false
            } else {
                !jne_mask(f2, x(f1), 0x41)
            };
            if reduce {
                let v = comp()
                    .fmul_m(THREE_TENTHS_8710C0.get())
                    .fsubr_m(rd::<f32>(self.ptr(), r_off));
                let lo = ONE_FIFTH.get();
                let v = if v.fcom(x(lo)).test_any(0x41) { x(lo) } else { v };
                wr::<f32>(self.ptr(), r_off, f32_of(v));
            }
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_SCALAR_DELETING_DESTRUCTOR,
    HOOK_AUTOMOBILE_DESTRUCTOR,
    HOOK_AUTOMOBILE_CUSTOM_CAR_PLATE_BEFORE_RENDERING_START,
    HOOK_AUTOMOBILE_CUSTOM_CAR_PLATE_AFTER_RENDERING_STOP,
    HOOK_AUTOMOBILE_GET_COMPONENT_WORLD_POSITION,
    HOOK_GET_CAR_NODE_INDEX_FROM_PANEL,
    HOOK_GET_CAR_NODE_INDEX_FROM_DOOR,
    HOOK_AUTOMOBILE_PROCESS_CONTROL_COLLISION_CHECK,
    HOOK_AUTOMOBILE_SET_BUMPER_DAMAGE,
    HOOK_AUTOMOBILE_SET_PANEL_DAMAGE,
    HOOK_AUTOMOBILE_SET_DOOR_DAMAGE,
    HOOK_AUTOMOBILE_OPEN_DOOR,
    HOOK_AUTOMOBILE_DO_BURST_AND_SOFT_GROUND_RATIOS,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
