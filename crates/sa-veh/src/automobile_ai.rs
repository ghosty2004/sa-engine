//! `CAutomobile::ProcessAI`, the per-status driver (player input,
//! simple / physical AI, abandoned, wrecked, remote control, trailers). Ported from the 1.0 US
//! bytes; gta-reversed as a structural guide only.

use sa_core::views::{PhysicalFlags};
use crate::rdata::{SEVEN_TEN_THOUSANDTHS, ONE_OVER_200_87102C};
use sa_core::rdata::{HALF, MINUS_ONE, ONE_OVER_128, ONE_OVER_500, THREE_TENTHS, TWO_FIFTHS};
use sa_core::views::{MatrixLink};
use sa_world::views::{Ped};
use crate::views::{AutomobileFlags};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::{find_player_coors, find_player_ped, find_player_vehicle};

use crate::common::{g, rd, wr, x, xi};

use crate::bindings::calculate_gear_for_simple_car;
use crate::bindings::do_drive_by_shootings;
use crate::bindings::has_valid_45c;
use crate::bindings::process_wheel_rotation;
use sa_input::bindings::get_pad;
use sa_core::bindings::vector_magnitude;
use sa_pop::bindings::car_gun_just_down;
use sa_pop::bindings::steer_ai_car_with_physics;
use sa_pop::bindings::update_car_ai;
use sa_pop::bindings::update_car_on_rails;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::find_player_speed;
use sa_world::bindings::get_adhesion_group;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::physical_process_control;
use sa_world::bindings::process_line_of_sight;
use sa_world::bindings::take_remote_controlled_car_from_player;
use sa_world::bindings::tm_find_active_task_by_type as find_active_task_by_type;
use sa_world::bindings::vector_magnitude_sqr;
use crate::bindings::pad_get_hand_brake as get_hand_brake;
use sa_world::bindings::prune_references;
use sa_world::bindings::vector_sub;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_world::bindings::pad_get_accelerate as get_accelerate;
use sa_world::bindings::pad_get_steering_left_right as get_steering_left_right;
use sa_world::bindings::pad_get_steering_up_down as get_steering_up_down;
use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_mul_scalar;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_world::bindings::max_f;
use sa_world::bindings::min_f;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
orig! {
    fn scan_for_crimes(v: GPtr<u8>) = thiscall 0x6ADFF0 => crate::views::Automobile::scan_for_crimes_port;
    fn get_car_to_park_at_coors(v: GPtr<u8>, p: GPtr<u8>) -> f64 = cdecl 0x41D350 => unported;
    fn rcbandit_check_hit_wheels(v: GPtr<u8>) -> u32 = thiscall 0x6B45E0 => crate::views::Automobile::rcbandit_check_hit_wheels_port;
    fn find_player_slot_with_remote_vehicle_pointer(v: GPtr<u8>) -> i32 = cdecl 0x563FD0 => unported;
    fn do_soft_ground_resistance(v: GPtr<u8>, flags: GPtr<u32>) = thiscall 0x6A4AF0 => unported;
    fn play_horn_if_necessary(v: GPtr<u8>) = thiscall 0x6A3820 => crate::views::Automobile::play_horn_if_necessary_port;
    fn reconsider_route(v: GPtr<u8>) = cdecl 0x42FC40 => sa_pop::carctrl4::reconsider_route;
    fn v_process_control_inputs(v: GPtr<u8>, player: u32) = thiscall vslot 0x60 => unported;
    fn v_blow_up_car(v: GPtr<u8>, culprit: GPtr<u8>, in_cutscene: u32) = thiscall vslot 0xA4 => unported;
    fn v_break_tow_link(v: GPtr<u8>) -> u8 = thiscall vslot 0xF8 => unported;
}

fn player_field(base: usize) -> GPtr<u32> {
    g::<u32>(base + usize::from(PLAYER_IN_FOCUS.get()) * 0x190)
}

fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_math::fpu::st0;

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

fn sq3(p: GPtr<u8>, off: isize) -> X87 {
    let (a, b, cc) = (ld(p, off), ld(p, off + 4), ld(p, off + 8));
    a.fmul(a).fadd(b.fmul(b)).fadd(cc.fmul(cc))
}

use sa_world::world::common::entity_pos as pos_ptr;
use sa_core::timer::FRAME_COUNTER;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::collision::surface::WET_ROADS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_core::timer::TIME_STEP;
use sa_world::views::HandlingFlags;
use crate::views::HandlingData;
use sa_world::views::AutoPilotCarCtrlFlags;

#[hook]
impl Automobile {
    /// ; returns true when the caller (ProcessControl) must stop.
    ///
    /// Police chases: with the player in another vehicle, wanted level > 3, a chase mission (2..5)
    /// and the player faster than 0.3: flags |= 1, and |= 2 when the player is faster than 0.4
    /// while this car is slower than 0.3, or farther than 50 m; the RC Bandit (not
    /// remote-controlled) gets flag 1. Law enforcers scan for crimes (not abandoned / wrecked /
    /// player / remote / disabled).
    ///
    /// Abandoned: brake 1.0/0.5/0.2/0 by wheel contacts and speed; wrecked: brake 0.05; disabled
    /// player: handbrake when slow or in some driving tasks; trailer: no inputs and `BreakTowLink`
    /// without a tractor.
    #[hook(addr = 0x6b4800, conv = thiscall, name = "CAutomobile::ProcessAI", this = "CAutomobile",
           expect = "81 EC A4 00 00 00",
           route = "L2", hazards = "uninit-locals",
           recs = "driving,car-ai,grove-walk",
           note = "the parking probe's CColPoint is uninitialised in the original (zeroed here; ProcessLineOfSight writes it on a hit); the in-air control reuses argument slots for min/max operands")]
    pub fn process_ai(self, flags: GPtr<u32>) -> u8 {
        let col = get_col_model(self.into());
        self.auto_pilot().car_ctrl_flags().write(AutoPilotCarCtrlFlags::from_bits_retain(self.auto_pilot().car_ctrl_flags().read().bits() & 0xFC));
        let idx = self.auto_pilot().vehicle_recording_id().read();
        if idx >= 0 && g::<u8>((0x97_D6C0 + idx as i32) as usize).read() == 0 {
            return 0;
        }
        chase_flags(self.into(), flags);
        centre_of_mass(self.into(), col, flags);
        let st = self.info().status().get();
        if !matches!(st, 4 | 5 | 0 | 8 | 9) && self.vehicle_flags().byte_intersects(VehicleFlags::IS_LAW_ENFORCER) {
            scan_for_crimes(self.into());
        }
        park_probe(self.into());

        let dl = rd::<u8>(self.ptr(), 0x36);
        match dl >> 3 {
            0 => player(self.into(), col, flags, false),
            8 => {
                if car_gun_just_down(get_pad(0)) as u32 & 0xFFFF != 0 && g::<u8>(0xC1_CC00).read() == 0 {
                    v_blow_up_car(self.into(), find_player_ped(-1), 0);
                    take_remote_controlled_car_from_player(1);
                }
                if self.model_index().read() == 0x1B9 && g::<u8>(0xC1_CC01).read() == 0 {
                    let mut p = [0f32; 3];
                    find_player_coors(GPtr::from_raw(p.as_mut_ptr()), -1);
                    if rcbandit_check_hit_wheels(self.into()) & 0xFFFF != 0 || self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
                        take_remote_controlled_car_from_player(1);
                        v_blow_up_car(self.into(), find_player_ped(-1), 0);
                    }
                }
                let remote = player_field(0xB7_CE48).read() as usize == self.ptr().addr();
                player(self.into(), col, flags, remote)
            }
            2 => {
                update_car_ai(self.into());
                physical_process_control(self.into());
                update_car_on_rails(self.into());
                let speed = ld(self.into(), 0x3C8).fmul_m(f32::from_bits(0x3CA3_D70A)).to_f32();
                let dl2 = self.num_drive_wheels_on_ground().read();
                self.num_contact_wheels().write(4);
                self.num_drive_wheels_on_ground_last_frame().write(dl2);
                self.num_drive_wheels_on_ground().write(4);
                calculate_gear_for_simple_car(
                    Vehicle::from(self).handling_data().read().byte_add(0x2C),
                    speed,
                    self.ptr().byte_add(0x4B4),
                );
                let m: MatrixLink = self.matrix().get();
                let w = st0(process_wheel_rotation(
                    self.into(),
                    0,
                    m.ptr().byte_add(0x10),
                    self.ptr().byte_add(0x44),
                    f32::from_bits(0x3EB3_3333),
                ));
                for off in [0x828isize, 0x82C, 0x830, 0x834] {
                    wr::<f32>(self.ptr(), off, w.fadd_m(rd::<f32>(self.ptr(), off)).to_f32());
                }
                play_horn_if_necessary(self.into());
                let h = self.horn_counter().read();
                if h > 0 {
                    self.horn_counter().write(h - 1);
                }
                self.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
                1
            }
            3 | 12 => {
                update_car_ai(self.into());
                steer_ai_car_with_physics(self.into());
                reconsider_route(self.into());
                play_horn_if_necessary(self.into());
                if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED) {
                    let al = rd::<u8>(self.ptr(), 0x428) | 0x20;
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(1.0);
                    wr::<u8>(self.ptr(), 0x428, al);
                }
                let si = GPtr::from_addr(0xB7_9538);
                let sand = (0..4isize).any(|i| {
                    !ge(ld(self.into(), 0x7D4 + 4 * i), c(0x3F80_0000))
                        && get_adhesion_group(si, u32::from(rd::<u8>(self.ptr(), 0x747 + 0x2C * i))) == 4
                });
                let model = self.model_index().read();
                if !sand || model == 0x1B9 || model == 0x1EF || model == 0x1A8 {
                    return 0;
                }
                self.automobile_flags().update(|f| f | AutomobileFlags::IS_BOGGED_DOWN_IN_SAND);
                let gsand = x(WET_ROADS.get());
                let s = if !le(gsand, X87::zero()) {
                    c(0x3F80_0000)
                        .fsub(gsand)
                        .fmul_m(self.mass().read())
                        .fmul_m(TIME_STEP.get())
                        .fmul_m(ONE_OVER_200_87102C.get())
                        .fchs()
                } else {
                    x(TIME_STEP.get())
                        .fmul_m(self.mass().read())
                        .fmul_m(ONE_OVER_200_87102C.get())
                        .fchs()
                };
                let mut out = CVector::default();
                let f = rv(
                    scalar_mul_vector(GPtr::from_raw(&mut out).cast(), s.to_f32(), self.ptr().byte_add(0x44)),
                    0,
                );
                apply_move_force(self.into(), f);
                0
            }
            4 => {
                for off in [0x8E8isize, 0x8EC, 0x8F0, 0x8F4] {
                    if rd::<u32>(self.ptr(), off) != 0 {
                        self.vehicle_flags2().byte_insert(VehicleFlags2::RESTING_ON_PHYSICAL);
                    }
                }
                let sub = self.sub_kind().read().into_raw() as u32;
                if sub == 3 || (sub == 4 && !ge(sq3(self.into(), 0x44), c(0x3DCC_CCCD))) {
                    self.brake_pedal().write(1.0);
                }
                let brake = if self.vehicle_flags2().byte_intersects(VehicleFlags2::RESTING_ON_PHYSICAL) {
                    0x3F00_0000
                } else if !ge(sq3(self.into(), 0x44), c(0x3C23_D70A)) {
                    0x3E4C_CCCD
                } else {
                    0
                };
                self.brake_pedal().write(f32::from_bits(brake));
                let al = rd::<u8>(self.ptr(), 0x428) & 0xDF;
                let horn = self.alarm_state().read();
                wr::<u8>(self.ptr(), 0x428, al);
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                if horn == 0 || horn == 0xFFFF || dl & 0xF8 == 0x28 {
                    self.horn_counter().write(0);
                }
                if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED) {
                    wr::<u8>(self.ptr(), 0x428, al | 0x20);
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(1.0);
                }
                0
            }
            5 => {
                self.brake_pedal().write(f32::from_bits(0x3D4C_CCCD));
                self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
                stop_inputs(self)
            }
            9 => {
                let brake_on = if !ge(st0(vector_magnitude_sqr(self.ptr().byte_add(0x44)).to_f64()), c(0x3C23_D70A)) {
                    true
                } else {
                    let d: Ped = self.driver().get();
                    if d.is_null() || ped_is_player(d.into()) == 0 {
                        false
                    } else {
                        let d: Ped = self.driver().get();
                        (d.ped_state().read() as u32) == 0x3F
                            || [0x337, 0x339, 0x329].iter().any(|&t| {
                                let tm = rd::<GPtr<u8>>(self.driver().get().into(), 0x47C).byte_add(4);
                                !find_active_task_by_type(tm, (t as u32) as i32).is_null()
                            })
                    }
                };
                if brake_on {
                    self.brake_pedal().write(1.0);
                    self.gas_pedal().write(0.0);
                    self.vehicle_flags().byte_insert(VehicleFlags::IS_HANDBRAKE_ON);
                } else {
                    self.brake_pedal().write(0.0);
                    self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
                }
                stop_inputs(self)
            }
            10 => {
                self.brake_pedal().write(0.0);
                self.vehicle_flags().byte_remove(VehicleFlags::IS_HANDBRAKE_ON);
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                if rd::<u32>(self.ptr(), 0x4C4) == 0 {
                    v_break_tow_link(self.into());
                }
                0
            }
            _ => 0,
        }
    }
}

fn stop_inputs(this: Automobile) -> u8 {
    this.steer_angle().write(f32::from_bits(0));
    this.gas_pedal().write(f32::from_bits(0));
    if has_valid_45c(this.into()) as u8 == 0 {
        this.horn_counter().write(0);
    }
    0
}

fn chase_flags(this: GPtr<u8>, flags: GPtr<u32>) {
    let automobile = Automobile::from(this);
    let pv = find_player_vehicle(-1, 0);
    let chase = 'c: {
        if pv.is_null() || find_player_vehicle(-1, 0) == this {
            break 'c false;
        }
        let w = rd::<GPtr<u8>>(find_player_ped(-1), 0x480);
        let wanted = if w.is_null() {
            GPtr::<u8>::from_addr(0)
        } else {
            rd::<GPtr<u8>>(w, 0)
        };
        if rd::<i32>(wanted, 0x2C) <= 3 {
            break 'c false;
        }
        matches!(automobile.auto_pilot().car_mission().read(), 2..=5)
    };
    if chase {
        let sp = find_player_speed(-1);
        if !le(sq3(sp, 0).fsqrt(), c(0x3E99_999A)) {
            flags.write(flags.read() | 1);
            let fast = !le(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(find_player_speed(-1)))), c(0x3ECC_CCCD))
                && !ge(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44)))), c(0x3E99_999A));
            if fast {
                flags.write(flags.read() | 2);
            } else {
                let mut pc = [0f32; 3];
                let p = find_player_coors(GPtr::from_raw(pc.as_mut_ptr()), -1);
                let mut d = [0f32; 3];
                let r = vector_sub(GPtr::from_raw(d.as_mut_ptr()).cast(), pos_ptr(this), p.cast());
                if !le(st0(vector_magnitude(r.cast::<u32>())), c(0x4248_0000)) {
                    flags.write(flags.read() | 2);
                }
            }
            return;
        }
    }
    if automobile.model_index().read() == 0x1B9 && automobile.info().status().get() != 8 {
        flags.write(flags.read() | 1);
    }
}

fn centre_of_mass(this: GPtr<u8>, col: GPtr<u8>, flags: GPtr<u32>) {
    let automobile = Automobile::from(this);
    let copy_com = |this: GPtr<u8>| {
        let h = rd::<GPtr<u8>>(this, 0x384);
        for k in 0..3isize {
            wr::<u32>(this, 0xA4 + 4 * k, rd::<u32>(h, 0x14 + 4 * k));
        }
    };
    if flags.read() & 1 != 0 || g::<u8>(0x96_914C).read() != 0 {
        let z = ld(this, 0x878)
            .fmul_m(THREE_TENTHS.get())
            .fsub_m(automobile.front_height_above_road().read());
        automobile.centre_of_mass().z().write(z.to_f32());
        return;
    }
    if automobile.info().status().get() != 3 {
        copy_com(this);
        return;
    }
    let mut f = automobile.handling_flags_int_value().read() as u32;
    if f & 0x1_0000 != 0 {
        let cd = rd::<GPtr<u8>>(col, 0x2C);
        if automobile.auto_pilot().car_mission().read() != 0 && !cd.is_null() && rd::<i8>(cd, 6) > 0 {
            let lines = rd::<GPtr<u8>>(cd, 0x10);
            f |= 8;
            let y = ld(lines, 0x24).fadd_m(rd::<f32>(lines, 4)).fmul_m(HALF.get());
            automobile.centre_of_mass().y().write(y.to_f32());
        } else {
            copy_com(this);
            f &= 0xFFFF_FFF7;
        }
        automobile.handling_flags_int_value().write(f as i32);
    }
    if automobile.handling_flags().byte_intersects(HandlingFlags::NPC_ANTI_ROLL) {
        let h = automobile.handling_data().get();
        let z = ld(col, 8)
            .fsub_m(h.centre_of_mass().z().read())
            .fmul_m(TWO_FIFTHS.get())
            .fadd_m(h.centre_of_mass().z().read());
        automobile.centre_of_mass().z().write(z.to_f32());
    }
}

fn park_probe(this: GPtr<u8>) {
    let automobile = Automobile::from(this);
    let al = rd::<u8>(this, 0x42C);
    if al & 8 == 0 || al & 4 != 0 || automobile.created_by().read() == 2 || automobile.auto_pilot().car_mission().read() != 1 {
        return;
    }
    let fc = FRAME_COUNTER.get();
    if (u32::from(rd::<u8>(this, 0x20)).wrapping_add(fc)) & 0xF != 0 {
        return;
    }
    let model = automobile.model_index().read();
    if model == 0x1A4 || model == 0x1B6 {
        return;
    }
    let m = GPtr::<u8>::from(automobile.matrix().read());
    let pos = pos_ptr(this);
    let mut a = CVector::default();
    let ap = vector_mul_scalar(GPtr::from_raw(&mut a).cast(), m, 3.0);
    let mut b = CVector::default();
    let bp = vector_mul_scalar(GPtr::from_raw(&mut b).cast(), m.byte_add(0x10), 10.0);
    let mut cc = CVector::default();
    let cp = vector_add(GPtr::from_raw(&mut cc).cast(), pos, bp);
    let mut target = CVector::default();
    let tp = GPtr::from_raw(&mut target).cast::<u8>();
    vector_add(tp, cp, ap);
    // L2c: the colpoint, La4: the hit entity
    let mut colpoint = [0u32; 0x2C / 4];
    let mut hit = GPtr::<u8>::from_addr(0);
    let ok = process_line_of_sight(
        pos,
        tp,
        GPtr::from_raw(colpoint.as_mut_ptr()).cast(),
        GPtr::from_raw(&mut hit).cast(),
        1,
        1,
        1,
        0,
        0,
        0,
        0,
        0,
    );
    if ok != 0 && hit != this {
        return;
    }
    get_car_to_park_at_coors(this, tp);
}

fn player(this: GPtr<u8>, col: GPtr<u8>, flags: GPtr<u32>, remote: bool) -> u8 {
    let automobile = Automobile::from(this);
    if !remote {
        let d = GPtr::<u8>::from(automobile.driver().read());
        if d.is_null() || matches!(Ped::from(d).ped_state().read() as u32, 0x3D | 0x3A | 0x3F) {
            return 0;
        }
    }
    let d = GPtr::<u8>::from(automobile.driver().read());
    let pad = if d.is_null() {
        GPtr::from_addr(0)
    } else {
        get_pad_from_player(d)
    };
    prune_references(this.into());
    if remote {
        let slot = find_player_slot_with_remote_vehicle_pointer(this);
        if slot >= 0 {
            v_process_control_inputs(this, slot as u32);
        }
    } else {
        let n = automobile.driver().get().ped_type().read() as u32;
        if n == 0 || n == 1 {
            v_process_control_inputs(this, n);
        }
    }
    let sub = automobile.sub_kind().raw().read() as u32;
    let model = automobile.model_index().read();
    if automobile.info().status().get() == 0
        && sub != 3
        && (model == 0x21B || sub != 4)
        && model != 0x259
        && model != 0x1B0
    {
        do_drive_by_shootings(this);
    }

    // the centre-of-mass lean in the air
    let t = player_field(0xB7_CE98).read();
    let h = GPtr::<u8>::from(automobile.handling_data().read());
    let sub = automobile.sub_kind().raw().read() as u32;
    if t > 500 && sub != 3 && sub != 4 {
        let v = (t - 500).min(1000);
        let mut lean = xi(v as i32).fmul_m(ONE_OVER_500.get()).to_f32();
        let m = GPtr::<u8>::from(automobile.matrix().read());
        if !le(ld(m, 0x28), c(0xBECC_CCCD)) && !pad.is_null() {
            if le(ld(m, 8), X87::zero()) {
                lean = x(lean).fmul_m(MINUS_ONE.get()).to_f32();
            }
            let lr = (get_steering_left_right(pad) as u32) as u16 as i16;
            let h = automobile.handling_data().get();
            let z = xi(i32::from(lr))
                .fmul_m(ONE_OVER_128.get())
                .fmul_m(rd::<f32>(col, 0x14))
                .fmul_m(g::<f32>(0x8D_3138).read())
                .fmul_m(lean)
                .fadd_m(h.centre_of_mass().z().read());
            automobile.centre_of_mass().z().write(z.to_f32());
        } else {
            let z = x(g::<f32>(0x8D_3138).read())
                .fmul_m(rd::<f32>(col, 0x14))
                .fmul_m(HALF.get())
                .fsubr_m(HandlingData::from(h).centre_of_mass().z().read());
            automobile.centre_of_mass().z().write(z.to_f32());
        }
    } else {
        automobile.centre_of_mass().z().bits().write(HandlingData::from(h).centre_of_mass().z().bits().read());
    }

    let sub = automobile.sub_kind().raw().read() as u32;
    if automobile.num_contact_wheels().read() == 0 && !pad.is_null() && sub != 3 && sub != 4 {
        air_control(this, pad, sub);
    }
    do_soft_ground_resistance(this, flags);
    0
}

fn air_control(this: GPtr<u8>, pad: GPtr<u8>, sub: u32) {
    let automobile = Automobile::from(this);
    // La0: the control strength
    let base = if sub == 1 {
        f32::from_bits(0x3B23_D70A)
    } else {
        st0(get_fat_and_muscle_modifier(0xE))
            .fmul_m(SEVEN_TEN_THOUSANDTHS.get())
            .to_f32()
    };
    let r = c(0x453B_8000).fdiv_m(automobile.turn_mass().read()).to_f32();
    let strength = st0(min_f(1.0f32.to_bits(), r.to_bits()).to_f64())
        .fmul_m(base)
        .fmul_m(automobile.turn_mass().read())
        .to_f32();
    // L9c: left/right, La4: up/down
    let lr = (get_steering_left_right(pad) as u32) as u16 as i16;
    let mut lr = xi(i32::from(lr)).fmul_m(ONE_OVER_128.get()).to_f32();
    let ud = (get_steering_up_down(pad) as u32) as u16 as i16;
    let mut ud = xi(i32::from(ud)).fmul_m(ONE_OVER_128.get()).to_f32();
    let small = c(0x3D4C_CCCD);
    if USE_MOUSE_3RD_PERSON.get() != 0 && !ge(x(lr).fabs(), small) && !ge(x(ud).fabs(), small) {
        let clamp = |addr: usize| {
            let v = x(g::<f32>(addr).read())
                .fmul_m(f32::from_bits(0x3CA3_D70A))
                .to_f32();
            let v = st0(max_f(-1.5, v).to_f64()).to_f32();
            st0(min_f(1.5f32.to_bits(), v.to_bits()).to_f64()).to_f32()
        };
        lr = clamp(0xB7_3424);
        ud = clamp(0xB7_3428);
    }
    let ts = TIME_STEP.get();
    let lim = c(0x3CA3_D70A);
    // the shared turn-speed test: (d < 0.02 && axis < 0) || (d > -0.02 && axis > 0)
    let wants = |d: X87, axis: f32| {
        if !ge(d, lim) && !ge(x(axis), X87::zero()) {
            return true;
        }
        !le(d, lim.fchs()) && !le(x(axis), X87::zero())
    };
    let turn = |this: GPtr<u8>, point_axis: isize, force_axis: isize, axis: f32| {
        let m = rd::<GPtr<u8>>(this, 0x14);
        let mut pc = CVector::default();
        let point = rv(
            vector_add(
                GPtr::from_raw(&mut pc).cast(),
                this.byte_add(0xA4),
                m.byte_add(point_axis),
            ),
            0,
        );
        let s = x(ts).fmul_m(axis).fmul_m(strength).to_f32();
        let mut fc = CVector::default();
        let force = rv(
            scalar_mul_vector(GPtr::from_raw(&mut fc).cast(), s, m.byte_add(force_axis)),
            0,
        );
        apply_turn_force(this, force, point);
    };
    if get_hand_brake(pad) as u32 & 0xFFFF != 0 {
        let m = GPtr::<u8>::from(automobile.matrix().read());
        let d = st0(dot_product(this.byte_add(0x50), m.byte_add(0x20)).to_f64());
        if wants(d, lr) {
            turn(this, 0x10, 0, lr);
        }
    } else if get_accelerate(pad) & 0xFFFF == 0 {
        let m = GPtr::<u8>::from(automobile.matrix().read());
        let d = st0(dot_product(this.byte_add(0x50), m.byte_add(0x10)).to_f64());
        if wants(d, lr) {
            turn(this, 0x20, 0, lr);
        }
    }
    if get_accelerate(pad) & 0xFFFF != 0 {
        return;
    }
    let m = GPtr::<u8>::from(automobile.matrix().read());
    let d = st0(dot_product(this.byte_add(0x50), m).to_f64());
    if wants(d, ud) {
        turn(this, 0x10, 0x20, ud);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PROCESS_AI];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
