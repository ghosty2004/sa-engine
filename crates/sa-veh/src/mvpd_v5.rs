//! `CAutomobile` water handling. Ported from the 1.0
//! US bytes; gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::views::{HandlingData, HandlingModelFlags};
use crate::rdata::{ZERO_POINT_000008000001, ONE_AND_ONE_TWENTIETH, ZERO_POINT_0064000003, ONE_OVER_125};
use sa_core::rdata::{EIGHT, HALF, MINUS_TWO, ONE, ONE_AND_A_HALF, ONE_HUNDREDTH, ONE_FIFTIETH, ONE_TWENTIETH};
use sa_core::views::{MatrixLink};
use sa_world::views::{Ped};
use crate::views::{BikeFlags};
use sa_core::view::View;
use crate::views::{Automobile, Bike};
use sa_core::views::{PhysicalFlags};
use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, g, model_info, rand_at, rd, wr, x};

use sa_core::bindings::get_ambient_blue_obj;
use sa_core::bindings::get_ambient_green_obj;
use sa_core::bindings::get_ambient_red_obj;
use sa_core::bindings::vector_magnitude;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::buoyancy_process;
use sa_world::bindings::damage_calc_compute_damage_response;
use sa_world::bindings::damage_calc_ctor;
use sa_world::bindings::damage_calc_dtor;
use sa_world::bindings::event_damage_affects_ped;
use sa_world::bindings::event_damage_ctor;
use sa_world::bindings::event_damage_dtor;
use sa_world::bindings::event_group_add;
use sa_world::bindings::kob_ctor;
use crate::bindings::kob_dtor;
use sa_world::bindings::player_handle_breath;
use sa_world::bindings::surface_is_water;
use sa_world::bindings::vec_mul_assign as vector_mul_assign;
use sa_world::bindings::vector_div;
use sa_core::bindings::vector_normalise as normalise;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::bindings::physical_get_speed as get_speed;
orig! {
    fn blow_up_car_virtual(v: GPtr<u8>, damager: GPtr<u8>, in_cutscene: u32) = thiscall vslot 0xA4 => unported;
}


use sa_math::fpu::lt;

use sa_math::fpu::gt;
use crate::views::AutomobileFlags;

fn all_extended(this: GPtr<u8>) -> bool {
    (0..4).all(|k| !x(rd::<f32>(this, 0x7D4 + 4 * k)).fcom(x(ONE.get())).test_parity(0x44))
}

fn occupant(this: GPtr<u8>, ped: Ped, is_driver: bool) {
    let automobile = Automobile::from(this);
    ped.physical_flags().write(PhysicalFlags::from_bits_retain(ped.physical_flags().read().bits() | 0x800_0000));
    if ped_is_player(ped.into()) == 0 && automobile.automobile_flags().read().contains(AutomobileFlags::WATER_TIGHT) {
        return;
    }
    let group = |p: GPtr<u8>| rd::<GPtr<u8>>(p, 0x47C).byte_add(0x68);
    if automobile.sub_kind().raw().read() as u32 == 2 && all_extended(this) {
        let mut v = CVector::new(
            f32_of(x(automobile.move_speed().x().read()).fchs()),
            f32_of(x(automobile.move_speed().y().read()).fchs()),
            f32_of(x(automobile.move_speed().z().read()).fchs()),
        );
        normalise(GPtr::<sa_math::vector::CVector>::cast::<[f32;3]>(GPtr::from_raw(&mut v)));
        let f = f32_of(X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44)))).fmul_m(automobile.mass().read()));
        let mut ev = [0u32; 0x20];
        let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
        kob_ctor(evp, this, this.byte_add(0x44), GPtr::from_raw(&mut v).cast(), f.to_bits(), f32::from_bits(0), 0x35, 0, 0, GPtr::NULL, 0, 0);
        event_group_add(group(ped.into()), evp, 0);
        if ped_is_player(ped.into()) != 0 {
            player_handle_breath(ped.into(), 1, 0x3F80_0000);
        }
        if is_driver {
            automobile.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
        }
        kob_dtor(evp);
        return;
    }
    drown_occupant(this, ped.into());
}

pub(crate) fn drown_occupant(this: GPtr<u8>, ped: GPtr<u8>) {
    if ped_is_player(ped) != 0 {
        player_handle_breath(ped, 1, 0x3F80_0000);
        return;
    }
    ped_damage_event(this, ped, TIME_STEP.get().to_bits(), 0x35, 0, 1, || {});
}

pub(crate) fn ped_damage_event(src: GPtr<u8>, ped: GPtr<u8>, damage: u32, weapon: u32, dir: u32, b: u32, then: impl FnOnce()) {
    let group = |p: GPtr<u8>| rd::<GPtr<u8>>(p, 0x47C).byte_add(0x68);
    let mut calc = [0u32; 8];
    let cp = GPtr::from_raw(calc.as_mut_ptr()).cast::<u8>();
    damage_calc_ctor(cp, src.addr() as u32, damage, weapon, 3, 0);
    let mut ev = [0u32; 0x20];
    let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
    event_damage_ctor(evp, src, TIME_MS.get(), weapon, 3, dir, 0, b);
    if event_damage_affects_ped(evp, ped) != 0 {
        damage_calc_compute_damage_response(cp, ped, evp.byte_add(0x38), 1);
    } else {
        wr::<u8>(evp, 0x42, 1);
    }
    event_group_add(group(ped), evp, 0);
    then();
    event_damage_dtor(evp);
    damage_calc_dtor(cp);
}

fn clear_in_water(this: GPtr<u8>) {
    let automobile = Automobile::from(this);
    automobile.physical_flags().update(|f| f - PhysicalFlags::SUBMERGED_IN_WATER);
    automobile.vehicle_flags().byte_remove(VehicleFlags::IS_DROWNING);
}

#[hook]
impl Automobile {
    /// Not in water: helicopter-boats with imm < 3 and up.z > -0.5 (or imm < 0.6), a player car on
    /// water (cheat / Vortex) upright and not drowning, or `imm < 0.6`, or `0.6 < imm < 1` with no
    /// wheel fully extended.
    #[hook(addr = 0x6A8C00, conv = thiscall, name = "CAutomobile::ProcessBuoyancy", this = "CAutomobile", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving",
           note = "pow through orig::x87_binary(0x822130); rand site 0x6A8C3B (value dropped); epilogue through the protection fragment 0x408C75; event objects on the Rust stack")]
    pub fn process_buoyancy(self) {
        get_ambient_red_obj();
        get_ambient_green_obj();
        get_ambient_blue_obj();
        rand_at(0x6A_8C3B);
        let mut centre = CVector::default();
        let mut force = CVector::default();
        let ok = buoyancy_process(
            GPtr::from_addr(0xC1_C890),
            self.into(),
            f32::from_bits(self.buoyancy_constant().read().to_bits()),
            GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut centre).cast()),
            GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut force).cast()),
        );
        if ok == 0 {
            self.vehicle_flags().byte_remove(VehicleFlags::IS_DROWNING);
            self.physical_flags().update(|f| f.difference(PhysicalFlags::SUBMERGED_IN_WATER | PhysicalFlags::TOUCHING_WATER));
            self.buoyancy_constant().write(f32::from_bits(rd::<u32>(Vehicle::from(self).handling_data().read(), 0x24)));
            for i in 0..4isize {
                if !lt(x(rd::<f32>(self.ptr(), 0x7D4 + 4 * i)), x(ONE.get())) {
                    continue;
                }
                let cpt = self.ptr().byte_add(0x724 + 0x2C * i);
                if surface_is_water(GPtr::from_addr(0xB7_9538), u32::from(rd::<u8>(cpt, 0x23))) == 0 {
                    continue;
                }
                let m: MatrixLink = self.matrix().get();
                let pos = if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
                let k = f32::from_bits(0x3E99_999A);
                let ux = x(m.up().x().read()).fmul_m(k);
                let uy = x(m.up().y().read()).fmul_m(k);
                let uz = f32_of(x(m.up().z().read()).fmul_m(k));
                let px = f32_of(ux.fadd_m(rd::<f32>(cpt, 0)));
                let py = uy.fadd_m(rd::<f32>(cpt, 4));
                let pz = x(uz).fadd_m(rd::<f32>(cpt, 8));
                let p = CVector::new(
                    f32_of(x(px).fsub_m(rd::<f32>(pos, 0))),
                    f32_of(py.fsub_m(rd::<f32>(pos, 4))),
                    f32_of(pz.fsub_m(rd::<f32>(pos, 8))),
                );
                let mut out = CVector::default();
                get_speed(self.into(), GPtr::from_raw(&mut out), p);
            }
            return;
        }
        if (self.sub_kind().read().into_raw() as u32) == 4 && lt(x(self.move_speed().z().read()), x(-1.0)) {
            blow_up_car_virtual(self.into(), self.into(), 0);
        }
        let fl = self.physical_flags().read().bits() | 0x800_0000;
        self.physical_flags().write(PhysicalFlags::from_bits_retain(fl));
        let ts = TIME_STEP.get();
        let t = if x(ONE_HUNDREDTH.get()).fcom(x(ts)).test_any(0x41) { x(ts) } else { x(ONE_HUNDREDTH.get()) };
        let mut imm = f32_of(t.fmul_m(self.mass().read()).fmul_m(ONE_OVER_125.get()).fdivr_m(force.z));
        let lim = x(self.mass().read()).fmul_m(ONE_OVER_125.get());
        if gt(lim, x(self.buoyancy_constant().read())) {
            imm = f32_of(lim.fdiv_m(self.buoyancy_constant().read()).fmul_m(imm).fmul_m(ONE_AND_ONE_TWENTIETH.get()));
        }
        if fl & 1 != 0 {
            imm = f32_of(x(imm).fmul_m(ONE_AND_A_HALF.get()));
        }
        let k = x(imm).fmul_m(ONE_TWENTIETH.get()).fsubr_m(ONE.get());
        let damp = if x(HALF.get()).fcom(k).test_any(0x41) { f32_of(k) } else { 0.5 };
        let p = f32_of(X87::from_f64_exact(sa_core::orig::x87_binary(0x82_2130, x(damp).to_f64(), x(ts).to_f64())));
        let model = self.model_index().read();
        let upright_vortex = model == 0x21B
            && gt(x(rd::<f32>(self.matrix().get().into(), 0x28)), x(f32::from_bits(0x3E99_999A)))
            && !self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING);
        if !upright_vortex {
            for off in [0x44, 0x48, 0x4C, 0x50, 0x54, 0x58] {
                wr::<f32>(self.ptr(), off, f32_of(x(p).fmul_m(rd::<f32>(self.ptr(), off))));
            }
        }
        let heli_boat = |m: u16| m == 0x1BF || m == 0x1A1;
        let mut floating = false;
        if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::IS_HELI) && gt(x(self.wheel_speed().at(1).read()), x(0.15)) {
            if heli_boat(model) {
                floating = gt(x(imm), x(3.0));
            } else {
                let t8 = x(imm).fmul_m(EIGHT.get());
                let c = if x(ONE.get()).fcom(t8).test_any(0x41) { f32_of(t8) } else { 1.0 };
                let mut tmp = [
                    f32_of(x(force.x).fmul_m(MINUS_TWO.get())),
                    f32_of(x(force.y).fmul_m(MINUS_TWO.get())),
                    f32_of(x(force.z).fmul_m(MINUS_TWO.get())),
                ];
                let mut out = [0f32; 3];
                let r = vector_div(GPtr::from_raw(out.as_mut_ptr()).cast(), GPtr::from_raw(tmp.as_mut_ptr()).cast(), c);
                apply_move_force(self.into(), CVector::new(rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)));
                vector_mul_assign(self.ptr().byte_add(0x50), p);
                if !gt(x(imm), x(f32::from_bits(0x3F66_6666))) {
                    return;
                }
                floating = true;
            }
            if floating {
                self.wheel_speed().at(1).write(0.0);
            }
        }
        self.physical_flags().update(|f| f | PhysicalFlags::TOUCHING_WATER);
        apply_move_force(self.into(), force);
        apply_turn_force(self.into(), force, centre);
        let model = self.model_index().read();
        if heli_boat(model) && lt(x(imm), x(3.0)) {
            let upz = x(rd::<f32>(self.matrix().get().into(), 0x28));
            if gt(upz, x(-0.5)) || lt(x(imm), x(f32::from_bits(0x3F19_999A))) {
                clear_in_water(self.into());
                return;
            }
        }
        if (g::<u8>(0x96_9152).read() != 0 || model == 0x21B)
            && self.info().status().get() == 0
            && gt(x(rd::<f32>(self.matrix().get().into(), 0x28)), x(f32::from_bits(0x3E99_999A)))
            && !self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING)
        {
            clear_in_water(self.into());
            return;
        }
        if !floating && lt(x(imm), x(ONE.get())) {
            if !gt(x(imm), x(f32::from_bits(0x3F19_999A))) {
                clear_in_water(self.into());
                return;
            }
            let any_full = (0..4).any(|k| !x(rd::<f32>(self.ptr(), 0x7D4 + 4 * k)).fcom(x(ONE.get())).test_parity(0x44));
            if !any_full {
                clear_in_water(self.into());
                return;
            }
        }
        self.vehicle_flags().byte_insert(VehicleFlags::IS_DROWNING);
        self.physical_flags().update(|f| f | PhysicalFlags::SUBMERGED_IN_WATER);
        if lt(x(self.move_speed().z().read()), x(f32::from_bits(0xBDCC_CCCD))) {
            self.move_speed().z().write(f32::from_bits(0xBDCC_CCCD));
        }
        let mass = self.mass().read();
        if lt(x(mass).fmul_m(ZERO_POINT_0064000003.get()), x(self.buoyancy_constant().read())) {
            self.buoyancy_constant().write(f32_of(x(mass).fmul_m(ZERO_POINT_000008000001.get()).fsubr_m(self.buoyancy_constant().read())));
        }
        if lt(x(self.buoyancy_constant().read()), x(self.mass().read()).fmul_m(ONE_OVER_125.get())) {
            self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
        }
        let driver: Ped = self.driver().get();
        if !driver.is_null() {
            occupant(self.into(), driver, true);
        }
        let mut i = 0u32;
        while i < u32::from(self.max_passengers().read()) {
            let p = rd::<GPtr<u8>>(self.ptr(), 0x464 + 4 * i as isize);
            if !p.is_null() {
                occupant(self.into(), p.into(), false);
            }
            i += 1;
        }
    }
}

use crate::bindings::do_drive_by_shootings;
use crate::bindings::do_soft_ground_resistance;
use crate::bindings::process_wheel_rotation;
use sa_core::bindings::find_player_ped;
use sa_input::bindings::get_pad;
use sa_world::bindings::prune_references;
use sa_pop::bindings::car_gun_just_down;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::vector_scale;
use crate::bindings::activate_bomb;
use crate::bindings::calculate_gear_for_simple_car;
use sa_pop::bindings::steer_ai_car_with_physics;
use sa_pop::bindings::update_car_ai;
use sa_pop::bindings::update_car_on_rails;
use sa_world::bindings::physical_process_control;
use sa_core::pools::PLAYER0_PED;
use sa_core::timer::TIME_MS;
use sa_world::views::VehicleFlags;
use sa_core::timer::TIME_STEP;
use sa_world::views::AutoPilotCarCtrlFlags;
orig! {
    fn process_control_inputs_virtual(v: GPtr<u8>, pad: u32) = thiscall vslot 0x60 => unported;
    fn play_car_horn_virtual(v: GPtr<u8>) = thiscall vslot 0xD8 => unported;
}

#[hook]
impl Bike {
    /// All player paths end with the bomb (`GetPad(0)->CarGunJustDown()` → `ActivateBomb`) and
    /// return true. Simple (1): flags += 2.
    #[hook(addr = 0x6BC930, conv = thiscall, name = "CBike::ProcessAI", this = "CBike", expect = "83 EC 30 53 55 56 8B F1",
           route = "L2", hazards = "stack-residue",
           recs = "driving",
           note = "the original keeps the wheelie torque / the time step in its own flags-pointer argument slot (it holds the pointer in ebx)")]
    pub fn process_ai(self, flags: GPtr<u32>) -> u8 {
        let mi = model_info(i32::from(self.model_index().read() as i16));
        self.auto_pilot().car_ctrl_flags().write(AutoPilotCarCtrlFlags::from_bits_retain(self.auto_pilot().car_ctrl_flags().read().bits() & 0xFC));
        let idx = self.auto_pilot().vehicle_recording_id().read();
        if idx >= 0 && g::<u8>((0x97_D6C0 + idx as i32) as usize).read() == 0 {
            flags.write(flags.read().wrapping_add(2));
            return 0;
        }
        let add2 = || flags.write(flags.read().wrapping_add(2));
        match self.info().status().get() {
            0 => {
                add2();
                self.bike_flags().update(|f| f.difference(BikeFlags::GETTING_PICKED_UP));
                let w = rd::<i32>(find_player_ped(-1), 0x530);
                let w2 = if w == 0x3D { w } else { rd::<i32>(find_player_ped(-1), 0x530) };
                if w != 0x3D && w2 != 0x3A {
                    player_ai(self.into(), flags);
                }
                if (car_gun_just_down(get_pad(0)) as u32) as u16 != 0 {
                    activate_bomb(self.into());
                }
                1
            }
            1 => {
                add2();
                1
            }
            2 => {
                update_car_ai(self.into());
                physical_process_control(self.into());
                update_car_on_rails(self.into());
                let speed = f32_of(x(self.auto_pilot().speed().read()).fmul_m(ONE_FIFTIETH.get()));
                let old = self.num_drive_wheels_on_ground().read();
                self.num_drive_wheels_on_ground_last_frame().write(old);
                self.no_of_contact_wheels().write(2);
                self.num_drive_wheels_on_ground().write(2);
                calculate_gear_for_simple_car(Vehicle::from(self).handling_data().read().byte_add(0x2C), speed, self.ptr().byte_add(0x4B4));
                for (k, off) in [(0x40, 0x750), (0x44, 0x754)] {
                    let ts = TIME_STEP.get();
                    let r = f32_of(x(rd::<f32>(mi, k)).fmul_m(HALF.get()));
                    let fwd = GPtr::<u8>::from(self.matrix().read()).byte_add(0x10);
                    let w = X87::from_f64_exact(process_wheel_rotation(self.into(), 0, fwd, self.ptr().byte_add(0x44), r));
                    wr::<f32>(self.ptr(), off, f32_of(w.fmul_m(ts).fadd_m(rd::<f32>(self.ptr(), off))));
                }
                if self.auto_pilot().car_ctrl_flags().read().bits() & 3 != 0 {
                    play_car_horn_virtual(self.into());
                }
                let t = self.horn_counter().read();
                if t > 0 {
                    self.horn_counter().write(t - 1);
                }
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                self.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
                1
            }
            3 | 12 => {
                update_car_ai(self.into());
                steer_ai_car_with_physics(self.into());
                if self.auto_pilot().car_ctrl_flags().read().bits() & 3 != 0 {
                    play_car_horn_virtual(self.into());
                }
                add2();
                let b614 = self.bike_flags().read().bits() & 0x7F;
                self.bike_flags().write(BikeFlags::from_bits_retain(b614));
                if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED) {
                    self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(1.0);
                } else {
                    self.bike_flags().write(BikeFlags::from_bits_retain(b614 & 0xF7));
                }
                1
            }
            4 => {
                self.brake_pedal().write(0.0);
                let still = !X87::from_f64_exact(vector_magnitude_sqr(self.ptr().byte_add(0x44)).to_f64()).fcom(x(0.01)).test_parity(0x05);
                let hb = if still || self.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND) { rd::<u8>(self.ptr(), 0x428) | 0x20 } else { rd::<u8>(self.ptr(), 0x428) & 0xDF };
                wr::<u8>(self.ptr(), 0x428, hb);
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                let occupied = self.driver().bits().read() != 0 || self.passengers().at(0).bits().read() != 0 || self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED);
                if occupied && !self.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND) {
                    add2();
                }
                self.ride_anim_data().anim_lean_left().write(0.0);
                self.ride_anim_data().anim_lean_fwd().write(0.0);
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED) {
                    self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(1.0);
                }
                1
            }
            9 => {
                if !X87::from_f64_exact(vector_magnitude_sqr(self.ptr().byte_add(0x44)).to_f64()).fcom(x(0.01)).test_parity(0x05) {
                    self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
                    self.brake_pedal().write(1.0);
                } else {
                    self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
                    self.brake_pedal().write(0.0);
                }
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                add2();
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                1
            }
            5 => {
                let hb = rd::<u8>(self.ptr(), 0x428) | 0x20;
                let b614 = self.bike_flags().read().bits() & 0x7F;
                self.brake_pedal().write(f32::from_bits(0x3D4C_CCCD));
                wr::<u8>(self.ptr(), 0x428, hb);
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                self.bike_flags().write(BikeFlags::from_bits_retain(b614));
                self.ride_anim_data().anim_lean_left().write(0.0);
                self.ride_anim_data().anim_lean_fwd().write(0.0);
                1
            }
            _ => 1,
        }
    }
}

fn player_ai(this: GPtr<u8>, flags: GPtr<u32>) {
    let driver = rd::<GPtr<u8>>(this, 0x460);
    if !driver.is_null() {
        if PLAYER0_PED.get() == driver {
            process_control_inputs_virtual(this, 0);
        } else if g::<GPtr<u8>>(0xB7_CF28).read() == driver {
            process_control_inputs_virtual(this, 1);
        }
    }
    let h = rd::<GPtr<u8>>(this, 0x384);
    let bh = rd::<GPtr<u8>>(this, 0x63C);
    let lean = rd::<f32>(this, 0x650);
    let back = !x(lean).fcom(x(0.0)).test_parity(0x05);
    let (lean_k, ctl_off, torque_k) = if back { (0xC, 0x49C, 0x10) } else { (4, 0x4A0, 8) };
    wr::<f32>(this, 0xA8, f32_of(x(rd::<f32>(bh, lean_k)).fmul_m(lean).fadd_m(HandlingData::from(h).centre_of_mass().y().read())));
    let skip_check = if back {
        x(rd::<f32>(this, 0x4A0)).fcom(x(0.0)).test_parity(0x44) || rd::<u8>(this, 0x428) & 0x20 != 0
    } else {
        !lt(x(rd::<f32>(this, 0x4A0)), x(0.0))
    };
    if !(skip_check && rd::<u8>(this, 0x804) != 0) {
        let tenth = f32::from_bits(0x3DCC_CCCD);
        let m = f32_of(X87::from_f64_exact(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44)))));
        let mn = f32_of(X87::from_f64_exact(min_f(tenth.to_bits(), m.to_bits()).to_f64()));
        let ctl = rd::<f32>(this, ctl_off);
        let r = f32_of(x(mn).fdiv_m(tenth));
        let g2 = X87::from_f64_exact(max_f(r, ctl).to_f64()).fadd_m(rd::<f32>(this, ctl_off));
        let a = x(rd::<f32>(bh, torque_k)).fmul_m(rd::<f32>(this, 0x90)).fmul_m(rd::<f32>(this, 0x650)).fmul_m(mn);
        let k = f32_of(g2.fmul(a).fmul_m(HALF.get()));
        let torque = f32_of(X87::from_f64_exact(get_fat_and_muscle_modifier(11)).fmul_m(k));
        let mat = rd::<GPtr<u8>>(this, 0x14);
        let mut point = [0f32; 3];
        let pp = GPtr::from_raw(point.as_mut_ptr()).cast::<u8>();
        vector_add(pp, this.byte_add(0xA4), mat.byte_add(0x10));
        let s = f32_of(x(TIME_STEP.get()).fmul_m(torque).fchs());
        let mut force = [0f32; 3];
        let fp = GPtr::from_raw(force.as_mut_ptr()).cast::<u8>();
        vector_scale(fp, s, mat.byte_add(0x20));
        apply_turn_force(
            this,
            CVector::new(rd::<f32>(fp, 0), rd::<f32>(fp, 4), rd::<f32>(fp, 8)),
            CVector::new(rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)),
        );
    }
    prune_references(this.into());
    if rd::<u8>(this, 0x36) & 0xF8 == 0 {
        do_drive_by_shootings(this);
    }
    do_soft_ground_resistance(this, flags);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_PROCESS_BUOYANCY,
    HOOK_BIKE_PROCESS_AI,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
