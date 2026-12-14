//! `CAutomobile::ProcessControl`, the per-frame driver of every
//! four-wheeled vehicle (and of the heli / plane / quad / monster truck / trailer subclasses, which
//! call it). Ported from the 1.0 US bytes block by block, x87 arithmetic through `sa_math::x87::X87`;
//! gta-reversed served as a structural guide only. Where they differ, the bytes win (noted inline).

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::views::PhysicalFlags;
use crate::rdata::{FIVE_THOUSAND, FOUR_HUNDRED_THOUSAND, MINUS_ONE_OVER_125, TWENTY_THOUSAND};
use sa_core::rdata::{PI_OVER_180, FORTY, HALF, ONE, HUNDRED, ONE_OVER_32767, ONE_AND_ONE_FIFTH, ONE_AND_THREE_TENTHS, ONE_AND_TWO_FIFTHS, THOUSAND, QUARTER, ONE_FIFTIETH, ONE_TENTH};
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use crate::views::AutomobileFlags;
use sa_core::view::View;
use crate::views::Automobile;
use sa_core::views::{Entity, EntityFlags};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::{find_player_ped, find_player_vehicle};

use crate::common::{ftol32, g, rand_at, rd, wr, x, xi};

use crate::bindings::audio_service;
use crate::bindings::automobile_is_in_air as is_in_air;
use crate::bindings::calculate_drive_acceleration;
use sa_pop::bindings::get_boat_pointer;
use crate::bindings::get_car_gun_left_right;
use sa_world::bindings::get_wheel_status;
use crate::bindings::process_car_alarm;
use crate::bindings::process_siren_and_horn;
use crate::bindings::reset_player_breath;
use crate::bindings::update_clump_alpha;
use sa_input::bindings::get_pad;
use sa_pop::bindings::car_gun_just_down;
use sa_pop::bindings::get_car_gun_up_down;
use sa_pop::bindings::scan_for_ped_danger;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::fx_kill;
use sa_world::bindings::garages_trigger_message;
use sa_world::bindings::get_adhesive_limit;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::get_roughness;
use sa_world::bindings::get_skidmark_type;
use sa_world::bindings::nitrous_control;
use sa_world::bindings::pad_start_shake as start_shake;
use sa_world::bindings::physical_process_control;
use sa_world::bindings::vector_magnitude_sqr;
use crate::bindings::area_check_stub;
use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
use sa_world::bindings::entity_register_reference as register_reference;
use sa_world::bindings::vector_sub;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::physical_add_to_moving_list as add_to_moving_list;
use sa_world::bindings::remove_from_moving_list;
use sa_world::bindings::skip_physics;
use sa_world::bindings::update_moving_collision;
use crate::bindings::uses_siren;
use crate::bindings::vehicle_is_upside_down as is_upside_down;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::bindings::physical_get_speed as get_speed;
use crate::bindings::process_car_wheel_pair;
use sa_core::game::G_HANDLING_DATA_MGR;
use sa_world::globals::FORCE_PROCESS_CONTROL;
orig! {
    fn process_auto_bus_doors(v: GPtr<u8>) = thiscall 0x6A38A0 => unported;
    fn update_passenger_list(v: GPtr<u8>) = thiscall 0x6D29E0 => crate::vehicle2::update_passenger_list;
    fn can_ped_enter_car(v: GPtr<u8>) -> u8 = thiscall 0x6D1E80 => unported;
    fn v_process_ai(v: GPtr<u8>, flags: GPtr<u32>) -> u8 = thiscall vslot 0x108 => unported;
    fn v_vehicle_damage(v: GPtr<u8>, dmg: u32, comp: u32, e: u32, p: u32, d: u32, weapon: u32) = thiscall vslot 0xE0 => unported;
    fn v_process_control_collision_check(v: GPtr<u8>, apply: u32) = thiscall vslot 0x5C => unported;
    fn v_process_flying_car_stuff(v: GPtr<u8>) = thiscall vslot 0x110 => unported;
    fn v_process_suspension(v: GPtr<u8>) = thiscall vslot 0x118 => unported;
    fn v_break_tow_link(v: GPtr<u8>) -> u8 = thiscall vslot 0xF8 => unported;
    fn fire_truck_control(v: GPtr<u8>, fire: u32) = thiscall 0x729B60 => unported;
    fn hydraulic_control(v: GPtr<u8>) = thiscall 0x6A07A0 => crate::views::Automobile::hydraulic_control_port;
    fn boost_jump_control(v: GPtr<u8>) = thiscall 0x6A3A60 => unported;
    fn tow_truck_control(v: GPtr<u8>) = thiscall 0x6A40F0 => crate::views::Automobile::tow_truck_control_port;
    fn tank_control(v: GPtr<u8>) = thiscall 0x6AE850 => crate::views::Automobile::tank_control_port;
    pub(crate) fn process_boat_control(v: GPtr<u8>, h: GPtr<u8>, res: GPtr<u8>, hit_wall: u32, post_collision: u32) = thiscall 0x6DBCE0 => crate::boat_physics::process_boat_control;
    fn process_buoyancy(v: GPtr<u8>) = thiscall 0x6A8C00 => crate::views::Automobile::process_buoyancy_port;
    fn process_car_on_fire_and_explode(v: GPtr<u8>, explode: u32) = thiscall 0x6A7090 => crate::views::Automobile::process_car_on_fire_and_explode_port;
    fn make_way_for_car_with_siren(v: GPtr<u8>) = cdecl 0x41D660 => sa_pop::carctrl4::make_way_for_car_with_siren;
    pub fn update_tractor_link(v: GPtr<u8>, a: u32, b: u32) = thiscall 0x6E0050 => crate::vehicle_tow_link::update_tractor_link;
    pub fn update_trailer_link(v: GPtr<u8>, a: u32, b: u32) = thiscall 0x6DFC50 => crate::vehicle_tow_link::update_trailer_link;
    fn process_harvester(v: GPtr<u8>) = thiscall 0x6A9680 => unported;
}

const TIME_STEP: usize = 0xB7_CB5C;
const SURFACE_INFOS: usize = 0xB7_9538;
const CHEAT_PERFECT_HANDLING: usize = 0x96_914C;
const CHEAT_CARS_ON_WATER: usize = 0x96_9152;
const CHEAT_ALL_CARS_NITRO: usize = 0x96_9165;
const CHEAT_ALL_TAXIS_NITRO: usize = 0x96_918B;

use sa_core::field::ldx as ld;

/// The vector at `p + off`.
fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

fn st(p: GPtr<u8>, off: isize, v: X87) {
    wr::<f32>(p, off, v.to_f32());
}

use sa_math::fpu::xc as c;

use sa_core::field::gx as gf;

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

use sa_math::fpu::fcom_ne as ne;
use sa_math::fpu::fcom_c0 as lt;
/// Of the vector at `p + off`, register operands (the inlined `SquaredMagnitude`).
fn sq3(p: GPtr<u8>, off: isize) -> X87 {
    let (vx, vy, vz) = (ld(p, off), ld(p, off + 4), ld(p, off + 8));
    vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz))
}

use sa_world::world::common::entity_pos as pos_ptr;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::TIME_MS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_world::world::common::CAM_ENTITY;
use sa_world::views::Vehicle;

fn status(this: Automobile) -> u8 {
    this.info().status().get()
}

fn any_nonzero3(p: GPtr<u8>, off: isize) -> bool {
    (0..3).any(|k| ne(ld(p, off + 4 * k), X87::zero()))
}

/// The cheat-and-water wheel test the original inlines twice: some wheel with `comp[i] < 1.0`
/// (compression at `comp_off`) stands on surface 0x27 (shallow water).
fn wheel_on_shallow_water(this: GPtr<u8>, comp_off: isize) -> bool {
    let automobile = Automobile::from(this);
    (0..4)
        .any(|i| !ge(ld(this, comp_off + 4 * i), c(0x3F80_0000)) && automobile.wheel_col_point().at(i as usize).surface_type_b().read() == 0x27)
}

#[hook]
impl Automobile {
    /// Kept from the bytes: the special hydraulic data is indexed with `+0x48B` without a -1 check;
    /// the shake frequency is `((speed / mass) * shake) * 400000 + 100` (gta-reversed reorders it);
    /// the steer-limit colpoint has only its two surface bytes written (the rest is the Rust zero).
    #[hook(addr = 0x6b1880, conv = thiscall, name = "CAutomobile::ProcessControl", this = "CAutomobile",
           expect = "81 EC D8 00 00 00 53 55",
           route = "split", hazards = "x87-transcendental,heap-writes,uninit-locals",
           recs = "driving,car-ai,grove-walk",
           note = "rand site 0x6B367E; _CIasin/_CIpow through orig::x87_unary/x87_binary; the bool dword arguments the original builds from stack residue (ProcessBoatControl's two flags, CalculateDriveAcceleration's cheat, StartShake's frequency, ProcessCarOnFireAndExplode's flag) are passed zero-extended; the steer-limit CColPoint is zeroed apart from its surface bytes")]
    pub fn process_control(self) {
        // La0: the extra handling flags ProcessAI receives by reference
        let mut extra: u32 = u32::from(self.vehicle_flags2().byte_intersects(VehicleFlags2::USE_CAR_CHEATS));
        let col_data = rd::<GPtr<u8>>(get_col_model(self.into()), 0x2C);
        self.vehicle_flags().byte_remove(VehicleFlags::WARNED_PEDS);
        wr::<u16>(self.ptr(), 0x86A, 0);
        self.automobile_flags().update(|f| f.difference(AutomobileFlags::IS_BOGGED_DOWN_IN_SAND));
        self.vehicle_flags2().byte_remove(VehicleFlags2::RESTING_ON_PHYSICAL);
        audio_service(self.ptr().byte_add(0x138));

        // Lc8: explode immediately
        let mut explode = false;
        let sub = self.sub_kind().read().into_raw() as u32;
        if sub == 4 || sub == 3 {
            let mission = self.auto_pilot().car_mission().read();
            let crashing = mission == 0x39
                || mission == 0x3A
                || (rd::<u8>(self.ptr(), 0x36) & 0xF8 == 0
                    && !ge(ld(self.into(), 0x4C0), c(0x437A_0000))
                    && self.fire_particle_counter().read() == 2);
            if crashing && self.info().status().get() != 5 {
                let hit_below = !le(ld(self.into(), 0xD8), X87::zero()) && !le(ld(self.into(), 0xE8), X87::zero());
                if hit_below || is_in_air(self.into()) == 0 {
                    // move speed z >= 0 (C0 clear), or submerged
                    if !lt(ld(self.into(), 0x4C), X87::zero()) || self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                        explode = true;
                    }
                }
            }
        }

        if g::<u8>(CHEAT_ALL_TAXIS_NITRO).read() != 0 && self.info().status().get() == 0 {
            let mi = self.model_index().read();
            if mi == 0x1A4 || mi == 0x1B6 {
                extra = extra.wrapping_add(0x10);
            }
        }
        if g::<u8>(CHEAT_ALL_CARS_NITRO).read() != 0 || extra & 0x10 != 0 {
            self.handling_flags_int_value().write(((self.handling_flags_int_value().read() as u32) | 0x8_0000) as i32);
            self.nitro_boosts().write(0x65);
        }
        if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BUS) {
            process_auto_bus_doors(self.into());
        }
        process_car_alarm(self.into());
        update_clump_alpha(self.into());
        update_passenger_list(self.into());
        let flags_42c = if !GPtr::<u8>::from(self.driver().read()).is_null() {
            if !self.vehicle_flags2().byte_intersects(VehicleFlags2::DRIVER_LAST_FRAME) && self.bomb_on_board().get() == 5 {
                let who: Ped = self.who_installed_bomb_on_me().get();
                self.bomb_timer().write(1000_i16);
                self.who_detonated_me().set(who);
                if !who.is_null() {
                    register_reference(who.into(), self.ptr().byte_add(0x4E0));
                }
            }
            rd::<u8>(self.ptr(), 0x42C) | 0x20
        } else {
            rd::<u8>(self.ptr(), 0x42C) & 0xDF
        };
        wr::<u8>(self.ptr(), 0x42C, flags_42c);
        if self.num_passengers().read() > 0 && is_upside_down(self.into()) != 0 {
            can_ped_enter_car(self.into());
        }
        if v_process_ai(self.into(), GPtr::from_raw(&mut extra)) != 0 {
            return;
        }

        // Ld1: skip physics
        let mut skip = false;
        let st_now = status(self);
        if st_now == 4 || st_now == 5 {
            abandoned_fake_physics(self.into(), st_now, &mut skip);
        }

        for i in 0..4isize {
            let e = rd::<GPtr<u8>>(self.ptr(), 0x8E8 + 4 * i);
            if !e.is_null() {
                self.vehicle_flags2().byte_insert(VehicleFlags2::RESTING_ON_PHYSICAL);
                if FORCE_PROCESS_CONTROL.get() == 0 && (rd::<u32>(e, 0x1C) >> 5) & 1 != 0 {
                    Entity::from(self).flags().update(|f| f | EntityFlags::WAS_POSTPONED);
                    return;
                }
            }
        }
        if self.vehicle_flags2().byte_intersects(VehicleFlags2::RESTING_ON_PHYSICAL) {
            skip = false;
            self.fake_physics().write(0);
        }

        v_vehicle_damage(self.into(), 0, 0, 0, 0, 0, 0x31);
        let model = self.model_index().read();
        if status(self) == 0 && (model == 0x197 || model == 0x259) {
            fire_truck_control(self.into(), 0);
        } else {
            match model {
                0x1B0 | 0x234 => tank_control(self.into()),
                0x1BB | 0x1E6 | 0x196 | 0x20C | 0x250 | 0x212 => {
                    if update_moving_collision(self.into(), 0xBF80_0000) != 0 {
                        skip = false;
                    }
                }
                0x20D | 0x213 => tow_truck_control(self.into()),
                _ => {
                    if (self.handling_flags_int_value().read() as u32) & 0x2_0000 != 0 {
                        hydraulic_control(self.into());
                    } else if (g::<u8>(CHEAT_PERFECT_HANDLING).read() != 0 || extra & 0x10 != 0)
                        && status(self) == 0
                        && !le(
                            X87::from_f64_exact(vector_magnitude_sqr(self.ptr().byte_add(0x44)).to_f64()),
                            c(0x3D23_D70B),
                        )
                    {
                        boost_jump_control(self.into());
                    }
                }
            }
        }
        if (self.handling_flags_int_value().read() as u32) & 0x8_0000 != 0 {
            nitrous_control(self.into(), 0);
        } else {
            for off in [0x978isize, 0x97C] {
                let fx = rd::<GPtr<u8>>(self.ptr(), off);
                if !fx.is_null() {
                    fx_kill(fx);
                    wr::<u32>(self.ptr(), off, 0);
                }
            }
        }
        if find_player_vehicle(-1, 0) == self.ptr() && car_gun_just_down(get_pad(0)) as u32 & 0xFFFF != 0 {
            let b = rd::<u8>(self.ptr(), 0x4A8);
            match b & 7 {
                1 => {
                    wr::<u8>(self.ptr(), 0x4A8, (b & 0xFC) | 4);
                    self.bomb_timer().write(7000_i16);
                    let p = find_player_ped(-1);
                    self.who_detonated_me().set(p.into());
                    garages_trigger_message(0x87_126C, -1, 3000, -1);
                }
                2 => {
                    wr::<u8>(self.ptr(), 0x4A8, (b & 0xFD) | 5);
                    garages_trigger_message(0x87_126C, -1, 3000, -1);
                }
                _ => {}
            }
        }

        if skip {
            skip_physics(self.into());
            self.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
            self.tire_temperature().write(1.0);
        } else {
            physics(self.into(), col_data, extra);
        }

        process_car_on_fire_and_explode(self.into(), u32::from(explode));
        if self.vehicle_flags2().byte_intersects(VehicleFlags2::SIREN_OR_ALARM)
            && FRAME_COUNTER.get() & 7 == 5
            && uses_siren(self.into()) != 0
            && self.model_index().read() != 0x1A7
            && find_player_vehicle(-1, 0) == self.ptr()
        {
            make_way_for_car_with_siren(self.into());
        }

        shake_and_wheel_spin(self.into(), extra);

        self.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
        if !self.vehicle_flags().byte_intersects(VehicleFlags::WARNED_PEDS) {
            scan_for_ped_danger(self.into());
        }
        hydraulic_roll(self);
        tow_links(self.into());
        rest_checks(self.into(), skip);

        // camera shake: jitter the position's z
        let shake = gf(0xC8_1340);
        if !le(shake, X87::zero()) {
            let p = pos_ptr(self.into());
            let (px, py, pz) = (rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<f32>(p, 8));
            let half = shake.fmul_m(HALF.get()).to_f32();
            let r = rand_at(0x6B_367E);
            let z = xi(r).fmul_m(ONE_OVER_32767.get()).fmul_m(half).fadd_m(pz);
            let m: MatrixLink = self.matrix().get();
            if m.is_null() {
                st(self.into(), 0xC, z);
                self.placement().posn().x().write(f32::from_bits(px));
                self.placement().posn().y().write(f32::from_bits(py));
            } else {
                m.pos().x().write(f32::from_bits(px));
                wr::<u32>(self.matrix().get().into(), 0x34, py);
                st(GPtr::<u8>::from(self.matrix().read()), 0x38, z);
            }
        }
        if self.model_index().read() == 0x214 {
            process_harvester(self.into());
        }
        if self.model_index().read() == 0x1B0 && (any_nonzero3(self.into(), 0x44) || any_nonzero3(self.into(), 0x50)) {
            for off in [0x618isize, 0x61C, 0x624, 0x628, 0x630, 0x634, 0x63C, 0x640] {
                wr::<u32>(self.ptr(), off, 0x3F80_0000);
            }
        }
    }
}

fn abandoned_fake_physics(this: GPtr<u8>, st_now: u8, skip: &mut bool) {
    let automobile = Automobile::from(this);
    let one = 0x3F80_0000u32;
    // Lbd: idle
    let idle = !automobile.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) && !any_nonzero3(this, 0x44) && automobile.wheels_suspension_compression_prev().at(3).bits().read() != one;
    let damaged_by = |kind: u8| {
        if le(ld(this, 0xD8), X87::zero()) {
            return false;
        }
        let e = GPtr::<u8>::from(automobile.damage_entity().read());
        !e.is_null() && Entity::from(e).info().kind().get() == kind
    };
    // force limit (register), torque limit (Lc4), moving-speed limit (Ld8)
    let (force_lim, torque_lim, speed_lim) = if automobile.sub_kind().raw().read() as u32 == 4 {
        let f = if damaged_by(2) {
            c(0x3B44_9BA6)
        } else {
            c(0x3C13_74BC)
        };
        (f, 0x3B44_9BA6u32, 0x3DCC_CCCDu32)
    } else if st_now == 5 {
        (c(0x3BC4_9BA6), 0x3AC4_9BA6, 0x3C75_C28F)
    } else {
        (c(0x3B44_9BA6), 0x3A6B_EDFB, 0x3BA3_D70A)
    };
    // force = (force + moveSpeed) * 0.5, torque = (torque + turnSpeed) * 0.5
    let half = f32::from_bits(0x3F00_0000);
    let fx = ld(this, 0x74).fadd_m(automobile.move_speed().x().read());
    let fy = ld(this, 0x78).fadd_m(automobile.move_speed().y().read());
    let fz = ld(this, 0x7C).fadd_m(automobile.move_speed().z().read()).to_f32();
    st(this, 0x74, fx.fmul_m(half));
    st(this, 0x78, fy.fmul_m(half));
    st(this, 0x7C, x(fz).fmul_m(half));
    let tx = ld(this, 0x80).fadd_m(automobile.turn_speed().x().read());
    let ty = ld(this, 0x54).fadd_m(automobile.torque().y().read());
    let tz = ld(this, 0x58).fadd_m(automobile.torque().z().read()).to_f32();
    st(this, 0x80, tx.fmul_m(half));
    st(this, 0x84, ty.fmul_m(half));
    st(this, 0x88, x(tz).fmul_m(half));
    let fl = force_lim.fmul_m(sa_core::timer::TIME_STEP.get());
    let tl = gf(TIME_STEP).fmul_m(f32::from_bits(torque_lim));

    let reset = 'r: {
        if lt(fl.fmul(fl), sq3(this, 0x74)) {
            break 'r false;
        }
        if lt(tl.fmul(tl), sq3(this, 0x80)) {
            break 'r false;
        }
        if ge(ld(this, 0xD4), x(f32::from_bits(speed_lim))) {
            break 'r false;
        }
        if damaged_by(3) {
            break 'r false;
        }
        if automobile.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
            let cm = CAM_ENTITY.get();
            let cam = if cm.is_null() {
                GPtr::from_addr(0xB6_F02C)
            } else {
                cm.byte_add(0x30)
            };
            let mut d = CVector::default();
            let r = vector_sub(GPtr::from_raw(&mut d).cast(), pos_ptr(this), cam);
            if !ge(X87::from_f64_exact(vector_magnitude_sqr(r.cast::<u8>()).to_f64()), c(0x451C_4000)) {
                break 'r false;
            }
        }
        true
    };
    if !reset && !idle {
        automobile.fake_physics().write(0);
    } else {
        let n = automobile.fake_physics().read().wrapping_add(1);
        automobile.fake_physics().write(n);
        if n > 10 || idle {
            let p = pos_ptr(this);
            if area_check_stub(rd::<u32>(p, 0), rd::<u32>(p, 4)) == 0 {
                if !idle || automobile.fake_physics().read() > 10 {
                    automobile.fake_physics().write(10);
                }
                for off in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
                    wr::<u32>(this, off, 0);
                }
                *skip = true;
            }
        }
    }

    // keep physics for: helis with rotor speed, 0x1BF/0x1A1 without contact wheels and damage,
    // the Vortex, cars on shallow water with the cheat
    let h = automobile.handling_data().get();
    let model = automobile.model_index().read();
    let keep = (h.model_flags().read().contains(HandlingModelFlags::IS_HELI) && !le(ld(this, 0x84C), X87::zero()))
        || ((model == 0x1BF || model == 0x1A1)
            && automobile.num_contact_wheels().read() == 0
            && !ld(this, 0xD8).fcom(X87::zero()).test_parity(0x41))
        || model == 0x21B
        || (g::<u8>(CHEAT_CARS_ON_WATER).read() != 0 && wheel_on_shallow_water(this, 0x7D4));
    if keep {
        *skip = false;
        automobile.fake_physics().write(0);
    }
}

#[allow(clippy::needless_range_loop)]
fn physics(this: GPtr<u8>, col_data: GPtr<u8>, extra: u32) {
    let automobile = Automobile::from(this);
    if !automobile.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) {
        v_process_control_collision_check(this, 1);
    }
    let hit_wall = (automobile.flags().read().bits() >> 12) & 1;
    let was_submerged = automobile.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER);
    let post_collision = !le(ld(this, 0xD8), X87::zero()) && !le(ld(this, 0xE8), c(0x3DCC_CCCD));
    physical_process_control(this);
    if automobile.model_index().read() == 0x1CC {
        let mi = g::<GPtr<u8>>(0xA9_B7F8).read();
        let id = rd::<i16>(mi, 0x4A) as i32 as u32;
        let h = get_boat_pointer(G_HANDLING_DATA_MGR.ptr().cast(), id as u8);
        process_boat_control(this, h, this.byte_add(0x94C), hit_wall, u32::from(post_collision));
        let f = automobile.physical_flags().read().bits();
        wr::<u32>(
            this,
            0x40,
            if f & 0x100 != 0 {
                f | 0x800_0000
            } else {
                f & 0xF7FF_FFFF
            },
        );
    } else {
        process_buoyancy(this);
    }
    if !was_submerged && automobile.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
        let d = GPtr::<u8>::from(automobile.driver().read());
        if !d.is_null() && ped_is_player(d) != 0 {
            reset_player_breath(GPtr::<u8>::from(automobile.driver().read()));
        } else if automobile.max_passengers().read() > 0 {
            let mut i = 0u32;
            loop {
                let p = rd::<GPtr<u8>>(this, 0x464 + 4 * i as isize);
                if !p.is_null() && ped_is_player(p) != 0 {
                    reset_player_breath(rd::<GPtr<u8>>(this, 0x464 + 4 * i as isize));
                }
                i += 1;
                if i >= u32::from(automobile.max_passengers().read()) {
                    break;
                }
            }
        }
    }
    if automobile.model_index().read() == 0x1D0 {
        v_process_flying_car_stuff(this);
    }
    if !automobile.automobile_flags().read().contains(AutomobileFlags::IS_MONSTER_TRUCK) {
        for i in 0..4isize {
            let r = ld(this, 0x878 + 4 * i)
                .fdiv_m(automobile.suspension_line_length().at(i as usize).read())
                .fsubr_m(ONE.get());
            let num = ld(this, 0x7D4 + 4 * i).fsub(r);
            let den = c(0x3F80_0000).fsub(r);
            st(this, 0x7D4 + 4 * i, num.fdiv(den));
        }
    }
    v_process_suspension(this);

    // L5c: contact points, L8c: contact speeds
    let mut points = [CVector::default(); 4];
    let mut speeds = [CVector::default(); 4];
    for i in 0..4usize {
        let ii = i as isize;
        if !ge(ld(this, 0x7D4 + 4 * ii), c(0x3F80_0000)) {
            wr::<u8>(this, 0x824 + ii, 0);
            let skid = get_skidmark_type(
                GPtr::from_addr(SURFACE_INFOS),
                u32::from(automobile.wheel_col_point().at(ii as usize).surface_type_b().read()),
            );
            automobile.wheel_skidmark_type().at(ii as usize).write(skid as i32);
            if skid == 2 {
                wr::<u8>(this, 0x824 + ii, 1);
            }
            let p = pos_ptr(this);
            let cp = 0x724 + 0x2C * ii;
            points[i] = CVector::new(
                ld(this, cp).fsub_m(rd::<f32>(p, 0)).to_f32(),
                ld(this, cp + 4).fsub_m(rd::<f32>(p, 4)).to_f32(),
                ld(this, cp + 8).fsub_m(rd::<f32>(p, 8)).to_f32(),
            );
        } else {
            let base = rd::<GPtr<u8>>(col_data, 0x10);
            let mut out = CVector::default();
            if rd::<u8>(col_data, 7) & 1 != 0 {
                let disk = base.byte_add(0x24 * ii);
                points[i] = CVector::new(rd::<f32>(disk, 0), rd::<f32>(disk, 4), rd::<f32>(disk, 8));
                points[i].z = x(points[i].z).fsub_m(rd::<f32>(disk, 0xC)).to_f32();
                let pi = GPtr::from_raw(&mut points[i]).cast::<u8>();
                multiply3x3(GPtr::from_raw(&mut out).cast(), GPtr::<u8>::from(automobile.matrix().read()), pi);
            } else {
                multiply3x3(
                    GPtr::from_raw(&mut out).cast(),
                    GPtr::<u8>::from(automobile.matrix().read()),
                    base.byte_add(0x20 * ii + 0x10),
                );
            }
            points[i] = out;
        }
    }
    for i in 0..4usize {
        let ii = i as isize;
        let mut tmp = CVector::default();
        let r = get_speed(this, GPtr::from_raw(&mut tmp), points[i]);
        speeds[i] = rv(r.cast(), 0);
        let e = GPtr::<u8>::from(automobile.wheel_collision_entity().at(ii as usize).read());
        if !e.is_null() {
            let pos = rv(this, 0x8F8 + 0xC * ii);
            let mut t2 = CVector::default();
            let s = rv(get_speed(e, GPtr::from_raw(&mut t2), pos).cast(), 0);
            speeds[i].x = x(speeds[i].x).fsub_m(s.x).to_f32();
            speeds[i].y = x(speeds[i].y).fsub_m(s.y).to_f32();
            automobile.wheel_collision_entity().at(ii as usize).clear();
            speeds[i].z = x(speeds[i].z).fsub_m(s.z).to_f32();
        }
    }

    let m = automobile.matrix().get();
    // Lc4: speed along the forward axis
    let mut fwd_speed = ld(this, 0x4C)
        .fmul_m(m.forward().z().read())
        .fadd(ld(this, 0x48).fmul_m(m.forward().y().read()))
        .fadd(ld(this, 0x44).fmul_m(m.forward().x().read()))
        .to_f32();
    if automobile.vehicle_flags().byte_intersects(VehicleFlags::AUDIO_CHANGING_GEAR)
        && !le(ld(this, 0x49C), c(0x3ECC_CCCD))
        && !ge(ld(this, 0x4A0), c(0x3DCC_CCCD))
        && !le(x(fwd_speed), c(0x3E19_999A))
        && find_player_vehicle(-1, 0) == this
    {
        let cam = usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238;
        if g::<u16>(0xB6_F1A8 + cam).read() != 0x10 {
            gear_change_nose_down(this);
        }
    }

    let h = automobile.handling_data().get();
    // L9c: brake
    let brake = ld(this, 0x4A0)
        .fmul_m(h.brake_deceleration().read())
        .fmul_m(sa_core::timer::TIME_STEP.get())
        .to_f32();
    automobile.num_drive_wheels_on_ground_last_frame().write(automobile.num_drive_wheels_on_ground().read());
    automobile.num_contact_wheels().write(0);
    automobile.num_drive_wheels_on_ground().write(0);
    for i in 0..4isize {
        let wc = 0x7F4 + 4 * i;
        if ge(ld(this, 0x7D4 + 4 * i), c(0x3F80_0000)) {
            let mut v = ld(this, wc).fsub_m(sa_core::timer::TIME_STEP.get());
            if le(v, X87::zero()) {
                v = X87::zero();
            }
            st(this, wc, v);
            if le(v, X87::zero()) {
                continue;
            }
        } else {
            wr::<u32>(this, wc, 0x4080_0000);
        }
        automobile.num_contact_wheels().write(automobile.num_contact_wheels().read().wrapping_add(1));
        let drive = match automobile.handling_data().get().transmission_data().drive_type().read() {
            0x34 => true,
            0x46 => i == 0 || i == 2,
            0x52 => i == 1 || i == 3,
            _ => false,
        };
        if drive {
            automobile.num_drive_wheels_on_ground().write(automobile.num_drive_wheels_on_ground().read().wrapping_add(1));
        }
    }

    // Lcc: cheat type
    let cheat_type: u32 = if automobile.handling_flags_int_value().read() as u32 & 0x8_0000 != 0 && !ge(ld(this, 0x8A4), X87::zero()) {
        2
    } else if extra & 1 != 0 || g::<u8>(CHEAT_PERFECT_HANDLING).read() != 0 {
        1
    } else {
        0
    };
    // Ld8: acceleration
    let mut accel: f32 = 0.0;
    let h = GPtr::<u8>::from(automobile.handling_data().read());
    if automobile.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON) && !HandlingData::from(h).model_flags().read().intersects(HandlingModelFlags::IS_HELI | HandlingModelFlags::IS_PLANE) {
        let a = calculate_drive_acceleration(
            h.byte_add(0x2C),
            this.byte_add(0x49C),
            this.byte_add(0x4B4),
            this.byte_add(0x4B8),
            GPtr::from_raw(&mut fwd_speed).cast(),
            this.byte_add(0x808),
            this.byte_add(0x80C),
            u32::from(automobile.num_drive_wheels_on_ground().read()),
            cheat_type,
        );
        accel = X87::from_f64_exact(a).fdiv_m(automobile.velocity_frequency().read()).to_f32();
    }
    // Ld0: traction
    let h = automobile.handling_data().get();
    let t = if automobile.info().status().get() == 3 {
        ld(this, 0x8A0)
            .fmul_m(h.traction_multiplier().read())
            .fmul_m(g::<f32>(0xC1_BFEC).read())
    } else {
        gf(0xC1_BFEC).fmul_m(h.traction_multiplier().read())
    };
    let mut traction = t.fmul_m(QUARTER.get()).fdiv_m(automobile.velocity_frequency().read()).to_f32();
    if g::<u8>(CHEAT_PERFECT_HANDLING).read() != 0
        || (automobile.model_index().read() == 0x21B && !ld(this, 0x994).fcom(X87::zero()).test_parity(0x44))
    {
        traction = x(traction).fmul_m(4.0).to_f32();
    }
    if find_player_vehicle(-1, 0) != this {
        let cheat = g::<u8>(CHEAT_PERFECT_HANDLING).read() != 0;
        if extra & 1 != 0 || cheat {
            traction = x(traction).fmul_m(ONE_AND_ONE_FIFTH.get()).to_f32();
            accel = x(accel).fmul_m(ONE_AND_TWO_FIFTHS.get()).to_f32();
            if extra & 2 != 0 || cheat {
                traction = x(traction).fmul_m(ONE_AND_THREE_TENTHS.get()).to_f32();
                accel = x(accel).fmul_m(ONE_AND_TWO_FIFTHS.get()).to_f32();
            }
        }
    }

    steer_limit(this, fwd_speed, traction);

    let flags = automobile.handling_flags_int_value().read() as u32;
    let rear_first = (flags >> 23) & 1 != 0;
    let sp = GPtr::from_raw(speeds.as_mut_ptr()).cast::<u8>();
    let pp = GPtr::from_raw(points.as_mut_ptr()).cast::<u8>();
    let (tb, ab, bb) = (traction.to_bits(), accel.to_bits(), brake.to_bits());
    let front_steer = |this: GPtr<u8>| {
        if rd::<u32>(this, 0x38C) & 0x20 != 0 {
            0xC479_C000
        } else {
            rd::<u32>(this, 0x494)
        }
    };
    if !rear_first {
        process_car_wheel_pair(this, 0, 2, front_steer(this), sp, pp, tb, ab, bb, 1);
    }
    let f = automobile.handling_flags_int_value().read() as u32;
    let rear_steer = if f & 0x20 != 0 {
        ld(this, 0x494).fchs().to_f32().to_bits()
    } else if f & 0x40 != 0 {
        automobile.f2nd_steer_angle().bits().read()
    } else {
        0xC479_C000
    };
    process_car_wheel_pair(this, 1, 3, rear_steer, sp, pp, tb, ab, bb, 0);
    if rear_first {
        process_car_wheel_pair(this, 0, 2, front_steer(this), sp, pp, tb, ab, bb, 1);
    }

    let s = status(this.into());
    if s == 0 {
        let no_check = automobile.handling_flags_int_value().read() as u32 & 0x2_0000 != 0
            || g::<u8>(CHEAT_PERFECT_HANDLING).read() != 0
            || extra & 0x10 != 0;
        process_siren_and_horn(this, u32::from(!no_check));
    } else {
        let horn = automobile.alarm_state().read();
        if (horn == 0 || horn == 0xFFFF || s == 5) && automobile.horn_counter().read() > 0 {
            automobile.horn_counter().write(automobile.horn_counter().read() - 1);
        }
    }
    if automobile.model_index().read() != 0x1D0 {
        v_process_flying_car_stuff(this);
    }
}

fn gear_change_nose_down(this: GPtr<u8>) {
    let automobile = Automobile::from(this);
    if automobile.info().status().get() == 0 && !automobile.handling_data().get().model_flags().byte_intersects(HandlingModelFlags::IS_BUS) {
        let t = automobile.bus_door_timer_end().read();
        if t == 0 {
            automobile.bus_door_timer_end().write(1000);
        } else {
            let dec = ftol32(
                gf(TIME_STEP)
                    .fmul_m(ONE_FIFTIETH.get())
                    .fmul_m(THOUSAND.get()),
            ) as u32;
            automobile.bus_door_timer_end().write(t.saturating_sub(dec));
        }
    }
    let one = c(0x3F80_0000);
    let front = !ge(ld(this, 0x7D4), one) || !ge(ld(this, 0x7DC), one);
    let rear = !ge(ld(this, 0x7D8), one) || !ge(ld(this, 0x7E0), one);
    if !(front && rear) {
        return;
    }
    let m = GPtr::<u8>::from(automobile.matrix().read());
    let minus1 = f32::from_bits(0xBF80_0000);
    let point = CVector::new(
        ld(m, 0x10).fmul_m(minus1).to_f32(),
        ld(m, 0x14).fmul_m(minus1).to_f32(),
        ld(m, 0x18).fmul_m(minus1).to_f32(),
    );
    let mut tm = ld(this, 0x90);
    if ge(tm, c(0x451C_4000)) {
        tm = c(0x451C_4000);
    }
    let k = tm.fmul_m(MINUS_ONE_OVER_125.get());
    let force = CVector::new(
        k.fmul_m(MatrixLink::from(m).up().x().read()).to_f32(),
        k.fmul_m(MatrixLink::from(m).up().y().read()).to_f32(),
        k.fmul_m(MatrixLink::from(m).up().z().read()).to_f32(),
    );
    apply_turn_force(this, force, point);
}

fn steer_limit(this: GPtr<u8>, fwd_speed: f32, traction: f32) {
    let automobile = Automobile::from(this);
    let gmul = 0x8D_3214;
    if le(gf(gmul), X87::zero()) {
        return;
    }
    let one = c(0x3F80_0000);
    let v = x(fwd_speed);
    let limited = 'l: {
        if le(v, c(0x3C23_D70A)) {
            break 'l None;
        }
        if le(ld(this, 0x7F4), X87::zero()) && le(ld(this, 0x7F8), X87::zero()) {
            break 'l None;
        }
        if automobile.info().status().get() != 0 {
            break 'l None;
        }
        let m = automobile.matrix().get();
        // Lcc: speed along the right axis
        let right = ld(this, 0x4C)
            .fmul_m(m.right().z().read())
            .fadd(ld(this, 0x48).fmul_m(m.right().y().read()))
            .fadd(ld(this, 0x44).fmul_m(m.right().x().read()))
            .to_f32();
        // L2c: a CColPoint with only surface A (wheelbase 0x3C) and B (tarmac 1) written
        let mut cp = [0u8; 0x2C];
        cp[0x20] = 0x3C;
        cp[0x23] = 1;
        let adh = X87::from_f64_exact(get_adhesive_limit(
            GPtr::from_addr(SURFACE_INFOS),
            GPtr::from_raw(cp.as_mut_ptr()),
        ));
        let q = adh
            .fmul_m(traction)
            .fmul_m(g::<f32>(gmul).read())
            .fmul_m(4.0)
            .fdiv(v.fmul_m(fwd_speed));
        // La4 = min(q, 1.0) as stored
        let a = if ge(one, q) { q.to_f32() } else { 1.0 };
        let asin = X87::from_f64_exact(sa_core::orig::x87_unary(0x82_1E70, x(a).to_f64()));
        let lim = asin.fdiv(ld(GPtr::<u8>::from(automobile.handling_data().read()), 0xA0).fmul_m(PI_OVER_180.get()));
        let steer = ld(this, 0x494);
        let r = x(right);
        if !ge(steer, X87::zero()) {
            if !le(r, c(0x3D4C_CCCD)) {
                break 'l None;
            }
        } else if !le(steer, X87::zero()) && !ge(r, c(0xBD4C_CCCD)) {
            break 'l None;
        }
        if automobile.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
            break 'l None;
        }
        if ge(one, lim) { Some(lim) } else { None }
    };
    let k = limited.unwrap_or(one);
    st(this, 0x494, k.fmul_m(automobile.steer_angle().read()));
}

fn shake_and_wheel_spin(this: GPtr<u8>, extra: u32) {
    let automobile = Automobile::from(this);
    // Ld0: suspension shake, Lc4: roughness shake, Ld8: wheel-spin rate
    let mut susp = 0.0f32;
    let mut rough = 0.0f32;
    let mut spin = 0.0f32;
    // La4: |moveSpeed|^2 as stored
    let ms2 = sq3(this, 0x44).to_f32();
    for i in 0..4isize {
        let comp = 0x7D4 + 4 * i;
        let change = ld(this, comp + 0x10).fsub_m(rd::<f32>(this, comp)).to_f32();
        if !le(x(change), c(0x3E99_999A)) && extra & 8 == 0 && !le(x(ms2), c(0x3D23_D70B)) {
            get_wheel_status(this.byte_add(0x5A0), (i as i32) as u32);
            if !le(x(change), x(susp)) {
                susp = change;
            }
        }
        if !ge(ld(this, comp), c(0x3F80_0000)) && automobile.info().status().get() == 0 {
            let r = get_roughness(
                GPtr::from_addr(SURFACE_INFOS),
                u32::from(automobile.wheel_col_point().at(i as usize).surface_type_b().read()),
            );
            let rr = xi(r as i32).fmul_m(ONE_TENTH.get());
            if le(x(rough), rr) {
                rough = rr.to_f32();
            }
        }
        let wc = ld(this, comp + 0x20);
        let mut in_air_spin = false;
        if !wc.fcom(X87::zero()).test_parity(0x41) {
            let gas = ld(this, 0x49C);
            if !le(gas, c(0x3F00_0000)) || !ge(gas, c(0xBF00_0000)) {
                let id = usize::from(rd::<u8>(GPtr::<u8>::from(automobile.handling_data().read()), 0));
                let drive = g::<u8>(0xC2_BA50 + id * 0xE0).read();
                in_air_spin = if i == 0 || i == 2 {
                    drive != 0x52
                } else {
                    (i == 1 || i == 3) && drive != 0x46
                };
            }
        }
        if in_air_spin {
            spin = x(spin).fadd_m(WHEELSPIN_INAIR_TARGET_RATE.get()).to_f32();
        } else if rd::<u32>(this, comp + 0x194) == 1 {
            spin = x(spin).fadd_m(WHEELSPIN_TARGET_RATE.get()).to_f32();
        }
        wr::<u32>(this, comp + 0x10, rd::<u32>(this, comp));
        wr::<u32>(this, comp, 0x3F80_0000);
    }
    let four = automobile.handling_data().get().transmission_data().drive_type().read() == 0x34;
    let rate = x(spin).fmul_m(if four { 0.25 } else { 0.5 });
    let spin_s = rate.to_f32();
    let rf = if ge(rate, ld(this, 0x4BC)) {
        X87::from_f32(WHEELSPIN_RISE_RATE.get())
    } else {
        X87::from_f32(WHEELSPIN_FALL_RATE.get())
    };
    let p = X87::from_f64_exact(sa_core::orig::x87_binary(
        0x82_2130,
        rf.to_f64(),
        gf(TIME_STEP).to_f64(),
    ));
    let v = c(0x3F80_0000)
        .fsub(p)
        .fmul_m(spin_s)
        .fadd(p.fmul_m(automobile.wheel_spin_for_audio().read()));
    st(this, 0x4BC, v);

    if TIME_MS.get() & 0x7FF > 0x320 {
        if !lt(x(rough), c(0x3E94_7AE1)) {
            susp = 0.0;
        }
        rough = 0.0;
    }
    if extra & 8 != 0 {
        return;
    }
    if le(x(susp), X87::zero()) && le(x(rough), X87::zero()) {
        return;
    }
    if automobile.info().status().get() != 0 {
        return;
    }
    let s2 = sq3(this, 0x44);
    if le(s2, c(0x3C23_D70B)) {
        return;
    }
    let sp = s2.fsqrt().fdiv_m(automobile.mass().read());
    let ts = sa_core::timer::TIME_STEP.get();
    let (freq, time) = if !le(x(susp), X87::zero()) {
        let mut f = sp.fmul_m(susp).fmul_m(FOUR_HUNDRED_THOUSAND.get()).fadd_m(HUNDRED.get());
        if !ge(c(0x437A_0000), f) {
            f = c(0x437A_0000);
        }
        let fb = ftol32(f) as u8;
        (fb, ftol32(x(ts).fmul_m(TWENTY_THOUSAND.get()).fdiv(xi(i32::from(fb)))))
    } else {
        let mut f = sp.fmul_m(rough).fmul_m(FOUR_HUNDRED_THOUSAND.get()).fadd_m(FORTY.get());
        if !ge(c(0x4316_0000), f) {
            f = c(0x4316_0000);
        }
        let fb = ftol32(f) as u8;
        (fb, ftol32(x(ts).fmul_m(FIVE_THOUSAND.get()).fdiv(xi(i32::from(fb)))))
    };
    start_shake(get_pad(0), time as u32, u32::from(freq), 0);
}

fn hydraulic_roll(this: Automobile) {
    if (this.handling_flags_int_value().read() as u32) & 0x2_0000 == 0 {
        return;
    }
    if ge(sq3(this.into(), 0x44).fsqrt(), c(0x3E4C_CCCD)) {
        return;
    }
    let s = status(this);
    let half = c(0x3F00_0000);
    let mut go = false;
    if s == 3 {
        let idx = this.vehicle_special_col_index().read() as i32;
        let rec = (0xC1_CB78i64 + i64::from(idx) * 0x28) as usize;
        let w = |k: usize| x(g::<f32>(rec + 4 * k).read());
        go = (!le(w(0), half) && !le(w(1), half)) || (!le(w(2), half) && !le(w(3), half));
    }
    if !go {
        if s != 0 {
            return;
        }
        let d = this.driver().get();
        if d.is_null() || ped_is_player(d.into()) == 0 {
            return;
        }
        let pad = get_pad_from_player(this.driver().get().ptr());
        let lr = get_car_gun_left_right(pad) as u16 as i16;
        if le(xi(i32::from(lr)).fabs(), c(0x4248_0000)) {
            return;
        }
        let ud = (get_car_gun_up_down(pad) as u32) as u16 as i16;
        if ge(xi(i32::from(ud)).fabs(), c(0x4248_0000)) {
            return;
        }
    }
    let m = this.matrix().get();
    // Lc4: turn speed along the forward axis
    let tf = ld(this.into(), 0x58)
        .fmul_m(m.forward().z().read())
        .fadd(ld(this.into(), 0x54).fmul_m(m.forward().y().read()))
        .fadd(ld(m.into(), 0x10).fmul_m(this.turn_speed().x().read()))
        .to_f32();
    let ts = gf(TIME_STEP);
    let p1 = X87::from_f64_exact(sa_core::orig::x87_binary(
        0x82_2130,
        gf(0x8D_3210).to_f64(),
        ts.to_f64(),
    ));
    let q = p1.fdiv(x(tf).fmul_m(tf).fmul_m(g::<f32>(0x8D_320C).read()).fadd_m(1.0));
    let p2 = X87::from_f64_exact(sa_core::orig::x87_binary(
        0x82_2130,
        q.to_f64(),
        gf(TIME_STEP).to_f64(),
    ));
    let sp = p2.fmul_m(tf).fsub_m(tf);
    let tm = this.turn_mass().read();
    let minus1 = f32::from_bits(0xBF80_0000);
    let (ux, uy, uz) = (
        ld(m.into(), 0x20).fmul_m(minus1),
        ld(m.into(), 0x24).fmul_m(minus1),
        ld(m.into(), 0x28).fmul_m(minus1).to_f32(),
    );
    let fx = sp.fmul(ux).to_f32();
    let fy_reg = sp.fmul(uy);
    let fz = sp.fmul_m(uz).to_f32();
    let force = CVector::new(
        x(fx).fmul_m(tm).to_f32(),
        fy_reg.fmul_m(tm).to_f32(),
        x(fz).fmul_m(tm).to_f32(),
    );
    let mut com = CVector::default();
    let r = multiply3x3(GPtr::from_raw(&mut com).cast(), m.into(), this.ptr().byte_add(0xA4));
    let point = CVector::new(
        ld(m.into(), 0).fadd_m(rd::<f32>(r, 0)).to_f32(),
        ld(r, 4).fadd_m(m.right().y().read()).to_f32(),
        ld(r, 8).fadd_m(m.right().z().read()).to_f32(),
    );
    apply_turn_force(this.into(), force, point);
}

/// 0x6B31E5..0x6B32EC: tractor / trailer link maintenance.
fn tow_links(this: GPtr<u8>) {
    let automobile = Automobile::from(this);
    let tractor = GPtr::<u8>::from(automobile.towing_vehicle().read());
    if !tractor.is_null() {
        if automobile.info().status().get() != 0xa {
            v_break_tow_link(this);
            return;
        }
        let mut moved = false;
        if any_nonzero3(tractor, 0x44) || !le(sq3(this, 0x44), c(0x3C23_D70B)) {
            update_tractor_link(tractor, 0, 0);
            moved = true;
        }
        update_trailer_link(this, 0, 0);
        let tractor = GPtr::<u8>::from(automobile.towing_vehicle().read());
        if !tractor.is_null() && automobile.info().status().get() == 0xa {
            if moved {
                update_tractor_link(tractor, 0, 1);
            }
            update_trailer_link(this, 0, 1);
        }
        return;
    }
    let trailer = GPtr::<u8>::from(automobile.vehicle_being_towed().read());
    if trailer.is_null() {
        return;
    }
    if Vehicle::from(trailer).info().status().get() != 0xa {
        clean_up_old_reference(trailer.into(), this.byte_add(0x4C8));
        automobile.vehicle_being_towed().clear();
    } else if GPtr::<u8>::from(Vehicle::from(trailer).towing_vehicle().read()) == this {
        remove_from_moving_list(this);
        add_to_moving_list(this);
    }
}

fn rest_checks(this: GPtr<u8>, skip: bool) {
    let automobile = Automobile::from(this);
    let f = automobile.physical_flags().read().bits();
    if f & 4 != 0 && f & 8 != 0 {
        for off in (0x44isize..0x74).step_by(4) {
            wr::<u32>(this, off, 0);
        }
        return;
    }
    if skip {
        return;
    }
    if ne(ld(this, 0x49C), X87::zero()) && automobile.info().status().get() != 5 {
        return;
    }
    let lim = c(0x3BA3_D70A);
    if (0..3).any(|k| ge(ld(this, 0x44 + 4 * k).fabs(), lim)) {
        return;
    }
    if !le(ld(this, 0xD8), X87::zero()) && GPtr::<u8>::from(automobile.damage_entity().read()) == find_player_ped(-1) {
        return;
    }
    let sub = automobile.sub_kind().raw().read() as u32;
    if sub == 4 && ne(ld(this, 0x994), X87::zero()) {
        return;
    }
    if sub == 3 && ne(ld(this, 0x998), X87::zero()) {
        return;
    }
    let w = automobile.misc_component_angle().read();
    if ne(xi(i32::from(w)), X87::zero()) && w != automobile.misc_component_angle_prev().read() {
        return;
    }
    if automobile.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
        return;
    }
    let tractor = GPtr::<u8>::from(automobile.towing_vehicle().read());
    if !tractor.is_null() && any_nonzero3(tractor, 0x44) {
        return;
    }
    if (0..4).all(|i| ge(ld(this, 0x7E4 + 4 * i), c(0x3F80_0000))) {
        return;
    }
    if automobile.model_index().read() == 0x21B
        || (g::<u8>(CHEAT_CARS_ON_WATER).read() != 0 && wheel_on_shallow_water(this, 0x7E4))
    {
        automobile.fake_physics().write(0);
        return;
    }
    automobile.move_speed().x().write(0.0);
    automobile.move_speed().y().write(0.0);
    automobile.move_speed().z().write(0.0);
    automobile.turn_speed().z().write(0.0);
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PROCESS_CONTROL];

sa_core::globals! {
    list GLOBALS;
    /// `WHEELSPIN_TARGET_RATE`
    pub(crate) static WHEELSPIN_TARGET_RATE @ 0x8D3498: f32 = 1.0;
    /// `WHEELSPIN_INAIR_TARGET_RATE`
    pub(crate) static WHEELSPIN_INAIR_TARGET_RATE @ 0x8D349C: f32 = 10.0;
    /// `WHEELSPIN_RISE_RATE`
    pub(crate) static WHEELSPIN_RISE_RATE @ 0x8D34A0: f32 = 0.95;
    /// `WHEELSPIN_FALL_RATE`
    pub(crate) static WHEELSPIN_FALL_RATE @ 0x8D34A4: f32 = 0.7;
}
