//! `CBike` construction and suspension lines. Ported
//! from the 1.0 US bytes; gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::views::{EntityFlags, PhysicalFlags};
use crate::rdata::THOUSAND_871280;
use sa_core::rdata::{PI_OVER_180, FOUR, HALF, MINUS_ONE, MINUS_QUARTER, ONE, ONE_OVER_32767, ONE_AND_ONE_TENTH, THOUSAND, QUARTER, THIRTY, TWO, TWO_TO_THE_32, ZERO, ONE_FIFTIETH, ONE_FIFTH, TWO_FIFTHS};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::{Automobile, Bike};
use sa_core::views::Entity;
use sa_world::views::{Vehicle, VehicleKind};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, g, model_info, rand_at, rd, wr, x, xi};

use crate::bindings::audio_initialise;
use crate::bindings::get_flying_pointer;
use crate::bindings::vehicle_ctor;
use crate::bindings::vehicle_set_model_index;
use sa_core::bindings::memory_malloc as mem_malloc;
use sa_core::bindings::rw_matrix_transform;
use sa_stream::bindings::choose_vehicle_colour;
use sa_stream::bindings::fill_frame_array;
use sa_core::bindings::matrix_assign;
use sa_world::globals::SYS_SMOKE;
orig! {
    pub fn ride_anim_data_ctor(r: GPtr<u8>) -> GPtr<u8> = thiscall 0x6D0B10 => crate::bike2::ride_anim_data_constructor;
    fn mi_get_anim_file_index(mi: GPtr<u8>) -> i32 = thiscall vslot 0x38 => unported;
    fn setup_suspension_lines_call(b: GPtr<u8>) = thiscall 0x6B89B0 => crate::views::Bike::setup_suspension_lines_port;
}

#[hook]
impl Bike {
    /// = 0, audio `Initialise`.
    #[hook(addr = 0x6BF430, conv = thiscall, name = "CBike::Constructor", this = "CBike", expect = "6A FF E9 5E 64 D4 FF",
           route = "L2", hazards = "stack-residue,x87-transcendental,heap-writes",
           recs = "driving",
           note = "the original uses its modelIndex slot as the suspension loop counter (ends 0) and stores the handling id into its createdBy slot; FPTAN result stored to f32; writes the shared col model's line array (malloc)")]
    pub fn constructor(self, mi: u32, created_by: u32) -> GPtr<u8> {
        vehicle_ctor(self.into(), created_by);
        self.vtable().write(0x0087_1360);
        self.lean_matrix().attach_matrix().write(GPtr::NULL);
        wr::<u32>(self.ptr(), 0x610, 0);
        ride_anim_data_ctor(self.ptr().byte_add(0x640));
        let mip = model_info(mi as i32);
        let hid = i32::from(rd::<i16>(mip, 0x4A)) as u32;
        if rd::<u32>(mip, 0x3C) == 9 {
            let idx = mi_get_anim_file_index(mip);
            let v = g::<i32>((idx << 5).wrapping_add(0xB5_D4BC) as u32 as usize).read();
            self.ride_anim_data().anim_group().write(v);
            if !(2..=6).contains(&v) {
                self.ride_anim_data().anim_group().write(2);
            }
        }
        self.sub_kind().write(VehicleKind::from_raw(9_i32));
        self.kind().write(VehicleKind::from_raw(9_i32));
        self.blow_up_timer().write(0.0);
        self.brakes_on().write(0);
        self.bike_flags().write(BikeFlags::from_bits_retain(0));
        vehicle_set_model_index(self.into(), mi);
        for k in 0..10 {
            self.bike_nodes().at(k as usize).clear();
        }
        fill_frame_array(self.rw_object().read(), self.ptr().byte_add(0x5A0));
        let id = (hid & 0xFF) as usize;
        let h = GPtr::<u8>::from_addr(0xC2_B9DC + 0xE0 * id);
        Vehicle::from(self).handling_data().write(h);
        self.bike_handling().bits().write((0xC3_491C + 0x40 * id) as u32);
        self.handling_flags_int_value().write((rd::<u32>(h, 0xD0)) as i32);
        let fp = get_flying_pointer(GPtr::from_addr(0xC2_B9C8), hid);
        Vehicle::from(self).flying_handling_data().write(fp);
        self.brake_count().write(f32::from_bits(g::<u32>(0x87_1288).read()));
        choose_vehicle_colour(mip, self.ptr().byte_add(0x434), self.ptr().byte_add(0x435), self.ptr().byte_add(0x436), self.ptr().byte_add(0x437), 1);
        self.swing_arm_length().write(0.0);
        self.fork_y_offset().write(0.0);
        self.fork_z_offset().write(0.0);
        let arg = x(rd::<f32>(mip, 0x58)).fmul_m(PI_OVER_180.get());
        let h = Vehicle::from(self).handling_data().read();
        self.fix_left_hand().write(0);
        // FPTAN leaves the operand when |x| >= 2^63 (nothing pushed); `fstp st(0)` then pops it and the
        // store reads an empty register (the indefinite NaN)
        let tan = match arg.fptan() {
            Some((t, _one)) => f32_of(t),
            None => f32::from_bits(0xFFC0_0000),
        };
        self.fix_right_hand().write(0);
        self.steer_angle_tan().write(tan);
        self.mass().write(f32::from_bits(rd::<u32>(h, 4)));
        self.turn_mass().write(f32::from_bits(rd::<u32>(h, 0xC)));
        for k in 0..3 {
            wr::<u32>(self.ptr(), 0xA4 + 4 * k, rd::<u32>(h, 0x14 + 4 * k));
        }
        self.centre_of_mass().z().write(f32::from_bits(0x3DCC_CCCD));
        if !x(rd::<f32>(h, 0x10)).fcom(x(0.01)).test_any(0x41) {
            self.air_resistance().write(f32_of(x(rd::<f32>(h, 0x10)).fdiv_m(THOUSAND_871280.get()).fmul_m(HALF.get())));
        } else {
            self.air_resistance().write(f32::from_bits(rd::<u32>(h, 0x10)));
        }
        self.elasticity().write(f32::from_bits(0x3D4C_CCCD));
        self.buoyancy_constant().write(f32::from_bits(rd::<u32>(h, 0x24)));
        for off in [0x494, 0x49C, 0x4A0, 0x800, 0x4CC, 0x808] {
            wr::<u32>(self.ptr(), off, 0);
        }
        self.tyre_temp().write(1.0);
        self.braking_slide().write(0.0);
        self.prev_speed().write(0.0);
        for k in 0..2 {
            self.wheel_pitch_angles().at(k as usize).write(0.0);
            self.wheel_angular_velocity().at(k as usize).write(0.0);
            self.wheel_states().at(k as usize).write(0);
            self.wheel_skidmark_type().at(k as usize).write(0);
            wr::<u8>(self.ptr(), 0x74C + k, 0);
            wr::<u8>(self.ptr(), 0x74E + k, 0);
            wr::<u8>(self.ptr(), 0x65C + k, 0);
        }
        for k in 0..4 {
            for c in 0..3 {
                wr::<u32>(self.ptr(), 0x7D0 + 12 * k + 4 * c, 0);
            }
            self.ground_physical_ptrs().at(k as usize).clear();
            self.wheel_ratios().at(k as usize).write(1.0);
            self.ratio_history().at(k as usize).write(1.0);
            self.wheel_counts().at(k as usize).write(0.0);
        }
        self.no_of_contact_wheels().write(0);
        self.num_drive_wheels_on_ground().write(0);
        self.num_drive_wheels_on_ground_last_frame().write(0);
        self.height_above_road().write(0.0);
        self.extra_traction_mult().write(1.0);
        let cd = rd::<GPtr<u8>>(rd::<GPtr<u8>>(mip, 0x14), 0x2C);
        const FAR: u32 = 0x47C3_4FFF;
        if rd::<u32>(cd, 0x10) == 0 {
            wr::<u8>(cd, 6, 4);
            let lines = mem_malloc(0x80, 0);
            wr::<GPtr<u8>>(cd, 0x10, lines);
            wr::<u32>(lines, 0x28, FAR);
        }
        wr::<u32>(rd::<GPtr<u8>>(cd, 0x10), 8, FAR);
        setup_suspension_lines_call(self.into());
        let f3db = self.auto_pilot().car_ctrl_flags().read().bits() & 0xFB;
        self.auto_pilot().car_mission().write(0);
        self.auto_pilot().temp_action().write(0);
        self.auto_pilot().car_ctrl_flags().write(AutoPilotCarCtrlFlags::from_bits_retain(f3db));
        self.info().status().set(2);
        let f429 = rd::<u8>(self.ptr(), 0x429) & 0xF0;
        self.auto_pilot().time_to_start_mission().write(TIME_MS.get());
        self.num_passengers().write(0);
        wr::<u8>(self.ptr(), 0x429, f429);
        self.lean_matrix_calculated().write_raw(0);
        matrix_assign(self.ptr().byte_add(0x5CC), GPtr::<u8>::from(self.matrix().read()));
        self.old_speed_for_playback().x().write(0.0);
        self.old_speed_for_playback().y().write(0.0);
        self.old_speed_for_playback().z().write(0.0);
        audio_initialise(self.ptr().byte_add(0x138), self.into());
        self.into()
    }
}

fn frame_matrix(frame: GPtr<u8>, stop: GPtr<u8>, out: &mut [u32; 16]) {
    for (k, o) in out.iter_mut().enumerate() {
        *o = rd::<u32>(frame, 0x10 + 4 * k as isize);
    }
    let m = GPtr::from_raw(out.as_mut_ptr()).cast::<u8>();
    let mut p = rd::<GPtr<u8>>(frame, 4);
    while !p.is_null() {
        rw_matrix_transform(m, p.byte_add(0x10), 2);
        p = rd::<GPtr<u8>>(p, 4);
        if p == stop {
            break;
        }
    }
}

use sa_math::fpu::lt;

pub(crate) fn magnitude(p: GPtr<u8>) -> X87 {
    let (vx, vy, vz) = (x(rd::<f32>(p, 0)), x(rd::<f32>(p, 4)), x(rd::<f32>(p, 8)));
    vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt()
}

#[hook]
impl Bike {
    /// Col data of the model's col model; `already = line[0].start.z != 99999.99` and `first =
    /// line[1].start.z == 99999.99` (bit compares). Otherwise the wheel position is the frame
    /// (+0x5B0 front, +0x5B4 rear) position in the clump frame's space (parents up to the clump
    /// frame), with y shifted by ±0.25 * the wheel scale (model +0x40 front / +0x44 rear; the shift
    /// is applied after the z is recorded: line 0 stores +0x768, line 2 stores +0x76C and +0x798 =
    /// the y/z distance to the frame +0x5AC, 0 without it).
    #[hook(addr = 0x6B89B0, conv = thiscall, name = "CBike::SetupSuspensionLines", this = "CBike", expect = "83 EC 68 53 8B D9",
           route = "L2", hazards = "heap-writes,x87-transcendental",
           recs = "driving",
           note = "writes the shared col model (lines, bounding box/sphere, spheres); fsqrt results stored")]
    pub fn setup_suspension_lines(self) {
        let mi = model_info(i32::from(self.model_index().read() as i16));
        let colm = rd::<GPtr<u8>>(mi, 0x14);
        let cd = rd::<GPtr<u8>>(colm, 0x2C);
        let lines0 = rd::<GPtr<u8>>(cd, 0x10);
        const FAR: u32 = 0x47C3_4FFF;
        let first = rd::<u32>(lines0, 0x28) == FAR;
        let already = rd::<u32>(lines0, 8) != FAR;
        let mut mat = [0u32; 16];
        for i in 0..4isize {
            let (px, mut py, mut pz);
            if already {
                let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
                px = rd::<u32>(line, 0);
                py = rd::<u32>(line, 4);
                pz = rd::<u32>(self.ptr(), if i < 2 { 0x768 } else { 0x76C });
            } else {
                let (o, frame) = match i {
                    0 => (x(rd::<f32>(mi, 0x40)).fmul_m(QUARTER.get()), self.bike_nodes().at(4).read()),
                    1 => (x(rd::<f32>(mi, 0x40)).fmul_m(MINUS_QUARTER.get()), self.bike_nodes().at(4).read()),
                    2 => (x(rd::<f32>(mi, 0x44)).fmul_m(QUARTER.get()), self.bike_nodes().at(5).read()),
                    _ => (x(rd::<f32>(mi, 0x44)).fmul_m(MINUS_QUARTER.get()), self.bike_nodes().at(5).read()),
                };
                let off = f32_of(o);
                let root = rd::<GPtr<u8>>(self.rw_object().read(), 4);
                frame_matrix(frame.into(), root, &mut mat);
                px = mat[12];
                py = mat[13];
                pz = mat[14];
                if i == 0 {
                    self.wheel_orig_heights().at(0).write(f32::from_bits(pz));
                } else if i == 2 {
                    self.wheel_orig_heights().at(1).write(f32::from_bits(pz));
                    let f = self.bike_nodes().at(3).read();
                    if !f.is_none() {
                        frame_matrix(f.into(), root, &mut mat);
                        let dy = x(f32::from_bits(py)).fsub_m(f32::from_bits(mat[13]));
                        let dz = x(f32::from_bits(pz)).fsub_m(f32::from_bits(mat[14]));
                        self.swing_arm_length().write(f32_of(dz.fmul(dz).fadd(dy.fmul(dy)).fsqrt()));
                    } else {
                        self.swing_arm_length().write(0.0);
                    }
                }
                py = f32_of(x(f32::from_bits(py)).fadd_m(off)).to_bits();
            }
            let h = Vehicle::from(self).handling_data().read();
            pz = f32_of(x(f32::from_bits(pz)).fadd_m(rd::<f32>(h, 0xB8))).to_bits();
            let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
            wr::<u32>(line, 0, px);
            wr::<u32>(line, 4, py);
            wr::<u32>(line, 8, pz);
            let scale = x(rd::<f32>(mi, if i < 2 { 0x40 } else { 0x44 }));
            let h = Vehicle::from(self).handling_data().read();
            let d = x(rd::<f32>(h, 0xBC)).fsub_m(rd::<f32>(h, 0xB8));
            let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
            wr::<u32>(line, 0x10, px);
            wr::<u32>(line, 0x14, py);
            pz = f32_of(d.fsub(scale.fmul_m(HALF.get())).fadd_m(f32::from_bits(pz))).to_bits();
            wr::<u32>(line, 0x18, pz);
            let h = Vehicle::from(self).handling_data().read();
            self.suspension_length().at(i as usize).write(f32_of(x(rd::<f32>(h, 0xB8)).fsub_m(rd::<f32>(h, 0xBC))));
            let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
            self.line_length().at(i as usize).write(f32_of(x(rd::<f32>(line, 8)).fsub_m(rd::<f32>(line, 0x18))));
        }
        if !already {
            let f: GPtr<u8> = self.bike_nodes().at(2).read().into();
            frame_matrix(f, f, &mut mat);
            self.fork_y_offset().write(f32::from_bits(mat[13]));
            self.fork_z_offset().write(f32::from_bits(mat[14]));
        }
        let h = Vehicle::from(self).handling_data().read();
        let lines = rd::<GPtr<u8>>(cd, 0x10);
        let a = x(rd::<f32>(h, 0xAC)).fmul_m(FOUR.get()).fdivr_m(ONE.get()).fsubr_m(ONE.get()).fmul_m(self.suspension_length().at(0).read());
        let b = x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()).fsub_m(rd::<f32>(lines, 8));
        self.height_above_road().write(f32_of(a.fadd(b)));
        for k in 0..2isize {
            let s = x(rd::<f32>(mi, if k == 0 { 0x40 } else { 0x44 }));
            self.wheel_suspension_heights().at(k as usize).write(f32_of(s.fmul_m(HALF.get()).fsub_m(self.height_above_road().read())));
        }
        let lines = rd::<GPtr<u8>>(cd, 0x10);
        if lt(x(rd::<f32>(lines, 0x18)), x(rd::<f32>(colm, 8))) {
            wr::<u32>(colm, 8, rd::<u32>(lines, 0x18));
        }
        let r1 = magnitude(colm);
        let r2 = magnitude(colm.byte_add(0xC));
        let r = if !r1.fcom(r2).test_any(0x41) { r1 } else { magnitude(colm.byte_add(0xC)) };
        if !r.fcom(x(rd::<f32>(colm, 0x24))).test_any(0x41) {
            wr::<f32>(colm, 0x24, f32_of(r));
        }
        let h = Vehicle::from(self).handling_data().read();
        if !HandlingData::from(h).model_flags().read().contains(HandlingModelFlags::FORCE_GROUND_CLEARANCE) || !first {
            return;
        }
        let t = f32_of(x(QUARTER.get()).fsub_m(self.height_above_road().read()));
        let mut j = 0i32;
        while j < i32::from(rd::<i16>(cd, 0)) {
            let s = rd::<GPtr<u8>>(cd, 8).byte_add(0x14 * j as isize);
            if lt(x(rd::<f32>(s, 8)).fsub_m(rd::<f32>(s, 0xC)), x(t)) {
                if !x(rd::<f32>(s, 0xC)).fcom(x(TWO_FIFTHS.get())).test_any(0x41) {
                    let r = x(rd::<f32>(s, 8)).fsub_m(t);
                    let r = if x(TWO_FIFTHS.get()).fcom(r).test_any(0x41) { r } else { x(TWO_FIFTHS.get()) };
                    wr::<f32>(s, 0xC, f32_of(r));
                }
                let s = rd::<GPtr<u8>>(cd, 8).byte_add(0x14 * j as isize);
                wr::<f32>(s, 8, f32_of(x(t).fadd_m(rd::<f32>(s, 0xC))));
            }
            j += 1;
        }
    }
}

use crate::bindings::automobile_is_in_air;
use crate::bindings::event_vehicle_on_fire_ctor;
use crate::bindings::event_vehicle_on_fire_dtor;
use crate::bindings::fx_set_vel_add;
use sa_core::bindings::fx_play;
use sa_core::bindings::random_float_in_range as random_float;
use sa_world::bindings::event_group_add;
use sa_world::bindings::fx_add_particle;
use sa_world::bindings::fx_create_system as fx_create_fx_system;
use sa_world::bindings::fx_kill;
use crate::bindings::get_engine_status as dm_get_engine_status;
use sa_world::bindings::get_event_global_group;
use crate::bindings::process_delayed_explosion;
use sa_core::bindings::general_random_int_in_range as random_i32;
use sa_world::bindings::add_explosion;
use sa_world::bindings::fx_prt_mult_ctor;
orig! {
    fn blow_up_car_virtual(v: GPtr<u8>, damager: GPtr<u8>, in_cutscene: u32) = thiscall vslot 0xA4 => unported;
}

/// Reloaded with `fild` as unsigned (+2^32 when negative).
fn step_ms() -> X87 {
    let t = crate::common::ftol32(x(TIME_STEP.get()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
    let v = crate::common::xi(t);
    if t < 0 {
        v.fadd_m(TWO_TO_THE_32.get())
    } else {
        v
    }
}

use sa_world::world::common::entity_pos;

fn is_rc(this: Vehicle) -> bool {
    matches!(this.model_index().read(), 0x1D0 | 0x1D1 | 0x1F5 | 0x1B9 | 0x234)
}

#[hook]
impl Automobile {
    /// Otherwise the burn timer is 0 and the fx is killed.
    #[hook(addr = 0x6A7090, conv = thiscall, name = "CAutomobile::ProcessCarOnFireAndExplode", this = "CAutomobile", expect = "6A FF 68 B8 7F 84 00",
           route = "L2", hazards = "stack-residue",
           recs = "driving",
           note = "the original stores the ftol step into its own explodeImmediately slot (the plane path reads the flag before that store)")]
    pub fn process_car_on_fire_and_explode(self, explode: u32) {
        let eng = dm_get_engine_status(self.ptr().byte_add(0x5A0).into()) as u8;
        let burning = !x(self.health().read()).fcom(x(250.0)).test_parity(0x05)
            && self.info().status().get() != 5
            && !self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING);
        if burning {
            let sub = self.sub_kind().read().into_raw() as u32;
            let mut kind = u32::from(self.fire_particle().bits().read() == 0 && sub != 4 && sub != 3);
            let mut player_check = false;
            if sub != 4 && sub != 3 {
                let burn = step_ms().fadd_m(self.burn_timer().read());
                self.burn_timer().write(f32_of(burn));
                if !burn.fcom(x(5000.0)).test_any(0x41) {
                    blow_up_car_virtual(self.into(), GPtr::<u8>::from(self.explosion_victim().read()), 0);
                }
            } else {
                if self.fire_particle_counter().read() == 0 {
                    let air = automobile_is_in_air(self.into());
                    self.fire_particle_counter().write(if air != 0 { 2 } else { 1 });
                }
                if explode as u8 != 0 {
                    blow_up_car_virtual(self.into(), GPtr::<u8>::from(self.explosion_victim().read()), 0);
                } else {
                    let rc = is_rc(self.into());
                    let step = if self.fire_particle_counter().read() == 1 || rc { step_ms() } else { step_ms().fmul_m(ONE_FIFTH.get()) };
                    self.burn_timer().write(f32_of(step.fadd_m(self.burn_timer().read())));
                    if !x(self.burn_timer().read()).fcom(x(5000.0)).test_any(0x41) {
                        blow_up_car_virtual(self.into(), GPtr::<u8>::from(self.explosion_victim().read()), 0);
                    } else {
                        let mut mult = [0u32; 8];
                        let mp = GPtr::from_raw(mult.as_mut_ptr()).cast::<u8>();
                        fx_prt_mult_ctor(mp, f32::from_bits(0), f32::from_bits(0), f32::from_bits(0), f32::from_bits(0x3ECC_CCCD), f32::from_bits(0x3F80_0000), f32::from_bits(0x3F80_0000), f32::from_bits(0x3E99_999A));
                        if rc {
                            if self.info().status().get() == 8 {
                                wr::<u32>(mp, 0xC, 0x3F00_0000);
                                wr::<u32>(mp, 0x10, 0x3DCC_CCCD);
                                wr::<u32>(mp, 0x18, 0x3DCC_CCCD);
                            } else {
                                wr::<u32>(mp, 0xC, 0x3E19_999A);
                                wr::<u32>(mp, 0x10, 0x3E99_999A);
                                wr::<u32>(mp, 0x18, 0x3E99_999A);
                            }
                        }
                        if FRAME_COUNTER.ptr().cast::<u8>().read() & 1 == 0 {
                            let p = entity_pos(self.into());
                            let mut pos = [rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8)];
                            let (v, z, o) = if rc { (0.5f32, 0.4f32, 0.7f32) } else { (1.5, 1.0, 2.0) };
                            let vx = f32_of(X87::from_f64_exact(random_float(-v, v).to_f64()));
                            let vy = f32_of(X87::from_f64_exact(random_float(-v, v).to_f64()));
                            let vz = f32_of(X87::from_f64_exact(random_float(0.0, z).to_f64()));
                            let mut vel = [vx, vy, vz];
                            pos[0] = f32_of(X87::from_f64_exact(random_float(-o, o).to_f64()).fadd_m(pos[0]));
                            pos[1] = f32_of(X87::from_f64_exact(random_float(-o, o).to_f64()).fadd_m(pos[1]));
                            fx_add_particle(
                                FX_SMOKE_HUGE.get(),
                                GPtr::from_raw(pos.as_mut_ptr()).cast(),
                                GPtr::from_raw(vel.as_mut_ptr()).cast(),
                                f32::from_bits(0).to_bits(),
                                mp,
                                f32::from_bits(0xBF80_0000).to_bits(),
                                f32::from_bits(0x3F99_999A),
                                f32::from_bits(0x3F19_999A),
                                0,
                            );
                        }
                    }
                    let st = self.info().status().get();
                    if st == 0 || st == 8 {
                        if self.fire_particle().bits().read() == 0 && !x(self.burn_timer().read()).fcom(x(2500.0)).test_any(0x41) {
                            kind = 2;
                        }
                    } else {
                        player_check = !is_rc(self.into()) && random_i32(0, 250) < 3;
                    }
                }
            }
            if player_check {
                let p = entity_pos(self.into());
                add_explosion(self.into(), GPtr::<u8>::from(self.explosion_victim().read()), 2, f32::from_bits(rd::<u32>(p, 0)), f32::from_bits(rd::<u32>(p, 4)), f32::from_bits(rd::<u32>(p, 8)), 0, 1, f32::from_bits(0xBF80_0000), 0);
            }
            if kind != 0 {
                let dummies = rd::<GPtr<u8>>(model_info(i32::from(self.model_index().read() as i16)), 0x5C);
                let mut pos = [rd::<u32>(dummies, 0x54), rd::<u32>(dummies, 0x58), rd::<u32>(dummies, 0x5C)];
                let rw = self.rw_object().read();
                if !rw.is_null() {
                    let mat = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
                    if !mat.is_null() {
                        let name = match kind {
                            1 => Some(0x0085_AA68),
                            2 => Some(0x0085_AA74),
                            _ => None,
                        };
                        if let Some(name) = name {
                            let fx = fx_create_fx_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(name as usize), GPtr::from_raw(pos.as_mut_ptr()).cast(), mat, 0);
                            self.fire_particle().write(fx);
                        }
                    }
                }
                let fx = self.fire_particle().read();
                if !fx.is_null() {
                    fx_play(fx);
                    let mut ev = [0u32; 8];
                    let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
                    event_vehicle_on_fire_ctor(evp, self.into());
                    event_group_add(get_event_global_group(), evp, 0);
                    event_vehicle_on_fire_dtor(evp);
                }
            }
            let fx = self.fire_particle().read();
            if !fx.is_null() {
                let k = 50.0f32;
                let mut v = [
                    f32_of(x(self.move_speed().x().read()).fmul_m(k)),
                    f32_of(x(self.move_speed().y().read()).fmul_m(k)),
                    f32_of(x(self.move_speed().z().read()).fmul_m(k)),
                ];
                fx_set_vel_add(fx, GPtr::from_raw(v.as_mut_ptr()).cast());
            }
        } else {
            self.burn_timer().write(0.0);
            let fx = self.fire_particle().read();
            if !fx.is_null() {
                fx_kill(fx);
                self.fire_particle().write(GPtr::NULL);
            }
        }
        if eng > 0xE1 && !x(self.health().read()).fcom(x(250.0)).test_any(0x41) {
            self.health().write(f32_of(x(self.health().read()).fsub_m(TWO.get())));
        }
        process_delayed_explosion(self.into());
    }
}

use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::get_water_level;
use sa_world::bindings::vector_ne;
use crate::bindings::bike_calculate_lean_matrix as calculate_lean_matrix;
use sa_world::bindings::matrix_copy_ctor;
use crate::views::BikeFlags;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::TIME_MS;
use sa_core::timer::TIME_STEP;
use sa_world::views::VehicleFlags;
use sa_world::world::common::CAM_ENTITY;
use sa_world::world::common::FX_SMOKE_HUGE;
use sa_world::views::AutoPilotCarCtrlFlags;

const EXHAUST_GUARD: usize = 0xC1_CDB8;
const EXHAUST_BACK: usize = 0xC1_CDB4;

/// As `fld 0; fcomp st(1); test ah, 0x41; jne`: v is kept unless `0 > v`.
fn clamp0(v: X87) -> f32 {
    if x(ZERO.get()).fcom(v).test_any(0x41) {
        f32_of(v)
    } else {
        0.0
    }
}

/// Velocity: below 0.05 forward speed `fwd * r` with a once-drawn `r = rand(-1.8, -0.9)` (static),
/// else `moveSpeed * 30` (x, y; z 0). One `rand`: emit only when `(2 * rand/32767 + 1) * (gas +
/// 1.1) > 2.5`. Colour multiplier (0.9, 0.9, 1.0, a1, 0.2, 1.0, a2) with `a1 = max(0.25 - |v|/2,
/// 0)`, `a2 = max(0.2 - |v|/2, 0)`.
#[hook(addr = 0x6DE240, conv = thiscall, name = "CVehicle::AddExhaustParticles", this = "CVehicle", expect = "64 A1 00 00 00 00",
       route = "L2", hazards = "none",
       recs = "driving",
       note = "two rand sites (0x6DE572, 0x6DE744); the colour multiplier is changed in place by in-water particles")]
pub fn vehicle_add_exhaust_particles(this: Vehicle) {
    if Entity::from(this).flags().read().contains(EntityFlags::OFFSCREEN) {
        return;
    }
    let m: MatrixLink = this.matrix().get();
    let p = if m.is_null() { this.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    let cm = CAM_ENTITY.get();
    let c = if cm.is_null() { GPtr::<u8>::from_addr(0xB6_F02C) } else { cm.byte_add(0x30) };
    let dz = x(rd::<f32>(c, 8)).fsub_m(rd::<f32>(p, 8));
    let dy = x(rd::<f32>(c, 4)).fsub_m(rd::<f32>(p, 4));
    let dx = x(rd::<f32>(c, 0)).fsub_m(rd::<f32>(p, 0));
    let d2 = dx.fmul(dx).fadd(dy.fmul(dy)).fadd(dz.fmul(dz));
    if !d2.fcom(x(256.0)).test_any(0x41) {
        return;
    }
    if !d2.fcom(x(64.0)).test_any(0x41) {
        let fc = FRAME_COUNTER.get();
        if (u32::from(rd::<u8>(this.ptr(), 0x22)).wrapping_add(fc)) & 1 == 0 {
            return;
        }
    }
    let mi = model_info(i32::from(this.model_index().read() as i16));
    let dummies = rd::<GPtr<u8>>(mi, 0x5C);
    let mut pos_l = [rd::<u32>(dummies, 0x48), rd::<u32>(dummies, 0x4C), rd::<u32>(dummies, 0x50)];
    let mut pos_r = [f32_of(x(f32::from_bits(pos_l[0])).fmul_m(MINUS_ONE.get())).to_bits(), pos_l[1], pos_l[2]];
    let mut mat = [0u32; 0x12];
    let mp = GPtr::from_raw(mat.as_mut_ptr()).cast::<u8>();
    matrix_copy_ctor(mp, m.into());
    let mut double = HandlingData::from(this.handling_data().read()).model_flags().read().contains(HandlingModelFlags::DOUBLE_EXHAUST);
    if (this.sub_kind().read().into_raw() as u32) == 9 {
        calculate_lean_matrix(Bike::from(this.ptr()));
        matrix_assign(mp, this.ptr().byte_add(0x5CC));
        let extra = this.extras().at(0).read();
        match this.model_index().read() {
            0x209 => double |= extra == 1 || extra == 2,
            0x20A => {
                if extra == 0 || extra == 1 {
                    let d = rd::<GPtr<u8>>(mi, 0x5C);
                    pos_r = [rd::<u32>(d, 0x84), rd::<u32>(d, 0x88), rd::<u32>(d, 0x8C)];
                }
            }
            0x245 => double |= extra == 2,
            _ => {}
        }
    }
    let mut world_r = [0u32; 3];
    let pl = GPtr::from_raw(pos_l.as_mut_ptr()).cast::<u8>();
    if vector_ne(pl, GPtr::from_raw(world_r.as_mut_ptr()).cast()) == 0 {
        matrix_dtor(mp);
        return;
    }
    let m: MatrixLink = this.matrix().get();
    let fwd_speed = x(m.forward().z().read())
        .fmul_m(this.move_speed().z().read())
        .fadd(x(m.forward().y().read()).fmul_m(this.move_speed().y().read()))
        .fadd(x(m.forward().x().read()).fmul_m(this.move_speed().x().read()));
    let mut vel = [0f32; 3];
    if !fwd_speed.fcom(x(0.05)).test_parity(0x05) {
        if g::<u32>(EXHAUST_GUARD).read() & 1 == 0 {
            g::<u32>(EXHAUST_GUARD).write(g::<u32>(EXHAUST_GUARD).read() | 1);
            let r = random_float(f32::from_bits(0xBFE6_6666), f32::from_bits(0xBF66_6666)).to_f64();
            g::<f32>(EXHAUST_BACK).write(f32_of(X87::from_f64_exact(r)));
        }
        let m: MatrixLink = this.matrix().get();
        vel[0] = f32_of(x(g::<f32>(EXHAUST_BACK).read()).fmul_m(m.forward().x().read()));
        vel[1] = f32_of(x(g::<f32>(EXHAUST_BACK).read()).fmul_m(m.forward().y().read()));
    } else {
        vel[0] = f32_of(x(this.move_speed().x().read()).fmul_m(THIRTY.get()));
        vel[1] = f32_of(x(this.move_speed().y().read()).fmul_m(THIRTY.get()));
    }
    let mut world_l = [0u32; 3];
    matrix_mul_vec(GPtr::from_raw(world_l.as_mut_ptr()).cast(), mp, pl);
    let mut level = 0f32;
    let lp = GPtr::from_raw(&mut level).cast::<u8>();
    let mut water_l = false;
    let mut water_r = false;
    if this.physical_flags().read().contains(PhysicalFlags::TOUCHING_WATER)
        && get_water_level(f32::from_bits(world_l[0]), f32::from_bits(world_l[1]), f32::from_bits(world_l[2]), lp, 1, GPtr::NULL) != 0
        && !x(level).fcom(x(f32::from_bits(world_l[2]))).c0()
    {
        water_l = true;
    }
    if double {
        let mut tmp = [0u32; 3];
        let r = matrix_mul_vec(GPtr::from_raw(tmp.as_mut_ptr()).cast(), mp, GPtr::from_raw(pos_r.as_mut_ptr()).cast());
        world_r = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
        if this.physical_flags().read().contains(PhysicalFlags::TOUCHING_WATER)
            && get_water_level(f32::from_bits(world_r[0]), f32::from_bits(world_r[1]), f32::from_bits(world_r[2]), lp, 1, GPtr::NULL) != 0
            && !x(level).fcom(x(f32::from_bits(world_r[2]))).c0()
        {
            water_r = true;
        }
    }
    let gas = this.gas_pedal().read();
    let r = xi(rand_at(0x6D_E572)).fmul_m(ONE_OVER_32767.get());
    let prod = r.fadd(r).fadd_m(ONE.get()).fmul(x(gas).fadd_m(ONE_AND_ONE_TENTH.get()));
    if prod.fcom(x(g::<f32>(0x8D_3680).read())).test_any(0x41) {
        matrix_dtor(mp);
        return;
    }
    let s = X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(this.ptr().byte_add(0x44)))).fmul_m(HALF.get());
    let a1 = clamp0(x(QUARTER.get()).fsub(s));
    let a2 = clamp0(s.fsubr_m(ONE_FIFTH.get()));
    let mut mult = [0u32; 8];
    let mlt = GPtr::from_raw(mult.as_mut_ptr()).cast::<u8>();
    fx_prt_mult_ctor(mlt, f32::from_bits(0x3F66_6666), f32::from_bits(0x3F66_6666), f32::from_bits(0x3F80_0000), f32::from_bits(a1.to_bits()), f32::from_bits(0x3E4C_CCCD), f32::from_bits(0x3F80_0000), f32::from_bits(a2.to_bits()));
    let wl = GPtr::from_raw(world_l.as_mut_ptr()).cast::<u8>();
    let wrp = GPtr::from_raw(world_r.as_mut_ptr()).cast::<u8>();
    let vp = GPtr::from_raw(vel.as_mut_ptr()).cast::<u8>();
    let emit = |pos: GPtr<u8>, in_water: bool| {
        let bright = this.contact_surface_brightness().read().to_bits();
        if in_water {
            wr::<f32>(mlt, 0xC, f32_of(x(a1).fmul_m(HALF.get())));
            wr::<u32>(mlt, 0x10, 0x3F19_999A);
            fx_add_particle(g::<GPtr<u8>>(0xA9_AE08).read(), pos, vp, f32::from_bits(0).to_bits(), mlt, f32::from_bits(0xBF80_0000).to_bits(), f32::from_bits(bright), f32::from_bits(0x3F19_999A), 0);
        } else {
            fx_add_particle(SYS_SMOKE.get(), pos, vp, f32::from_bits(0).to_bits(), mlt, f32::from_bits(0xBF80_0000).to_bits(), f32::from_bits(bright), f32::from_bits(0x3F19_999A), 0);
        }
    };
    for _ in 0..2 {
        emit(wl, water_l);
        if double {
            emit(wrp, water_r);
        }
        if !x(this.gas_pedal().read()).fcom(x(g::<f32>(0x8D_367C).read())).test_any(0x41) && this.current_gear().read() < 3 {
            if rand_at(0x6D_E744) & 1 != 0 {
                emit(wl, water_l);
            } else if double {
                emit(wrp, water_r);
            }
        }
    }
    matrix_dtor(mp);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_BIKE_CONSTRUCTOR,
    HOOK_BIKE_SETUP_SUSPENSION_LINES,
    HOOK_AUTOMOBILE_PROCESS_CAR_ON_FIRE_AND_EXPLODE,
    HOOK_VEHICLE_ADD_EXHAUST_PARTICLES,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
