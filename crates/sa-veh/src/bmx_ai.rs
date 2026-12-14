//! `CBmx::ProcessAI`, the BMX's per-status driver (rider input,
//! pedalling and sprint energy, simple / physical AI, abandoned, wrecked, disabled). Ported from
//! the 1.0 US bytes (gta-reversed has no code for it).

use crate::rdata::{ONE_OVER_500_8714C4, ONE_OVER_125, THREE_TENTHS_8714CC, TWO_FIFTHS_8714D0};
use sa_core::rdata::{HALF, ONE, ONE_OVER_128, ONE_OVER_255, ONE_AND_A_QUARTER, ONE_AND_A_HALF, TWO_AND_TWO_FIFTHS, SEVEN_TENTHS};
use sa_world::views::{Ped};
use crate::views::{BikeFlags};
use sa_core::view::View;
use crate::views::{Bmx};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{rd, wr, x, xi};

use crate::bindings::calculate_gear_for_simple_car;
use crate::bindings::do_drive_by_shootings;
use crate::bindings::do_soft_ground_resistance;
use crate::bindings::process_wheel_rotation;
use sa_core::bindings::vector_magnitude;
use sa_pop::bindings::car_gun_just_down;
use sa_pop::bindings::steer_ai_car_with_physics;
use sa_pop::bindings::update_car_ai;
use sa_pop::bindings::update_car_on_rails;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::get_button_sprint_results;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::physical_process_control;
use crate::bindings::activate_bomb;
use sa_core::bindings::clump_get_association as get_association;
use sa_world::bindings::prune_references;
use sa_world::bindings::handle_sprint_energy;
use sa_world::bindings::pad_get_accelerate as get_accelerate;
use sa_world::bindings::pad_get_steering_left_right as get_steering_left_right;
use sa_world::bindings::player_control_button_sprint as control_button_sprint;
use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_world::bindings::max_f;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
orig! {
    fn process_bunny_hop(v: GPtr<u8>) = thiscall 0x6C0590 => crate::views::Bike::bmx_process_bunny_hop_port;
    /// Bool in AL
    fn get_accelerate_just_down(pad: GPtr<u8>) -> u32 = thiscall 0x540440 => unported;
    fn update_stats_when_cycling(sprint: u32, v: GPtr<u8>) = cdecl 0x55C780 => unported;
    fn play_horn_if_necessary(v: GPtr<u8>) = thiscall 0x6B7130 => crate::views::Bike::play_horn_if_necessary_port;
    fn reduce_horn_counter(v: GPtr<u8>) = thiscall 0x6B5F90 => crate::views::Bike::reduce_horn_counter_port;
    fn v_process_control_inputs(v: GPtr<u8>, player: u32) = thiscall vslot 0x60 => unported;
}

const F1: u32 = 0x3F80_0000;

fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_math::fpu::st0;

fn ts() -> f32 {
    TIME_STEP.get()
}

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_core::timer::TIME_STEP;
use sa_world::views::AutoPilotCarCtrlFlags;

fn sq3(p: GPtr<u8>, off: isize) -> X87 {
    let (a, b, cc) = (ld(p, off), ld(p, off + 4), ld(p, off + 8));
    a.fmul(a).fadd(b.fmul(b)).fadd(cc.fmul(cc))
}

fn add_flags(flags: GPtr<u32>) {
    flags.write(flags.read().wrapping_add(2));
}

#[hook]
impl Bmx {
    /// ; always returns true.
    ///
    /// Simple: car AI, physics, rails, gear, both wheel rotations (`ProcessWheelRotation`, radius =
    /// model wheel scale / 2), horn. Abandoned / wrecked / disabled: brakes and inputs reset.
    ///
    /// The original reuses its argument slot (the flags pointer) as a float local once done with
    /// it.
    #[hook(addr = 0x6c1470, conv = thiscall, name = "CBmx::ProcessAI", this = "CBmx",
           expect = "83 EC 44 53 55 56 8B F1",
           route = "L2", hazards = "stack-residue",
           recs = "driving",
           note = "the original continues through the protection fragment 0x401797 (`mov eax, [esi+0x460]; jmp 0x6C1A04`); own argument slot rewritten")]
    pub fn process_ai(self, flags: GPtr<u32>) -> u8 {
        let mi = crate::common::model_info(i32::from(self.model_index().read() as i16));
        self.auto_pilot().car_ctrl_flags().write(AutoPilotCarCtrlFlags::from_bits_retain(self.auto_pilot().car_ctrl_flags().read().bits() & 0xFC));
        self.is_freewheeling().write_raw(0);
        match self.info().status().get() {
            0 => {
                add_flags(flags);
                self.bike_flags().update(|f| f.difference(BikeFlags::GETTING_PICKED_UP));
                let d: Ped = self.driver().get();
                if !d.is_null() && ped_is_player(d.into()) != 0 {
                    player(self.into(), flags);
                }
            }
            1 => add_flags(flags),
            2 => {
                update_car_ai(self.into());
                physical_process_control(self.into());
                update_car_on_rails(self.into());
                let speed = ld(self.into(), 0x3C8).fmul_m(f32::from_bits(0x3CA3_D70A)).to_f32();
                let dl = self.num_drive_wheels_on_ground().read();
                self.no_of_contact_wheels().write(2);
                self.num_drive_wheels_on_ground_last_frame().write(dl);
                self.num_drive_wheels_on_ground().write(2);
                calculate_gear_for_simple_car(
                    Vehicle::from(self).handling_data().read().byte_add(0x2C),
                    speed,
                    self.ptr().byte_add(0x4B4),
                );
                for (k, off) in [(0x40isize, 0x750isize), (0x44, 0x754)] {
                    let r = ld(mi, k).fmul_m(HALF.get()).to_f32();
                    let fwd = GPtr::<u8>::from(self.matrix().read()).byte_add(0x10);
                    let w = st0(process_wheel_rotation(self.into(), 0, fwd, self.ptr().byte_add(0x44), r));
                    wr::<f32>(self.ptr(), off, w.fadd_m(rd::<f32>(self.ptr(), off)).to_f32());
                }
                play_horn_if_necessary(self.into());
                reduce_horn_counter(self.into());
                self.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                self.control_pedaling().write(0.0);
            }
            3 => {
                update_car_ai(self.into());
                steer_ai_car_with_physics(self.into());
                play_horn_if_necessary(self.into());
                add_flags(flags);
                let dl = self.bike_flags().read().bits() & 0x7F;
                self.bike_flags().write(BikeFlags::from_bits_retain(dl));
                if self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED) {
                    let al = rd::<u8>(self.ptr(), 0x428) | 0x20;
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(f32::from_bits(F1));
                    wr::<u8>(self.ptr(), 0x428, al);
                } else {
                    self.bike_flags().write(BikeFlags::from_bits_retain(dl & 0xF7));
                }
                if !le(ld(self.into(), 0x818), X87::zero()) {
                    let d = if !le(ld(self.into(), 0x818), c(0x40A0_0000)) {
                        x(ts()).fmul_m(f32::from_bits(0x3CA3_D70A))
                    } else {
                        let d = x(ts()).fmul_m(f32::from_bits(0x3C23_D70A));
                        if self.vehicle_flags2().byte_intersects(VehicleFlags2::USE_CAR_CHEATS) {
                            d.fadd(d)
                        } else {
                            d
                        }
                    };
                    self.control_pedaling().write(d.fsubr_m(self.control_pedaling().read()).to_f32());
                    if !ge(ld(self.into(), 0x818), X87::zero()) {
                        self.control_pedaling().write(0.0);
                    }
                }
            }
            4 => {
                self.brake_pedal().write(0.0);
                let slow = !ge(sq3(self.into(), 0x44), c(0x3C23_D70A));
                let on = slow || self.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND);
                let al = rd::<u8>(self.ptr(), 0x428);
                wr::<u8>(self.ptr(), 0x428, if on { al | 0x20 } else { al & 0xDF });
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                let occupied =
                    self.driver().bits().read() != 0 || self.passengers().at(0).bits().read() != 0 || self.vehicle_flags().byte_intersects(VehicleFlags::IS_BEING_CAR_JACKED);
                if occupied && !self.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND) {
                    add_flags(flags);
                }
                let al = rd::<u8>(self.ptr(), 0x42A);
                self.ride_anim_data().anim_lean_left().write(0.0);
                self.ride_anim_data().anim_lean_fwd().write(0.0);
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                self.control_pedaling().write(0.0);
                if al & 8 != 0 {
                    let a = rd::<u8>(self.ptr(), 0x428) | 0x20;
                    self.gas_pedal().write(0.0);
                    self.brake_pedal().write(f32::from_bits(F1));
                    wr::<u8>(self.ptr(), 0x428, a);
                }
            }
            5 => {
                let cl = rd::<u8>(self.ptr(), 0x428) | 0x20;
                let al = self.bike_flags().read().bits() & 0x7F;
                self.brake_pedal().write(f32::from_bits(0x3D4C_CCCD));
                wr::<u8>(self.ptr(), 0x428, cl);
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                self.bike_flags().write(BikeFlags::from_bits_retain(al));
                self.control_pedaling().write(0.0);
                self.ride_anim_data().anim_lean_left().write(0.0);
                self.ride_anim_data().anim_lean_fwd().write(0.0);
            }
            9 => {
                let al = rd::<u8>(self.ptr(), 0x428);
                if !ge(sq3(self.into(), 0x44), c(0x3C23_D70A)) {
                    self.brake_pedal().write(f32::from_bits(F1));
                    wr::<u8>(self.ptr(), 0x428, al | 0x20);
                } else {
                    self.brake_pedal().write(0.0);
                    wr::<u8>(self.ptr(), 0x428, al & 0xDF);
                }
                self.steer_angle().write(0.0);
                self.gas_pedal().write(0.0);
                self.horn_counter().write(0);
                add_flags(flags);
                self.bike_flags().update(|f| f.difference(BikeFlags::WHEELIE_FOR_CAMERA));
                self.control_pedaling().write(0.0);
            }
            _ => {}
        }
        pedalling(self.into());
        1
    }
}

fn player(this: GPtr<u8>, flags: GPtr<u32>) {
    let bmx = Bmx::from(this);
    let driver = GPtr::<u8>::from(bmx.driver().read());
    v_process_control_inputs(this, u32::from(rd::<u8>(driver, 0x598)));
    let pad = get_pad_from_player(GPtr::<u8>::from(bmx.driver().read()));
    let ped = GPtr::<u8>::from(bmx.driver().read());
    let bh = GPtr::<u8>::from(bmx.bike_handling().read());
    let h = bmx.handling_data().get();
    let lean = bmx.ride_anim_data().lean_fwd().read();
    let min_speed = |this: GPtr<u8>| {
        if !le(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44)))), c(0x3DCC_CCCD)) {
            c(0x3DCC_CCCD)
        } else {
            st0(vector_magnitude(GPtr::<u8>::cast::<u32>(this.byte_add(0x44))))
        }
    };
    // the pedal / brake lean torque
    let torque = if !ge(x(lean), X87::zero()) {
        wr::<f32>(
            this,
            0xA8,
            ld(bh, 0xC).fmul_m(lean).fadd_m(h.centre_of_mass().y().read()).to_f32(),
        );
        let braking = x(bmx.brake_pedal().read()).fcom(X87::zero()).test_parity(0x44)
            || bmx.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON);
        if braking && bmx.no_of_contact_wheels().read() != 0 {
            None
        } else {
            let mv = min_speed(this);
            let f = if bmx.model_index().read() == 0x1D4 {
                ld(this, 0x49C)
                    .fmul_m(SEVEN_TENTHS.get())
                    .fadd_m(f32::from_bits(0x3E99_999A))
            } else {
                ld(this, 0x49C).fadd_m(ONE.get()).fmul_m(HALF.get())
            };
            let bh = bmx.bike_handling().get();
            Some(
                f.fmul_m(bh.lean_bak_force().read())
                    .fmul_m(bmx.turn_mass().read())
                    .fmul_m(bmx.ride_anim_data().lean_fwd().read())
                    .fmul(mv)
                    .to_f32(),
            )
        }
    } else {
        wr::<f32>(
            this,
            0xA8,
            ld(bh, 4).fmul_m(lean).fadd_m(h.centre_of_mass().y().read()).to_f32(),
        );
        if ge(ld(this, 0x4A0), X87::zero()) && bmx.no_of_contact_wheels().read() != 0 {
            None
        } else {
            let mv = min_speed(this);
            let bh = GPtr::<u8>::from(bmx.bike_handling().read());
            Some(
                ld(bh, 8)
                    .fmul_m(bmx.turn_mass().read())
                    .fmul(mv)
                    .fmul_m(bmx.ride_anim_data().lean_fwd().read())
                    .to_f32(),
            )
        }
    };
    if let Some(k) = torque {
        let m = GPtr::<u8>::from(bmx.matrix().read());
        let mut pc = CVector::default();
        let point = rv(
            vector_add(
                GPtr::from_raw(&mut pc).cast(),
                this.byte_add(0xA4),
                m.byte_add(0x10),
            ),
            0,
        );
        let s = x(ts()).fmul_m(k).fchs().to_f32();
        let mut fc = CVector::default();
        let force = rv(
            scalar_mul_vector(GPtr::from_raw(&mut fc).cast(), s, m.byte_add(0x20)),
            0,
        );
        apply_turn_force(this, force, point);
    }
    prune_references(this.into());
    if bmx.info().status().get() == 0 {
        do_drive_by_shootings(this);
    }
    do_soft_ground_resistance(this, flags);

    // in-air steering roll (all compressions exactly 1.0)
    if (0..4isize).all(|i| bmx.wheel_ratios().at(i as usize).bits().read() == F1) {
        let m = GPtr::<u8>::from(bmx.matrix().read());
        let d = st0(dot_product(this.byte_add(0x50), m.byte_add(0x20)).to_f64()).to_f32();
        let lim = c(0x3D23_D70A);
        let lr0 = || i32::from((get_steering_left_right(pad) as u32) as u16 as i16);
        let wants = if !ge(x(d), lim) && !ge(xi(lr0()), X87::zero()) {
            true
        } else {
            !ge(lim.fchs(), x(d)) && !le(xi(lr0()), X87::zero())
        };
        if wants {
            let m = GPtr::<u8>::from(bmx.matrix().read());
            let t = ts();
            let lr = lr0();
            let s = xi(lr)
                .fmul_m(ONE_OVER_128.get())
                .fmul_m(bmx.turn_mass().read())
                .fmul_m(t)
                .fmul_m(ONE_OVER_500_8714C4.get())
                .to_f32();
            let mut fc = CVector::default();
            let force = rv(scalar_mul_vector(GPtr::from_raw(&mut fc).cast(), s, m), 0);
            let point = rv(m, 0x10);
            apply_turn_force(this, force, point);
        }
    }
    process_bunny_hop(this);
    let assoc = get_association(bmx.driver().get().rw_object().read(), 0xD0);
    let strong = !le(st0(control_button_sprint(ped, 1)), c(0x3F99_999A))
        || (!le(st0(get_button_sprint_results(ped, 1)), c(F1))
            && !assoc.is_null()
            && !le(ld(assoc, 0x18), c(0x3F00_0000)));
    if strong {
        bmx.bike_flags().update(|f| f | BikeFlags::PLAYER_BOOST);
        bmx.control_pedaling().bits().write(rd::<u32>(Ped::from(ped).player_data().read(), 0x1C));
    } else {
        let acc = get_accelerate(pad) as u16 as i16;
        let r = xi(i32::from(acc))
            .fmul_m(ONE_OVER_255.get())
            .fmul_m(HALF.get())
            .fsubr_m(ONE.get())
            .to_f32();
        let rate = st0(max_f(0.5, r).to_f64()).to_f32();
        handle_sprint_energy(ped, 0, rate);
        if !le(st0(get_button_sprint_results(ped, 1)), X87::zero()) {
            bmx.control_pedaling().write(4.9);
            if !ld(this, 0x49C).fcom(X87::zero()).test_parity(0x44)
                && !ld(this, 0x4A0).fcom(X87::zero()).test_parity(0x44)
            {
                bmx.gas_pedal().bits().write(F1);
            }
        } else if ge(ld(Ped::from(ped).player_data().read(), 0x18), X87::zero()) {
            bmx.control_pedaling().write(0.0);
        } else if get_accelerate_just_down(pad) as u8 != 0 {
            bmx.control_pedaling().write(4.9);
        } else {
            let v = ld(this, 0x818).fsub_m(TWO_FIFTHS_8714D0.get()).to_f32();
            bmx.control_pedaling().write(st0(max_f(0.0, v).to_f64()).to_f32());
        }
    }
    update_stats_when_cycling(u32::from((bmx.bike_flags().read().bits() >> 5) & 1), this);
    if car_gun_just_down(pad) as u32 & 0xFFFF != 0 {
        activate_bomb(this);
    }
}

fn pedalling(this: GPtr<u8>) {
    let d = rd::<GPtr<u8>>(this, 0x460);
    let half = c(0x3F00_0000);
    if !d.is_null() {
        let clump = |this: GPtr<u8>| rd::<GPtr<u8>>(rd::<GPtr<u8>>(this, 0x460), 0x18);
        let mut a = get_association(rd::<GPtr<u8>>(d, 0x18), 0xC7);
        if a.is_null() || !ge(ld(a, 0x18), half) {
            a = get_association(clump(this), 0xC6);
        }
        let mut b = get_association(clump(this), 0xCA);
        if b.is_null() || !ge(ld(b, 0x18), half) {
            b = get_association(clump(this), 0xCB);
            if b.is_null() || !ge(ld(b, 0x18), half) {
                b = get_association(clump(this), 0xCC);
            }
        }
        let a_on = !a.is_null() && !le(ld(a, 0x18), half);
        let b_on = !b.is_null() && !le(ld(b, 0x18), half);
        if a_on || b_on {
            wr::<u32>(this, 0x49C, 0);
            if rd::<u8>(this, 0x428) & 0x20 != 0 {
                return;
            }
            if (0..4isize).any(|i| !ge(ld(this, 0x710 + 4 * i), c(F1))) {
                wr::<u8>(this, 0x834, 1);
            }
            return;
        }
    }
    if le(ld(this, 0x818), c(0x40A0_0000)) {
        return;
    }
    if ge(ld(this, 0x718), c(F1)) && ge(ld(this, 0x71C), c(F1)) {
        return;
    }
    let m = rd::<GPtr<u8>>(this, 0x14);
    let h = rd::<GPtr<u8>>(this, 0x384);
    let v = ld(this, 0x4C)
        .fmul_m(rd::<f32>(m, 0x18))
        .fadd(ld(this, 0x48).fmul_m(rd::<f32>(m, 0x14)))
        .fadd(ld(this, 0x44).fmul_m(rd::<f32>(m, 0x10)))
        .fdiv_m(rd::<f32>(h, 0x88))
        .fmul_m(ONE_AND_A_HALF.get())
        .fsubr_m(TWO_AND_TWO_FIFTHS.get());
    let two = c(0x4000_0000);
    // A4: the clamped push factor as stored
    let k = if !le(v, two) {
        two
    } else if !ge(v, X87::zero()) {
        X87::zero()
    } else {
        v
    };
    let k = if rd::<u8>(this, 0x36) & 0xF8 == 0 {
        let a4 = k.to_f32();
        st0(get_fat_and_muscle_modifier(5)).fmul_m(a4)
    } else if rd::<u8>(this, 0x42F) & 2 != 0 {
        k.fmul_m(ONE_AND_A_QUARTER.get())
    } else {
        k
    };
    let f = x(ts())
        .fmul_m(rd::<f32>(this, 0x8C))
        .fmul_m(THREE_TENTHS_8714CC.get())
        .fmul(k)
        .fmul_m(ONE_OVER_125.get());
    let m = rd::<GPtr<u8>>(this, 0x14);
    let force = CVector::new(
        f.fmul_m(rd::<f32>(m, 0x10)).to_f32(),
        f.fmul_m(rd::<f32>(m, 0x14)).to_f32(),
        f.fmul_m(rd::<f32>(m, 0x18)).to_f32(),
    );
    apply_move_force(this, force);
}

pub const HOOKS: &[HookReg] = &[HOOK_BMX_PROCESS_AI];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
