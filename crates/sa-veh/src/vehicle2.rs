//! `CVehicle`, second pass (docs/arch/veh-port.md): passenger/driver bookkeeping, render
//! helpers (the RenderWare calls stay original through `orig!`), lighting, small state checks, the
//! vehicle pool's operator new/delete. Ported from the 1.0 US bytes; gta-reversed `Vehicle.cpp` and
//! docs/re/specs/VEH as reading aids.

use crate::rdata::{THREE_HUNDRED_871DD4, ONE_OVER_50000, FIFTEEN_AND_FIFTEEN_SIXTEENTHS, MINUS_ONE_POINT_1};
use sa_core::rdata::{EIGHT, HALF, MINUS_ONE_FIFTIETH, MINUS_ONE_TENTH, MINUS_ONE_FIFTH, MINUS_FOUR_FIFTHS, MINUS_NINE_TENTHS, ONE, ONE_OVER_32767, ONE_SIXTEENTH, ONE_THIRTIETH, THOUSAND, QUARTER, SIXTEEN, SIXTEEN_AND_TWO_THIRDS, THIRTY_TWO, TWO_HUNDRED_FIFTY, ZERO, ONE_OVER_2500, ONE_FIFTIETH, ONE_TWENTIETH, TWO_FIFTHS, FOUR_FIFTHS};
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use sa_world::views::VehicleRenderLightsFlags;
use sa_core::view::View;
use sa_core::views::{Entity, EntityFlags, PhysicalFlags};
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use sa_math::x87::X87;

use crate::common::{b, ftol32, g, rand_at, rand_frac, rd, wr, x, xi};


pub use sa_core::bindings::activate_directional as light_activate_directional;
pub use sa_core::bindings::atexit;
pub use sa_core::bindings::deactivate_directional as light_deactivate_directional;
pub use sa_core::bindings::set_ambient_colours as light_set_ambient_colours;
pub use sa_stream::bindings::col_model_ctor;
pub use sa_world::bindings::collision_data_ctor;
pub use sa_world::bindings::entity_render;
pub use sa_world::bindings::remove_lights_affecting_object as point_lights_remove_lights_affecting_object;
pub use sa_world::bindings::renderer_setup_lighting_for_entity;
pub use sa_core::bindings::eh_vector_ctor as eh_vector_constructor_iterator;
pub use crate::bindings::is_law_enforcement_vehicle;
use sa_stream::views::VehicleModelInfo;
use sa_core::views::RwTexture;
use sa_world::views::ColPoint;
use sa_stream::views::BaseModelInfo;
use sa_core::views::Vector;
use sa_world::views::AutoPilotCarCtrlFlags;
use sa_stream::shared::TXD_POOL;
use sa_world::globals::DN_BALANCE;
use sa_pop::carctrl::CAR_COUNTS;
use sa_stream::modelinfo::vehicle::COMPS_USED;
use sa_stream::modelinfo::vehicle::REMAP_TEXTURE;
orig! {
    pub fn set_dirt_textures(mi: GPtr<u8>, level: i32) = cdecl 0x5D5DB0 => unported;
    pub fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
    pub fn reset_editable_materials(clump: GPtr<u8>) = cdecl 0x4C8460 => unported;
    pub fn custom_car_plate_after_rendering_stop(a: GPtr<u8>, mi: GPtr<u8>) = thiscall 0x6A2F30 => unported;
    pub fn vehicle_pool_new(pool: GPtr<u8>) -> GPtr<u8> = thiscall 0x6E2A50 => unported;
}

const VEHICLE_POOL: usize = 0xB74494;
const MODEL_INFO_PTRS: usize = 0xA9B0C8;

fn mi_of(v: Vehicle) -> GPtr<u8> {
    g::<GPtr<u8>>(MODEL_INFO_PTRS + 4 * (i32::from(v.model_index().read() as i16) as u32 as usize)).read()
}

/// AL = bit 5 of byte `+0x428` (EAX's upper bytes are the caller's).
#[hook(addr = 0x4F4CA0, conv = thiscall, name = "FUN_004f4ca0", expect = "8A 81 28 04 00 00", this = "CVehicle")]
pub fn flag_428_bit5(v: Vehicle) -> u8 {
    (rd::<u8>(v.ptr(), 0x428) >> 5) & 1
}

/// EAX = 1 when the word at `+0x45C` is neither 0 nor 0xFFFF and the entity type/status byte `+0x36
/// & 0xF8` is not 0x28, else 0.
#[hook(addr = 0x4F4CE0, conv = thiscall, name = "FUN_004f4ce0", expect = "66 8B 81 5C 04 00 00", this = "CVehicle")]
pub fn has_valid_45c(v: Vehicle) -> u32 {
    let w = v.alarm_state().read();
    if w == 0 || w == 0xFFFF || v.info().status().get() == 5 {
        0
    } else {
        1
    }
}

#[hook(addr = 0x5533D0, conv = thiscall, name = "CVehicle::RemoveLighting", expect = "F7 41 40 00 00 00 20", this = "CVehicle")]
pub fn remove_lighting(v: Vehicle, _reset: u32) {
    if !v.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
        point_lights_remove_lights_affecting_object();
    }
    light_set_ambient_colours();
    light_deactivate_directional();
}

/// `Light::ActivateDirectional()`, then the result of `CRenderer::SetupLightingForEntity(this)`
/// (whole EAX).
#[hook(addr = 0x553F20, conv = thiscall, name = "CVehicle::SetupLighting", expect = "56 8B F1 E8 58 1D 1E 00", this = "CVehicle")]
pub fn setup_lighting(v: Vehicle) -> u32 {
    light_activate_directional();
    renderer_setup_lighting_for_entity(v.into())
}

/// Stores the atomic at `*data` when its object flags (`+2`) have bit 2 (rpATOMICRENDER); returns
/// the atomic.
#[hook(addr = 0x6A0750, conv = cdecl, name = "GetCurrentAtomicObjectCB", expect = "8B 44 24 04 F6 40 02 04")]
pub fn get_current_atomic_object_cb(atomic: GPtr<u8>, data: GPtr<GPtr<u8>>) -> GPtr<u8> {
    if rd::<u8>(atomic, 2) & 4 != 0 {
        data.write(atomic);
    }
    atomic
}

#[hook(addr = 0x853DF0, conv = cdecl, name = "__init_s_TestBladeCol", expect = "B9 38 CD C1 00")]
pub fn init_s_test_blade_col() {
    col_model_ctor(GPtr::from_addr(0xC1CD38));
    atexit(0x856A50);
}

#[hook(addr = 0x853E10, conv = cdecl, name = "__init_s_TestBladeColData", expect = "B9 68 CD C1 00")]
pub fn init_s_test_blade_col_data() -> GPtr<u8> {
    collision_data_ctor(GPtr::from_addr(0xC1CD68))
}

#[hook(addr = 0x853DC0, conv = cdecl, name = "__init_CVehicle__m_aSpecialColModel", expect = "68 00 F7 40 00")]
pub fn init_special_col_model() {
    eh_vector_constructor_iterator(GPtr::from_addr(0xC1CC78), 0x30, 4, 0x40FB60, 0x40F700);
    atexit(0x856A30);
}

#[hook(addr = 0x6D29E0, conv = thiscall, name = "CVehicle::UpdatePassengerList", expect = "8A 81 84 04 00 00", this = "CVehicle")]
pub fn update_passenger_list(v: Vehicle) {
    if v.num_passengers().read() != 0 && (0..8).any(|k| rd::<u32>(v.ptr(), 0x464 + 4 * k) != 0) {
        return;
    }
    v.num_passengers().write(0);
}

#[hook(addr = 0x6D0E60, conv = thiscall, name = "CVehicle::Render", expect = "56 8B F1 D9 86 B0 04 00 00", this = "CVehicle")]
pub fn render(v: Vehicle) {
    let level = ftol32(x(v.dirt_level().read())) & 0xF;
    set_dirt_textures(mi_of(v), level);
    entity_render(v.into());
}

#[hook(addr = 0x6D0E20, conv = thiscall, name = "CVehicle::ResetAfterRender", expect = "A1 24 7B C9 00", this = "CVehicle")]
pub fn reset_after_render(v: Vehicle) {
    rw_render_state_set(0x14, 2);
    reset_editable_materials(v.rw_object().read());
    if (v.kind().read().into_raw() as u32) == 0 {
        custom_car_plate_after_rendering_stop(v.into(), mi_of(v));
    }
}

/// Models 407 (firetruk), 416 (ambulan), 423 (mrwhoop) -> true, 432 (rhino) -> false, otherwise
/// `IsLawEnforcementVehicle() != 0` (`setne al`).
#[hook(addr = 0x6D8470, conv = thiscall, name = "CVehicle::UsesSiren", expect = "0F BF 41 22 05 69 FE FF FF", this = "CVehicle")]
pub fn uses_siren(v: Vehicle) -> u8 {
    match i32::from(v.model_index().read() as i16) {
        407 | 416 | 423 => 1,
        432 => 0,
        _ => b(is_law_enforcement_vehicle(v.into()) != 0),
    }
}

/// sets/clears bit 0 of `+0x428` and keeps `CCarCtrl::NumLawEnforcerCars` counting the change.
#[hook(addr = 0x6D2330, conv = thiscall, name = "CVehicle::ChangeLawEnforcerState", expect = "8A 44 24 04 84 C0", this = "CVehicle")]
pub fn change_law_enforcer_state(v: Vehicle, on: u32) {
    let f = rd::<u8>(v.ptr(), 0x428);
    let n = CAR_COUNTS.ptr().cast::<i32>();
    if on as u8 != 0 {
        if f & 1 == 0 {
            wr::<u8>(v.ptr(), 0x428, f | 1);
            n.write(n.read().wrapping_add(1));
        }
    } else if f & 1 != 0 {
        wr::<u8>(v.ptr(), 0x428, f & 0xFE);
        n.write(n.read().wrapping_sub(1));
    }
}

/// Null -> false; else whether one of the 8 passenger slots holds it.
#[hook(addr = 0x6D1BD0, conv = thiscall, name = "CVehicle::IsPassenger-Ped", expect = "8B 54 24 04 85 D2", this = "CVehicle")]
pub fn is_passenger_ped(v: Vehicle, ped: GPtr<u8>) -> u8 {
    if ped.is_null() {
        return 0;
    }
    b((0..8).any(|k| rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * k) == ped))
}

#[hook(addr = 0x6E2D50, conv = cdecl, name = "new", expect = "8B 0D 94 44 B7 00")]
pub fn operator_new(_size: u32) -> GPtr<u8> {
    vehicle_pool_new(g::<GPtr<u8>>(VEHICLE_POOL).read())
}

#[hook(addr = 0x6E2D90, conv = cdecl, name = "delete", expect = "8B 4C 24 04 56")]
pub fn operator_delete(p: GPtr<u8>) {
    let pool = g::<GPtr<u8>>(VEHICLE_POOL).read();
    let d = (p.addr() as u32).wrapping_sub(rd::<u32>(pool, 0)) as i32;
    let slot = d / 0xA18;
    let map = rd::<GPtr<u8>>(pool, 4).byte_add(slot as isize);
    map.write(map.read() | 0x80);
    if slot < rd::<i32>(pool, 0xC) {
        wr::<i32>(pool, 0xC, slot);
    }
}

pub use crate::bindings::vis_get_model_info;
pub use sa_rwcore::bindings::frame_for_all_children as rw_frame_for_all_children;
pub use sa_rwcore::bindings::rp_atomic_destroy;
pub use sa_stream::bindings::get_atomic_id as vis_get_atomic_id;
pub use sa_stream::bindings::model_info_remove_ref as base_model_info_remove_ref;
pub use sa_stream::bindings::ped_is_player;
pub use sa_stream::bindings::rp_clump_remove_atomic;
pub use sa_world::bindings::ped_pre_render_after_test;
pub use sa_rwcore::bindings::frame_for_all_objects as rw_frame_for_all_objects;
orig! {
    pub fn entity_render_virtual(e: GPtr<u8>) = thiscall vslot 0x48 => unported;
}

/// `matrix.up.z <= -0.9` (fcomp + `test ah, 0x41` + `jp`: NaN gives false).
#[hook(addr = 0x6D1D90, conv = thiscall, name = "CVehicle::IsUpsideDown", expect = "83 EC 0C 8B 49 14", this = "CVehicle")]
pub fn is_upside_down(v: Vehicle) -> u8 {
    let z = v.matrix().get().up().z().read();
    b(!x(z).fcom(x(MINUS_NINE_TENTHS.get())).test_parity(0x41))
}

/// `right.z >= 0.8` (not below) or `right.z <= -0.8`; NaN gives false.
#[hook(addr = 0x6D1DD0, conv = thiscall, name = "CVehicle::IsOnItsSide", expect = "83 EC 0C 8B 41 14", this = "CVehicle")]
pub fn is_on_its_side(v: Vehicle) -> u8 {
    let z = x(v.matrix().get().right().z().read());
    if !z.fcom(x(FOUR_FIFTHS.get())).test_any(0x01) {
        return 1;
    }
    b(!z.fcom(x(MINUS_FOUR_FIFTHS.get())).test_parity(0x41))
}

/// When the atomic id has bit 0 or 1, the atomic's flags byte (`+2`) becomes 4 (rpATOMICRENDER) if
/// `id & 3 == state`, else 0.
#[hook(addr = 0x6D2690, conv = cdecl, name = "CVehicle::SetVehicleAtomicVisibilityCB-Object", expect = "56 8B 74 24 08")]
pub fn set_vehicle_atomic_visibility_cb_object(atomic: GPtr<u8>, state: u32) -> GPtr<u8> {
    if vis_get_atomic_id(atomic) & 3 != 0 {
        let id = vis_get_atomic_id(atomic) & 3;
        wr::<u8>(atomic, 2, if id == state { 4 } else { 0 });
    }
    atomic
}

#[hook(addr = 0x6D1230, conv = thiscall, name = "CVehicle::ProcessWheelRotation", expect = "8B 44 24 04 48", this = "CVehicle")]
pub fn process_wheel_rotation(_v: Vehicle, state: u32, fwd: GPtr<f32>, speed: GPtr<f32>, radius: f32) -> X87 {
    match state {
        1 => x(MINUS_ONE_POINT_1.get()),
        3 => x(ZERO.get()),
        _ => {
            let a = |k: usize| fwd.wrapping_index(k as i32).read();
            let s = |k: usize| speed.wrapping_index(k as i32).read();
            let z = x(a(2)).fmul_m(s(2));
            let y = x(a(1)).fmul_m(s(1));
            let sum = z.fadd(y);
            let xx = x(a(0)).fmul_m(s(0));
            sum.fadd(xx).fdiv_m(radius).fchs()
        }
    }
}

/// An atomic with a model info (an upgrade) is removed from its clump, destroyed, and the model
/// info's reference released.
#[hook(addr = 0x6D34D0, conv = cdecl, name = "CVehicle::RemoveAllUpgradesCB", expect = "56 8B 74 24 08")]
pub fn remove_all_upgrades_cb(atomic: GPtr<u8>, _data: u32) -> GPtr<u8> {
    let mi = vis_get_model_info(atomic);
    if !mi.is_null() {
        rp_clump_remove_atomic(rd::<GPtr<u8>>(atomic, 0x3C), atomic);
        rp_atomic_destroy(atomic);
        base_model_info_remove_ref(mi.cast::<sa_stream::shared::CBaseModelInfo>());
    }
    atomic
}

fn for_driving_occupants(v: Vehicle, f: impl Fn(GPtr<u8>)) {
    let d: Ped = v.driver().get();
    if !d.is_null() && (d.ped_state().read() as u32) == 0x32 {
        f(d.into());
    }
    for k in 0..8 {
        let p = rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * k);
        if !p.is_null() && rd::<u32>(p, 0x530) == 0x32 {
            f(p);
        }
    }
}

#[hook(addr = 0x6D3DB0, conv = thiscall, name = "CVehicle::PreRenderDriverAndPassengers", expect = "56 8B F1 8B 8E 60 04 00 00", this = "CVehicle")]
pub fn pre_render_driver_and_passengers(v: Vehicle) {
    for_driving_occupants(v, ped_pre_render_after_test);
}

#[hook(addr = 0x6D3D60, conv = thiscall, name = "CVehicle::RenderDriverAndPassengers", expect = "56 8B F1 8B 8E 60 04 00 00", this = "CVehicle")]
pub fn render_driver_and_passengers(v: Vehicle) {
    for_driving_occupants(v, entity_render_virtual);
}

#[hook(addr = 0x6D2700, conv = thiscall, name = "CVehicle::SetComponentVisibility", expect = "56 8B 74 24 08", this = "CVehicle")]
pub fn set_component_visibility(v: Vehicle, frame: GPtr<u8>, state: u32) {
    if frame.is_null() {
        return;
    }
    if state == 2 {
        v.vehicle_flags().byte_insert(VehicleFlags::IS_DAMAGED);
    }
    rw_frame_for_all_objects(frame, 0x6D2690, GPtr::<u8>::addr(GPtr::from_addr(state as usize)) as u32);
    rw_frame_for_all_children(frame, 0x6D26D0, GPtr::<u8>::addr(GPtr::from_addr(state as usize)) as u32);
}

#[hook(addr = 0x6D1080, conv = thiscall, name = "CVehicle::GetVehicleAppearance", expect = "8B 81 84 03 00 00", preserve = "ecx,edx", this = "CVehicle")]
pub fn get_vehicle_appearance(v: Vehicle) -> u32 {
    match rd::<u32>(v.handling_data().read(), 0xCC) & 0x0F00_0000 {
        0 => 1,
        0x0100_0000 => 2,
        0x0200_0000 => 3,
        0x0800_0000 => 4,
        0x0400_0000 => 5,
        _ => 0,
    }
}

/// SAMP-4 registered it for phase B; that registration was dropped because
/// `wake_locks_component_rotation` hooks the address.
pub fn can_ped_open_locks(v: Vehicle, ped: GPtr<u8>) -> u8 {
    let lock = v.door_lock().read() as u32;
    if matches!(lock, 2 | 4 | 5 | 7) {
        return 0;
    }
    if ped_is_player(ped) != 0 && (v.door_lock().read() as u32) == 3 {
        return 0;
    }
    1
}

pub use sa_world::bindings::entity_register_reference;
pub use sa_rwcore::bindings::rp_clump_for_all_atomics;
pub use sa_stream::bindings::txd_store_remove_ref;
pub use sa_world::bindings::entity_delete_rw_object;
pub use sa_world::bindings::get_clump_alpha as vis_get_clump_alpha;
pub use sa_world::bindings::get_lighting_from_col as physical_get_lighting_from_col_st0;
pub use sa_world::bindings::set_clump_alpha as vis_set_clump_alpha;
pub use sa_world::bindings::entity_process_lights_for_entity;
orig! {
    pub fn blow_up_car_virtual(v: GPtr<u8>, culprit: GPtr<u8>, cutscene: u32) = thiscall vslot 0xA4 => unported;
    pub fn calculate_lighting_from_collision_o(v: GPtr<u8>) = thiscall 0x6D0CF0 => calculate_lighting_from_collision;
    pub fn pre_render_driver_and_passengers_o(v: GPtr<u8>) = thiscall 0x6D3DB0 => pre_render_driver_and_passengers;
    pub fn vmi_set_env_map_coeff(mi: GPtr<u8>, c: f32) = thiscall 0x4C9800 => unported;
}

use sa_pop::carctrl3::time_step;
#[hook(addr = 0x6D1340, conv = thiscall, name = "CVehicle::ProcessDelayedExplosion", expect = "56 8B F1 57 66 8B BE DE 04 00 00", this = "CVehicle")]
pub fn process_delayed_explosion(v: Vehicle) {
    let t = v.bomb_timer().read() as u16;
    if t == 0 {
        return;
    }
    let d = ftol32(x(time_step()).fmul_m(SIXTEEN_AND_TWO_THIRDS.get())) as u32;
    if u32::from(t) <= d {
        v.bomb_timer().write(0);
    } else {
        v.bomb_timer().write((t.wrapping_sub(d as u16)) as i16);
    }
    if (v.bomb_timer().read() as u16) == 0 {
        blow_up_car_virtual(v.into(), GPtr::<u8>::from(v.who_detonated_me().read()), 0);
    }
}

/// With a driver: unless already armed (bit 5 of `+0x42C`), a bomb type (+0x4A8 & 7) of 5 starts
/// the timer (+0x4DE = 1000) with the bomb owner (+0x4E0 = +0x4CC, reference registered when not
/// null); bit 5 is set.
#[hook(addr = 0x6D2570, conv = thiscall, name = "CVehicle::ActivateBombWhenEntered", expect = "56 8B F1 8B 86 60 04 00 00", this = "CVehicle")]
pub fn activate_bomb_when_entered(v: Vehicle) {
    let f = rd::<u8>(v.ptr(), 0x42C);
    if !v.driver().is_some() {
        wr::<u8>(v.ptr(), 0x42C, f & 0xDF);
        return;
    }
    if f & 0x20 == 0 && v.bomb_on_board().get() == 5 {
        let owner: Ped = v.who_installed_bomb_on_me().get();
        v.bomb_timer().write(1000_i16);
        v.who_detonated_me().set(owner);
        if !owner.is_null() {
            entity_register_reference(owner.into(), v.ptr().byte_add(0x4E0));
        }
    }
    v.vehicle_flags2().byte_insert(VehicleFlags2::DRIVER_LAST_FRAME);
}

#[hook(addr = 0x6D21F0, conv = thiscall, name = "CVehicle::ProcessCarAlarm", expect = "56 57 8B F9 66 8B B7 5C 04 00 00", this = "CVehicle")]
pub fn process_car_alarm(v: Vehicle) {
    let t = v.alarm_state().read();
    if t == 0 || t == 0xFFFF {
        return;
    }
    let step = x(time_step())
        .fmul_m(ONE_FIFTIETH.get())
        .fmul_m(THOUSAND.get());
    let d = ftol32(step) as u32;
    if u32::from(t) < d {
        v.alarm_state().write(0);
        v.horn_counter().write(0);
    } else {
        v.alarm_state().write(t.wrapping_sub(d as u16));
    }
}

#[hook(addr = 0x6D6410, conv = thiscall, name = "CVehicle::DeleteRwObject", expect = "56 8B F1 66 8B 86 98 05 00 00", this = "CVehicle")]
pub fn delete_rw_object(v: Vehicle) {
    let txd = v.previous_remap_txd().read();
    if txd != -1 {
        v.remap_texture().write(None);
        txd_store_remove_ref(i32::from(txd));
        v.previous_remap_txd().write(-1);
        v.remap_txd().write(-1);
    }
    rp_clump_for_all_atomics(v.rw_object().read(), 0x6D34D0, GPtr::<u8>::addr(GPtr::NULL) as u32);
    for k in 0..7 {
        wr::<u32>(v.ptr(), 0x43A + 4 * k, 0xFFFF_FFFF);
    }
    v.upgrades().at(14).write(-1);
    entity_delete_rw_object(v.into());
}

#[hook(addr = 0x6D6480, conv = thiscall, name = "CVehicle::PreRender", expect = "51 56 8B F1 83 BE 90 05 00 00 06", this = "CVehicle")]
pub fn pre_render(v: Vehicle) {
    if (v.kind().read().into_raw() as u32) != 6 {
        calculate_lighting_from_collision_o(v.into());
    }
    pre_render_driver_and_passengers_o(v.into());
    if rd::<u8>(mi_of(v), 0xD) != 0 {
        entity_process_lights_for_entity(v.into());
    }
    v.render_lights_flags().update(|f| f.difference(VehicleRenderLightsFlags::RIGHT_FRONT | VehicleRenderLightsFlags::LEFT_FRONT | VehicleRenderLightsFlags::RIGHT_REAR | VehicleRenderLightsFlags::LEFT_REAR));
    let c = X87::from_f64_exact(physical_get_lighting_from_col_st0(v.into(), 0)).fmul_m(TWO_FIFTHS.get());
    vmi_set_env_map_coeff(mi_of(v), c.to_f32());
}

#[hook(addr = 0x6D2980, conv = thiscall, name = "CVehicle::UpdateClumpAlpha", expect = "56 8B F1 8B 46 18", this = "CVehicle")]
pub fn update_clump_alpha(v: Vehicle) {
    let mut a = vis_get_clump_alpha(v.rw_object().read());
    if v.vehicle_flags().byte_intersects(VehicleFlags::FADE_OUT) {
        a = a.wrapping_sub(8);
        if a < 0 {
            a = 0;
        }
    } else if a < 0xFF {
        a += 0x10;
        if a > 0xFF {
            a = 0xFF;
        }
    }
    vis_set_clump_alpha(v.rw_object().read(), a);
}

#[hook(addr = 0x6D2A10, conv = thiscall, name = "CVehicle::PickRandomPassenger", expect = "51 56 57 8B F1", this = "CVehicle")]
pub fn pick_random_passenger(v: Vehicle) -> GPtr<u8> {
    let r = rand_at(0x6D2A1A);
    let start = ftol32(rand_frac(r).fmul_m(EIGHT.get()));
    for i in 0..8i32 {
        let k = i.wrapping_add(start) % 8;
        let p = rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * k as isize);
        if !p.is_null() {
            return p;
        }
    }
    GPtr::NULL
}

/// Models 1/2 (heli-like): h < 500 -> -1; h < 950 -> h - 500; h < 1500 -> -1; else `(h - 1000) +
/// 500`. ST0; the NaN paths follow the `jp`/`jnp` tests.
#[hook(addr = 0x6D2600, conv = thiscall, name = "CVehicle::HeightAboveCeiling", expect = "8B 44 24 08 83 F8 01", preserve = "edx", this = "CVehicle")]
pub fn height_above_ceiling(_v: Vehicle, h: f32, model: u32) -> X87 {
    let c = |a: usize| g::<f32>(a).read();
    let minus1 = x(c(0x858C1C));
    if model != 1 && model != 2 {
        if !x(h).fcom(x(c(0x8594DC))).test_parity(0x05) {
            return minus1;
        }
        return x(h).fsub_m(c(0x8594DC));
    }
    if !x(h).fcom(x(c(0x858B58))).test_parity(0x05) {
        return minus1;
    }
    if !x(h).fcom(x(c(0x858F4C))).test_parity(0x05) {
        return x(h).fsub_m(c(0x858B58));
    }
    if !x(h).fcom(x(c(0x86CD80))).test_parity(0x05) {
        return minus1;
    }
    x(h).fsub_m(c(0x858C4C)).fadd_m(c(0x858B58))
}

pub use crate::bindings::audio_set_radio_bass_setting;
pub use sa_world::bindings::entity_clean_up_old_reference;
pub use sa_core::bindings::find_player_ped;
pub use sa_core::bindings::matrix_mul_vec;
pub use sa_core::bindings::ped_give_weapon;
pub use sa_stream::bindings::set_model_is_deletable as streaming_set_model_is_deletable;
pub use sa_pop::bindings::create_plate_texture;
pub use sa_world::bindings::entity_set_model_index;
pub use sa_world::bindings::event_group_add;
pub use sa_world::bindings::grant_ammo as ped_grant_ammo;
pub use sa_world::bindings::is_coop_game_going_on;
pub use sa_world::bindings::ropes_find_rope;
pub use sa_stream::bindings::set_custom_car_plate_text as vmi_set_custom_car_plate_text;
pub use sa_world::bindings::darkel_register_kill_by_player;
pub use sa_world::bindings::does_player_want_new_weapon;
pub use sa_world::bindings::nitrous_control;
pub use sa_world::bindings::ropes_register_rope;
orig! {
    pub fn vmi_get_custom_car_plate_text(mi: GPtr<u8>) -> GPtr<u8> = thiscall 0x4C8970 => unported;
    pub fn custom_car_plate_texture_create_o(v: GPtr<u8>, mi: GPtr<u8>) -> u8 = thiscall 0x6D10E0 => custom_car_plate_texture_create;
    pub fn vmi_max_passengers_from_doors(model: u32) -> u8 = cdecl 0x4C89B0 => unported;
    pub fn setup_suspension_lines_virtual(v: GPtr<u8>) = thiscall vslot 0xC0 => unported;
    pub fn event_vehicle_died_ctor(e: GPtr<u8>, v: GPtr<u8>) -> GPtr<u8> = thiscall 0x4B0D10 => unported;
    pub fn event_vehicle_died_dtor(e: GPtr<u8>) = thiscall 0x4B0DA0 => unported;
}

/// The original passes the type as the dword of its own argument slot after storing the type byte
/// into it: the upper 3 bytes are the model-info pointer's (kept).
#[hook(addr = 0x6D10E0, conv = thiscall, name = "CVehicle::CustomCarPlate_TextureCreate", expect = "56 8B 74 24 08", this = "CVehicle")]
pub fn custom_car_plate_texture_create(v: Vehicle, mi: GPtr<u8>) -> u8 {
    let vehicle_model_info = VehicleModelInfo::from(mi);
    v.custom_car_plate().write(None);
    if !vehicle_model_info.plate_material().is_some() {
        return 0;
    }
    let text = vmi_get_custom_car_plate_text(mi);
    if !text.is_null() {
        let ty = (mi.addr() as u32 & 0xFFFF_FF00) | u32::from(vehicle_model_info.plate_type().read());
        let tex = create_plate_texture(text, ty);
        v.custom_car_plate().write(tex.into());
        vmi_set_custom_car_plate_text(mi, GPtr::NULL);
        vehicle_model_info.plate_type().write(0xFF);
        return 1;
    }
    let tex = GPtr::<u8>::from(vehicle_model_info.plate_material().get().texture().read());
    RwTexture::from(tex).ref_count().write(((RwTexture::from(tex).ref_count().read() as u32).wrapping_add(1)) as i32);
    v.custom_car_plate().write(tex.into());
    1
}

/// False for vehicle type (+0x594) 11, for type 6 with `+0x5C0` set, and with bit 7 of `+0x42C`;
/// else true when the model's seat offset (vehicle struct `mi + 0x5C`, +0x30 unless the model type
/// `mi + 0x3C` is 5) has `(z*z + y*y) + x*x > 0` (fcomp, `test ah, 0x41`; NaN -> false). AL on the
/// early exits, EAX 0/1 at the end.
#[hook(addr = 0x6D5400, conv = thiscall, name = "CVehicle::CanBeDriven", expect = "8B 81 94 05 00 00", this = "CVehicle")]
pub fn can_be_driven(v: Vehicle) -> u8 {
    let ty = v.sub_kind().read().into_raw() as u32;
    if ty == 0xB || (ty == 6 && rd::<u8>(v.into(), 0x5C0) != 0) || v.vehicle_flags2().byte_intersects(VehicleFlags2::IS_RC_VEHICLE) {
        return 0;
    }
    let mi = mi_of(v);
    let mut s = rd::<GPtr<u8>>(mi, 0x5C);
    if rd::<u32>(mi, 0x3C) != 5 {
        s = s.byte_add(0x30);
    }
    let (px, py, pz) = (rd::<f32>(s, 0), rd::<f32>(s, 4), rd::<f32>(s, 8));
    let sum = x(pz).fmul_m(pz).fadd(x(py).fmul_m(py)).fadd(x(px).fmul_m(px));
    b(!sum.fcom(x(ZERO.get())).test_any(0x41))
}

/// `CEntity::SetModelIndex`, the custom plate texture, the colour bytes +0x438/+0x439 from
/// 0xB4E478/9, max passengers from the door count; bit 7 of `+0x42C` set for models 441, 464, 465,
/// 501, 564 (RC vehicles) and cleared otherwise; `+0x513` (plane weapon) = 1 for 476/513, 2 for
/// 511, 3 for 520/576.
#[hook(addr = 0x6D6A40, conv = thiscall, name = "CVehicle::SetModelIndex", expect = "56 57 8B 7C 24 0C", this = "CVehicle")]
pub fn set_model_index(v: Vehicle, model: u32) {
    entity_set_model_index(v.into(), model);
    custom_car_plate_texture_create_o(v.into(), g::<GPtr<u8>>(MODEL_INFO_PTRS + 4 * model as usize).read());
    v.extras().at(0).write(COMPS_USED.ptr().cast::<u8>().read());
    v.extras().at(1).write(g::<u8>(0xB4E479).read());
    let n = vmi_max_passengers_from_doors(model);
    v.max_passengers().write(n);
    let m = i32::from(v.model_index().read() as i16);
    let f = rd::<u8>(v.ptr(), 0x42C);
    wr::<u8>(
        v.ptr(),
        0x42C,
        if matches!(m, 441 | 464 | 465 | 501 | 564) {
            f | 0x80
        } else {
            f & 0x7F
        },
    );
    match m {
        476 | 513 => v.vehicle_weapon_in_use().write(1),
        511 => v.vehicle_weapon_in_use().write(2),
        520 | 576 => v.vehicle_weapon_in_use().write(3),
        _ => {}
    }
}

#[hook(addr = 0x6D1610, conv = thiscall, name = "CVehicle::RemovePassenger", expect = "8B 54 24 04 85 D2", this = "CVehicle")]
pub fn remove_passenger(v: Vehicle, ped: GPtr<u8>) {
    if ped.is_null() {
        return;
    }
    let n = if (v.kind().read().into_raw() as u32) == 6 {
        8
    } else {
        i32::from(v.max_passengers().read())
    };
    let mut i = 0;
    while i < n {
        if rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * i as isize) == ped {
            let slot = v.ptr().byte_add(0x464 + 4 * i as isize);
            let p = slot.cast::<GPtr<u8>>().read();
            if !p.is_null() {
                entity_clean_up_old_reference(p.into(), slot.cast::<u8>());
            }
            slot.cast::<u32>().write(0);
            v.num_passengers().write(v.num_passengers().read().wrapping_sub(1));
            return;
        }
        i += 1;
        if (v.kind().read().into_raw() as u32) != 6 {
            // the loop bound is re-read every iteration (movzx edi, byte [esi + 0x488])
            if i >= i32::from(v.max_passengers().read()) {
                return;
            }
        }
    }
}

#[hook(addr = 0x6D3210, conv = thiscall, name = "CVehicle::ClearVehicleUpgradeFlags", expect = "8B 44 24 08 83 F8 10", this = "CVehicle")]
pub fn clear_vehicle_upgrade_flags(v: Vehicle, _unused: u32, comp: u32) -> u8 {
    match comp {
        0x10 => {
            if (v.handling_flags_int_value().read() as u32) & 0x20000 != 0 {
                let slot = v.vehicle_special_col_index().read();
                if slot > -1 {
                    g::<u32>(0xC1CC08 + 4 * slot as usize).write(0);
                    v.vehicle_special_col_index().write(-1);
                    setup_suspension_lines_virtual(v.into());
                    v.fake_physics().write(0);
                    v.move_speed().z().write(f32::from_bits(0x3CA3_D70A));
                }
            }
            v.handling_flags_int_value().write(((v.handling_flags_int_value().read() as u32) & 0xFFFD_FFFF) as i32);
            1
        }
        0x11 => {
            if rd::<u8>(v.ptr(), 0x1D3) == 0 && v.vehicle_flags2().byte_intersects(VehicleFlags2::UPGRADED_STEREO) {
                match rd::<u8>(v.ptr(), 0x1BE) {
                    0 => wr::<u8>(v.ptr(), 0x1BE, 2),
                    1 => wr::<u8>(v.ptr(), 0x1BE, 0),
                    _ => {}
                }
                audio_set_radio_bass_setting(GPtr::from_addr(0xB6BC90), u32::from(rd::<u8>(v.ptr(), 0x1BE)));
                v.vehicle_flags2().byte_remove(VehicleFlags2::UPGRADED_STEREO);
            }
            1
        }
        0xF if (v.kind().read().into_raw() as u32) == 0 => {
            nitrous_control(v.into(), -1);
            b(rd::<i32>(rd::<GPtr<u8>>(mi_of(v), 0x5C), 0x2B0) < 0)
        }
        _ => 0,
    }
}

/// `+0x513` = 1 when choosing, else kept; then by model: 425 (hunter) and 576: ordnance 1 -> 4; 476
/// (rustler): 1 -> 2; 520 (hydra): 1 -> 4, 2 -> 3; 447/464: nothing more.
#[hook(addr = 0x6D4900, conv = thiscall, name = "CVehicle::SelectPlaneWeapon", expect = "0F BF 41 22 05 57 FE FF FF", preserve = "edx", this = "CVehicle")]
pub fn select_plane_weapon(v: Vehicle, choice: u32, ordnance: u32) {
    let m = i32::from(v.model_index().read() as i16);
    if !matches!(m, 425 | 447 | 464 | 476 | 520 | 576) {
        return;
    }
    let cur = if choice as u8 != 0 { 1 } else { v.vehicle_weapon_in_use().read() };
    v.vehicle_weapon_in_use().write(cur);
    match (m, ordnance) {
        (425 | 576, 1) => v.vehicle_weapon_in_use().write(4),
        (476, 1) => v.vehicle_weapon_in_use().write(2),
        (520, 1) => v.vehicle_weapon_in_use().write(4),
        (520, 2) => v.vehicle_weapon_in_use().write(3),
        _ => {}
    }
}

/// For a winch type (`+0x4A8 >> 5 & 3`) other than 0: rope id = `this + 0x1D`; length = -0.2 (type
/// 3) or -0.6; with an existing rope, segments = `ftol(rope+0x31C * 32.0)` and length =
/// `(rope+0x308 * rope+0x31C - segments * rope+0x30C) + length`; the start is `matrix * (0, 0,
/// length)`; `CRopes::RegisterRope(id, type, start, false, segments, 1, this, 20000)`.
#[hook(addr = 0x6D3B80, conv = thiscall, name = "CVehicle::UpdateWinch", expect = "83 EC 20 53 55", this = "CVehicle")]
pub fn update_winch(v: Vehicle) {
    let ty = (rd::<u8>(v.ptr(), 0x4A8) >> 5) & 3;
    if ty == 0 {
        return;
    }
    let id = (v.ptr().addr() as u32).wrapping_add(0x1D);
    let len = f32::from_bits(if ty == 3 { 0xBE4C_CCCD } else { 0xBF19_999A });
    let mut segs = 0i32;
    let r = ropes_find_rope(GPtr::from_addr(id as usize));
    let z = if r >= 0 {
        let rope = g::<u8>(0xB768B8).byte_add(r as isize * 0x328);
        segs = ftol32(x(rd::<f32>(rope, 0x31C)).fmul_m(THIRTY_TWO.get()));
        let a = x(rd::<f32>(rope, 0x308)).fmul_m(rd::<f32>(rope, 0x31C));
        let n = xi(segs).fmul_m(rd::<f32>(rope, 0x30C));
        a.fsub(n).fadd_m(len)
    } else {
        x(len)
    };
    let mut vec = [0f32, 0.0, z.to_f32()];
    let mut out = [0u32; 3];
    let outp = GPtr::from_raw(&raw mut out).cast::<u8>();
    matrix_mul_vec(
        outp.cast::<u8>(),
        GPtr::<u8>::from(v.matrix().read()),
        GPtr::from_raw(&raw mut vec).cast::<u8>(),
    );
    ropes_register_rope(
        GPtr::from_addr(id as usize),
        u32::from(ty),
        f32::from_bits(out[0]),
        f32::from_bits(out[1]),
        f32::from_bits(out[2]),
        0,
        segs as u32,
        1,
        v.into(),
        20000,
    );
}

#[hook(addr = 0x6D1950, conv = thiscall, name = "CVehicle::RemoveDriver", expect = "53 56 57 8B F9", this = "CVehicle")]
pub fn remove_driver(v: Vehicle, keep: u32) {
    v.info().status().set(4);
    if keep as u8 == 0 {
        let d: Ped = v.driver().get();
        if d.is_null() || ped_is_player(d.into()) == 0 {
            v.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
        }
    }
    let d: Ped = v.driver().get();
    if d == find_player_ped(-1) {
        let m = i32::from(v.model_index().read() as i16);
        if m == 0x1C9 {
            if g::<u8>(0x8E66D4).read() == 1 {
                if does_player_want_new_weapon(d.into(), 2, 1) != 0 {
                    ped_give_weapon(GPtr::<u8>::from(v.driver().read()), 2, 1, 1);
                }
                streaming_set_model_is_deletable(0x14D);
            }
        } else if (0x254..=0x257).contains(&m) && g::<u8>(0x8E6814).read() == 1 {
            if v.vehicle_flags().byte_intersects(VehicleFlags::FREEBIES) {
                let want = does_player_want_new_weapon(d.into(), 0x19, 1);
                let p: Ped = v.driver().get();
                if want != 0 {
                    ped_give_weapon(p.into(), 0x19, 5, 1);
                } else {
                    ped_grant_ammo(p.into(), 0x19, 5);
                }
                v.vehicle_flags().byte_remove(VehicleFlags::FREEBIES);
            }
            streaming_set_model_is_deletable(0x15D);
        }
    }
    let slot = v.ptr().byte_add(0x460);
    let p: Ped = v.driver().get();
    if !p.is_null() {
        entity_clean_up_old_reference(p.into(), slot.cast::<u8>());
    }
    v.driver().write(None);
}

/// The ped pointer is re-read from the slot after the event constructor, as the original does.
#[hook(addr = 0x6D1C80, conv = thiscall, name = "CVehicle::KillPedsInVehicle", expect = "64 A1 00 00 00 00", this = "CVehicle")]
pub fn kill_peds_in_vehicle(v: Vehicle) {
    let d: Ped = v.driver().get();
    if !d.is_null() {
        kill_ped_slot(v, 0x460);
    }
    let mut i = 0isize;
    while i < isize::from(v.max_passengers().read()) {
        if rd::<u32>(v.ptr(), 0x464 + 4 * i) != 0 {
            kill_ped_slot(v, 0x464 + 4 * i);
        }
        i += 1;
    }
}

/// One `CEventVehicleDied(this)` added to the event group (`[ped + 0x47C] + 0x68`) of the ped in
/// the slot at `off`, after `CDarkel::RegisterKillByPlayer(ped, 0x33, false, 0)` unless a co-op
/// game is on; the ped is re-read from the slot after every call, as the original does.
fn kill_ped_slot(v: Vehicle, off: isize) {
    if is_coop_game_going_on() == 0 {
        darkel_register_kill_by_player(rd::<GPtr<u8>>(v.ptr(), off), 0x33, 0, 0);
    }
    let mut ev = [0u32; 6];
    let e = GPtr::from_raw(&raw mut ev).cast::<u8>();
    event_vehicle_died_ctor(e, v.into());
    let ped = rd::<GPtr<u8>>(v.ptr(), off);
    event_group_add(rd::<GPtr<u8>>(ped, 0x47C).byte_add(0x68), e, 0);
    event_vehicle_died_dtor(e);
}

pub use sa_stream::bindings::streaming_request_model;
pub use sa_stream::bindings::txd_add_ref as txd_store_add_ref;
pub use sa_stream::bindings::vmi_set_vehicle_colour;
pub use sa_world::bindings::cam_no_rain as cull_zones_cam_no_rain;
pub use sa_world::bindings::get_first_texture;
pub use sa_world::bindings::pad_get_horn;
pub use crate::bindings::uses_siren as uses_siren_o;
orig! {
    pub fn custom_car_plate_before_rendering_start(a: GPtr<u8>, mi: GPtr<u8>) = thiscall 0x6A2F00 => unported;
    pub fn vmi_setup_light_flags(v: GPtr<u8>) = cdecl 0x4C8C90 => unported;
    pub fn vmi_set_editable_materials(clump: GPtr<u8>) = cdecl 0x4C8430 => unported;
}

/// x87 at PC = 24, the original's operation order.
#[hook(addr = 0x6D0CF0, conv = thiscall, name = "CVehicle::CalculateLightingFromCollision", expect = "51 8A 81 74 05 00 00", this = "CVehicle")]
pub fn calculate_lighting_from_collision(v: Vehicle) {
    let k = ONE_THIRTIETH.get();
    let one = ONE.get();
    let mut sum: Option<X87> = None;
    for i in 0..4 {
        let d = x(DN_BALANCE.get());
        let byte = rd::<u8>(v.ptr(), 0x574 + i);
        let lo = xi(i32::from(byte & 0xF)).fmul_m(k);
        let a = lo.fmul(x(one).fsub(d));
        let hi = xi(i32::from(byte >> 4)).fmul_m(k).fmul(d);
        let t = a.fadd(hi);
        sum = Some(match sum {
            None => t,
            Some(s) => s.fadd(t),
        });
    }
    let r = sum.unwrap_or(X87::zero()).fmul_m(QUARTER.get());
    v.contact_surface_brightness().write(r.to_f32());
}

#[hook(addr = 0x6E0950, conv = thiscall, name = "CVehicle::ProcessSirenAndHorn", expect = "56 57 8B F1 E8 17 7B FF FF", this = "CVehicle")]
pub fn process_siren_and_horn(v: Vehicle, check: u32) {
    if uses_siren_o(v) != 0 {
        let c = i32::from(g::<u8>(0xB7356E).read());
        let hist = |k: i32| g::<u8>(0xB73569 + k as usize).read();
        let h = |k: i32| hist(k % 5);
        if hist(c) != 0 {
            if h(c + 4) != 0 && h(c + 3) != 0 {
                v.horn_counter().write(1);
            } else {
                v.horn_counter().write(0);
            }
            return;
        }
        if h(c + 4) == 0 || h(c + 1) != 0 {
            v.horn_counter().write(0);
            return;
        }
        v.horn_counter().write(0);
        wr::<u8>(v.ptr(), 0x42D, rd::<u8>(v.ptr(), 0x42D) ^ 0x80);
        return;
    }
    if check as u8 == 0 {
        return;
    }
    let w = v.alarm_state().read();
    if w == 0 || w == 0xFFFF || v.info().status().get() == 5 {
        let horn = pad_get_horn(GPtr::from_addr(0xB73458));
        v.horn_counter().write(u32::from(horn != 0));
    }
}

/// AL only.
#[hook(addr = 0x6D55C0, conv = thiscall, name = "CVehicle::GetVehicleLightsStatus", expect = "51 A0 53 01 B7 00", this = "CVehicle")]
pub fn get_vehicle_lights_status(v: Vehicle) -> u8 {
    let h = CLOCK_HOURS.get();
    let m = u16::from(CLOCK_MINUTES.get());
    let r = u16::from(rd::<u8>(v.ptr(), 0x20) & 0x3F);
    let mut on = if h > 20 || (h > 19 && m > r) || h < 6 || (h < 7 && m < r) {
        true
    } else {
        let s = xi(i32::from(v.random_seed().read())).fmul_m(ONE_OVER_50000.get());
        !x(g::<f32>(0xC81300).read()).fcom(s).test_any(0x41)
            || !x(WET_ROADS.get()).fcom(s).test_any(0x41)
    };
    let mut check_driver = on;
    if !x(v.contact_surface_brightness().read())
        .fcom(x(ONE_TWENTIETH.get()))
        .test_parity(0x05)
        && cull_zones_cam_no_rain() != 0
    {
        on = true;
        check_driver = true;
    }
    if !check_driver {
        return 0;
    }
    let d: Ped = v.driver().get();
    if !d.is_null() {
        let t = d.ped_type().read();
        if (7..=16).contains(&t) && rd::<u8>(d.into(), 0x20) & 1 != 0 && CURRENT_ZONE_IS_GANG_AREA.get() != 0 {
            return 0;
        }
    }
    b(on)
}

#[hook(addr = 0x6D64F0, conv = thiscall, name = "CVehicle::SetupRender", expect = "56 8B F1 0F BF 46 22", this = "CVehicle")]
pub fn setup_render(v: Vehicle) {
    let mi = mi_of(v);
    rw_render_state_set(0x14, 1);
    if (v.kind().read().into_raw() as u32) == 0 {
        custom_car_plate_before_rendering_start(v.into(), mi);
    }
    let pending = v.remap_txd().read();
    if pending < 0 {
        v.vehicle_flags2().byte_remove(VehicleFlags2::DONT_SET_COLOUR_WHEN_REMAPPING);
    } else if g::<u8>(0x946750 + 20 * pending as usize).read() == 1 {
        if v.remap_texture().is_some() {
            let old = i32::from(v.previous_remap_txd().read());
            v.remap_texture().write(None);
            txd_store_remove_ref(old);
        }
        let s = v.remap_txd().read() as u16;
        v.previous_remap_txd().write((s) as i16);
        v.remap_txd().write(-1);
        txd_store_add_ref(i32::from(s as i16));
        let idx = i32::from(v.previous_remap_txd().read());
        let pool = TXD_POOL.ptr().cast::<GPtr<u8>>().read();
        let entry = if rd::<GPtr<u8>>(pool, 4).byte_add(idx as isize).read() & 0x80 != 0 {
            GPtr::<u8>::NULL
        } else {
            rd::<GPtr<u8>>(pool, 0).byte_add(idx as isize * 12)
        };
        let tex = get_first_texture(rd::<GPtr<u8>>(entry, 0));
        v.remap_texture().write(tex.into());
        if !v.vehicle_flags2().byte_intersects(VehicleFlags2::DONT_SET_COLOUR_WHEN_REMAPPING) {
            v.primary_color().write(1);
        }
    } else {
        streaming_request_model(i32::from(pending) + 20000, 8);
    }
    vmi_set_vehicle_colour(
        mi,
        u32::from(v.primary_color().read()),
        u32::from(v.secondary_color().read()),
        u32::from(v.tertiary_color().read()),
        u32::from(v.quaternary_color().read()),
    );
    vmi_setup_light_flags(v.into());
    REMAP_TEXTURE.ptr().cast::<u32>().write(v.remap_texture().bits().read());
    vmi_set_editable_materials(v.rw_object().read());
}

/// + `fabs`.
fn xabs(v: f32) -> X87 {
    x(f32::from_bits(v.to_bits() & 0x7FFF_FFFF))
}

fn speed_2d(v: Vehicle) -> X87 {
    let (sx, sy) = (x(v.move_speed().x().read()), x(v.move_speed().y().read()));
    sx.fmul(sx).fadd(sy.fmul(sy)).fsqrt()
}

/// Of the turn speed (+0x50..+0x58) compared with 0.0004: true when not above (`test ah, 0x41` +
/// `jne`; NaN -> true).
fn turn_small(v: Vehicle) -> bool {
    let (tx, ty, tz) = (
        x(v.turn_speed().x().read()),
        x(v.turn_speed().y().read()),
        x(v.turn_speed().z().read()),
    );
    let s = tx.fmul(tx).fadd(ty.fmul(ty)).fadd(tz.fmul(tz));
    s.fcom(x(ONE_OVER_2500.get())).test_any(0x41)
}

/// upright-ish (`-0.1 <= up.z <= 0.1`): false when `|moveSpeed.z| > 0.05` or the 2D speed > 0.01,
/// else the turn-speed test. Otherwise (tilted, or NaN): boats (subclass 5) -> true; with the
/// argument only the turn-speed test; else false when the 2D speed > 0.01, the turn-speed test when
/// `|moveSpeed.z| <= 0.05`, false otherwise.
#[hook(addr = 0x6D1F30, conv = thiscall, name = "CVehicle::CanPedStepOutCar", expect = "83 EC 0C 8B 41 14", this = "CVehicle")]
pub fn can_ped_step_out_car(v: Vehicle, ignore_speed: u32) -> u8 {
    let z = x(v.matrix().get().up().z().read());
    let c = |a: usize| x(g::<f32>(a).read());
    let tilted = z.fcom(c(0x858B1C)).test_parity(0x41) || z.fcom(c(0x858EF4)).test_any(0x01);
    if !tilted {
        if !xabs(v.move_speed().z().read()).fcom(c(0x858C28)).test_any(0x41) {
            return 0;
        }
        if !speed_2d(v).fcom(c(0x858C58)).test_any(0x41) {
            return 0;
        }
        return b(turn_small(v));
    }
    if (v.kind().read().into_raw() as u32) == 5 {
        return 1;
    }
    if ignore_speed as u8 != 0 {
        return b(turn_small(v));
    }
    if !speed_2d(v).fcom(c(0x858C58)).test_any(0x41) {
        return 0;
    }
    if xabs(v.move_speed().z().read()).fcom(c(0x858C28)).test_any(0x41) {
        return b(turn_small(v));
    }
    0
}

pub use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
pub use sa_world::bindings::player_info_add_health;
pub use sa_world::bindings::stats_increment_stat;
pub use sa_world::bindings::apply_turn_force_6 as physical_apply_turn_force_65da70;

fn apply_occupant_weight(v: Vehicle, ped: Ped) {
    let f = x(ped.mass().read()).fmul_m(MINUS_ONE_FIFTIETH.get());
    if (v.kind().read().into_raw() as u32) == 9 {
        let m: MatrixLink = v.matrix().get();
        let fx = f.fmul_m(m.up().x().read()).to_f32();
        let fy = f.fmul_m(m.up().y().read()).to_f32();
        let fz = f.fmul_m(m.up().z().read()).to_f32();
        physical_apply_move_force(v.into(), sa_math::vector::CVector::new(f32::from_bits(fx.to_bits()), f32::from_bits(fy.to_bits()), f32::from_bits(fz.to_bits())));
    } else {
        let (pm, vm) = (ped.matrix().get().ptr(), GPtr::<u8>::from(v.matrix().read()));
        let dy = x(rd::<f32>(pm, 0x34)).fsub_m(rd::<f32>(vm, 0x34)).to_f32();
        let dx = x(rd::<f32>(pm, 0x30)).fsub_m(rd::<f32>(vm, 0x30)).to_f32();
        physical_apply_turn_force_65da70(v.into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(f.to_f32().to_bits()), f32::from_bits(dx.to_bits()), f32::from_bits(dy.to_bits()), f32::from_bits(0));
    }
}

/// The driver reference is changed (old released, new registered without a null check). Then the
/// driver's weight is applied.
#[hook(addr = 0x6D16A0, conv = thiscall, name = "CVehicle::SetDriver", expect = "83 EC 0C 53 56", this = "CVehicle")]
pub fn set_driver(v: Vehicle, ped: GPtr<u8>) {
    let ped_view = Ped::from(ped);
    let slot = v.ptr().byte_add(0x460);
    let old: Ped = v.driver().get();
    if !old.is_null() {
        entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
    }
    v.driver().set(ped.into());
    entity_register_reference(ped.into(), slot);
    if v.vehicle_flags().byte_intersects(VehicleFlags::FREEBIES) && ped == find_player_ped(-1) {
        v.vehicle_flags().byte_remove(VehicleFlags::FREEBIES);
        if sa_core::options::enabled(sa_core::options::Feature::VehicleFreebies) {
            match i32::from(v.model_index().read() as i16) {
                416 => player_info_add_health(GPtr::from_addr(0xB7CD98), 0x14),
                420 | 438 => {
                    let p = g::<i32>(0xB7CE50 + 0x190 * usize::from(PLAYER_IN_FOCUS.get()));
                    p.write(p.read().wrapping_add(12));
                }
                427 => {
                    let max = xi(i32::from(g::<u8>(0xB7CEE8).read()));
                    let cur = x(ped_view.armour().read());
                    let v2 = if !max.fcom(cur).test_any(0x41) { max } else { cur };
                    ped_view.armour().write(v2.to_f32());
                }
                457 => {
                    if ped_is_player(ped) == 0 || does_player_want_new_weapon(ped, 2, 1) != 0 {
                        streaming_request_model(0x14D, 2);
                    }
                }
                588 => stats_increment_stat(0xF5, f32::from_bits(0x4220_0000)),
                596..=599 => {
                    streaming_request_model(0x15D, 2);
                    v.vehicle_flags().byte_insert(VehicleFlags::FREEBIES);
                }
                _ => {}
            }
        }
    }
    apply_occupant_weight(v, ped.into());
}

pub use sa_core::bindings::car_ctrl_update_car_count;
pub use sa_pop::bindings::rope_remove;
pub use sa_core::bindings::eh_vector_dtor as eh_vector_destructor_iterator;
pub use sa_stream::bindings::get_frame_from_id as clump_get_frame_from_id;
orig! {
    pub fn vehicle_pool_create_at_ref(pool: GPtr<u8>, handle: i32) = thiscall 0x6D5DD0 => unported;
}

/// AL = the dword at `+0x9EC` equals -1000.0's bits (0xC47A0000).
#[hook(addr = 0x6D0AF0, conv = thiscall, name = "FUN_006d0af0", expect = "81 B9 EC 09 00 00 00 00 7A C4")]
pub fn field_9ec_is_minus_1000(v: Vehicle) -> u8 {
    b(rd::<u32>(v.into(), 0x9EC) == 0xC47A_0000)
}

#[hook(addr = 0x856A30, conv = cdecl, name = "__dtor_CVehicle__m_aSpecialColModel", expect = "68 00 F7 40 00")]
pub fn dtor_special_col_model() {
    eh_vector_destructor_iterator(GPtr::from_addr(0xC1CC78), 0x30, 4, 0x40F700);
}

#[hook(addr = 0x41BDD0, conv = thiscall, name = "thunk_FUN_01567620", expect = "E9 4B B8 14 01")]
pub fn set_flag_428_bit4(v: Vehicle, on: u32) {
    let f = rd::<u8>(v.ptr(), 0x428);
    if v.vehicle_flags2().byte_intersects(VehicleFlags2::ENGINE_BROKEN) {
        wr::<u8>(v.ptr(), 0x428, f & 0xEF);
    } else {
        wr::<u8>(v.ptr(), 0x428, f ^ (((on as u8) << 4 ^ f) & 0x10));
    }
}

#[hook(addr = 0x6E2D60, conv = cdecl, name = "FUN_006e2d60", expect = "8B 44 24 08 8B 0D 94 44 B7 00")]
pub fn operator_new_at(_size: u32, handle: i32) -> GPtr<u8> {
    let pool = g::<GPtr<u8>>(VEHICLE_POOL).read();
    let p = rd::<GPtr<u8>>(pool, 0).byte_add(((handle >> 8).wrapping_mul(0xA18)) as isize);
    vehicle_pool_create_at_ref(pool, handle);
    p
}

#[hook(addr = 0x6E2DD0, conv = cdecl, name = "FUN_006e2dd0", expect = "8B 4C 24 04 56")]
pub fn operator_delete_at(p: GPtr<u8>, _handle: i32) {
    operator_delete(p);
}

#[hook(addr = 0x6D25D0, conv = thiscall, name = "CVehicle::CarHasRoof", expect = "8B 81 84 03 00 00", this = "CVehicle")]
pub fn car_has_roof(v: Vehicle) -> u8 {
    let fl = rd::<u32>(v.handling_data().read(), 0xCC);
    b(!(fl & 0x800 != 0 && v.extras().at(0).read() != 0 && v.extras().at(1).read() != 0))
}

#[hook(addr = 0x6D3080, conv = thiscall, name = "CVehicle::SetWindowOpenFlag", expect = "0F B6 44 24 04", this = "CVehicle")]
pub fn set_window_open_flag(v: Vehicle, node: u32) {
    let f = clump_get_frame_from_id(v.rw_object().read(), (node & 0xFF) as i32);
    if !f.is_null() {
        rw_frame_for_all_objects(f, 0x4C7B90, GPtr::<u8>::addr(GPtr::from_addr(0x1000)) as u32);
    }
}

#[hook(addr = 0x6D30B0, conv = thiscall, name = "CVehicle::ClearWindowOpenFlag", expect = "0F B6 44 24 04", this = "CVehicle")]
pub fn clear_window_open_flag(v: Vehicle, node: u32) {
    let f = clump_get_frame_from_id(v.rw_object().read(), (node & 0xFF) as i32);
    if !f.is_null() {
        rw_frame_for_all_objects(f, 0x4C7BB0, GPtr::<u8>::addr(GPtr::from_addr(0x1000)) as u32);
    }
}

/// 425, 447, 464, 487, 497, 548 -> 1; 476 -> 6; 520, 576 -> 2; else 0.
#[hook(addr = 0x6D3F30, conv = thiscall, name = "CVehicle::GetPlaneNumGuns", expect = "0F BF 41 22 05 57 FE FF FF", this = "CVehicle", preserve = "ecx,edx")]
pub fn get_plane_num_guns(v: Vehicle) -> u32 {
    match i32::from(v.model_index().read() as i16) {
        425 | 447 | 464 | 487 | 497 | 548 => 1,
        476 => 6,
        520 | 576 => 2,
        _ => 0,
    }
}

#[hook(addr = 0x6D3C70, conv = thiscall, name = "CVehicle::RemoveWinch", expect = "56 8B F1 8D 86 20 A3 00 00", this = "CVehicle")]
pub fn remove_winch(v: Vehicle) {
    let r = ropes_find_rope(GPtr::from_addr(((v.ptr().addr() as u32).wrapping_add(0xA320)) as usize));
    if r >= 0 {
        rope_remove(g::<u8>(0xB768B8).byte_add(r as isize * 0x328));
    }
    v.rope_type().set(0);
}

/// AL only.
#[hook(addr = 0x6D22F0, conv = thiscall, name = "CVehicle::IsVehicleNormal", expect = "8B 91 60 04 00 00", this = "CVehicle")]
pub fn is_vehicle_normal(v: Vehicle) -> u8 {
    b(v.driver().bits().read() != 0
        && v.num_passengers().read() == 0
        && v.info().status().get() != 5
        && rd::<u8>(mi_of(v), 0x4D) != 0xFF)
}

/// Recurses over the frame's objects and children; returns the frame.
#[hook(addr = 0x6D26D0, conv = cdecl, name = "CVehicle::SetVehicleAtomicVisibilityCB-Frame", expect = "56 8B 74 24 08")]
pub fn set_vehicle_atomic_visibility_cb_frame(frame: GPtr<u8>, data: u32) -> GPtr<u8> {
    rw_frame_for_all_objects(frame, 0x6D2690, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
    rw_frame_for_all_children(frame, 0x6D26D0, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
    frame
}

/// Recurses with `RemoveObjectsCB-Object` over the objects and itself over the children; returns
/// the frame.
#[hook(addr = 0x6D3420, conv = cdecl, name = "CVehicle::RemoveObjectsCB-Frame", expect = "56 8B 74 24 08")]
pub fn remove_objects_cb_frame(frame: GPtr<u8>, data: u32) -> GPtr<u8> {
    rw_frame_for_all_objects(frame, 0x6D33B0, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
    rw_frame_for_all_children(frame, 0x6D3420, GPtr::<u8>::addr(GPtr::from_addr(data as usize)) as u32);
    frame
}

#[hook(addr = 0x6D3AB0, conv = thiscall, name = "CVehicle::RemoveAllUpgrades", expect = "56 57 8B F1 8B 46 18", this = "CVehicle")]
pub fn remove_all_upgrades(v: Vehicle) {
    rp_clump_for_all_atomics(v.rw_object().read(), 0x6D34D0, GPtr::<u8>::addr(GPtr::NULL) as u32);
    for k in 0..7 {
        wr::<u32>(v.ptr(), 0x43A + 4 * k, 0xFFFF_FFFF);
    }
    v.upgrades().at(14).write(-1);
}

#[hook(addr = 0x6D0BC0, conv = thiscall, name = "CVehicle::SetRemapTexDictionary", expect = "56 8B F1 0F BF 86 98 05 00 00", this = "CVehicle")]
pub fn set_remap_tex_dictionary(v: Vehicle, txd: i32) {
    let cur = i32::from(v.previous_remap_txd().read());
    if txd == cur {
        return;
    }
    if txd == -1 {
        v.remap_texture().write(None);
        txd_store_remove_ref(cur);
        v.previous_remap_txd().write((txd as u16) as i16);
    }
    v.remap_txd().write((txd as u16) as i16);
}

#[hook(addr = 0x6D5D70, conv = thiscall, name = "CVehicle::SetVehicleCreatedBy", expect = "53 8B 5C 24 08", this = "CVehicle")]
pub fn set_vehicle_created_by(v: Vehicle, by: u32) {
    if u32::from(v.created_by().read()) == by {
        return;
    }
    car_ctrl_update_car_count(v.into(), 1);
    v.created_by().write(by as u8);
    car_ctrl_update_car_count(v.into(), 0);
}

pub use crate::bindings::get_atomic_id as vis_get_model_info_index;
pub use sa_rwcore::bindings::rp_atomic_clone;
pub use sa_core::bindings::rp_atomic_set_frame;
pub use sa_stream::bindings::get_num_remaps as vmi_get_num_remaps;
pub use sa_rwcore::bindings::rp_clump_add_atomic;
pub use sa_world::bindings::add_ped_in_car as population_add_ped_in_car;

#[hook(addr = 0x6D1C00, conv = thiscall, name = "CVehicle::IsPassenger-ModelID", expect = "56 8B 74 24 08", this = "CVehicle")]
pub fn is_passenger_model(v: Vehicle, model: i32) -> u8 {
    b((0..8).any(|k| {
        let p = rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * k);
        !p.is_null() && i32::from(rd::<i16>(p, 0x22)) == model
    }))
}

#[hook(addr = 0x6D3450, conv = cdecl, name = "CVehicle::CopyObjectsCB", expect = "57 8B 7C 24 08")]
pub fn copy_objects_cb(obj: GPtr<u8>, frame: GPtr<u8>) -> GPtr<u8> {
    if rd::<u8>(obj, 0) == 1 {
        let a = rp_atomic_clone(obj);
        rp_clump_add_atomic(g::<GPtr<u8>>(0xC1CB58).read(), a);
        rp_atomic_set_frame(a, frame);
    }
    obj
}

#[hook(addr = 0x6D4090, conv = thiscall, name = "CVehicle::GetFiringRateMultiplier", expect = "51 8B 81 94 05 00 00", this = "CVehicle")]
pub fn get_firing_rate_multiplier(v: Vehicle) -> X87 {
    let k = ONE_SIXTEENTH.get();
    match v.sub_kind().read().into_raw() as u32 {
        4 => xi(i32::from(rd::<u8>(v.into(), 0x9D8))).fmul_m(k),
        3 => xi(i32::from(rd::<u8>(v.into(), 0xA10))).fmul_m(k),
        _ => x(ONE.get()),
    }
}

#[hook(addr = 0x6D4010, conv = thiscall, name = "CVehicle::SetFiringRateMultiplier", expect = "D9 44 24 04 56", this = "CVehicle")]
pub fn set_firing_rate_multiplier(v: Vehicle, m: f32) {
    let mut m = m;
    if !x(m).fcom(x(ZERO.get())).test_parity(0x05) {
        m = 0.0;
    } else if !x(m).fcom(x(FIFTEEN_AND_FIFTEEN_SIXTEENTHS.get())).test_any(0x41) {
        m = f32::from_bits(0x417F_0000);
    }
    let off = match v.sub_kind().read().into_raw() as u32 {
        4 => 0x9D8,
        3 => 0xA10,
        _ => return,
    };
    let n = ftol32(x(m).fmul_m(SIXTEEN.get()));
    wr::<u8>(v.ptr(), off, n as u8);
}

#[hook(addr = 0x6D3490, conv = cdecl, name = "CVehicle::FindReplacementUpgradeCB", expect = "56 8B 74 24 08")]
pub fn find_replacement_upgrade_cb(a: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> {
    if rd::<u8>(a, 0) == 1 && vis_get_atomic_id(a) & 0x800 == 0 && vis_get_model_info_index(a) != -1 {
        wr::<GPtr<u8>>(data, 4, a);
        return GPtr::NULL;
    }
    a
}

#[hook(addr = 0x6D3370, conv = cdecl, name = "CVehicle::FindUpgradeCB", expect = "56 8B 74 24 08")]
pub fn find_upgrade_cb(a: GPtr<u8>, data: GPtr<u8>) -> GPtr<u8> {
    if vis_get_atomic_id(a) & 0x800 != 0 {
        let mi = vis_get_model_info(a);
        let slot = (u32::from(BaseModelInfo::from(mi).flags().read().bits()) >> 10) & 0x1F;
        if rd::<u32>(data, 0) == slot {
            wr::<GPtr<u8>>(data, 4, a);
            return GPtr::NULL;
        }
    }
    a
}

/// An existing driver is returned; otherwise a random-created vehicle (`+0x4A4` == 1) gets
/// `CPopulation::AddPedInCar(this, true, a, 0, b, c)` and its driver is returned; else null.
#[hook(addr = 0x6D1A50, conv = thiscall, name = "CVehicle::SetUpDriver", expect = "56 8B F1 8B 86 60 04 00 00", this = "CVehicle")]
pub fn set_up_driver(v: Vehicle, a: u32, b2: u32, c: u32) -> GPtr<u8> {
    let d: Ped = v.driver().get();
    if !d.is_null() {
        return d.into();
    }
    if v.created_by().read() != 1 {
        return GPtr::NULL;
    }
    population_add_ped_in_car(v.into(), 1, a as i32, 0, b2, c);
    GPtr::<u8>::from(v.driver().read())
}

#[hook(addr = 0x6D3A50, conv = thiscall, name = "CVehicle::GetReplacementUpgrade", expect = "83 EC 08 8B 41 18", this = "CVehicle")]
pub fn get_replacement_upgrade(v: Vehicle, node: u32) -> i32 {
    let f = clump_get_frame_from_id(v.rw_object().read(), node as i32);
    let mut data = [node, 0u32];
    rw_frame_for_all_objects(f, 0x6D3490, GPtr::<u8>::addr(GPtr::from_addr((GPtr::from_raw(&raw mut data).addr() as u32) as usize)) as u32);
    if data[1] == 0 {
        return -1;
    }
    vis_get_model_info_index(GPtr::from_addr(data[1] as usize))
}

#[hook(addr = 0x6D0B70, conv = thiscall, name = "CVehicle::GetRemapIndex", expect = "53 8B D9 0F BF 43 22", this = "CVehicle")]
pub fn get_remap_index(v: Vehicle) -> i32 {
    let mi = mi_of(v);
    let mut i = 0i32;
    while i < vmi_get_num_remaps(mi) {
        let k = i32::from(i as i16);
        if rd::<u16>(mi, 0x2FA + 2 * k as isize) == (v.previous_remap_txd().read() as u16) {
            return i;
        }
        i += 1;
    }
    -1
}

#[hook(addr = 0x6D3AE0, conv = thiscall, name = "CVehicle::GetSpareHasslePosId", expect = "8B 81 94 05 00 00", this = "CVehicle")]
pub fn get_spare_hassle_pos_id(v: Vehicle) -> i32 {
    let n = match v.sub_kind().read().into_raw() as u32 {
        0 => 6,
        2 | 9 | 10 => 2,
        _ => 0,
    };
    let bits = v.hassle_pos_id().read() as u8;
    (0..n).find(|&k| bits & (1u8 << k) == 0).unwrap_or(-1)
}

pub use sa_core::bindings::get_frame_hierarchy_id as vis_get_frame_hierarchy_id;
pub use sa_core::bindings::rw_frame_destroy;
pub use sa_world::bindings::add_vehicle_upgrade;
pub use sa_world::bindings::fire_extinguish;
pub use sa_world::bindings::garages_trigger_message;
pub use crate::bindings::get_engine_status as dm_get_engine_status;
pub use crate::bindings::set_engine_status as dm_set_engine_status;

#[hook(addr = 0x6D3E00, conv = thiscall, name = "CVehicle::GetPlaneGunsAutoAimAngle", expect = "0F BF 41 22 05 57 FE FF FF", this = "CVehicle")]
pub fn get_plane_guns_auto_aim_angle(v: Vehicle) -> X87 {
    let a = match i32::from(v.model_index().read() as i16) {
        425 => 0x871E00,
        447 => 0x871E04,
        464 => 0x871E24,
        476 => 0x871E08,
        487 => 0x871E14,
        497 => 0x871E18,
        520 => 0x871E0C,
        548 => 0x871E1C,
        564 => 0x871E20,
        576 => 0x871E10,
        _ => 0x858B50,
    };
    x(g::<f32>(a).read())
}

/// Bomb type (+0x4A8 & 7) 1 becomes 5 with the timer at 7000 and the player as owner (no reference
/// registered); type 2 becomes 5 at once (`& 0xFD | 5`); both show the garage message at 0x87126C
/// for 3000 ms.
#[hook(addr = 0x6D24F0, conv = thiscall, name = "CVehicle::ActivateBomb", expect = "56 8B F1 8A 86 A8 04 00 00", this = "CVehicle")]
pub fn activate_bomb(v: Vehicle) {
    let f = rd::<u8>(v.ptr(), 0x4A8);
    match f & 7 {
        1 => {
            wr::<u8>(v.ptr(), 0x4A8, (f & 0xFC) | 4);
            v.bomb_timer().write(7000_i16);
            let p = find_player_ped(-1);
            v.who_detonated_me().set(p.into());
            garages_trigger_message(0x87126C, -1, 3000, -1);
        }
        2 => {
            wr::<u8>(v.ptr(), 0x4A8, (f & 0xFD) | 5);
            garages_trigger_message(0x87126C, -1, 3000, -1);
        }
        _ => {}
    }
}

/// Unless wrecked (status 5) health (+0x4C0) is raised to 300 (kept when above; NaN -> 300); a
/// burning fire (+0x490) loses bit 1 of its flags and is extinguished; automobiles with engine
/// status >= 225 get 215, and `+0x8E4` = 0.
#[hook(addr = 0x6D2460, conv = thiscall, name = "CVehicle::ExtinguishCarFire", expect = "56 8B F1 8A 46 36", this = "CVehicle")]
pub fn extinguish_car_fire(v: Vehicle) {
    if v.info().status().get() != 5 {
        let h = x(v.health().read());
        let c = x(THREE_HUNDRED_871DD4.get());
        v.health().write(if h.fcom(c).test_any(0x41) { c } else { h }.to_f32());
    }
    let fire = v.fire().read();
    if !fire.is_null() {
        fire.write(fire.read() & 0xFD);
        fire_extinguish(v.fire().read());
        v.fire().clear();
    }
    if (v.kind().read().into_raw() as u32) == 0 {
        let dm = v.ptr().byte_add(0x5A0);
        if dm_get_engine_status(dm.into()) >= 0xE1 {
            dm_set_engine_status(dm.into(), 0xD7);
        }
        wr::<u32>(v.into(), 0x8E4, 0);
    }
}

/// The original passes its own argument slot (zeroed) as the callbacks' data word; the port passes
/// a zeroed local.
#[hook(addr = 0x6D39E0, conv = thiscall, name = "CVehicle::RemoveReplacementUpgrade", expect = "53 8B 5C 24 08", this = "CVehicle")]
pub fn remove_replacement_upgrade(v: Vehicle, node: u32) {
    let f = clump_get_frame_from_id(v.rw_object().read(), node as i32);
    let mut slot = 0u32;
    let sp = GPtr::from_raw(&raw mut slot).addr() as u32;
    rw_frame_for_all_objects(f, 0x6D33B0, GPtr::<u8>::addr(GPtr::from_addr(sp as usize)) as u32);
    rw_frame_for_all_children(f, 0x6D3420, GPtr::<u8>::addr(GPtr::from_addr(sp as usize)) as u32);
    let f2 = clump_get_frame_from_id(rd::<GPtr<u8>>(mi_of(v), 0x1C), node as i32);
    g::<u32>(0xC1CB58).write(v.rw_object().bits().read());
    rw_frame_for_all_objects(f2, 0x6D3450, GPtr::<u8>::addr(GPtr::from_addr((f.addr() as u32) as usize)) as u32);
}

/// -1 releases a loaded remap TXD (+0x59C = null, `RemoveRef`, +0x598 / +0x59A = -1); otherwise the
/// TXD of the model's remap list entry (`mi + 0x2FA`) becomes pending (+0x59A), and when it is -1
/// the current one is released first.
#[hook(addr = 0x6D0C00, conv = thiscall, name = "CVehicle::SetRemap", expect = "8B 44 24 04 83 F8 FF", this = "CVehicle")]
pub fn set_remap(v: Vehicle, idx: i32) {
    if idx == -1 {
        let cur = v.previous_remap_txd().read();
        if cur != -1 {
            v.remap_texture().write(None);
            txd_store_remove_ref(i32::from(cur));
            v.previous_remap_txd().write(-1);
            v.remap_txd().write(-1);
        }
        return;
    }
    let txd = i32::from(rd::<i16>(mi_of(v), 0x2FA + 2 * isize::from(idx as i16)));
    let cur = i32::from(v.previous_remap_txd().read());
    if txd == cur {
        return;
    }
    if txd == -1 {
        v.remap_texture().write(None);
        txd_store_remove_ref(cur);
        v.previous_remap_txd().write((txd as u16) as i16);
    }
    v.remap_txd().write((txd as u16) as i16);
}

#[hook(addr = 0x6D33B0, conv = cdecl, name = "CVehicle::RemoveObjectsCB-Object", expect = "53 56 8B 74 24 0C")]
pub fn remove_objects_cb_object(obj: GPtr<u8>, data: GPtr<u32>) -> GPtr<u8> {
    if rd::<u8>(obj, 0) == 1 {
        let id = vis_get_atomic_id(obj);
        data.write(id);
        if id & 0x800 == 0 {
            let mi = vis_get_model_info(obj);
            let frame = rd::<GPtr<u8>>(obj, 4);
            rp_clump_remove_atomic(rd::<GPtr<u8>>(obj, 0x3C), obj);
            rp_atomic_destroy(obj);
            if vis_get_frame_hierarchy_id(frame) == 0 {
                rw_frame_destroy(frame);
            }
            if !mi.is_null() {
                base_model_info_remove_ref(mi.cast::<sa_stream::shared::CBaseModelInfo>());
            }
        }
    }
    obj
}

/// Anim group (handling `+0xDE`) 13: only the driver or the first passenger (EAX 0/1); groups
/// 14..18: false; vehicle types 3, 4, 5, 6: false; else true (AL).
#[hook(addr = 0x6D5CF0, conv = thiscall, name = "CVehicle::CanPedLeanOut", expect = "90 E9 D7 B4 D2 FF", this = "CVehicle")]
pub fn can_ped_lean_out(v: Vehicle, ped: GPtr<u8>) -> u8 {
    let grp = u32::from(rd::<u8>(v.handling_data().read(), 0xDE)) + 0x58;
    if grp == 0x65 {
        return b(ped == GPtr::<u8>::from(v.passengers().at(0).read()) || ped == GPtr::<u8>::from(v.driver().read()));
    }
    if (0x66..=0x6A).contains(&grp) || matches!( v.sub_kind().read().into_raw() as u32, 3..=6) {
        return 0;
    }
    1
}

/// / `GetTowBarPos` body: `out = matrix * (0, colModel bbox y (+off) + sign * 1.0, 0)`.
fn tow_pos(v: Vehicle, out: GPtr<u8>, off: isize, add: bool) {
    let vector = Vector::from(out);
    vector.x().write(0.0);
    let cm = rd::<GPtr<u8>>(mi_of(v), 0x14);
    vector.z().write(0.0);
    let y = x(rd::<f32>(cm, off));
    let one = ONE.get();
    vector.y().write(if add { y.fadd_m(one) } else { y.fsub_m(one) }.to_f32());
    let mut tmp = [0u32; 3];
    let tp = GPtr::from_raw(&raw mut tmp).cast::<u8>();
    let r = matrix_mul_vec(tp.cast::<u8>(), GPtr::<u8>::from(v.matrix().read()), out);
    for k in 0..3 {
        wr::<u32>(out, 4 * k, rd::<u32>(r, 4 * k));
    }
}

/// With the flag, the point 1.0 in front of the bounding box (`max.y + 1`) in world space; AL = the
/// flag.
#[hook(addr = 0x6DFB70, conv = thiscall, name = "CVehicle::GetTowHitchPos", expect = "8A 44 24 08 83 EC 0C", this = "CVehicle")]
pub fn get_tow_hitch_pos(v: Vehicle, out: GPtr<u8>, on: u32, _other: GPtr<u8>) -> u8 {
    if on as u8 == 0 {
        return 0;
    }
    tow_pos(v, out, 0x10, true);
    1
}

#[hook(addr = 0x6DFBE0, conv = thiscall, name = "CVehicle::GetTowBarPos", expect = "8A 44 24 08 83 EC 0C", this = "CVehicle")]
pub fn get_tow_bar_pos(v: Vehicle, out: GPtr<u8>, on: u32, _other: GPtr<u8>) -> u8 {
    if on as u8 == 0 {
        return 0;
    }
    tow_pos(v, out, 4, false);
    1
}

#[hook(addr = 0x6E3400, conv = thiscall, name = "CVehicle::SetupUpgradesAfterLoad", expect = "53 56 57 8B F9", this = "CVehicle")]
pub fn setup_upgrades_after_load(v: Vehicle) {
    for k in 0..15 {
        let w = rd::<u16>(v.ptr(), 0x43A + 2 * k);
        if w != 0xFFFF {
            wr::<u16>(v.ptr(), 0x43A + 2 * k, 0xFFFF);
            add_vehicle_upgrade(v.into(), i32::from(w as i16));
        }
    }
}

pub use sa_world::bindings::add_passenger_auto;
pub use sa_world::bindings::physical_apply_turn_force;
pub use sa_world::bindings::surface_is_water;
orig! {
    pub fn surface_makes_car_dirty(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E8D0 => unported;
    pub fn surface_makes_car_clean(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E8F0 => unported;
    pub fn vslot_e4(v: GPtr<u8>, a: u32) -> u8 = thiscall vslot 0xE4 => unported;
}

const SURFACE_INFOS: usize = 0xB79538;

/// Otherwise a dirty surface above the speed 0x859934 raises it by `timeStep * k` (capped at 15.0)
/// and a cleaning surface below the speed 0x858CEC lowers it above the minimum by `timeStep * 0.02`
/// (floored). x87 as the original.
#[hook(addr = 0x6D2BF0, conv = thiscall, name = "CVehicle::MakeDirty", expect = "56 57 8B 7C 24 0C", this = "CVehicle")]
pub fn make_dirty(v: Vehicle, cp: GPtr<u8>) {
    let col_point = ColPoint::from(cp);
    let si = GPtr::<u8>::from_addr(SURFACE_INFOS);
    let c = |a: usize| g::<f32>(a).read();
    let ts = c(0xB7CB5C);
    let wet = surface_is_water(si, u32::from(col_point.surface_type_b().read())) != 0
        || !x(c(0xC81324)).fcom(x(c(0x858CC4))).test_any(0x01);
    if wet {
        let d = v.dirt_level().read();
        if !x(d).fcom(x(c(0x858624))).test_any(0x41) {
            v.dirt_level().write(x(ts).fmul_m(c(0x858C58)).fsubr_m(d).to_f32());
        }
        return;
    }
    if surface_makes_car_dirty(si, u32::from(col_point.surface_type_b().read())) != 0 {
        if speed_2d(v).fcom(x(c(0x859934))).test_any(0x41) {
            return;
        }
        let nv = x(ts).fmul_m(c(0x859CD8)).fadd_m(v.dirt_level().read());
        let max = x(c(0x858B48));
        v.dirt_level().write(if max.fcom(nv).test_parity(0x05) { nv } else { max }.to_f32(),);
        return;
    }
    if surface_makes_car_clean(si, u32::from(col_point.surface_type_b().read())) == 0 {
        return;
    }
    if speed_2d(v).fcom(x(c(0x858CEC))).test_any(0x41) {
        return;
    }
    let min = x(c(0x858B90));
    if x(v.dirt_level().read()).fcom(min).test_any(0x41) {
        return;
    }
    let nv = x(ts).fmul_m(c(0x858B38)).fsubr_m(v.dirt_level().read());
    v.dirt_level().write(if min.fcom(nv).test_any(0x41) { nv } else { min }.to_f32(),);
}

/// Of the move speed (no square root), PC = 24.
fn speed_2d_sq(v: Vehicle) -> X87 {
    let (sx, sy) = (x(v.move_speed().x().read()), x(v.move_speed().y().read()));
    sx.fmul(sx).fadd(sy.fmul(sy))
}

#[hook(addr = 0x6D2030, conv = thiscall, name = "CVehicle::CanPedJumpOutCar", expect = "56 8B F1 8B 8E 90 05 00 00", this = "CVehicle")]
pub fn can_ped_jump_out_car(v: Vehicle, ped: GPtr<u8>) -> u8 {
    let c = |a: usize| g::<f32>(a).read();
    let sub = v.kind().read().into_raw() as u32;
    if sub == 9 {
        let p0: Ped = v.passengers().at(0).get();
        if !p0.is_null() && ped != p0.ptr() {
            return 0;
        }
        return b(speed_2d_sq(v).fcom(x(c(0x858CA8))).test_parity(0x05));
    }
    let s = speed_2d_sq(v);
    let ty = v.sub_kind().read().into_raw() as u32;
    let slow_branch = ty == 4
        || ty == 3
        || (sub == 0
            && !x(rd::<f32>(v.matrix().get().into(), 0x28))
                .fcom(x(c(0x858C24)))
                .test_parity(0x05)
            && v.last_collision_time().read() > TIME_MS.get().wrapping_sub(1000));
    if !slow_branch {
        if !s.fcom(x(c(0x858B1C))).test_parity(0x05) {
            return 0;
        }
        return b(s.fcom(x(c(0x858B8C))).test_any(0x41));
    }
    if s.fcom(x(c(0x858B1C))).test_parity(0x05) {
        return 1;
    }
    if vslot_e4(v.into(), 0) != 0 {
        return 0;
    }
    let damp = c(0x858C20);
    for off in [0x50, 0x54, 0x58] {
        wr::<f32>(v.ptr(), off, x(rd::<f32>(v.ptr(), off)).fmul_m(damp).to_f32());
    }
    let (mx, my, mz) = (
        x(v.move_speed().x().read()),
        x(v.move_speed().y().read()),
        x(v.move_speed().z().read()),
    );
    let sum = mx.fmul(mx).fadd(my.fmul(my)).fadd(mz.fmul(mz));
    let a = x(c(0x858C58)).fmul(sum);
    let ts = c(0xB7CB5C);
    let bb = x(ts).fmul_m(ts).fmul_m(c(0x871E38));
    if !bb.fcom(a).test_parity(0x05) {
        for off in [0x44, 0x48, 0x4C] {
            wr::<f32>(v.ptr(), off, x(rd::<f32>(v.ptr(), off)).fmul_m(damp).to_f32());
        }
        return 0;
    }
    let mut r = sum.fsqrt().fdivr_m(ts).fmul_m(c(0x863C00)).fsubr_m(c(0x858624));
    let zero = x(c(0x858B50));
    if !zero.fcom(r).test_any(0x41) {
        r = zero;
    }
    for off in [0x44, 0x48, 0x4C] {
        wr::<f32>(v.ptr(), off, r.fmul_m(rd::<f32>(v.ptr(), off)).to_f32());
    }
    0
}

/// With bit 1 of `+0x429` the automatic-seat overload decides; otherwise the passenger's weight is
/// applied (bikes: turn force `up * (mass * -0.02)` at `forward * -0.1`; others: 0x65DA70 with `(0,
/// 0, mass * -0.2)` at the 2D offset), then the seat (below the max passenger count, empty) is
/// taken with a registered reference and the count raised. AL.
#[hook(addr = 0x6D14D0, conv = thiscall, name = "CVehicle::AddPassenger-Fixed-Seat", expect = "83 EC 18 56 8B F1", this = "CVehicle")]
pub fn add_passenger_fixed_seat(v: Vehicle, ped: Ped, seat: u32) -> u8 {
    if v.vehicle_flags().byte_intersects(VehicleFlags::IS_BUS) {
        return add_passenger_auto(v.into(), ped.into());
    }
    let m: MatrixLink = v.matrix().get();
    if (v.kind().read().into_raw() as u32) == 9 {
        let k = c01();
        let px = x(m.forward().x().read()).fmul_m(k).to_f32();
        let py = x(m.forward().y().read()).fmul_m(k).to_f32();
        let pz = x(m.forward().z().read()).fmul_m(k).to_f32();
        let f = x(ped.mass().read()).fmul_m(MINUS_ONE_FIFTIETH.get());
        let fx = f.fmul_m(m.up().x().read()).to_f32();
        let fy = f.fmul_m(m.up().y().read()).to_f32();
        let fz = f.fmul_m(m.up().z().read()).to_f32();
        physical_apply_turn_force(v.into(), sa_math::vector::CVector::new(f32::from_bits(fx.to_bits()), f32::from_bits(fy.to_bits()), f32::from_bits(fz.to_bits())), sa_math::vector::CVector::new(f32::from_bits(px.to_bits()), f32::from_bits(py.to_bits()), f32::from_bits(pz.to_bits())));
    } else {
        let pm = ped.matrix().get();
        let dy = x(pm.pos().y().read()).fsub_m(m.pos().y().read()).to_f32();
        let dx = x(pm.pos().x().read()).fsub_m(m.pos().x().read()).to_f32();
        let f = x(ped.mass().read()).fmul_m(MINUS_ONE_FIFTH.get()).to_f32();
        physical_apply_turn_force_65da70(v.into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(f.to_bits()), f32::from_bits(dx.to_bits()), f32::from_bits(dy.to_bits()), f32::from_bits(0));
    }
    let s = seat as u8;
    if s >= v.max_passengers().read() {
        return 0;
    }
    let off = 0x464 + 4 * isize::from(s);
    if rd::<u32>(v.ptr(), off) != 0 {
        return 0;
    }
    wr::<GPtr<u8>>(v.ptr(), off, ped.into());
    entity_register_reference(ped.into(), v.ptr().byte_add(off));
    v.num_passengers().write(v.num_passengers().read().wrapping_add(1));
    1
}

fn c01() -> f32 {
    MINUS_ONE_TENTH.get()
}

pub use sa_world::bindings::multiply3x3 as multiply_3x3;
pub use sa_world::bindings::multiply3x3_vm as multiply_3x3_vec_mat;

use sa_world::world::mvpe_ent1::ci_pow;
use sa_core::light::CLOCK_HOURS;
use sa_core::light::CLOCK_MINUTES;
use sa_core::rdata::HALF_F64;
use sa_core::timer::TIME_MS;
use sa_core::timer::TIME_STEP;
use sa_pop::popcycle::CURRENT_ZONE_IS_GANG_AREA;
use sa_world::collision::surface::WET_ROADS;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
/// The original keeps k and the impulse in its own argument slot (the depth's); the port keeps them
/// in locals.
#[hook(addr = 0x6D2740, conv = thiscall, name = "CVehicle::ApplyBoatWaterResistance", expect = "D9 44 24 08 83 EC 28", this = "CVehicle")]
pub fn apply_boat_water_resistance(v: Vehicle, bh: GPtr<u8>, depth: f32) {
    let c = |a: usize| g::<f32>(a).read();
    let mut f = x(depth)
        .fmul_m(rd::<f32>(v.handling_data().read(), 0xAC))
        .fmul_m(depth)
        .fmul_m(v.mass().read())
        .fmul_m(c(0x858CDC));
    if v.model_index().read() == 0x1CC {
        f = f.fmul_m(c(0x871DDC));
    }
    let m: MatrixLink = v.matrix().get();
    let d = x(v.move_speed().z().read())
        .fmul_m(m.forward().z().read())
        .fadd(x(v.move_speed().y().read()).fmul_m(m.forward().y().read()))
        .fadd(x(v.move_speed().x().read()).fmul_m(m.forward().x().read()));
    let mut s = f.fmul(d.fmul(d).fadd_m(c(0x858C28))).fadd_m(c(0x858624));
    if !s.fcom(x(c(0x858B50))).test_parity(0x05) {
        s = s.fchs();
    }
    let k = x(c(0x858624)).fdiv(s).to_f32();
    let t = x(c(0xB7CB5C)).fmul_m(c(0x858B8C)).to_f32();
    let px = ci_pow(x(k).fmul_m(rd::<f32>(bh, 0x24)), t).to_f32();
    let py = ci_pow(x(k).fmul_m(rd::<f32>(bh, 0x28)), t).to_f32();
    let pz = ci_pow(x(k).fmul_m(rd::<f32>(bh, 0x2C)), t).to_f32();
    let ms = v.ptr().byte_add(0x44);
    let mut out = [0u32; 3];
    let op = GPtr::from_raw(&raw mut out).cast::<u8>();
    let r = multiply_3x3_vec_mat(op, ms, m.into());
    for k2 in 0..3 {
        wr::<u32>(ms, 4 * k2, rd::<u32>(r, 4 * k2));
    }
    v.move_speed().x().write(x(px).fmul_m(v.move_speed().x().read()).to_f32());
    let ny = x(py).fmul_m(v.move_speed().y().read());
    v.move_speed().y().write(ny.to_f32());
    v.move_speed().z().write(x(pz).fmul_m(v.move_speed().z().read()).to_f32());
    let imp = x(py).fsub_m(c(0x858624)).fmul(ny).to_f32();
    let m2: MatrixLink = v.matrix().get();
    let r2 = multiply_3x3(op, m2.into(), ms);
    for k2 in 0..3 {
        wr::<u32>(ms, 4 * k2, rd::<u32>(r2, 4 * k2));
    }
    let m3: MatrixLink = v.matrix().get();
    let neg = c(0x858C1C);
    let dx = x(m3.up().x().read()).fmul_m(neg).to_f32();
    let dy = x(m3.up().y().read()).fmul_m(neg).to_f32();
    let dz = x(m3.up().z().read()).fmul_m(neg).to_f32();
    let fm = x(imp).fmul_m(v.mass().read());
    let fx = fm.fmul_m(m3.forward().x().read()).to_f32();
    let fy = fm.fmul_m(m3.forward().y().read()).to_f32();
    let fz = fm.fmul_m(m3.forward().z().read()).to_f32();
    physical_apply_turn_force(v.into(), sa_math::vector::CVector::new(f32::from_bits(fx.to_bits()), f32::from_bits(fy.to_bits()), f32::from_bits(fz.to_bits())), sa_math::vector::CVector::new(f32::from_bits(dx.to_bits()), f32::from_bits(dy.to_bits()), f32::from_bits(dz.to_bits())));
    let vz = v.move_speed().z().read();
    if !x(vz).fcom(x(c(0x858B50))).test_any(0x41) {
        v.move_speed().z().write(x(pz).fmul_m(vz).to_f32());
    } else {
        let half = X87::from_f64_exact(HALF_F64.get());
        let damp = x(c(0x858624))
            .fsub_m(pz)
            .fmul(half)
            .fadd_m(pz)
            .fmul_m(v.move_speed().z().read());
        v.move_speed().z().write(damp.to_f32());
    }
}

pub use sa_core::bindings::matrix_attach;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_rotate_x;
pub use sa_core::bindings::matrix_rotate_y;
pub use sa_core::bindings::matrix_set_rotate_x;
pub use sa_core::bindings::matrix_set_rotate_y;
pub use sa_core::bindings::matrix_set_rotate_z;
pub use sa_core::bindings::matrix_update_rw;
pub use sa_core::bindings::matrix_rotate_z;

/// A stack `CMatrix` attached to the frame's modelling matrix; with the flag the rotation is set
/// (`SetRotateX/Y/Z` for axis 0/1/2), else the position is first cancelled (`pos += -pos`) and the
/// matrix rotated (`RotateX/Y/Z`); then the saved position is added back, `UpdateRW`, and the
/// matrix destroyed.
pub fn set_component_rotation(_v: Vehicle, frame: GPtr<u8>, axis: u32, angle: f32, reset: u32) {
    if frame.is_null() {
        return;
    }
    let mut mat = [0u32; 18];
    let m = GPtr::from_raw(&raw mut mat).cast::<u8>();
    matrix_attach(m, frame.byte_add(0x10), 0);
    let saved = [rd::<f32>(m, 0x30), rd::<f32>(m, 0x34), rd::<f32>(m, 0x38)];
    if reset as u8 != 0 {
        match axis {
            2 => matrix_set_rotate_z(m, angle),
            1 => matrix_set_rotate_y(m, angle),
            0 => matrix_set_rotate_x(m, angle),
            _ => {}
        }
    } else {
        let negs = [
            x(rd::<f32>(m, 0x30)).fchs(),
            x(rd::<f32>(m, 0x34)).fchs(),
            x(rd::<f32>(m, 0x38)).fchs(),
        ];
        for (k, n) in negs.iter().enumerate() {
            let off = 0x30 + 4 * k as isize;
            wr::<f32>(m, off, x(rd::<f32>(m, off)).fadd(*n).to_f32());
        }
        match axis {
            2 => matrix_rotate_z(m, angle),
            1 => matrix_rotate_y(m, angle),
            0 => matrix_rotate_x(m, angle),
            _ => {}
        }
    }
    for (k, s) in saved.iter().enumerate() {
        let off = 0x30 + 4 * k as isize;
        wr::<f32>(m, off, x(rd::<f32>(m, off)).fadd_m(*s).to_f32());
    }
    matrix_update_rw(m);
    matrix_dtor(m);
}

pub use sa_world::bindings::crt_ceil;
pub use sa_world::bindings::entity_get_col_model;

fn axis_speed(v: Vehicle, m: GPtr<u8>, row: isize) -> X87 {
    let d = x(v.move_speed().z().read())
        .fmul_m(rd::<f32>(m, row + 8))
        .fadd(x(v.move_speed().y().read()).fmul_m(rd::<f32>(m, row + 4)))
        .fadd(x(v.move_speed().x().read()).fmul_m(rd::<f32>(m, row)));
    X87::from_f64_exact(f64::from_bits(d.to_f64().to_bits() & !(1u64 << 63)))
        .fmul_m(TIME_STEP.get())
}

/// `s = |v|^2 * timeStep^2` (f32); below 0.16 -> 1. Steps = `ftol(ceil(sqrt(s) * k))` with k =
/// 6.6667 (player bike) / 5.0 (player) / 3.3333 (others, s > 0.32) / 2.5. The largest per-axis
/// travel relative to the bounding box (forward / y extent, right / x, up / z; x1.5 for bikes) sets
/// `*processBefore` below 1.0, else `*processAfter` below 2.0. Returns the steps (AL).
#[hook(addr = 0x6D0E90, conv = thiscall, name = "CVehicle::SpecialEntityCalcCollisionSteps", expect = "51 53 56 8B F1", this = "CVehicle")]
pub fn special_entity_calc_collision_steps(v: Vehicle, before: GPtr<u8>, after: GPtr<u8>) -> u8 {
    if v.physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE) {
        return 1;
    }
    let c = |a: usize| g::<f32>(a).read();
    let ts = c(0xB7CB5C);
    let (mx, my, mz) = (
        x(v.move_speed().x().read()),
        x(v.move_speed().y().read()),
        x(v.move_speed().z().read()),
    );
    let s = mx
        .fmul(mx)
        .fadd(my.fmul(my))
        .fadd(mz.fmul(mz))
        .fmul_m(ts)
        .fmul_m(ts)
        .to_f32();
    if x(s).fcom(x(c(0x871E34))).test_any(0x01) {
        return 1;
    }
    let r = x(s).fsqrt();
    let k = if v.info().status().get() == 0 {
        if (v.kind().read().into_raw() as u32) == 9 {
            c(0x866FBC)
        } else {
            c(0x858C80)
        }
    } else if !x(s).fcom(x(c(0x871E30))).test_any(0x41) {
        c(0x859F60)
    } else {
        c(0x858FA0)
    };
    let steps = ftol32(X87::from_f64_exact(crt_ceil(r.fmul_m(k).to_f64()))) as u8;
    let cm = entity_get_col_model(v.into());
    let m: MatrixLink = v.matrix().get();
    let ext = |hi: isize, lo: isize| x(rd::<f32>(cm, hi)).fsub_m(rd::<f32>(cm, lo));
    let v1 = axis_speed(v, m.into(), 0x10).fdiv(ext(0x10, 4));
    let w = ext(0xC, 0).to_f32();
    let v2 = axis_speed(v, m.into(), 0).fdiv_m(w);
    let mut cur = if !v1.fcom(v2).test_any(0x41) { v1 } else { v2 };
    let h = ext(0x14, 8).to_f32();
    let v3 = axis_speed(v, m.into(), 0x20).fdiv_m(h);
    if cur.fcom(v3).test_any(0x41) {
        cur = v3;
    }
    if (v.kind().read().into_raw() as u32) == 9 {
        cur = cur.fmul_m(c(0x858CE8));
    }
    if !cur.fcom(x(c(0x858624))).test_parity(0x05) {
        before.write(1);
    } else if !cur.fcom(x(c(0x858CA0))).test_parity(0x05) {
        after.write(1);
    }
    steps
}

pub use sa_world::bindings::physical_ctor;
orig! {
    pub fn vehicle_audio_entity_ctor(a: GPtr<u8>) -> GPtr<u8> = thiscall 0x4F63E0 => unported;
    pub fn auto_pilot_ctor(a: GPtr<u8>) -> GPtr<u8> = thiscall 0x6D5E20 => unported;
}

/// `CPhysical` base, vtable 0x871E80, the audio entity (+0x138) and autopilot (+0x390) members,
/// then the field defaults in the original's store order (incl. two `rand()` calls: the bit 3 of
/// `+0x42C` from `rand * 3.05e-5 < 0`, never true, at 0x6D5FCF; the dirt level `rand() % 15` at
/// 0x6D621F) and `UpdateCarCount(this, false)`.
#[hook(addr = 0x6D5F10, conv = thiscall, name = "CVehicle::Constructor", expect = "6A FF 68 06 87 84 00", this = "CVehicle")]
pub fn constructor(v: Vehicle, created_by: u32) -> GPtr<u8> {
    physical_ctor(v.into());
    v.vtable().write(0x0087_1E80);
    vehicle_audio_entity_ctor(v.ptr().byte_add(0x138));
    auto_pilot_ctor(v.ptr().byte_add(0x390));
    wr::<u8>(v.ptr(), 0x36, (rd::<u8>(v.ptr(), 0x36) & 0xFA) | 2);
    let f42c = rd::<u8>(v.ptr(), 0x42C) & 0xF8;
    Entity::from(v).flags().update(|f| f | EntityFlags::HAS_PRE_RENDER_EFFECTS);
    for off in [0x58C, 0x494, 0x498] {
        wr::<u32>(v.ptr(), off, 0);
    }
    v.current_gear().write(1);
    v.gear_change_count().write(0.0);
    v.wheel_spin_for_audio().write(0.0);
    v.created_by().write(created_by as u8);
    v.forced_random_route_seed().write(0);
    wr::<u8>(v.ptr(), 0x428, 0xB0);
    wr::<u8>(v.ptr(), 0x429, 0);
    wr::<u8>(v.ptr(), 0x42A, 0x20);
    wr::<u8>(v.ptr(), 0x42B, 0);
    wr::<u8>(v.ptr(), 0x42C, f42c);
    let r = rand_at(0x6D5FD4);
    let neg = !xi(r)
        .fmul_m(ONE_OVER_32767.get())
        .fcom(x(ZERO.get()))
        .test_parity(0x05);
    wr::<u8>(v.ptr(), 0x42C, (u8::from(neg) << 3) | (rd::<u8>(v.ptr(), 0x42C) & 7));
    let f42f = rd::<u8>(v.ptr(), 0x42F) & 0xF0;
    wr::<u8>(v.ptr(), 0x42D, 0x50);
    wr::<u8>(v.ptr(), 0x42E, 0x64);
    wr::<u8>(v.ptr(), 0x42F, f42f);
    car_ctrl_update_car_count(v.into(), 0);
    v.extended_removal_range().write(0);
    v.health().write(f32::from_bits(0x447A_0000));
    v.driver().write(None);
    for off in 0x484..0x488 {
        wr::<u8>(v.ptr(), off, 0);
    }
    v.max_passengers().write(8);
    let mut i = 0isize;
    loop {
        wr::<u32>(v.ptr(), 0x464 + 4 * i, 0);
        i += 1;
        if i >= isize::from(v.max_passengers().read()) {
            break;
        }
    }
    wr::<u8>(v.ptr(), 0x4A9, rd::<u8>(v.ptr(), 0x4A9) & 0xF0);
    v.vehicle_flags2().byte_remove(VehicleFlags2::DRIVER_LAST_FRAME | VehicleFlags2::NEVER_USE_SMALLER_REMOVAL_RANGE);
    wr::<u8>(v.ptr(), 0x4A8, rd::<u8>(v.ptr(), 0x4A8) & 0xE0);
    v.last_weapon_damage_type().write(0xFF);
    v.vehicle_special_col_index().write(-1);
    v.physical_flags().update(|f| f | PhysicalFlags::CAN_BE_COLLIDED_WITH);
    v.bomb_timer().write(0);
    v.who_detonated_me().write(None);
    v.pac_mans_collected().write(0);
    v.time_when_blowed_up().write(0);
    v.fire().write(GPtr::NULL);
    v.gun_firing_time().write(0);
    v.cops_in_car_timer().write(0);
    v.used_for_cover().write(0);
    v.horn_counter().write(0);
    v.horn_pattern().write(0);
    v.car_horn_timer().write(0);
    v.field_4_ec().write(0);
    for off in [0x4C4, 0x4C8, 0x4CC, 0x4D0] {
        wr::<u32>(v.ptr(), off, 0);
    }
    v.alarm_state().write(0);
    v.door_lock().write(1);
    for off in [0x4FC, 0x500, 0x504, 0x50C, 0x4E8, 0x4E4, 0x48C] {
        wr::<u32>(v.ptr(), off, 0);
    }
    for off in [0x511, 0x512, 0x51A, 0x540, 0x56C] {
        wr::<u8>(v.ptr(), off, 0);
    }
    v.handling_data().write(GPtr::NULL);
    v.handling_flags_int_value().write(0);
    v.auto_pilot().car_mission().write(0);
    v.auto_pilot().temp_action().write(0);
    v.auto_pilot().time_to_start_mission().write(TIME_MS.get());
    v.auto_pilot().car_ctrl_flags().update(|f| f - AutoPilotCarCtrlFlags::AVOID_LEVEL_TRANSITIONS);
    v.remap_txd().write(-1);
    v.previous_remap_txd().write(-1);
    for off in [0x59C, 0x578, 0x57C, 0x580, 0x588] {
        wr::<u32>(v.ptr(), off, 0);
    }
    for k in 0..7 {
        wr::<u32>(v.ptr(), 0x43A + 4 * k, 0xFFFF_FFFF);
    }
    v.upgrades().at(14).write(-1);
    let f4a8 = rd::<u8>(v.ptr(), 0x4A8) & 0x9F;
    v.wheel_scale().write(1.0);
    for off in [0x489, 0x48A, 0x51B, 0x513] {
        wr::<u8>(v.ptr(), off, 0);
    }
    wr::<u8>(v.ptr(), 0x4A8, f4a8);
    let r2 = rand_at(0x6D6224);
    v.dirt_level().write(xi(r2 % 15).to_f32());
    v.creation_time().write(TIME_MS.get());
    wr::<u32>(v.ptr(), 0x574, 0x4848_4848);
    v.into()
}

pub use sa_core::bindings::destroy_fx_system as fx_destroy_fx_system;
pub use sa_pop::bindings::darkel_register_car_blown_up as darkel_register_car_blown_up_by_player;
pub use sa_rwcore::bindings::rw_texture_destroy;
pub use sa_world::bindings::physical_dtor;
pub use sa_world::bindings::clear_blip_for_entity as radar_clear_blip_for_entity;
orig! {
    pub fn replay_record_vehicle_deleted(v: GPtr<u8>) = cdecl 0x45EBB0 => unported;
    pub fn delete_rw_object_o(v: GPtr<u8>) = thiscall 0x6D6410 => delete_rw_object;
    pub fn ped_vslot_54(p: GPtr<u8>) = thiscall vslot 0x54 => unported;
    pub fn vehicle_audio_entity_dtor(a: GPtr<u8>) = thiscall 0x6D0A10 => unported;
}

/// Vtable 0x871E80, `CReplay::RecordVehicleDeleted`, alarm (+0x45C) = 0, `DeleteRwObject`, the
/// radar blip of the pool handle cleared, occupants flagged for destruction (virtual +0x54; the
/// passenger loop counts in 16 bits against `+0x488`), the fire extinguished, the car counts and
/// the mission / law-enforcer counters (0x9690A8, 0x9690AC) updated, the hydraulics slot freed, the
/// three FX systems destroyed, the plate texture destroyed, the winch rope removed,
/// `RegisterCarBlownUpByPlayer` for a non-mission vehicle with health below 0x859F80, then the
/// audio entity and `CPhysical` destructors.
#[hook(addr = 0x6E2B40, conv = thiscall, name = "CVehicle::Destructor", expect = "6A FF E9 0E E8 D1 FF", this = "CVehicle")]
pub fn destructor(v: Vehicle) {
    v.vtable().write(0x0087_1E80);
    replay_record_vehicle_deleted(v.into());
    v.alarm_state().write(0);
    delete_rw_object_o(v.into());
    let pool = g::<GPtr<u8>>(VEHICLE_POOL).read();
    let slot = ((v.ptr().addr() as u32).wrapping_sub(rd::<u32>(pool, 0)) as i32) / 0xA18;
    let flags = i32::from(rd::<GPtr<u8>>(pool, 4).byte_add(slot as isize).read());
    radar_clear_blip_for_entity(1, (slot << 8).wrapping_add(flags));
    let d: Ped = v.driver().get();
    if !d.is_null() {
        ped_vslot_54(d.into());
    }
    if v.max_passengers().read() != 0 {
        let mut i = 0u16;
        loop {
            let p = rd::<GPtr<u8>>(v.ptr(), 0x464 + 4 * i as isize);
            if !p.is_null() {
                ped_vslot_54(p);
            }
            i = i.wrapping_add(1);
            if i >= u16::from(v.max_passengers().read()) {
                break;
            }
        }
    }
    let fire = v.fire().read();
    if !fire.is_null() {
        fire_extinguish(fire);
        v.fire().write(GPtr::NULL);
    }
    car_ctrl_update_car_count(v.into(), 1);
    if v.vehicle_flags().byte_intersects(VehicleFlags::IS_AMBULANCE_ON_DUTY) {
        let c = g::<i32>(0x9690A8);
        c.write(c.read().wrapping_sub(1));
        v.vehicle_flags().byte_remove(VehicleFlags::IS_AMBULANCE_ON_DUTY);
    }
    if v.vehicle_flags().byte_intersects(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY) {
        let c = g::<i32>(0x9690AC);
        c.write(c.read().wrapping_sub(1));
        v.vehicle_flags().byte_remove(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY);
    }
    let hs = v.vehicle_special_col_index().read();
    if hs > -1 {
        g::<u32>(0xC1CC08 + 4 * hs as usize).write(0);
        v.vehicle_special_col_index().write(-1);
    }
    for off in [0x578, 0x57C, 0x580] {
        let fx = rd::<GPtr<u8>>(v.ptr(), off);
        if !fx.is_null() {
            fx_destroy_fx_system(GPtr::from_addr(0xA9AE80), fx);
            wr::<u32>(v.ptr(), off, 0);
        }
    }
    let tex = v.custom_car_plate().read();
    if !tex.is_none() {
        rw_texture_destroy(tex.into());
        v.custom_car_plate().write(None);
    }
    let r = ropes_find_rope(GPtr::from_addr(((v.ptr().addr() as u32).wrapping_add(0x1D)) as usize));
    if r >= 0 {
        rope_remove(g::<u8>(0xB768B8).byte_add(r as isize * 0x328));
    }
    if !v.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED)
        && !x(v.health().read())
            .fcom(x(TWO_HUNDRED_FIFTY.get()))
            .test_parity(0x05)
    {
        darkel_register_car_blown_up_by_player(v.into(), 0);
    }
    vehicle_audio_entity_dtor(v.ptr().byte_add(0x138));
    physical_dtor(v.into());
}

pub use sa_core::bindings::find_player_vehicle;
pub use sa_pop::bindings::clear_cross_hair_immediately;
pub use sa_world::bindings::fx_system_set_matrix;
pub use crate::bindings::get_plane_num_guns as get_plane_num_guns_o;
orig! {
    pub fn get_plane_weapon_firing_status(v: GPtr<u8>, fire: GPtr<u8>, ord: GPtr<u8>) -> GPtr<u8> = thiscall 0x6E3440 => unported;
    pub fn select_plane_weapon_o(v: GPtr<u8>, choice: u32, ord: u32) = thiscall 0x6D4900 => select_plane_weapon;
    pub fn fire_plane_guns(v: GPtr<u8>) = thiscall 0x6D4D30 => crate::vehicle_guns::fire_plane_guns;
    pub fn possibly_drop_free_fall_bomb(v: GPtr<u8>, ord: u32, b: u32) = thiscall 0x6E07E0 => unported;
    pub fn fire_heat_seaking_missile(v: GPtr<u8>, target: GPtr<u8>, ord: u32, b: u32) = thiscall 0x6E05C0 => crate::vehicle_guns::fire_heat_seaking_missile;
    pub fn fire_unguided_missile(v: GPtr<u8>, ord: u32, b: u32) = thiscall 0x6D5110 => crate::vehicle_guns::fire_unguided_missile;
}

/// The player's plane (type 4) without gun FX clears the cross hair; unless the entity flag
/// 0x20000000: the player / remote status (0 or 8) asks `GetPlaneWeaponFiringStatus` and
/// `SelectPlaneWeapon(fire, ordnance)` (the fire flag is a byte stored into an uninitialised dword
/// local; the dword is passed whole), AI planes fire with bit 4 of `+0x42C` (ordnance 2 for the
/// hydra with weapon 3, else 1).
#[hook(addr = 0x6E3950, conv = thiscall, name = "CVehicle::ProcessWeapons", expect = "83 EC 08 53 56", this = "CVehicle")]
pub fn process_weapons(v: Vehicle) {
    let mut target = GPtr::<u8>::NULL;
    if (v.sub_kind().read().into_raw() as u32) == 4 && v == find_player_vehicle(-1, 0) && rd::<u32>(v.into(), 0x9DC) == 0 {
        clear_cross_hair_immediately(0);
    }
    if v.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
        return;
    }
    let status = v.info().status().get();
    let (fire, ord) = if status == 0 || status == 8 {
        let mut locals = [0u32; 2];
        let lp = GPtr::from_raw(&raw mut locals).cast::<u8>();
        target = get_plane_weapon_firing_status(v.into(), lp, lp.byte_add(4));
        select_plane_weapon_o(v.into(), locals[0], locals[1]);
        (locals[0] as u8, locals[1])
    } else if v.vehicle_flags2().byte_intersects(VehicleFlags2::FIRE_GUN) {
        let ord = if v.model_index().read() == 0x208 && v.vehicle_weapon_in_use().read() == 3 {
            2
        } else {
            1
        };
        (1, ord)
    } else {
        (0, 0)
    };
    match v.vehicle_weapon_in_use().read() {
        1 if fire != 0 => fire_plane_guns(v.into()),
        2 if ord != 0 => possibly_drop_free_fall_bomb(v.into(), ord, 1),
        3 if ord != 0 => {
            let s = v.info().status().get();
            if s != 0 && s != 8 {
                target = if matches!(v.auto_pilot().car_mission().read(), 0x23 | 0x3B | 0x3F) {
                    find_player_vehicle(-1, 0)
                } else {
                    GPtr::<u8>::from(v.auto_pilot().target_entity().read())
                };
            }
            if !target.is_null() {
                fire_heat_seaking_missile(v.into(), target, ord, 1);
            }
        }
        4 if ord != 0 => fire_unguided_missile(v.into(), ord, 1),
        _ => {}
    }
    let arr = match v.sub_kind().read().into_raw() as u32 {
        3 => rd::<GPtr<u8>>(v.into(), 0xA0C),
        4 => rd::<GPtr<u8>>(v.into(), 0x9D4),
        _ => return,
    };
    if arr.is_null() {
        return;
    }
    let n = get_plane_num_guns_o(v.into()) as i32;
    for i in 0..n.max(0) {
        let fx = rd::<GPtr<u8>>(arr, 4 * i as isize);
        if !fx.is_null() {
            let clump = v.rw_object().read();
            let m = if clump.is_null() {
                GPtr::NULL
            } else {
                rd::<GPtr<u8>>(clump, 4).byte_add(0x10)
            };
            fx_system_set_matrix(fx, m);
        }
    }
}

pub use crate::bindings::fx_set_vel_add;
pub use sa_core::bindings::fx_play;
pub use sa_world::bindings::fx_create_system as fx_create_fx_system;
pub use sa_world::bindings::fx_kill;
pub use sa_world::bindings::fx_set_const_time;
pub use sa_world::bindings::vector_mul_scalar as vec_mul_scalar;

/// With health in [250, 650), not exploded-flagged (bit 8 of `+0x40`) and a clump, the engine smoke
/// FX (+0x578; name 0x871E4C for handling engine type 'E', else 0x871E3C, at the model's engine
/// position `struct +0x54`) is created and played once, then kept at const time `1 - (health - 250)
/// * 0.0025` with the velocity `moveSpeed * 50`. Otherwise an existing FX is killed and cleared.
#[hook(addr = 0x6D2A80, conv = thiscall, name = "CVehicle::AddDamagedVehicleParticles", expect = "83 EC 18 56 8B F1", this = "CVehicle")]
pub fn add_damaged_vehicle_particles(v: Vehicle) {
    if (v.sub_kind().read().into_raw() as u32) == 4 {
        return;
    }
    let c = |a: usize| g::<f32>(a).read();
    let h = x(v.health().read());
    let electric = rd::<u8>(v.handling_data().read(), 0x75) == 0x45;
    let smoking = !h.fcom(x(c(0x862D20))).test_parity(0x05)
        && x(v.health().read()).fcom(x(c(0x859F80))).test_parity(0x05)
        && !v.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER);
    if !smoking {
        let fx = v.overheat_particle().read();
        if !fx.is_null() {
            fx_kill(fx);
            v.overheat_particle().write(GPtr::NULL);
        }
        return;
    }
    let clump = v.rw_object().read();
    let m = if clump.is_null() {
        GPtr::NULL
    } else {
        rd::<GPtr<u8>>(clump, 4).byte_add(0x10)
    };
    if v.overheat_particle().bits().read() == 0 && !m.is_null() {
        let s = rd::<GPtr<u8>>(mi_of(v), 0x5C).byte_add(0x54);
        let mut pos = [rd::<u32>(s, 0), rd::<u32>(s, 4), rd::<u32>(s, 8)];
        let name = if electric { 0x871E4C } else { 0x871E3C };
        let fx = fx_create_fx_system(
            GPtr::from_addr(0xA9AE80),
            GPtr::from_addr(name as usize),
            GPtr::from_raw(&raw mut pos).cast(),
            m,
            0,
        );
        v.overheat_particle().write(fx);
        if !fx.is_null() {
            fx_play(fx);
        }
    }
    let fx = v.overheat_particle().read();
    if fx.is_null() {
        return;
    }
    let t = x(v.health().read())
        .fsub_m(c(0x859F80))
        .fmul_m(c(0x86C340))
        .fsubr_m(c(0x858624));
    fx_set_const_time(fx, 1, t.to_f32());
    let mut tmp = [0u32; 3];
    let r = vec_mul_scalar(GPtr::from_raw(&raw mut tmp).cast(), v.ptr().byte_add(0x44), f32::from_bits(0x4248_0000));
    let mut vel = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
    fx_set_vel_add(v.overheat_particle().read(), GPtr::from_raw(&raw mut vel).cast());
}

pub use sa_world::bindings::surface_is_sand;
pub use sa_core::bindings::random_float_in_range as random_float_in_range_st0;
orig! {
    pub fn surface_creates_wheel_grass(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E910 => unported;
    pub fn surface_creates_wheel_gravel(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E930 => unported;
    pub fn surface_creates_wheel_mud(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E950 => unported;
    pub fn surface_creates_wheel_dust(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E970 => unported;
    pub fn surface_creates_wheel_sand(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E990 => unported;
    pub fn surface_creates_wheel_spray(s: GPtr<u8>, surf: u32) -> u8 = thiscall 0x55E9B0 => unported;
    pub fn fx_add_wheel_spray(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, b: u32, l: u32) = thiscall 0x49FB30 => unported;
    pub fn fx_add_wheel_grass(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, l: u32) = thiscall 0x49FF20 => unported;
    pub fn fx_add_wheel_gravel(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, l: u32) = thiscall 0x4A0170 => unported;
    pub fn fx_add_wheel_mud(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, l: u32) = thiscall 0x4A03C0 => unported;
    pub fn fx_add_wheel_dust(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, l: u32) = thiscall 0x4A09C0 => unported;
    pub fn fx_add_wheel_sand(fx: GPtr<u8>, v: GPtr<u8>, px: u32, py: u32, pz: u32, a: u32, l: u32) = thiscall 0x4A0610 => unported;
}

const G_FX: usize = 0xA9AE00;

/// Else by surface: grass, gravel (returns 1), mud, dust and sand (skipped when it rains and
/// `GetRandomNumberInRange(rain, 1.01) > 0.5`), spray (rain above 0.4 and no `CamNoRain` zone; else
/// returns 1); no effect -> 1. EAX 0/1.
#[hook(addr = 0x6D2D50, conv = thiscall, name = "CVehicle::AddWheelDirtAndWater", expect = "8B 44 24 08 85 C0", this = "CVehicle")]
pub fn add_wheel_dirt_and_water(v: Vehicle, cp: GPtr<u8>, below: u32, band: u32, in_water: u32) -> u32 {
    let col_point = ColPoint::from(cp);
    let si = GPtr::<u8>::from_addr(SURFACE_INFOS);
    let fx = GPtr::<u8>::from_addr(G_FX);
    let surf = || u32::from(col_point.surface_type_b().read());
    if below == 0 && surface_is_sand(si, surf()) == 0 {
        return 0;
    }
    let (px, py, pz) = (col_point.point().x().bits().read(), col_point.point().y().bits().read(), col_point.point().z().bits().read());
    let light = || v.contact_surface_brightness().read().to_bits();
    if in_water as u8 != 0 {
        fx_add_wheel_spray(fx, v.into(), px, py, pz, band, 1, light());
        return 0;
    }
    if surface_creates_wheel_grass(si, surf()) != 0 {
        fx_add_wheel_grass(fx, v.into(), px, py, pz, band, light());
        return 0;
    }
    if surface_creates_wheel_gravel(si, surf()) != 0 {
        fx_add_wheel_gravel(fx, v.into(), px, py, pz, band, light());
        return 1;
    }
    if surface_creates_wheel_mud(si, surf()) != 0 {
        fx_add_wheel_mud(fx, v.into(), px, py, pz, band, light());
        return 0;
    }
    let rain = || WET_ROADS.get();
    let dry_enough = || {
        if x(rain()).fcom(x(ZERO.get())).test_any(0x41) {
            return true;
        }
        X87::from_f64_exact(random_float_in_range_st0(f32::from_bits(rain().to_bits()), f32::from_bits(0x3F81_47AE)).to_f64())
            .fcom(x(HALF.get()))
            .test_any(0x41)
    };
    if surface_creates_wheel_dust(si, surf()) != 0 {
        if dry_enough() {
            fx_add_wheel_dust(fx, v.into(), px, py, pz, band, light());
        }
        return 0;
    }
    if surface_creates_wheel_sand(si, surf()) != 0 {
        if dry_enough() {
            fx_add_wheel_sand(fx, v.into(), px, py, pz, band, light());
        }
        return 0;
    }
    if surface_creates_wheel_spray(si, surf()) == 0
        || x(rain()).fcom(x(TWO_FIFTHS.get())).test_any(0x41)
        || cull_zones_cam_no_rain() != 0
    {
        return 1;
    }
    fx_add_wheel_spray(fx, v.into(), px, py, pz, band, 0, light());
    0
}

pub use sa_core::bindings::load_data_from_work_buffer;
pub use sa_core::bindings::save_data_to_work_buffer;
pub use crate::bindings::vehicle_destructor as destructor_o;
orig! {
    pub fn do_head_light_reflection_twin(v: GPtr<u8>, m: GPtr<u8>) = thiscall 0x6E1600 => unported;
    pub fn do_head_light_reflection_single(v: GPtr<u8>, m: GPtr<u8>, right: u32) = thiscall 0x6E1440 => unported;
    pub fn save_structure_construct(s: GPtr<u8>, v: GPtr<u8>) = thiscall 0x5D2330 => unported;
    pub fn save_structure_extract(s: GPtr<u8>, v: GPtr<u8>) = thiscall 0x5D23B0 => unported;
}

#[hook(addr = 0x6E38A0, conv = thiscall, name = "CVehicle::`scalar deleting destructor'", expect = "56 57 8B F9 E8 97 F2 FF FF", this = "CVehicle")]
pub fn scalar_deleting_destructor(v: Vehicle, flags: u32) -> GPtr<u8> {
    destructor_o(v.into());
    if flags & 1 != 0 {
        operator_delete(v.into());
    }
    v.into()
}

#[hook(addr = 0x6E1720, conv = thiscall, name = "CVehicle::DoHeadLightReflection", expect = "F6 44 24 08 01", this = "CVehicle")]
pub fn do_head_light_reflection(v: Vehicle, m: GPtr<u8>, flags: u32, left: u32, right: u32) {
    if flags & 1 != 0 {
        match (left as u8 != 0, right as u8 != 0) {
            (true, true) => do_head_light_reflection_twin(v.into(), m),
            (true, false) => do_head_light_reflection_single(v.into(), m, 0),
            (false, true) => do_head_light_reflection_single(v.into(), m, 1),
            (false, false) => {}
        }
    } else if v.model_index().read() == 0x214 {
        do_head_light_reflection_twin(v.into(), m);
    } else {
        do_head_light_reflection_single(v.into(), m, 1);
    }
}

/// A stack `CVehicleSaveStructure` (0x68 bytes, a `CMatrix` first) preceded by its size dword, as
/// `Save` / `Load` lay them out (matrix attach pointer and owns flag cleared).
fn save_buffer() -> [u32; 0x1B] {
    let mut b = [0u32; 0x1B];
    b[0] = 0x68;
    b
}

/// AL = 1.
///
/// The original's structure is an uninitialised stack buffer (entry ESP -0x74): the bytes neither
/// `Save` (+0x40 / +0x44 = 0) nor `Construct` writes (+0x48, +0x4D, +0x51..+0x53) reach the save
/// file as stack residue. The save code registers the port with a footprint window and takes them from its
/// snapshot (ADR-001 §5b): the original's residue whenever the caller is original code
/// (docs/arch/save-port.md).
#[hook(addr = 0x5D4760, conv = thiscall, name = "CVehicle::Save", expect = "6A FF 68 F8 D6 83 00", this = "CVehicle",
       route = "L2", hazards = "uninit-locals", recs = "save-load", footprint = 0x1000,
       note = "no vehicle of the corpus is saved (+0x4A4 == 2 only)")]
pub fn save(v: Vehicle) -> u8 {
    let mut b = save_buffer();
    for k in 4..0x6Cusize {
        let byte = sa_core::abi::footprint_residue_u8(k as i32 - 0x78, 0x1000);
        let w = &mut b[k / 4];
        *w = (*w & !(0xFF << (8 * (k % 4)))) | (u32::from(byte) << (8 * (k % 4)));
    }
    b[(4 + 0x40) / 4] = 0;
    b[(4 + 0x44) / 4] = 0;
    let p = GPtr::from_raw(&raw mut b).cast::<u8>();
    save_structure_construct(p.byte_add(4), v.into());
    save_data_to_work_buffer(p, 4);
    save_data_to_work_buffer(p.byte_add(4), 0x68);
    matrix_dtor(p.byte_add(4));
    1
}

/// AL = 1.
#[hook(addr = 0x5D2900, conv = thiscall, name = "CVehicle::Load", expect = "6A FF 68 D8 D5 83 00", this = "CVehicle")]
pub fn load(v: Vehicle) -> u8 {
    let mut b = save_buffer();
    let p = GPtr::from_raw(&raw mut b).cast::<u8>();
    load_data_from_work_buffer(p, 4);
    load_data_from_work_buffer(p.byte_add(4), 0x68);
    save_structure_extract(p.byte_add(4), v.into());
    matrix_dtor(p.byte_add(4));
    1
}

pub const HOOKS: &[HookReg] = &[
    HOOK_FLAG_428_BIT5,
    HOOK_HAS_VALID_45C,
    HOOK_REMOVE_LIGHTING,
    HOOK_SETUP_LIGHTING,
    HOOK_GET_CURRENT_ATOMIC_OBJECT_CB,
    HOOK_INIT_S_TEST_BLADE_COL,
    HOOK_INIT_S_TEST_BLADE_COL_DATA,
    HOOK_INIT_SPECIAL_COL_MODEL,
    HOOK_UPDATE_PASSENGER_LIST,
    HOOK_RENDER,
    HOOK_RESET_AFTER_RENDER,
    HOOK_USES_SIREN,
    HOOK_CHANGE_LAW_ENFORCER_STATE,
    HOOK_IS_PASSENGER_PED,
    HOOK_OPERATOR_NEW,
    HOOK_OPERATOR_DELETE,
    HOOK_IS_UPSIDE_DOWN,
    HOOK_IS_ON_ITS_SIDE,
    HOOK_SET_VEHICLE_ATOMIC_VISIBILITY_CB_OBJECT,
    HOOK_PROCESS_WHEEL_ROTATION,
    HOOK_REMOVE_ALL_UPGRADES_CB,
    HOOK_PRE_RENDER_DRIVER_AND_PASSENGERS,
    HOOK_RENDER_DRIVER_AND_PASSENGERS,
    HOOK_SET_COMPONENT_VISIBILITY,
    HOOK_GET_VEHICLE_APPEARANCE,
    HOOK_PROCESS_DELAYED_EXPLOSION,
    HOOK_ACTIVATE_BOMB_WHEN_ENTERED,
    HOOK_PROCESS_CAR_ALARM,
    HOOK_DELETE_RW_OBJECT,
    HOOK_PRE_RENDER,
    HOOK_UPDATE_CLUMP_ALPHA,
    HOOK_PICK_RANDOM_PASSENGER,
    HOOK_HEIGHT_ABOVE_CEILING,
    HOOK_CUSTOM_CAR_PLATE_TEXTURE_CREATE,
    HOOK_CAN_BE_DRIVEN,
    HOOK_SET_MODEL_INDEX,
    HOOK_REMOVE_PASSENGER,
    HOOK_CLEAR_VEHICLE_UPGRADE_FLAGS,
    HOOK_SELECT_PLANE_WEAPON,
    HOOK_UPDATE_WINCH,
    HOOK_REMOVE_DRIVER,
    HOOK_KILL_PEDS_IN_VEHICLE,
    HOOK_CALCULATE_LIGHTING_FROM_COLLISION,
    HOOK_PROCESS_SIREN_AND_HORN,
    HOOK_GET_VEHICLE_LIGHTS_STATUS,
    HOOK_SETUP_RENDER,
    HOOK_CAN_PED_STEP_OUT_CAR,
    HOOK_SET_DRIVER,
    HOOK_FIELD_9EC_IS_MINUS_1000,
    HOOK_DTOR_SPECIAL_COL_MODEL,
    HOOK_SET_FLAG_428_BIT4,
    HOOK_OPERATOR_NEW_AT,
    HOOK_OPERATOR_DELETE_AT,
    HOOK_CAR_HAS_ROOF,
    HOOK_SET_WINDOW_OPEN_FLAG,
    HOOK_CLEAR_WINDOW_OPEN_FLAG,
    HOOK_GET_PLANE_NUM_GUNS,
    HOOK_REMOVE_WINCH,
    HOOK_IS_VEHICLE_NORMAL,
    HOOK_SET_VEHICLE_ATOMIC_VISIBILITY_CB_FRAME,
    HOOK_REMOVE_OBJECTS_CB_FRAME,
    HOOK_REMOVE_ALL_UPGRADES,
    HOOK_SET_REMAP_TEX_DICTIONARY,
    HOOK_SET_VEHICLE_CREATED_BY,
    HOOK_IS_PASSENGER_MODEL,
    HOOK_COPY_OBJECTS_CB,
    HOOK_GET_FIRING_RATE_MULTIPLIER,
    HOOK_SET_FIRING_RATE_MULTIPLIER,
    HOOK_FIND_REPLACEMENT_UPGRADE_CB,
    HOOK_FIND_UPGRADE_CB,
    HOOK_SET_UP_DRIVER,
    HOOK_GET_REPLACEMENT_UPGRADE,
    HOOK_GET_REMAP_INDEX,
    HOOK_GET_SPARE_HASSLE_POS_ID,
    HOOK_GET_PLANE_GUNS_AUTO_AIM_ANGLE,
    HOOK_ACTIVATE_BOMB,
    HOOK_EXTINGUISH_CAR_FIRE,
    HOOK_REMOVE_REPLACEMENT_UPGRADE,
    HOOK_SET_REMAP,
    HOOK_REMOVE_OBJECTS_CB_OBJECT,
    HOOK_CAN_PED_LEAN_OUT,
    HOOK_GET_TOW_HITCH_POS,
    HOOK_GET_TOW_BAR_POS,
    HOOK_SETUP_UPGRADES_AFTER_LOAD,
    HOOK_MAKE_DIRTY,
    HOOK_CAN_PED_JUMP_OUT_CAR,
    HOOK_ADD_PASSENGER_FIXED_SEAT,
    HOOK_APPLY_BOAT_WATER_RESISTANCE,
    HOOK_SPECIAL_ENTITY_CALC_COLLISION_STEPS,
    HOOK_CONSTRUCTOR,
    HOOK_DESTRUCTOR,
    HOOK_PROCESS_WEAPONS,
    HOOK_ADD_DAMAGED_VEHICLE_PARTICLES,
    HOOK_ADD_WHEEL_DIRT_AND_WATER,
    HOOK_SCALAR_DELETING_DESTRUCTOR,
    HOOK_DO_HEAD_LIGHT_REFLECTION,
    HOOK_LOAD,
    HOOK_SAVE,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

/// [`physical_get_lighting_from_col_st0`] as an x87 value (ST0, returned through the f64 ABI).
#[allow(dead_code)]
pub fn physical_get_lighting_from_col(p: Vehicle, interior: u32) -> X87 {
    X87::from_f64_exact(physical_get_lighting_from_col_st0(p.into(), interior))
}

/// [`random_float_in_range_st0`] as an x87 value (ST0, returned through the f64 ABI).
#[allow(dead_code)]
pub fn random_float_in_range(min: u32, max: u32) -> X87 {
    X87::from_f64_exact(random_float_in_range_st0(f32::from_bits(min), f32::from_bits(max)).to_f64())
}

/// This module's phase B registrations (`#[native]`).
pub const NATIVES: &[sa_core::abi::NativeReg] = &[];
