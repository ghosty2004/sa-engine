//! `CHeli` and `CPlane`. Ported from the 1.0 US bytes;
//! gta-reversed and docs/re/specs/VEH as reading aids.

use sa_core::rdata::{FIVE, MINUS_THOUSAND, ONE_HUNDRED_SEVENTY, ONE_OVER_32767, SIX, TWO, ONE_FIFTIETH};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{g, rd, wr, x, xi};
use crate::globals::HARRIER_NOZZLE_ROTATE_LIMIT;
use sa_stream::globals::USE_NEWS_HELI;

/// / `CPlane*`.
type Ptr = GPtr<u8>;

use sa_pop::carctrl3::time_ms as now;
use sa_core::game::CURR_AREA;
use sa_core::timer::TIME_STEP;
use sa_world::world::common::FX_SMOKE_HUGE;
use sa_stream::modelinfo::vehicle::NEW_WEATHER_TYPE;
use sa_stream::modelinfo::vehicle::OLD_WEATHER_TYPE;
sa_core::globals! {
    list GLOBALS;
    pub static TEST_FOR_NEW_RANDOM_HELIS_TIMER @ 0xC1C960: u32 = 0;
}

pub use crate::bindings::automobile_destructor;
pub use crate::bindings::automobile_process_control;
pub use crate::bindings::bouncing_panel_set_panel;
pub use sa_world::bindings::dm_set_door_status as set_door_status;
pub use sa_world::bindings::dm_set_wheel_status as set_wheel_status;
pub use crate::bindings::vehicle_delete;
pub use crate::bindings::vehicle_render;
pub use sa_core::bindings::crt_free as free;
pub use sa_core::bindings::destroy_fx_system as fx_destroy;
pub use sa_world::bindings::entity_register_reference;
pub use sa_core::bindings::find_player_coors;
pub use sa_core::bindings::find_player_ped;
pub use sa_input::bindings::get_pad;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_set_translate;
pub use sa_core::bindings::matrix_update_rw;
pub use sa_world::bindings::world_remove;
pub use sa_stream::bindings::find_player_wanted;
pub use sa_rwcore::bindings::frame_for_all_objects as rw_frame_for_all_objects;
pub use sa_stream::bindings::get_first_object;
pub use sa_stream::bindings::get_wheel_posn;
pub use sa_stream::bindings::num_of_helis_required;
pub use sa_stream::bindings::vmi_set_vehicle_colour as set_vehicle_colour;
pub use sa_world::bindings::audio_terminate;
pub use crate::bindings::automobile_ctor;
pub use sa_world::bindings::entity_render;
pub use sa_world::bindings::fx_add_particle;
pub use sa_world::bindings::fx_kill;
pub use sa_world::bindings::heli_search_light_cone as search_light_cone;
pub use sa_core::bindings::matrix_ctor_rw;
pub use sa_world::bindings::player_no_rain;
pub use crate::bindings::get_plane_num_guns;
pub use crate::bindings::set_component_atomic_alpha;
pub use sa_world::bindings::fx_get_composite_matrix;
pub use sa_world::bindings::fx_prt_mult_ctor;
use sa_world::views::VehicleFlags;
use crate::views::Plane;
use sa_world::views::Ped;
use crate::views::Heli;
orig! {
    pub fn generate_heli(ped: GPtr<u8>, police: u32) -> GPtr<u8> = cdecl 0x6C6520 => crate::frontier_b3_veh::heli_generate_heli;
    pub fn entity_vdelete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
    pub fn automobile_open_door(v: GPtr<u8>, ped: GPtr<u8>, comp: i32, door: i32, ratio: f32, sound: u32) = thiscall 0x6A6AE0 => unported;
    pub fn process_weapons(v: GPtr<u8>) = thiscall 0x6E3950 => crate::vehicle2::process_weapons;
}

const GET_CURRENT_ATOMIC_OBJECT_CB: u32 = 0x6A_0750;
const FX_MAN: usize = 0xA9AE80;

#[hook(addr = 0x6CAB70, conv = thiscall, name = "CPlane::Render", expect = "A1 84 CB B7 00", this = "CPlane")]
pub fn plane_render(p: Ptr) {
    let plane = Plane::from(p);
    plane.time_till_we_need_this_car().write(now().wrapping_add(3000));
    vehicle_render(p);
}

/// Kills (and destroys through `g_fxMan`) the `GetPlaneNumGuns()` gun-flash systems of the array at
/// `off`, frees the array and clears the pointer (shared by `~CHeli` and `~CPlane`).
fn kill_gun_fx(v: Ptr, off: isize) {
    if rd::<u32>(v, off) == 0 {
        return;
    }
    let mut i = 0i32;
    if get_plane_num_guns(v) as i32 > 0 {
        loop {
            let fx = rd::<GPtr<u8>>(rd::<GPtr<u8>>(v, off), 4 * i as isize);
            if !fx.is_null() {
                fx_kill(fx);
                let fx = rd::<GPtr<u8>>(rd::<GPtr<u8>>(v, off), 4 * i as isize);
                fx_destroy(GPtr::from_addr(FX_MAN), fx);
            }
            i += 1;
            if i >= get_plane_num_guns(v) as i32 {
                break;
            }
        }
    }
    free(rd::<GPtr<u8>>(v, off));
    wr::<u32>(v, off, 0);
}

fn kill_fx_at(v: Ptr, off: isize) {
    let fx = rd::<GPtr<u8>>(v, off);
    if !fx.is_null() {
        fx_kill(fx);
        wr::<u32>(v, off, 0);
    }
}

#[hook(addr = 0x6C4340, conv = thiscall, name = "CHeli::~CHeli", expect = "6A FF 68 38 84 84 00", this = "CHeli")]
pub fn heli_dtor(h: Ptr) {
    wr::<u32>(h, 0, 0x0087_1680);
    kill_gun_fx(h, 0xA0C);
    audio_terminate(h.byte_add(0x138));
    automobile_destructor(h);
}

#[hook(addr = 0x6C9160, conv = thiscall, name = "CPlane::~CPlane", expect = "6A FF 68 68 85 84 00", this = "CPlane")]
pub fn plane_dtor(p: Ptr) {
    wr::<u32>(p, 0, 0x0087_1948);
    kill_gun_fx(p, 0x9D4);
    for k in 0..4 {
        kill_fx_at(p, 0x9E8 + 4 * k);
    }
    kill_fx_at(p, 0x9F8);
    audio_terminate(p.byte_add(0x138));
    automobile_destructor(p);
}

orig! {
    pub fn heli_dtor_o(h: GPtr<u8>) = thiscall 0x6C4340 => crate::air2::heli_dtor;
    pub fn plane_dtor_o(p: GPtr<u8>) = thiscall 0x6C9160 => crate::air2::plane_dtor;
}

#[hook(addr = 0x6C4810, conv = thiscall, name = "CHeli::`scalar deleting destructor'", expect = "56 8B F1 E8 28 FB FF FF", this = "CHeli")]
pub fn heli_scalar_deleting_dtor(h: Ptr, flags: u32) -> Ptr {
    heli_dtor_o(h);
    if flags & 1 != 0 {
        vehicle_delete(h);
    }
    h
}

#[hook(addr = 0x6CADB0, conv = thiscall, name = "CPlane::`scalar deleting destructor'", expect = "56 8B F1 E8 A8 E3 FF FF", this = "CPlane")]
pub fn plane_scalar_deleting_dtor(p: Ptr, flags: u32) -> Ptr {
    plane_dtor_o(p);
    if flags & 1 != 0 {
        vehicle_delete(p);
    }
    p
}

/// `SearchLightCone` for every registered light (8-bit counter compared unsigned with
/// `NumberOfSearchLights`): corona, origin and target by value, radius, power, the two flag bytes
/// zero-extended, pointers to the entry's `+0x28/+0x34/+0x40`, then 0, 0.05, 0, 0, 1.0.
#[hook(addr = 0x6C7C50, conv = cdecl, name = "CHeli::RenderAllHeliSearchLights", expect = "A1 6C C9 C1 00")]
pub fn render_all_heli_search_lights() {
    let n = crate::heli::NUMBER_OF_SEARCH_LIGHTS.get();
    if n == 0 {
        return;
    }
    let base = crate::heli::HELI_SEARCH_LIGHTS.ptr().cast::<u8>();
    let mut i: u8 = 0;
    loop {
        let e = base.byte_add(isize::from(i) * 0x4C);
        search_light_cone(
            rd::<u32>(e, 0x20),
            rd::<u32>(e, 0),
            rd::<u32>(e, 4),
            rd::<u32>(e, 8),
            rd::<u32>(e, 0xC),
            rd::<u32>(e, 0x10),
            rd::<u32>(e, 0x14),
            rd::<u32>(e, 0x18),
            rd::<u32>(e, 0x1C),
            u32::from(rd::<u8>(e, 0x24)),
            u32::from(rd::<u8>(e, 0x25)),
            e.byte_add(0x28),
            e.byte_add(0x34),
            e.byte_add(0x40),
            0,
            0x3D4C_CCCD,
            0,
            0,
            0x3F80_0000,
        );
        i = i.wrapping_add(1);
        if u32::from(i) >= crate::heli::NUMBER_OF_SEARCH_LIGHTS.get() {
            return;
        }
    }
}

#[hook(addr = 0x6CACB0, conv = thiscall, name = "CPlane::OpenDoor", expect = "64 A1 00 00 00 00", this = "CPlane")]
pub fn plane_open_door(p: Ptr, ped: GPtr<u8>, comp: i32, door: i32, ratio: f32, sound: u32) {
    let plane = Plane::from(p);
    automobile_open_door(p, ped, comp, door, ratio, sound);
    if plane.model_index().read() != 0x201 || g::<u8>(0xC1CAFC).read() == 0 {
        return;
    }
    let frame = rd::<GPtr<u8>>(p, 0x648 + 4 * comp as isize);
    let mut m = [0u32; 0x12];
    let mp = GPtr::from_raw(&raw mut m).cast::<u8>();
    matrix_ctor_rw(mp, frame.byte_add(0x10), 0);
    let d = 0x5B8 + 0x18 * door as isize;
    let y = x(rd::<f32>(p, d + 0xC))
        .fsub_m(rd::<f32>(p, d + 0x10))
        .fadd_m(rd::<f32>(mp, 0x34))
        .to_f32();
    matrix_set_translate(mp, f32::from_bits(rd::<u32>(mp, 0x30)), f32::from_bits(y.to_bits()), f32::from_bits(rd::<u32>(mp, 0x38)));
    matrix_update_rw(mp);
    matrix_dtor(mp);
}

#[hook(addr = 0x6C4400, conv = thiscall, name = "CHeli::Render", expect = "51 8B 15 84 CB B7 00", this = "CHeli")]
pub fn heli_render(h: Ptr) {
    let heli = Heli::from(h);
    let t = now();
    let mi = crate::common::model_info(i32::from(heli.model_index().read() as i16));
    heli.time_till_we_need_this_car().write(t.wrapping_add(3000));
    set_vehicle_colour(
        mi,
        u32::from(heli.primary_color().read()),
        u32::from(heli.secondary_color().read()),
        u32::from(heli.tertiary_color().read()),
        u32::from(heli.quaternary_color().read()),
    );
    for (off, alpha) in [(0x678, 0xFF), (0x680, 0xFF), (0x67C, 0), (0x684, 0)] {
        let frame = rd::<GPtr<u8>>(h, off);
        let mut atomic = GPtr::<u8>::NULL;
        if frame.is_null() {
            continue;
        }
        rw_frame_for_all_objects(
            frame,
            GET_CURRENT_ATOMIC_OBJECT_CB,
            GPtr::<u8>::addr(GPtr::from_raw(&raw mut atomic).cast()) as u32,
        );
        if !atomic.is_null() {
            set_component_atomic_alpha(atomic, alpha);
        }
    }
    entity_render(h);
}

#[hook(addr = 0x6C4190, conv = thiscall, name = "CHeli", expect = "6A FF E9 01 FB D3 FF", this = "CHeli")]
pub fn heli_ctor(h: Ptr, mi: i32, created_by: u32) -> Ptr {
    automobile_ctor(h.into(), mi as u32, created_by, 1);
    let b988 = rd::<u8>(h, 0x988) & 0xFC;
    let f40 = rd::<u32>(h, 0x40) | 0x0100_0000;
    wr::<u32>(h, 0, 0x0087_1680);
    wr::<u32>(h, 0x594, 3);
    for k in 0..7 {
        wr::<u32>(h, 0x98C + 4 * k, 0);
    }
    wr::<u32>(h, 0x9B0, 0x4120_0000);
    wr::<u32>(h, 0x9A8, 0x4120_0000);
    wr::<u32>(h, 0x9AC, 0x4120_0000);
    wr::<u32>(h, 0x9B4, 0);
    wr::<u8>(h, 0x988, b988);
    wr::<u32>(h, 0xA00, 0);
    wr::<u32>(h, 0x40, f40);
    if mi == 0x1A9 {
        set_door_status(h.byte_add(0x5A0), 2, 0);
        wr::<u32>(h, 0x5E8, 0x3F71_463B);
        wr::<u32>(h, 0x5EC, 0);
        wr::<u8>(h, 0x5F2, 1);
        wr::<u16>(h, 0x5F0, 0x13);
    }
    wr::<u8>(h, 0x9B9, 4);
    wr::<u32>(h, 0x9BA, 0);
    wr::<u32>(h, 0x9F0, now());
    for k in 0..6 {
        wr::<u32>(h, 0x9C0 + 4 * k, 0);
        wr::<u32>(h, 0x9D8 + 4 * k, 0);
    }
    let b42c = rd::<u8>(h, 0x42C) | 0x40;
    wr::<u32>(h, 0xA04, 0);
    wr::<u32>(h, 0xA08, now());
    wr::<u8>(h, 0x42C, b42c);
    wr::<u8>(h, 0x3DF, 0xA);
    wr::<u32>(h, 0xA0C, 0);
    wr::<u8>(h, 0xA10, 0x10);
    wr::<u8>(h, 0x9B8, 0);
    wr::<u8>(h, 0xA11, 0);
    let r = crate::common::rand_at(0x6C42E8);
    let v = xi(r)
        .fmul_m(ONE_OVER_32767.get())
        .fmul_m(SIX.get())
        .fadd_m(TWO.get());
    wr::<f32>(h, 0xA14, v.to_f32());
    h
}

#[hook(addr = 0x6C8E20, conv = thiscall, name = "CPlane::Constructor", expect = "6A FF 68 48 85 84 00", this = "CPlane")]
pub fn plane_ctor(p: Ptr, mi: i32, created_by: u32) -> Ptr {
    automobile_ctor(p.into(), mi as u32, created_by, 1);
    let mip = crate::common::model_info(mi);
    wr::<u32>(p, 0, 0x0087_1948);
    wr::<u32>(p, 0x594, 4);
    for off in [0x988, 0x98C, 0x990, 0x994] {
        wr::<u32>(p, off, 0);
    }
    wr::<u32>(p, 0x998, 0x3F80_0000);
    for off in [0x9C4, 0x9C8, 0x9CC, 0x9A0, 0x9A4, 0x9B4, 0x9B8] {
        wr::<u32>(p, off, 0);
    }
    wr::<u32>(p, 0x9A8, 0x4170_0000);
    wr::<u32>(p, 0x9AC, 0x41C8_0000);
    wr::<u32>(p, 0x9B0, 0x41A0_0000);
    for off in [0x9BC, 0x9C0, 0x99C] {
        wr::<u32>(p, off, 0);
    }
    if rd::<u16>(p, 0x22) != 0x21B {
        wr::<u32>(p, 0x40, rd::<u32>(p, 0x40) | 0x0100_0000);
    }
    let b42c = rd::<u8>(p, 0x42C) | 0x40;
    let b429 = rd::<u8>(p, 0x429) | 4;
    wr::<u16>(p, 0x4A6, 0xFF);
    wr::<u8>(p, 0x42C, b42c);
    wr::<u8>(p, 0x429, b429);
    let door = |angle: u32, axis: u8, dirn: u16| {
        set_door_status(p.byte_add(0x5A0), 2, 0);
        wr::<u32>(p, 0x5E8, angle);
        wr::<u8>(p, 0x5F2, axis);
        wr::<u16>(p, 0x5F0, dirn);
        wr::<u32>(p, 0x5EC, 0);
    };
    match mi {
        0x208 | 0x1DC | 0x200 => door(0x3FF1_463B, 1, 0x13),
        0x207 => {
            door(0xC016_CBE4, 1, 0x12);
            wr::<u8>(get_first_object(rd::<GPtr<u8>>(p, 0x65C)), 2, 0);
        }
        0x229 => door(0xBFA0_D97C, 2, 0x14),
        0x21B => {
            if rd::<u16>(p, 0x6AC) == 0xFFFF {
                bouncing_panel_set_panel(p.byte_add(0x6AC), 0x15, 1, 0xBE80_0000);
            }
        }
        0x201 => {
            door(0x3FF1_463B, 1, 0x13);
            wr::<u8>(get_first_object(rd::<GPtr<u8>>(p, 0x664)), 2, 0);
            wr::<u8>(get_first_object(rd::<GPtr<u8>>(p, 0x658)), 2, 0);
        }
        _ => {}
    }
    for i in 0..4i32 {
        let mut a = [0f32; 3];
        let mut b = [0f32; 3];
        get_wheel_posn(mip, i, GPtr::from_raw(&raw mut a).cast(), 0);
        get_wheel_posn(mip, i, GPtr::from_raw(&raw mut b).cast(), 1);
        let off = 0x838 + 4 * i as isize;
        wr::<f32>(p, off, x(rd::<f32>(p, off)).fsub_m(a[2]).fadd_m(b[2]).to_f32());
    }
    for off in [0x9D0, 0x9D4] {
        wr::<u32>(p, off, 0);
    }
    wr::<u8>(p, 0x9D8, 0x10);
    for off in [0x9DC, 0x9E0, 0x9E8, 0x9EC, 0x9F0, 0x9F4, 0x9F8] {
        wr::<u32>(p, off, 0);
    }
    if rd::<u16>(p, 0x22) == 0x208 {
        wr::<u16>(p, 0x86C, HARRIER_NOZZLE_ROTATE_LIMIT.ptr().cast::<u16>().read());
    }
    wr::<u8>(p, 0xA00, 0);
    p
}

#[hook(addr = 0x6C9260, conv = thiscall, name = "CPlane::ProcessControl", expect = "83 EC 74 56 8B F1", this = "CPlane")]
pub fn plane_process_control(p: Ptr) {
    let plane = Plane::from(p);
    if plane.info().status().get() == 0 && matches!(plane.model_index().read(), 0x200 | 0x201) {
        let drv = GPtr::<u8>::from(plane.driver().read());
        let n = i32::from(!drv.is_null() && Ped::from(drv).ped_type().read() as u32 == 1);
        let pad = get_pad((n as u32) as i32);
        if rd::<u16>(pad, 0x26) != 0 && rd::<u16>(pad, 0x56) == 0 {
            plane.smoke_ejector_enabled().write_raw(u8::from(plane.smoke_ejector_enabled().read_raw() == 0));
        }
    }
    if plane.smoke_ejector_enabled().read_raw() != 0
        && !(rd::<u8>(p, 0x428) & 0x10 != 0 && !plane.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) && plane.driver().is_some())
    {
        plane.smoke_ejector_enabled().write_raw(0);
    }
    if plane.model_index().read() == 0x1CC {
        for w in 0..4 {
            set_wheel_status(p.byte_add(0x5A0), w, 2);
        }
    }
    automobile_process_control(p);
    let v = plane.stall_counter().read();
    wr::<u16>(p, 0x1B4, v as u16);
    if v != 0 {
        plane.stall_counter().write(0);
    }
    process_weapons(p);
    if plane.model_index().read() == 0x21B {
        for off in [0x968, 0x96C, 0x970, 0x974] {
            wr::<u32>(p, off, 0);
        }
    }
    let fx = plane.smoke_particle().read();
    if fx.is_null() {
        return;
    }
    let add = crate::common::ftol32(
        x(TIME_STEP.get())
            .fmul_m(ONE_FIFTIETH.get())
            .fmul_m(MINUS_THOUSAND.get()),
    );
    plane.smoke_timer().write(((plane.smoke_timer().read() as i32).wrapping_add(add)) as u32);
    let mut m = [0u32; 0x10];
    let mp = GPtr::from_raw(&raw mut m).cast::<u8>();
    fx_get_composite_matrix(fx, mp);
    let k = FIVE.get();
    let nz = x(plane.move_speed().z().read()).fchs().to_f32();
    let mut vel = [
        x(plane.move_speed().x().read()).fchs().fmul_m(k).to_f32(),
        x(plane.move_speed().y().read()).fchs().fmul_m(k).to_f32(),
        x(nz).fmul_m(k).to_f32(),
    ];
    let vp = GPtr::from_raw(&raw mut vel).cast::<u8>();
    let mut mult = [0u32; 8];
    let mlt = GPtr::from_raw(&raw mut mult).cast::<u8>();
    fx_prt_mult_ctor(mlt, f32::from_bits(0), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0x3E4C_CCCD), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3DCC_CCCD));
    for time in [0, 0x3D4C_CCCD] {
        fx_add_particle(
            FX_SMOKE_HUGE.get(),
            mp.byte_add(0x30),
            vp,
            f32::from_bits(time).to_bits(),
            mlt,
            f32::from_bits(0xBF80_0000).to_bits(),
            f32::from_bits(0x3F99_999A),
            f32::from_bits(0x3F19_999A),
            0,
        );
    }
    if (plane.smoke_timer().read() as i32) <= 0 || plane.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) {
        fx_kill(plane.smoke_particle().read());
        plane.smoke_particle().clear();
    }
}

/// When generation is allowed (0x8E73A4 == 1), `now >` the timer (then timer = now + 15000) and
/// fewer helis exist than required, `GenerateHeli(player ped, flag)` fills the first free slot
/// (`RegisterReference`).
#[hook(addr = 0x6C79A0, conv = cdecl, name = "CHeli::UpdateHelis", expect = "83 EC 10 53 55 56")]
pub fn update_helis() {
    use crate::heli::{HELIS, NUMBER_OF_SEARCH_LIGHTS, POLICE_HELIS_ALLOWED};
    let slots = HELIS.ptr().cast::<GPtr<u8>>();
    NUMBER_OF_SEARCH_LIGHTS.set(0);
    let mut required = num_of_helis_required(find_player_wanted(-1));
    let mut count = 0i32;
    let mut police = false;
    let usable = |h: GPtr<u8>| rd::<u32>(h, 0x40) & 0x2000_0000 == 0 && rd::<u8>(h, 0x42B) & 0x40 == 0;
    for k in 0..2 {
        let h = slots.wrapping_index(k).read();
        if !h.is_null() {
            count += 1;
            if rd::<u16>(h, 0x22) == 0x1F1 && usable(h) {
                police = true;
            }
        }
    }
    if player_no_rain() != 0 || CURR_AREA.get() != 0 {
        required = 0;
    }
    if POLICE_HELIS_ALLOWED.get() == 0 {
        required = 0;
    }
    if (OLD_WEATHER_TYPE.get() as u16) == 0x13 || (NEW_WEATHER_TYPE.get() as u16) == 0x13 {
        required = 0;
    }
    for k in 0..2 {
        let h = slots.wrapping_index(k).read();
        if !h.is_null() && rd::<u16>(h, 0x22) == 0x1E8 {
            police = false;
        }
    }
    // 0: test 0x8E73A4 first, 1: skip that test, 2: no generation
    let path = if USE_NEWS_HELI.get() == 0 {
        police = false;
        0
    } else if !police {
        0
    } else if g::<u8>(0x8E72F0).read() == 1 {
        1
    } else {
        2
    };
    if path == 0 && g::<u8>(0x8E73A4).read() != 1 {
        // no generation
    } else if path != 2 {
        let now = now();
        if now > TEST_FOR_NEW_RANDOM_HELIS_TIMER.get() {
            TEST_FOR_NEW_RANDOM_HELIS_TIMER.set(now.wrapping_add(15000));
            if count < required {
                let h = generate_heli(find_player_ped(-1), u32::from(police));
                for k in 0..2 {
                    if slots.wrapping_index(k).read().is_null() {
                        slots.wrapping_index(k).write(h);
                        entity_register_reference(h.into(), slots.wrapping_index(k).cast());
                        break;
                    }
                }
            }
        }
    }
    for k in 0..2 {
        let slot = slots.wrapping_index(k);
        let h = slot.read();
        if h.is_null() {
            continue;
        }
        if !usable(h) {
            wr::<u8>(h, 0x3BA, 0x2A);
            slot.write(GPtr::NULL);
            continue;
        }
        if rd::<u8>(h, 0x3BA) != 0x2A {
            continue;
        }
        let m = rd::<GPtr<u8>>(h, 0x14);
        let hp = if m.is_null() {
            h.byte_add(4)
        } else {
            m.byte_add(0x30)
        };
        let mut pc = [0f32; 3];
        let pp = GPtr::<f32>::cast::<u8>(find_player_coors(GPtr::<u8>::cast::<f32>(GPtr::from_raw(&raw mut pc).cast()), -1));
        let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(hp, 0));
        let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(hp, 4));
        let dz = x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(hp, 8));
        let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
        let d = sa_math::x87::X87::from_f64_exact(f64::from_bits(d.to_f64().to_bits() & !(1 << 63)));
        if crate::common::jne_mask(d, x(ONE_HUNDRED_SEVENTY.get()), 0x41) {
            continue;
        }
        world_remove(slot.read());
        let h = slot.read();
        if !h.is_null() {
            entity_vdelete(h, 1);
        }
        slot.write(GPtr::NULL);
    }
    let mut left = required;
    let h0 = slots.wrapping_index(0).read();
    if !h0.is_null() && rd::<u8>(h0, 0x3BA) != 0x2A {
        if required > 0 {
            left = required - 1;
        } else {
            wr::<u8>(h0, 0x3BA, 0x2A);
            wr::<u32>(h0, 0x9B0, 0x42C8_0000);
            wr::<u32>(h0, 0x9A8, 0x42C8_0000);
        }
    }
    let h1 = slots.wrapping_index(1).read();
    if !h1.is_null() && rd::<u8>(h1, 0x3BA) != 0x2A && left <= 0 {
        wr::<u8>(h1, 0x3BA, 0x2A);
        wr::<u32>(h1, 0x9B0, 0x42C8_0000);
        wr::<u32>(h1, 0x9A8, 0x42C8_0000);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_UPDATE_HELIS,
    HOOK_PLANE_PROCESS_CONTROL,
    HOOK_PLANE_CTOR,
    HOOK_PLANE_RENDER,
    HOOK_HELI_DTOR,
    HOOK_PLANE_DTOR,
    HOOK_HELI_SCALAR_DELETING_DTOR,
    HOOK_PLANE_SCALAR_DELETING_DTOR,
    HOOK_RENDER_ALL_HELI_SEARCH_LIGHTS,
    HOOK_PLANE_OPEN_DOOR,
    HOOK_HELI_RENDER,
    HOOK_HELI_CTOR,
];
