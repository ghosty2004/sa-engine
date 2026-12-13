//! `CVehicleRecording` playback, `CAutoPilot`,
//! `CStuckCarCheck` and other small checks. Ported from the 1.0 US bytes; gta-reversed and
//! docs/re/specs/VEH as reading aids.

use sa_core::rdata::{TWO_OVER_32767, FIVE_HUNDRED, HALF, ONE, TWO_TO_THE_32, ZERO, ONE_OVER_127};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::checks::{PLAYBACK_BUFFER, PLAYBACK_GOING_ON, PLAYBACK_PAUSED, VEHICLE_FOR_PLAYBACK};
use crate::common::{g, jne_mask, jp5, rd, wr, x, xi};

sa_core::globals! {
    list GLOBALS;
    pub static USE_CAR_AI @ 0x97D6C0: [u8; 16] = [0; 16];
    pub static PLAYBACK_LOOPED @ 0x97D6E0: [u8; 16] = [0; 16];
    pub static PLAYBACK_SPEED @ 0x97D700: [f32; 16] = [0.0; 16];
    pub static PLAYBACK_RUNNING_TIME @ 0x97D740: [f32; 16] = [0.0; 16];
    pub static PLAYBACK_BUFFER_SIZE @ 0x97D780: [u32; 16] = [0; 16];
    pub static PLAYBACK_STREAMING_INDEX @ 0x97D670: [u32; 16] = [0; 16];
    pub static PLAYBACK_INDEX @ 0x97D7C0: [u32; 16] = [0; 16];
}

pub use crate::bindings::train_find_position_on_track_from_coors;
pub use sa_core::bindings::cross_product;
pub use sa_world::bindings::entity_update_rw_frame as update_rw_frame;
pub use sa_core::bindings::matrix_assign;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::matrix_scale;
pub use sa_core::bindings::memory_free;
pub use sa_core::bindings::memory_malloc;
pub use sa_rwcore::bindings::stream_read as rw_stream_read;
pub use sa_stream::bindings::streaming_remove_model;
pub use sa_stream::bindings::streaming_request_model;
pub use sa_world::bindings::crt_printf as printf;
pub use sa_world::bindings::entity_get_bound_centre as get_bound_centre;
pub use crate::bindings::mark_surrounding_entities as mark_surrounding_entities_for_collision_with_train;
pub use sa_world::bindings::matrix_copy_ctor;
pub use sa_world::bindings::physical_remove_and_add as remove_and_add;
pub use sa_world::bindings::rw_im3d_end;
pub use sa_world::bindings::update_rw_matrix;
pub use crate::bindings::set_recording_to_point_closest_to_coors as set_recording_to_point_closest_to_coors_o;
pub use sa_rwcore::bindings::rw_stream_close;
pub use crate::bindings::stop_playback_with_index as stop_playback_with_index_o;
pub use sa_world::bindings::camera_is_sphere_visible;
pub use sa_world::bindings::find_node_coors_for_script as find_node_coors_linked;
pub use sa_world::bindings::find_node_orientation_for_car_placement;
pub use sa_pop::bindings::find_nth_node_closest_to_coors;
pub use sa_world::bindings::rw_im3d_render_indexed_primitive;
pub use sa_world::bindings::rw_im3d_transform;
pub use crate::bindings::stop_playback_recorded_car as stop_playback_recorded_car_o;
orig! {
    pub fn sscanf(s: GPtr<u8>, fmt: u32, out: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    pub fn smooth_recording_o(idx: i32) = cdecl 0x45A0F0 => crate::checks2::smooth_recording;
    pub fn restore_info_for_matrix_o(m: GPtr<u8>, f: GPtr<u8>) = cdecl 0x459960 => crate::checks2::restore_info_for_matrix;
    pub fn matrix_add(out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) -> GPtr<u8> = cdecl 0x59BFA0 => unported;
    pub fn stuck_reset_array_element(c: GPtr<u8>, i: u32) = thiscall 0x463970 => unported;
    pub fn stuck_attempt_to_warp_vehicle(c: GPtr<u8>, v: GPtr<u8>, pos: GPtr<u8>, angle: f32) -> u8 = thiscall 0x463A60 => unported;
    pub fn find_node_coors_two(pf: GPtr<u8>, out: GPtr<u8>, a: u32, b: u32, angle: GPtr<u8>, found: GPtr<u8>) -> GPtr<u8> = thiscall 0x450780 => unported;
    pub fn restore_info_for_car_o(v: GPtr<u8>, f: GPtr<u8>, force: u32) = cdecl 0x459A30 => crate::checks2::restore_info_for_car;
    pub fn interpolate_info_for_car_o(v: GPtr<u8>, f: GPtr<u8>, t: f32) = cdecl 0x459B30 => crate::checks2::interpolate_info_for_car;
    pub fn process_control_collision_check(v: GPtr<u8>, b: u32) = thiscall vslot 0x5C => unported;
}

use sa_pop::carctrl3::time_ms as now;
use sa_core::rdata::QUARTER;
use sa_core::timer::PPPP_TIME_MS;
use sa_world::world::replay_playback::REPLAY_MODE;
use sa_world::views::VehicleFlags;
use sa_world::views::Vehicle;
use sa_core::views::PhysicalFlags;
fn fild_u(v: u32) -> X87 {
    let r = xi(v as i32);
    if (v as i32) < 0 {
        r.fadd_m(TWO_TO_THE_32.get())
    } else {
        r
    }
}

// ---------------------------------------------------------------------------------------------
// CAutoPilot

/// Node addresses -1, timers = now, cruise speed 10, ...
#[hook(addr = 0x6D5E20, conv = thiscall, name = "CAutoPilot::CAutoPilot", expect = "BA FF FF 00 00", this = "CAutoPilot")]
pub fn auto_pilot_ctor(a: GPtr<u8>) -> GPtr<u8> {
    for off in [0, 4, 8, 0x14, 0x16, 0x18] {
        wr::<u16>(a, off, 0xFFFF);
    }
    for k in 0..8 {
        wr::<u16>(a, 0x68 + 4 * k, 0xFFFF);
    }
    wr::<u8>(a, 0x26, 1);
    wr::<u8>(a, 0x25, 1);
    let b4b = rd::<u8>(a, 0x4B) & 0xFC;
    wr::<u8>(a, 0x4B, b4b);
    wr::<u32>(a, 0xC, 0);
    wr::<u32>(a, 0x10, 1000);
    for off in [0x28, 0x27, 0x29, 0x2A, 0x2B] {
        wr::<u8>(a, off, 0);
    }
    wr::<u8>(a, 0x40, 0xA);
    wr::<u32>(a, 0x38, 0x4120_0000);
    wr::<u16>(a, 0x88, 0);
    wr::<u32>(a, 0x8C, 0);
    let t = now();
    wr::<u8>(a, 0x4B, b4b & 7);
    let b4c = rd::<u8>(a, 0x4C) & 0xFC;
    wr::<u32>(a, 0x1C, t);
    wr::<u32>(a, 0x20, t);
    wr::<u8>(a, 0x41, 0);
    wr::<u32>(a, 0x44, 0x3F80_0000);
    wr::<u8>(a, 0x94, 0xFF);
    wr::<u8>(a, 0x35, 0);
    wr::<u8>(a, 0x4D, 0x14);
    wr::<u32>(a, 0x30, 0);
    wr::<u8>(a, 0x34, 0);
    wr::<u8>(a, 0x49, 0);
    wr::<u8>(a, 0x4A, 0);
    wr::<u8>(a, 0x4E, 0xA);
    wr::<u8>(a, 0x4F, 0xA);
    wr::<u8>(a, 0x95, 0);
    wr::<u8>(a, 0x4C, b4c);
    let r = crate::common::rand_at(0x6D5EED);
    wr::<u8>(a, 0x50, ((r as u8) & 7).wrapping_add(2));
    wr::<u32>(a, 0x90, 0);
    wr::<u32>(a, 0x3C, 0);
    a
}

// ---------------------------------------------------------------------------------------------
// CVehicleRecording

/// The frame index moves forward while the next frame's time `<` the running time (the bound is
/// checked before each step, the time read after it, so the frame at the buffer end is read), then
/// back while the current frame's time `>` it and the frame is above the buffer start (gta-reversed
/// bounds it by the old index instead). Otherwise `RestoreInfoForCar(cur, false)`,
/// `InterpolateInfoForCar(next, (t - cur) / (next - cur))`, trains `FindPositionOnTrackFromCoors`,
/// vtable +0x5C(false), RemoveAndAdd, UpdateRwMatrix, UpdateRwFrame and
/// `MarkSurroundingEntitiesForCollisionWithTrain(pos, 5.0, vehicle, true)`.
#[hook(addr = 0x45A610, conv = cdecl, name = "CVehicleRecording::SaveOrRetrieveDataForThisFrame", expect = "51 80 3D 88 30 A4 00 01")]
pub fn save_or_retrieve_data_for_this_frame() {
    if REPLAY_MODE.get() == 1 {
        return;
    }
    let going = PLAYBACK_GOING_ON.ptr().cast::<u8>();
    let veh = VEHICLE_FOR_PLAYBACK.ptr().cast::<GPtr<u8>>();
    let ai = USE_CAR_AI.ptr().cast::<u8>();
    let paused = PLAYBACK_PAUSED.ptr().cast::<u8>();
    let speed = PLAYBACK_SPEED.ptr().cast::<f32>();
    let rt = PLAYBACK_RUNNING_TIME.ptr().cast::<f32>();
    let buf = PLAYBACK_BUFFER.ptr().cast::<u32>();
    let idx = PLAYBACK_INDEX.ptr().cast::<u32>();
    let size = PLAYBACK_BUFFER_SIZE.ptr().cast::<u32>();
    let looped = PLAYBACK_LOOPED.ptr().cast::<u8>();
    let q = QUARTER.ptr();
    let p = |a: u32| GPtr::<u8>::from_addr(a as usize);
    for i in 0..16i32 {
        if going.wrapping_index(i).read() == 0 {
            continue;
        }
        let v = veh.wrapping_index(i).read();
        if v.is_null() || rd::<u32>(v, 0x40) & 0x2000_0000 != 0 {
            stop_playback_with_index_o(i);
            continue;
        }
        if ai.wrapping_index(i).read() != 0 {
            continue;
        }
        if paused.wrapping_index(i).read() == 0 {
            let dt = now().wrapping_sub(PPPP_TIME_MS.get());
            let step = fild_u(dt).fmul_m(speed.wrapping_index(i).read()).fmul_m(q.read());
            if !jne_mask(step, x(FIVE_HUNDRED.get()), 0x41) {
                printf(0x0085_9BE8);
            }
            let dt = now().wrapping_sub(PPPP_TIME_MS.get());
            let t = fild_u(dt)
                .fmul_m(speed.wrapping_index(i).read())
                .fmul_m(q.read())
                .fadd_m(rt.wrapping_index(i).read());
            rt.wrapping_index(i).write(t.to_f32());
        }
        let base = buf.wrapping_index(i).read();
        let mut cur = base.wrapping_add(idx.wrapping_index(i).read());
        let mut next = cur.wrapping_add(0x20);
        if !jp5(fild_u(rd::<u32>(p(cur), 0x20)), x(rt.wrapping_index(i).read())) {
            let end = size.wrapping_index(i).read().wrapping_add(base);
            loop {
                if next >= end {
                    break;
                }
                idx.wrapping_index(i)
                    .write(idx.wrapping_index(i).read().wrapping_add(0x20));
                next = next.wrapping_add(0x20);
                cur = cur.wrapping_add(0x20);
                if jp5(fild_u(rd::<u32>(p(next), 0)), x(rt.wrapping_index(i).read())) {
                    break;
                }
            }
        }
        if !jne_mask(fild_u(rd::<u32>(p(cur), 0)), x(rt.wrapping_index(i).read()), 0x41) {
            loop {
                if cur <= base {
                    break;
                }
                idx.wrapping_index(i)
                    .write(idx.wrapping_index(i).read().wrapping_sub(0x20));
                cur = cur.wrapping_sub(0x20);
                next = next.wrapping_sub(0x20);
                if jne_mask(fild_u(rd::<u32>(p(cur), 0)), x(rt.wrapping_index(i).read()), 0x41) {
                    break;
                }
            }
        }
        if next >= size.wrapping_index(i).read().wrapping_add(base) {
            if looped.wrapping_index(i).read() != 0 {
                rt.wrapping_index(i).write(0.0);
                idx.wrapping_index(i).write(0);
            } else {
                stop_playback_recorded_car_o(veh.wrapping_index(i).read());
            }
            continue;
        }
        restore_info_for_car_o(veh.wrapping_index(i).read(), p(cur), 0);
        let t0 = rd::<u32>(p(cur), 0);
        let a = fild_u(t0).fsubr_m(rt.wrapping_index(i).read());
        let d = fild_u(rd::<u32>(p(next), 0).wrapping_sub(t0));
        let f = a.fdiv(d).to_f32();
        interpolate_info_for_car_o(veh.wrapping_index(i).read(), p(next), f);
        let v = veh.wrapping_index(i).read();
        if rd::<u32>(v, 0x594) == 6 {
            train_find_position_on_track_from_coors(v);
        }
        process_control_collision_check(veh.wrapping_index(i).read(), 0);
        remove_and_add(veh.wrapping_index(i).read());
        update_rw_matrix(veh.wrapping_index(i).read());
        update_rw_frame(veh.wrapping_index(i).read().into());
        let v = veh.wrapping_index(i).read();
        let m = rd::<GPtr<u8>>(v, 0x14);
        let pos = if m.is_null() {
            v.byte_add(4)
        } else {
            m.byte_add(0x30)
        };
        mark_surrounding_entities_for_collision_with_train(
            f32::from_bits(rd::<u32>(pos, 0)),
            f32::from_bits(rd::<u32>(pos, 4)),
            f32::from_bits(rd::<u32>(pos, 8)),
            f32::from_bits(0x40A0_0000),
            v,
            1,
        );
    }
}

/// The unrolled search of the playback functions: the first index whose playback is going on with
/// vehicle `v`, else 16 (the value the originals go on with).
fn find_playback(v: GPtr<u8>) -> i32 {
    let going = PLAYBACK_GOING_ON.ptr().cast::<u8>();
    let veh = VEHICLE_FOR_PLAYBACK.ptr().cast::<GPtr<u8>>();
    for i in 0..16 {
        if going.wrapping_index(i).read() != 0 && veh.wrapping_index(i).read() == v {
            return i;
        }
    }
    16
}

fn release_streamed_recording(i: i32) {
    let si = PLAYBACK_STREAMING_INDEX
        .ptr()
        .cast::<u32>()
        .wrapping_index(i)
        .read();
    let e = crate::checks::STREAMING_ARRAY
        .ptr()
        .cast::<u8>()
        .byte_add((si << 4) as i32 as isize);
    let rc = rd::<u8>(e, 0xC).wrapping_sub(1);
    wr::<u8>(e, 0xC, rc);
    if rc == 0 {
        memory_free(rd::<GPtr<u8>>(e, 4));
        wr::<u32>(e, 4, 0);
        streaming_remove_model(si.wrapping_add(0x649B) as i32);
    }
}

#[hook(addr = 0x459440, conv = cdecl, name = "CVehicleRecording::StopPlaybackWithIndex", expect = "8B 44 24 04 8B 0C 85 40 D8 97 00")]
pub fn stop_playback_with_index(i: i32) {
    let veh = VEHICLE_FOR_PLAYBACK.ptr().cast::<GPtr<u8>>().wrapping_index(i);
    let v = veh.read();
    if !v.is_null() {
        wr::<u8>(v, 0x424, 0xFF);
        let v = veh.read();
        wr::<u32>(v, 0x40, rd::<u32>(v, 0x40) & 0xFFFF_FFFB);
    }
    veh.write(GPtr::NULL);
    PLAYBACK_BUFFER
        .ptr()
        .cast::<GPtr<u8>>()
        .wrapping_index(i)
        .write(GPtr::NULL);
    PLAYBACK_BUFFER_SIZE
        .ptr()
        .cast::<u32>()
        .wrapping_index(i)
        .write(0);
    PLAYBACK_GOING_ON.ptr().cast::<u8>().wrapping_index(i).write(0);
    release_streamed_recording(i);
}

/// StopPlaybackWithIndex of the vehicle's playback (tail jump), nothing when it has none.
#[hook(addr = 0x45A280, conv = cdecl, name = "CVehicleRecording::StopPlaybackRecordedCar", expect = "8B 4C 24 04 33 C0")]
pub fn stop_playback_recorded_car(v: GPtr<u8>) {
    let i = find_playback(v);
    if i < 16 {
        stop_playback_with_index_o(i);
    }
}

#[hook(addr = 0x459660, conv = cdecl, name = "CVehicleRecording::SetPlaybackSpeed", expect = "8B 4C 24 04 33 C0")]
pub fn set_playback_speed(v: GPtr<u8>, speed: f32) {
    let i = find_playback(v);
    if i < 16 {
        PLAYBACK_SPEED
            .ptr()
            .cast::<f32>()
            .wrapping_index(i)
            .write(x(speed).to_f32());
    }
}

#[hook(addr = 0x4594C0, conv = cdecl, name = "CVehicleRecording::IsPlaybackGoingOnForCar", expect = "E9 5B 8A 10 01")]
pub fn is_playback_going_on_for_car(v: GPtr<u8>) -> u8 {
    u8::from(find_playback(v) < 16)
}

/// `bPlaybackPaused [i] = 1`; without a playback index 16 is written, i.e. `bPlaybackLooped[0]`
/// (kept).
#[hook(addr = 0x459740, conv = cdecl, name = "CVehicleRecording::PausePlaybackRecordedCar", expect = "E9 4B C4 10 01")]
pub fn pause_playback_recorded_car(v: GPtr<u8>) {
    let i = find_playback(v);
    PLAYBACK_PAUSED.ptr().cast::<u8>().wrapping_index(i).write(1);
}

/// As Pause with 0 (index 16 clears `bPlaybackLooped[0]`, kept).
#[hook(addr = 0x459850, conv = cdecl, name = "CVehicleRecording::UnpausePlaybackRecordedCar", expect = "E9 0B 22 11 01")]
pub fn unpause_playback_recorded_car(v: GPtr<u8>) {
    let i = find_playback(v);
    PLAYBACK_PAUSED.ptr().cast::<u8>().wrapping_index(i).write(0);
}

#[hook(addr = 0x459960, conv = cdecl, name = "CVehicleRecording::RestoreInfoForMatrix", expect = "83 EC 18 56 8B 74 24 20")]
pub fn restore_info_for_matrix(m: GPtr<u8>, f: GPtr<u8>) {
    let k = ONE_OVER_127.get();
    for (j, off) in [0, 4, 8, 0x10, 0x14, 0x18].into_iter().enumerate() {
        let b = rd::<i8>(f, 0xA + j as isize);
        wr::<f32>(m, off, xi(i32::from(b)).fmul_m(k).to_f32());
    }
    let mut o = [0u32; 3];
    let r = cross_product(GPtr::from_raw(&raw mut o).cast(), m, m.byte_add(0x10));
    for j in 0..3 {
        wr::<u32>(m, 0x20 + 4 * j, rd::<u32>(r, 4 * j));
    }
    for j in 0..3 {
        wr::<u32>(m, 0x30 + 4 * j, rd::<u32>(f, 0x14 + 4 * j));
    }
}

#[hook(addr = 0x459A30, conv = cdecl, name = "CVehicleRecording::RestoreInfoForCar", expect = "56 8B 74 24 08")]
pub fn restore_info_for_car(v: GPtr<u8>, f: GPtr<u8>, force: u32) {
    let vehicle = Vehicle::from(v);
    restore_info_for_matrix_o(GPtr::<u8>::from(vehicle.matrix().read()), f);
    let k = TWO_OVER_32767.get();
    let sp = |o: isize| xi(i32::from(rd::<i16>(f, o))).fmul_m(k).to_f32();
    vehicle.move_speed().x().write(sp(4));
    vehicle.move_speed().y().write(sp(6));
    let z = sp(8);
    vehicle.turn_speed().x().write(0.0);
    vehicle.turn_speed().y().write(0.0);
    vehicle.turn_speed().z().write(0.0);
    vehicle.move_speed().z().write(z);
    let b = |o: isize, a: usize| xi(i32::from(rd::<i8>(f, o))).fmul_m(g::<f32>(a).read()).to_f32();
    vehicle.steer_angle().write(b(0x10, 0x858C28));
    vehicle.gas_pedal().write(b(0x11, 0x858C58));
    vehicle.brake_pedal().write(b(0x12, 0x858C58));
    let h = rd::<u8>(v, 0x428);
    wr::<u8>(
        v,
        0x428,
        if rd::<u8>(f, 0x13) != 0 {
            h | 0x20
        } else {
            h & 0xDF
        },
    );
    if force as u8 != 0 {
        for off in [0x49C, 0x4A0, 0x44, 0x48, 0x4C] {
            wr::<u32>(v, off, 0);
        }
        vehicle.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
    }
    if vehicle.kind().raw().read() as u32 == 9 {
        wr::<u8>(v, 0x614, rd::<u8>(v, 0x614) & 0xE7);
    }
}

#[hook(addr = 0x459B30, conv = cdecl, name = "CVehicleRecording::InterpolateInfoForCar", expect = "6A FF 68 DE 79 83 00")]
pub fn interpolate_info_for_car(v: GPtr<u8>, f: GPtr<u8>, t: f32) {
    let vehicle = Vehicle::from(v);
    let mut m1 = [0u32; 0x12];
    let mut m2 = [0u32; 0x12];
    let mut m3 = [0u32; 0x12];
    let p1 = GPtr::from_raw(&raw mut m1).cast::<u8>();
    let p2 = GPtr::from_raw(&raw mut m2).cast::<u8>();
    let p3 = GPtr::from_raw(&raw mut m3).cast::<u8>();
    matrix_copy_ctor(p2, GPtr::<u8>::from(vehicle.matrix().read()));
    restore_info_for_matrix_o(p1, f);
    matrix_scale(p1, t.to_bits());
    for off in [0x30, 0x34, 0x38] {
        wr::<f32>(p1, off, x(rd::<f32>(p1, off)).fmul_m(t).to_f32());
    }
    let u = x(ONE.get()).fsub_m(t).to_f32();
    matrix_scale(p2, u.to_bits());
    for off in [0x30, 0x34, 0x38] {
        wr::<f32>(p2, off, x(u).fmul_m(rd::<f32>(p2, off)).to_f32());
    }
    let r = matrix_add(p3, p1, p2);
    matrix_assign(GPtr::<u8>::from(vehicle.matrix().read()), r);
    matrix_dtor(p3);
    let k = TWO_OVER_32767.get();
    for (fo, vo) in [(4, 0x44), (6, 0x48), (8, 0x4C)] {
        let a = xi(i32::from(rd::<i16>(f, fo))).fmul_m(k).fmul_m(t);
        let b = x(u).fmul_m(rd::<f32>(v, vo));
        wr::<f32>(v, vo, a.fadd(b).to_f32());
    }
    matrix_dtor(p2);
    matrix_dtor(p1);
}

/// `bUseCarAI[i] = 1` (index 16 when the car has no playback, i.e. `bPlaybackPaused[0]`; kept);
/// autopilot mission 0x22; the recording index set to the frame closest to the car
/// (`SetRecordingToPointClosestToCoors`); `+0x40` bit 2 cleared; vtable +0x5C(false); status 3
/// (`+0x36` high bits 0x18).
#[hook(addr = 0x45A360, conv = cdecl, name = "CVehicleRecording::ChangeCarPlaybackToUseAI", expect = "56 8B 74 24 08")]
pub fn change_car_playback_to_use_ai(v: GPtr<u8>) {
    let vehicle = Vehicle::from(v);
    let i = find_playback(v);
    USE_CAR_AI.ptr().cast::<u8>().wrapping_index(i).write(1);
    vehicle.auto_pilot().car_mission().write(0x22);
    let m = GPtr::<u8>::from(vehicle.matrix().read());
    let pos = if m.is_null() {
        v.byte_add(4)
    } else {
        m.byte_add(0x30)
    };
    set_recording_to_point_closest_to_coors_o(i, rd::<f32>(pos, 0), rd::<f32>(pos, 4), rd::<f32>(pos, 8));
    vehicle.physical_flags().update(|f| f - PhysicalFlags::DISABLE_COLLISION_FORCE);
    process_control_collision_check(v, 0);
    wr::<u8>(v, 0x36, (rd::<u8>(v, 0x36) & 7) | 0x18);
}

#[hook(addr = 0x45A4A0, conv = cdecl, name = "CVehicleRecording::SkipToEndAndStopPlaybackRecordedCar", expect = "53 56 57 8B 7C 24 10")]
pub fn skip_to_end_and_stop_playback_recorded_car(v: GPtr<u8>) {
    let vehicle = Vehicle::from(v);
    let i = find_playback(v);
    if i >= 16 {
        return;
    }
    let veh = VEHICLE_FOR_PLAYBACK.ptr().cast::<GPtr<u8>>().wrapping_index(i);
    let pv = veh.read();
    wr::<u32>(pv, 0x40, rd::<u32>(pv, 0x40) & 0xFFFF_FFFB);
    let size = PLAYBACK_BUFFER_SIZE.ptr().cast::<u32>().wrapping_index(i).read();
    let buf = PLAYBACK_BUFFER.ptr().cast::<u32>().wrapping_index(i).read();
    let last = GPtr::<u8>::from_addr(size.wrapping_add(buf).wrapping_sub(0x20) as usize);
    restore_info_for_car_o(veh.read(), last, 0);
    process_control_collision_check(veh.read(), 0);
    veh.write(GPtr::NULL);
    PLAYBACK_BUFFER
        .ptr()
        .cast::<GPtr<u8>>()
        .wrapping_index(i)
        .write(GPtr::NULL);
    PLAYBACK_BUFFER_SIZE
        .ptr()
        .cast::<u32>()
        .wrapping_index(i)
        .write(0);
    PLAYBACK_GOING_ON.ptr().cast::<u8>().wrapping_index(i).write(0);
    vehicle.auto_pilot().vehicle_recording_id().write(-1);
    release_streamed_recording(i);
}

/// The recording file's `StreamingArray` entry (`CPath`, 16 bytes).
fn path_entry(k: i32) -> GPtr<u8> {
    crate::checks::STREAMING_ARRAY
        .ptr()
        .cast::<u8>()
        .byte_add(16 * k as isize)
}

/// `RequestModel(0x649B + index, 0xC)` of the file's StreamingArray index (0 when it is not
/// registered).
#[hook(addr = 0x45A020, conv = cdecl, name = "CVehicleRecording::RequestRecordingFile", expect = "E9 EB 30 11 01")]
pub fn request_recording_file(file: i32) {
    let n = crate::checks::NUM_PLAYBACK_FILES.get();
    let mut i = 0;
    while i < n {
        if rd::<i32>(path_entry(i), 0) == file {
            break;
        }
        i += 1;
    }
    if i >= n {
        i = 0;
    }
    streaming_request_model(i + 0x649B, 0xC);
}

fn free_recordings(keep: impl Fn(GPtr<u8>) -> bool) {
    for k in 0..475 {
        let e = path_entry(k);
        let d = rd::<GPtr<u8>>(e, 4);
        if d.is_null() || keep(e) {
            continue;
        }
        memory_free(d);
        wr::<u32>(e, 4, 0);
        streaming_remove_model(k + 0x649B);
    }
}

#[hook(addr = 0x459400, conv = cdecl, name = "CVehicleRecording::ShutDown", expect = "E9 6B 53 11 01")]
pub fn recording_shut_down() {
    free_recordings(|_| false);
}

#[hook(addr = 0x45A160, conv = cdecl, name = "CVehicleRecording::RemoveAllRecordingsThatArentUsed", expect = "E9 8B E7 10 01")]
pub fn remove_all_recordings_that_arent_used() {
    free_recordings(|e| rd::<u8>(e, 0xC) != 0);
}

#[hook(addr = 0x45A0A0, conv = cdecl, name = "CVehicleRecording::RemoveRecordingFile", expect = "E9 4B A0 10 01")]
pub fn remove_recording_file(file: i32) {
    free_recordings(|e| rd::<i32>(e, 0) != file || rd::<u8>(e, 0xC) != 0);
}

#[hook(addr = 0x459F80, conv = cdecl, name = "CVehicleRecording::RegisterRecordingFile", expect = "E9 8B 51 11 01")]
pub fn register_recording_file(name: GPtr<u8>) -> i32 {
    let mut num = 0x352i32;
    let np = GPtr::from_raw(&raw mut num).cast::<u8>();
    if sscanf(name, 0x0085_9BDC, np) == 0 {
        sscanf(name, 0x0085_9BD0, np);
    }
    let n = crate::checks::NUM_PLAYBACK_FILES.get();
    let e = path_entry(n);
    wr::<i32>(e, 0, num);
    wr::<u32>(e, 4, 0);
    crate::checks::NUM_PLAYBACK_FILES.set(n.wrapping_add(1));
    n
}

#[hook(addr = 0x45A0F0, conv = cdecl, name = "CVehicleRecording::SmoothRecording", expect = "57 8B 7C 24 08")]
pub fn smooth_recording(idx: i32) {
    let e = path_entry(idx);
    if rd::<u32>(e, 8).wrapping_sub(0x20) <= 0x20 {
        return;
    }
    let data = rd::<u32>(e, 4);
    let mut m = 0x20u32;
    loop {
        let f = GPtr::<u8>::from_addr(data.wrapping_add(m) as usize);
        let s = rd::<u32>(f, -0x20).wrapping_add(rd::<u32>(f, 0x20));
        let t = crate::common::ftol32(fild_u(s).fmul_m(HALF.get()));
        wr::<i32>(f, 0, t);
        m = m.wrapping_add(0x20);
        if m >= rd::<u32>(e, 8).wrapping_sub(0x20) {
            break;
        }
    }
}

#[hook(addr = 0x45A8F0, conv = cdecl, name = "CVehicleRecording::Load", expect = "E9 1B 4C 11 01")]
pub fn recording_load(stream: GPtr<u8>, idx: i32, size: i32) {
    let data = memory_malloc(size as u32, 0);
    let e = path_entry(idx);
    wr::<GPtr<u8>>(e, 4, data);
    let n = rw_stream_read(stream, data, 0x0098_967F);
    wr::<u32>(e, 8, n);
    rw_stream_close(stream, GPtr::NULL);
    let mut off = 0i32;
    if rd::<i32>(e, 8) > 0 {
        loop {
            let d = rd::<GPtr<u8>>(e, 4);
            if rd::<u32>(d, ((off as u32 >> 5) << 5) as isize) == 0 && off != 0 {
                wr::<i32>(e, 8, off);
            }
            off = off.wrapping_add(0x20);
            if off >= rd::<i32>(e, 8) {
                break;
            }
        }
    }
    smooth_recording_o(idx);
}

/// The playback index of the frame whose position is closest (`sqrt((dz² + dy²) + dx²)`, dx stored
/// as f32, minimum stored as f32, strictly below 999999.9).
#[hook(addr = 0x45A1E0, conv = cdecl, name = "CVehicleRecording::SetRecordingToPointClosestToCoors", expect = "83 EC 1C 56 57")]
pub fn set_recording_to_point_closest_to_coors(idx: i32, px: f32, py: f32, pz: f32) {
    let size = PLAYBACK_BUFFER_SIZE
        .ptr()
        .cast::<i32>()
        .wrapping_index(idx)
        .read();
    let buf = PLAYBACK_BUFFER
        .ptr()
        .cast::<GPtr<u8>>()
        .wrapping_index(idx)
        .read();
    let mut best = f32::from_bits(0x4974_23FE);
    let mut off = 0i32;
    while off < size {
        let f = buf.byte_add(off as isize);
        let dx = x(px).fsub_m(rd::<f32>(f, 0x14)).to_f32();
        let dy = x(py).fsub_m(rd::<f32>(f, 0x18));
        let dz = x(pz).fsub_m(rd::<f32>(f, 0x1C));
        let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(x(dx).fmul_m(dx)).fsqrt();
        if !jp5(d, x(best)) {
            best = d.to_f32();
            PLAYBACK_INDEX.ptr().cast::<i32>().wrapping_index(idx).write(off);
        }
        off += 0x20;
    }
}

/// While the remaining distance is `> 0` (or NaN) the index steps forward (bounded by size - 0x20)
/// and the 2D frame-to-frame distance (`sqrt(dx² + dy²)`) is subtracted; when it is not, the index
/// steps back (above frame 1) and the distance is added while it stays negative. A car without
/// playback works on index 16 (kept).
#[hook(addr = 0x459D10, conv = cdecl, name = "CVehicleRecording::SkipForwardInRecording", expect = "51 8B 44 24 08")]
pub fn skip_forward_in_recording(v: GPtr<u8>, distance: f32) {
    let i = find_playback(v);
    let pidx = PLAYBACK_INDEX.ptr().cast::<u32>().wrapping_index(i);
    let buf = PLAYBACK_BUFFER.ptr().cast::<u32>().wrapping_index(i).read();
    let at = |o: u32| GPtr::<u8>::from_addr(buf.wrapping_add(o) as usize);
    let mut cur = at(pidx.read());
    let zero = x(ZERO.get());
    let mut d = x(distance);
    loop {
        let off = pidx.read();
        if !jne_mask(d, zero, 0x41) {
            let size = PLAYBACK_BUFFER_SIZE.ptr().cast::<u32>().wrapping_index(i).read();
            if off >= size.wrapping_sub(0x20) {
                break;
            }
            let n = off.wrapping_add(0x20);
            pidx.write(n);
            let dy = x(rd::<f32>(at(off), 0x18)).fsub_m(rd::<f32>(at(n), 0x18));
            cur = at(n);
            let dx = x(rd::<f32>(at(off), 0x14)).fsub_m(rd::<f32>(cur, 0x14));
            let s = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
            d = d.fsub(s);
            if !d.fcom(zero).test_parity(0x41) {
                break;
            }
        } else {
            if off <= 0x20 {
                break;
            }
            let n = off.wrapping_sub(0x20);
            pidx.write(n);
            let dy = x(rd::<f32>(at(off), 0x18)).fsub_m(rd::<f32>(at(n), 0x18));
            cur = at(n);
            let dx = x(rd::<f32>(at(off), 0x14)).fsub_m(rd::<f32>(cur, 0x14));
            let s = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
            d = d.fadd(s);
            if !d.fcom(zero).test_any(1) {
                break;
            }
        }
    }
    let t = fild_u(rd::<u32>(cur, 0)).to_f32();
    PLAYBACK_RUNNING_TIME
        .ptr()
        .cast::<f32>()
        .wrapping_index(i)
        .write(t);
    if USE_CAR_AI.ptr().cast::<u8>().wrapping_index(i).read() != 0 {
        let veh = VEHICLE_FOR_PLAYBACK.ptr().cast::<GPtr<u8>>().wrapping_index(i);
        restore_info_for_car_o(veh.read(), at(pidx.read()), 0);
        process_control_collision_check(veh.read(), 0);
    }
}

#[hook(addr = 0x459F00, conv = cdecl, name = "CVehicleRecording::RenderLineSegment", expect = "56 8B 74 24 08")]
pub fn render_line_segment(n: GPtr<i32>) {
    if n.read() > 1 {
        let mut k = 0i32;
        if n.read() - 1 > 0 {
            loop {
                g::<u16>(0xC4B958 + 4 * k as usize).write(k as u16);
                g::<u16>(0xC4B95A + 4 * k as usize).write((k + 1) as u16);
                k += 1;
                if k >= n.read() - 1 {
                    break;
                }
            }
        }
        if !rw_im3d_transform(GPtr::from_addr(0xC4D958), n.read() as u32, GPtr::NULL, 0).is_null() {
            rw_im3d_render_indexed_primitive(1, GPtr::from_addr(0xC4B958), n.read().wrapping_mul(2).wrapping_sub(2));
            rw_im3d_end();
        }
    }
    n.write(0);
}

// ---------------------------------------------------------------------------------------------
// CStuckCarCheck

const THE_PATHS: usize = 0x96F050;

/// Otherwise, when `now > lastTime + interval` (unsigned), stuck = moved distance (`sqrt((dz² +
/// dy²) + dx²)`) `<` radius, position and time refreshed.
#[hook(addr = 0x465680, conv = thiscall, name = "CStuckCarCheck::Process", expect = "83 EC 4C 53 55", this = "CStuckCarCheck")]
pub fn stuck_car_check_process(c: GPtr<u8>) {
    let now = now();
    let paths = GPtr::<u8>::from_addr(THE_PATHS);
    for i in 0..16u32 {
        let e = c.byte_add(0x24 * i as isize);
        let h = rd::<i32>(e, 0);
        if h < 0 {
            continue;
        }
        let pool = g::<GPtr<u8>>(0xB74494).read();
        let idx = h >> 8;
        if rd::<u8>(rd::<GPtr<u8>>(pool, 4), idx as isize) != h as u8 {
            stuck_reset_array_element(c, i);
            continue;
        }
        let v = rd::<GPtr<u8>>(pool, 0).byte_add(idx as isize * 0xA18);
        if v.is_null() {
            stuck_reset_array_element(c, i);
            continue;
        }
        let m = rd::<GPtr<u8>>(v, 0x14);
        let pos = if m.is_null() {
            v.byte_add(4)
        } else {
            m.byte_add(0x30)
        };
        if rd::<u32>(v, 0x460) == 0 {
            for k in 0..3 {
                wr::<u32>(e, 4 + 4 * k, rd::<u32>(pos, 4 * k));
            }
            wr::<u32>(e, 0x10, now);
            continue;
        }
        if now > rd::<u32>(e, 0x18).wrapping_add(rd::<u32>(e, 0x10)) {
            let dx = x(rd::<f32>(pos, 0)).fsub_m(rd::<f32>(e, 4));
            let dy = x(rd::<f32>(pos, 4)).fsub_m(rd::<f32>(e, 8));
            let dz = x(rd::<f32>(pos, 8)).fsub_m(rd::<f32>(e, 0xC));
            let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
            wr::<u8>(e, 0x1C, u8::from(!jp5(d, x(rd::<f32>(e, 0x14)))));
            for k in 0..3 {
                wr::<u32>(e, 4 + 4 * k, rd::<u32>(pos, 4 * k));
            }
            wr::<u32>(e, 0x10, now);
        }
        if rd::<u8>(e, 0x1D) == 0 {
            continue;
        }
        let mut warp = rd::<u8>(e, 0x1E) != 0 && rd::<u8>(e, 0x1C) != 0;
        if rd::<u8>(e, 0x1F) != 0 && crate::checks::is_car_upside_down_call(GPtr::from_addr(0xA4892C), v) != 0
        {
            warp = true;
        }
        if !(rd::<u8>(e, 0x20) != 0 && rd::<u32>(v, 0x40) & 0x100 != 0) && !warp {
            continue;
        }
        let mi = crate::common::model_info(i32::from(rd::<i16>(v, 0x22)));
        let radius = rd::<u32>(rd::<GPtr<u8>>(mi, 0x14), 0x24);
        let mut centre = [0u32; 3];
        let cp = get_bound_centre(v, GPtr::from_raw(&raw mut centre).cast());
        if camera_is_sphere_visible(GPtr::from_addr(0xB6F028), cp, f32::from_bits(radius)) != 0 {
            continue;
        }
        let nodes = rd::<i8>(e, 0x21);
        let mut out = [0u32; 3];
        let op = GPtr::from_raw(&raw mut out).cast::<u8>();
        if nodes < 0 {
            let mut angle = 0f32;
            let mut found = 0u8;
            let r = find_node_coors_two(
                paths,
                op,
                rd::<u32>(v, 0x390),
                rd::<u32>(v, 0x394),
                GPtr::from_raw(&raw mut angle).cast(),
                GPtr::from_raw(&raw mut found).cast(),
            );
            let mut wp = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
            if found != 0 {
                stuck_attempt_to_warp_vehicle(c, v, GPtr::from_raw(&raw mut wp).cast(), angle);
            }
            continue;
        }
        let mut n: u8 = 0;
        let mut done = false;
        while i32::from(n) < i32::from(rd::<i8>(e, 0x21)) {
            if done {
                break;
            }
            let m = rd::<GPtr<u8>>(v, 0x14);
            let p = if m.is_null() {
                v.byte_add(4)
            } else {
                m.byte_add(0x30)
            };
            let mut na = 0u32;
            let r = GPtr::<u32>::cast::<u8>(find_nth_node_closest_to_coors(
                paths,
                GPtr::<u8>::cast::<u32>(GPtr::from_raw(&raw mut na).cast()),
                f32::from_bits(rd::<u32>(p, 0)),
                f32::from_bits(rd::<u32>(p, 4)),
                f32::from_bits(rd::<u32>(p, 8)),
                0,
                f32::from_bits(0x4974_23FE),
                0,
                1,
                u32::from(n) as i32,
                0,
                0,
                GPtr::NULL,
            ));
            let node = rd::<u32>(r, 0);
            let mut found = 0u8;
            let r = find_node_coors_linked(paths, op, node, GPtr::from_raw(&raw mut found).cast());
            let mut wp = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
            if found != 0 {
                let angle = find_node_orientation_for_car_placement(paths, node) as f32;
                if stuck_attempt_to_warp_vehicle(c, v, GPtr::from_raw(&raw mut wp).cast(), angle) != 0 {
                    done = true;
                    continue;
                }
            }
            n = n.wrapping_add(1);
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_REQUEST_RECORDING_FILE,
    HOOK_RECORDING_SHUT_DOWN,
    HOOK_REMOVE_ALL_RECORDINGS_THAT_ARENT_USED,
    HOOK_REMOVE_RECORDING_FILE,
    HOOK_REGISTER_RECORDING_FILE,
    HOOK_SMOOTH_RECORDING,
    HOOK_RECORDING_LOAD,
    HOOK_SET_RECORDING_TO_POINT_CLOSEST_TO_COORS,
    HOOK_SKIP_FORWARD_IN_RECORDING,
    HOOK_RENDER_LINE_SEGMENT,
    HOOK_STOP_PLAYBACK_WITH_INDEX,
    HOOK_STOP_PLAYBACK_RECORDED_CAR,
    HOOK_SET_PLAYBACK_SPEED,
    HOOK_IS_PLAYBACK_GOING_ON_FOR_CAR,
    HOOK_PAUSE_PLAYBACK_RECORDED_CAR,
    HOOK_UNPAUSE_PLAYBACK_RECORDED_CAR,
    HOOK_RESTORE_INFO_FOR_MATRIX,
    HOOK_RESTORE_INFO_FOR_CAR,
    HOOK_INTERPOLATE_INFO_FOR_CAR,
    HOOK_CHANGE_CAR_PLAYBACK_TO_USE_AI,
    HOOK_SKIP_TO_END_AND_STOP_PLAYBACK_RECORDED_CAR,
    HOOK_STUCK_CAR_CHECK_PROCESS,
    HOOK_AUTO_PILOT_CTOR,
    HOOK_SAVE_OR_RETRIEVE_DATA_FOR_THIS_FRAME,
];
