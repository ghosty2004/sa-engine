//! `CBike::ProcessControl`, the per-frame driver of every
//! two-wheeler (bikes, BMX, quad-style subclasses calling it). Ported from the 1.0 US bytes
//! (gta-reversed has no body for it), block by block with the x87 arithmetic through `X87`.

use crate::views::HandlingData;
use sa_world::views::HandlingFlags;
use crate::rdata::{FIVE_THOUSAND, FOUR_HUNDRED_THOUSAND, MINUS_ONE_OVER_250, MINUS_SEVEN_FIFTIETHS, ZERO_POINT_17453294, TWENTY_THOUSAND, ZERO_POINT_0016000001, ONE_OVER_125, THREE_FORTIETHS_8714A8, TWO_FIFTHS_87128C};
use sa_core::rdata::{PI_OVER_180, FORTY, FOUR, HALF, MINUS_ONE, MINUS_THREE_TENTHS, ONE, HUNDRED, THOUSAND, ZERO_POINT_2617994, QUARTER, ONE_OVER_500, ONE_OVER_200, ONE_FIFTIETH, ONE_TWENTIETH, ONE_TENTH, ONE_FIFTH, THREE_TENTHS, NINE_TENTHS, NINETEEN_TWENTIETHS};
use sa_world::views::Ped;
use crate::views::BikeFlags;
use sa_core::view::View;
use crate::views::Bike;
use sa_core::views::{Entity, EntityFlags};
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::find_player_ped;

use crate::common::{ftol32, g, rd, wr, x, xi};

use crate::bindings::audio_service;
use crate::bindings::calculate_drive_acceleration;
use crate::bindings::event_vehicle_on_fire_ctor;
use crate::bindings::event_vehicle_on_fire_dtor;
use crate::bindings::process_car_alarm;
use crate::bindings::process_siren_and_horn;
use crate::bindings::reset_player_breath;
use crate::bindings::update_clump_alpha;
use sa_core::bindings::fx_play;
use sa_input::bindings::get_pad;
use sa_pop::bindings::scan_for_ped_danger;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::apply_spring_collision;
use sa_world::bindings::apply_spring_collision_alt;
use sa_world::bindings::apply_spring_dampening;
use sa_world::bindings::do_extra_air_resistance_for_player;
use sa_world::bindings::event_group_add;
use sa_world::bindings::fx_create_system as create_fx_system;
use sa_world::bindings::fx_kill;
use sa_world::bindings::get_adhesion_group;
use sa_world::bindings::get_adhesive_limit;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::get_roughness;
use sa_world::bindings::get_skidmark_type;
use sa_world::bindings::get_wet_multiplier;
use sa_world::bindings::pad_start_shake as start_shake;
use sa_world::bindings::physical_process_control;
use sa_world::bindings::vector_magnitude_sqr;
use crate::bindings::area_check_stub;
use crate::bindings::process_delayed_explosion;
use sa_core::bindings::clump_get_association as get_association;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::multiply3x3_vm as multiply3x3_transposed;
use sa_world::bindings::skip_physics;
use sa_world::bindings::stats_get_fat_and_muscle_modifier as get_fat_and_muscle_modifier;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_div as vector_div_scalar;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_core::bindings::cross_product;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::bindings::physical_get_speed as get_speed;
use sa_stream::views::ColModel;
use sa_core::views::Vector;
use sa_world::globals::FORCE_PROCESS_CONTROL;
orig! {
    fn activate_bomb_when_entered(v: GPtr<u8>) = thiscall 0x6D2570 => crate::vehicle2::activate_bomb_when_entered;
    fn bike_process_buoyancy(v: GPtr<u8>) = thiscall 0x6B5FB0 => crate::views::Bike::process_buoyancy_port;
    fn process_bike_wheel(v: GPtr<u8>, fwd: GPtr<u8>, right: GPtr<u8>, speed: GPtr<u8>, point: GPtr<u8>, wheels: i32, thrust: f32, brake: f32, adhesion: f32, destab: f32, wheel: u32, wheel_speed: GPtr<u8>, state: GPtr<i32>, special: u32, status: u32) = thiscall 0x6D73B0 => crate::mvpd_v1::vehicle_process_bike_wheel;
    fn v_process_ai(v: GPtr<u8>, flags: GPtr<u32>) -> u8 = thiscall vslot 0x108 => unported;
    fn v_vehicle_damage(v: GPtr<u8>, dmg: u32, comp: u32, e: u32, p: u32, d: u32, weapon: u32) = thiscall vslot 0xE0 => unported;
    fn v_process_control_collision_check(v: GPtr<u8>, apply: u32) = thiscall vslot 0x5C => unported;
    fn v_blow_up_car(v: GPtr<u8>, culprit: GPtr<u8>, in_cutscene: u32) = thiscall vslot 0xA4 => unported;
}

const SURFACE_INFOS: usize = 0xB7_9538;
const F1: u32 = 0x3F80_0000;
const FRONT_STATE: usize = 0xC1_C26C;
const REAR_STATE: usize = 0xC1_C270;
const THRUST: usize = 0xC1_C27C;

fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

fn wv(p: GPtr<u8>, off: isize, v: CVector) {
    wr::<f32>(p, off, v.x);
    wr::<f32>(p, off + 4, v.y);
    wr::<f32>(p, off + 8, v.z);
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_math::fpu::st0;

fn ts() -> f32 {
    TIME_STEP.get()
}

use sa_core::field::gx as gf;

fn pow(base: X87, e: X87) -> X87 {
    st0(sa_core::orig::x87_binary(0x82_2130, base.to_f64(), e.to_f64()))
}

fn asin(v: f32) -> X87 {
    st0(sa_core::orig::x87_unary(0x82_1E70, x(v).to_f64()))
}

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

fn sq3(p: GPtr<u8>, off: isize) -> X87 {
    let (a, b, cc) = (ld(p, off), ld(p, off + 4), ld(p, off + 8));
    a.fmul(a).fadd(b.fmul(b)).fadd(cc.fmul(cc))
}

use sa_world::world::common::entity_pos as pos_ptr;
use sa_core::timer::TIME_MS;
use sa_world::views::VehicleFlags;
use sa_world::views::VehicleFlags2;
use sa_world::world::replay_playback::REPLAY_MODE;
use sa_core::timer::TIME_STEP;
use sa_core::views::PhysicalFlags;
use sa_core::views::Matrix;
use crate::views::BikeHandlingData;

pub(crate) fn mat(this: Vehicle) -> GPtr<u8> {
    this.matrix().get().ptr()
}

fn gp<T>(v: &mut T) -> GPtr<u8> {
    GPtr::from_raw(v).cast()
}

struct Frame {
    extra: u32,
    col_data: GPtr<u8>,
    mi: GPtr<u8>,
    skip: bool,
    upright: bool,
    points: [CVector; 4],
    dirs: [CVector; 4],
    speeds: [CVector; 4],
    springs: [f32; 4],
    old_speed: CVector,
}

#[hook]
impl Bike {
    /// Abandoned / wrecked bikes run the fake-physics counter. Finally: fire (the "fire_bike"
    /// effect, the on-fire event, blowing up after 5 s), delayed explosion, suspension and
    /// roughness pad shake, the danger scan, frozen / resting speeds, the ground alignment torques
    /// and the player's wheelie / stoppie control.
    ///
    /// Kept from the bytes: `CalculateDriveAcceleration` gets null inertia pointers; the rear wheel
    /// point mixes line 3's y with line 2's z; the front wheel rotation in the air of the
    /// front-first order does not scale by the time step; the burnout torque passes the rear
    /// contact point as the force and the scaled right vector as the point.
    #[hook(addr = 0x6b9250, conv = thiscall, name = "CBike::ProcessControl", this = "CBike",
           expect = "6A FF 68 EB 82 84 00",
           route = "split", hazards = "x87-transcendental,heap-writes,uninit-locals",
           recs = "driving",
           note = "pow/asin through orig::x87_binary/x87_unary; wheel status / bool dwords zero-extended (the original pushes register residue above the byte); the on-fire event lives on the Rust stack (0x30 bytes)")]
    pub fn process_control(self) {
        let col = get_col_model(self.into());
        let mut f = Frame {
            extra: 0,
            col_data: GPtr::<u8>::from(ColModel::from(col).col_data().read()),
            mi: crate::common::model_info(i32::from(self.model_index().read() as i16)),
            skip: false,
            upright: false,
            points: [CVector::default(); 4],
            dirs: [CVector::default(); 4],
            speeds: [CVector::default(); 4],
            springs: [0.0; 4],
            old_speed: CVector::default(),
        };
        audio_service(self.ptr().byte_add(0x138));
        self.vehicle_flags().byte_remove(VehicleFlags::WARNED_PEDS);
        self.lean_matrix_calculated().write_raw(0);
        self.brakes_on().write(0);
        self.bike_flags().update(|f| f.difference(BikeFlags::PLAYER_BOOST));
        self.vehicle_flags2().byte_remove(VehicleFlags2::RESTING_ON_PHYSICAL);
        if REPLAY_MODE.get() == 1 {
            return;
        }
        process_car_alarm(self.into());
        activate_bomb_when_entered(self.into());
        update_clump_alpha(self.into());
        let player_aboard = {
            let d: Ped = self.driver().get();
            if d.is_null() {
                false
            } else if ped_is_player(d.into()) != 0 {
                true
            } else {
                let p: Ped = self.passengers().at(0).get();
                !p.is_null() && ped_is_player(p.into()) != 0
            }
        };
        if player_aboard {
            match self.test_ped_collision().read() {
                1 => self.test_ped_collision().write(2),
                0 => self.test_ped_collision().write(1),
                _ => {}
            }
        } else {
            self.test_ped_collision().write(0);
        }
        v_process_ai(self.into(), GPtr::from_raw(&mut f.extra));
        if self.info().status().get() == 2 {
            return;
        }
        let dl = self.bike_flags().read().bits();
        if dl & 0x10 != 0 {
            let m = mat(self.into());
            if !le(ld(m, 8).fabs(), c(0x3EB3_3333)) || !le(ld(m, 0x18).fabs(), c(0x3F00_0000)) {
                self.bike_flags().write(BikeFlags::from_bits_retain(dl & 0xEF));
            }
        }
        if f.extra & 2 == 0 && !self.bike_flags().read().intersects(BikeFlags::GETTING_PICKED_UP | BikeFlags::ON_SIDE_STAND) {
            let h = Vehicle::from(self).handling_data().read();
            self.centre_of_mass().x().write(f32::from_bits(rd::<u32>(h, 0x14)));
            self.centre_of_mass().y().write(f32::from_bits(rd::<u32>(h, 0x18)));
            self.centre_of_mass().z().write(f32::from_bits(rd::<u32>(self.bike_handling().get().into(), 0x28)));
        } else {
            stability(self.into());
            if self.info().status().get() != 0 {
                let h = Vehicle::from(self).handling_data().read();
                for k in 0..3isize {
                    wr::<u32>(self.ptr(), 0xA4 + 4 * k, rd::<u32>(h, 0x14 + 4 * k));
                }
            }
        }
        let st = self.info().status().get();
        if !Entity::from(self).flags().read().contains(EntityFlags::IS_STUCK) && (st == 4 || st == 5) && !self.bike_flags().read().contains(BikeFlags::GETTING_PICKED_UP) {
            fake_physics(self.into(), st, &mut f);
        }
        for i in 0..4isize {
            let e = rd::<GPtr<u8>>(self.ptr(), 0x7C0 + 4 * i);
            if !e.is_null() {
                self.vehicle_flags2().byte_insert(VehicleFlags2::RESTING_ON_PHYSICAL);
                if FORCE_PROCESS_CONTROL.get() != 0 && (rd::<u32>(e, 0x1C) >> 5) & 1 != 0 {
                    Entity::from(self).flags().update(|f| f | EntityFlags::WAS_POSTPONED);
                    return;
                }
            }
        }
        if self.vehicle_flags2().byte_intersects(VehicleFlags2::RESTING_ON_PHYSICAL) {
            f.skip = false;
            self.fake_physics().write(0);
        }
        v_vehicle_damage(self.into(), 0, 0, 0, 0, 0, 0x31);
        f.upright = false;
        let hit_side = 'h: {
            if le(ld(self.into(), 0xD8), X87::zero()) {
                break 'h false;
            }
            let m = mat(self.into());
            let d = ld(self.into(), 0xE8)
                .fmul_m(Matrix::from(m).right().z().read())
                .fadd(ld(self.into(), 0xE4).fmul_m(Matrix::from(m).right().y().read()))
                .fadd(ld(self.into(), 0xE0).fmul_m(Matrix::from(m).right().x().read()));
            if le(d.fabs(), c(0x3F00_0000)) {
                break 'h false;
            }
            !ge(sq3(self.into(), 0x44), c(0x3DCC_CCCD))
        };
        if hit_side || self.bike_flags().read().contains(BikeFlags::GETTING_PICKED_UP) {
            f.upright = true;
        }
        if f.skip {
            skipped(self.into());
        } else {
            physics(self, &mut f);
        }
        after_physics(self.into(), &mut f);
    }
}

fn stability(this: GPtr<u8>) {
    let bike = Bike::from(this);
    // L158: forward damping, L15c: roll damping, L164: the speed factor, L154 (unused here)
    let l158 = g::<f32>(0x8D_323C).read();
    let mut l15c = g::<f32>(0x8D_3238).read();
    let mut l164 = 1.0f32;
    let mut local = CVector::default();
    multiply3x3_transposed(gp(&mut local), this.byte_add(0x50), mat(this.into()));
    let damp = if bike.info().status().get() != 0 {
        x(l15c)
    } else if !x(bike.wheel_ratios().at(0).read()).fcom(c(F1)).test_any(1)
        && !x(bike.wheel_ratios().at(1).read()).fcom(c(F1)).test_any(1)
    {
        // both front compressions at rest: the wheels are in the air
        l164 = f32::from_bits(0x42C8_0000);
        let l188 = st0(get_fat_and_muscle_modifier(0xD))
            .fmul_m(ONE_FIFTH.get())
            .to_f32();
        let rear_down = !ge(ld(this, 0x718), c(F1)) || !ge(ld(this, 0x71C), c(F1));
        let m = mat(this.into());
        if rear_down && !le(ld(m, 0x18), X87::zero()) {
            let bh = GPtr::<u8>::from(bike.bike_handling().read());
            let t = ld(bh, 0x2C).fsub_m(Matrix::from(m).forward().z().read()).fabs().fmul_m(l188);
            if !le(t, c(0x3D4C_CCCD)) {
                c(0x3D4C_CCCD).fsubr_m(l15c)
            } else {
                ld(bh, 0x2C)
                    .fsub_m(Matrix::from(m).forward().z().read())
                    .fabs()
                    .fmul_m(l188)
                    .fsubr_m(l15c)
            }
        } else {
            c(0x3F7A_E148)
        }
    } else if ld(this, 0x738).fcom(X87::zero()).test_parity(0x41)
        || ld(this, 0x73C).fcom(X87::zero()).test_parity(0x41)
    {
        // test ah, 0x41; jp: a positive rear wheel counter keeps the plain damping
        x(l15c)
    } else {
        l164 = f32::from_bits(0x42C8_0000);
        let l188 = st0(get_fat_and_muscle_modifier(0xD))
            .fmul_m(THREE_FORTIETHS_8714A8.get())
            .to_f32();
        let l14c = st0(get_fat_and_muscle_modifier(0xD)).fmul_m(QUARTER.get()).to_f32();
        let m = mat(this.into());
        if ge(ld(m, 0x18), X87::zero()) {
            x(l15c)
        } else {
            let bh = GPtr::<u8>::from(bike.bike_handling().read());
            let t = ld(bh, 0x30).fsub_m(Matrix::from(m).forward().z().read()).fabs().fmul_m(l14c);
            if !le(t, x(l188)) {
                x(l188).fadd_m(NINE_TENTHS.get()).fmul_m(l15c)
            } else {
                ld(bh, 0x30)
                    .fsub_m(Matrix::from(m).forward().z().read())
                    .fabs()
                    .fmul_m(l14c)
                    .fadd_m(NINE_TENTHS.get())
                    .fmul_m(l15c)
            }
        }
    };
    l15c = x(local.x)
        .fmul_m(local.x)
        .fmul_m(l164)
        .fadd_m(ONE.get())
        .fdivr(damp)
        .to_f32();
    let l158 = c(0x447A_0000)
        .fmul_m(local.y)
        .fmul_m(local.y)
        .fadd_m(ONE.get())
        .fdivr_m(l158)
        .to_f32();
    let p15c = pow(x(l15c), x(ts())).to_f32();
    let p158 = pow(x(l158), x(ts()));
    // L118: the roll-rate change, s2: the pitch-rate change (register)
    let l118 = x(local.x).fmul_m(p15c).fsub_m(local.x).to_f32();
    let s2 = p158.fmul_m(local.y).fsub_m(local.y);
    let m = mat(this.into());
    let tm = bike.turn_mass().read();
    let minus1 = f32::from_bits(0xBF80_0000);
    let (ux, uy, uz) = (
        ld(m, 0x20).fmul_m(minus1),
        ld(m, 0x24).fmul_m(minus1),
        ld(m, 0x28).fmul_m(minus1),
    );
    let ax = ux.to_f32();
    let l134 = uz.fmul(s2).to_f32();
    let l10c = uy.fmul(s2).to_f32();
    let l180 = x(ax).fmul(s2).to_f32();
    let force = CVector::new(
        x(l180).fmul_m(tm).to_f32(),
        x(l10c).fmul_m(tm).to_f32(),
        x(l134).fmul_m(tm).to_f32(),
    );
    let mut out = CVector::default();
    let r = multiply3x3(gp(&mut out), m, this.byte_add(0xA4));
    let point = CVector::new(
        ld(r, 0).fadd_m(Matrix::from(m).right().x().read()).to_f32(),
        ld(r, 4).fadd_m(Matrix::from(m).right().y().read()).to_f32(),
        ld(r, 8).fadd_m(Matrix::from(m).right().z().read()).to_f32(),
    );
    apply_turn_force(this, force, point);
    // around forward: L118 times up
    let m = mat(this.into());
    let tm = bike.turn_mass().read();
    let z = x(l118).fmul_m(Matrix::from(m).up().z().read());
    let l134 = x(l118).fmul_m(Matrix::from(m).up().y().read()).to_f32();
    let l180 = x(l118).fmul_m(Matrix::from(m).up().x().read()).to_f32();
    let force = CVector::new(
        x(l180).fmul_m(tm).to_f32(),
        x(l134).fmul_m(tm).to_f32(),
        z.fmul_m(tm).to_f32(),
    );
    let mut out = CVector::default();
    let r = multiply3x3(gp(&mut out), m, this.byte_add(0xA4));
    let point = CVector::new(
        ld(r, 0).fadd_m(Matrix::from(m).forward().x().read()).to_f32(),
        ld(r, 4).fadd_m(Matrix::from(m).forward().y().read()).to_f32(),
        ld(r, 8).fadd_m(Matrix::from(m).forward().z().read()).to_f32(),
    );
    apply_turn_force(this, force, point);
}

fn fake_physics(this: GPtr<u8>, st: u8, f: &mut Frame) {
    let bike = Bike::from(this);
    let idle = !bike.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED)
        && !(0..3isize).any(|k| ld(this, 0x44 + 4 * k).fcom(X87::zero()).test_parity(0x44))
        && bike.ratio_history().at(3).bits().read() != F1;
    let (fl, tl, sl) = if st == 5 {
        (0x3BC4_9BA6u32, 0x3AC4_9BA6u32, 0x3C75_C28Fu32)
    } else {
        (0x3B44_9BA6, 0x3A6B_EDFB, 0x3BA3_D70A)
    };
    for (acc, spd) in [(0x74isize, 0x44isize), (0x80, 0x50)] {
        let mut sum = CVector::default();
        let s = vector_add(gp(&mut sum), this.byte_add(acc), this.byte_add(spd));
        let mut half = CVector::default();
        let h = rv(vector_div_scalar(gp(&mut half), s, 2.0), 0);
        wv(this, acc, h);
    }
    let fl = x(f32::from_bits(fl)).fmul_m(ts()).to_f32();
    let rest = !x(fl)
        .fmul_m(fl)
        .fcom(st0(vector_magnitude_sqr(this.byte_add(0x74)).to_f64()))
        .test_any(1)
        && {
            let tl = x(f32::from_bits(tl)).fmul_m(ts()).to_f32();
            !x(tl)
                .fmul_m(tl)
                .fcom(st0(vector_magnitude_sqr(this.byte_add(0x80)).to_f64()))
                .test_any(1)
                && !ge(ld(this, 0xD4), x(f32::from_bits(sl)))
        };
    if !rest && !idle {
        bike.fake_physics().write(0);
        return;
    }
    let n = bike.fake_physics().read().wrapping_add(1);
    bike.fake_physics().write(n);
    if n <= 10 && !idle {
        return;
    }
    let p = pos_ptr(this);
    if area_check_stub(rd::<u32>(p, 0), rd::<u32>(p, 4)) != 0 {
        return;
    }
    if !idle || bike.fake_physics().read() > 10 {
        bike.fake_physics().write(10);
    }
    for off in [0x44isize, 0x48, 0x4C, 0x50, 0x54, 0x58] {
        wr::<u32>(this, off, 0);
    }
    f.skip = true;
}

fn skipped(this: GPtr<u8>) {
    let bike = Bike::from(this);
    skip_physics(this);
    bike.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
    let locked = bike.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND);
    if locked && !ge(ld(this, 0x644), c(0x3EB2_B8C3)) {
        wr::<f32>(
            this,
            0x644,
            x(ts())
                .fmul_m(PI_OVER_180.get())
                .fadd_m(bike.ride_anim_data().bar_steer_angle().read())
                .to_f32(),
        );
    }
    // 0x6B9B88: `test cl, cl; je 0x6BBC18`: only a locked lean recovers here
    if !locked {
        return;
    }
    let p = pow(
        X87::from_f64_exact(f64::from_bits(0x3FEF_0A3D_8000_0000)),
        x(ts()),
    )
    .to_f32();
    let m = mat(this.into());
    let rz = ld(m, 8);
    let l164 = if !le(rz, c(F1)) {
        1.0
    } else if !le(c(0xBF80_0000), rz) {
        -1.0
    } else {
        Matrix::from(m).right().z().read()
    };
    let a = asin(l164);
    let v = x(p)
        .fmul_m(bike.ride_anim_data().desired_lean_angle().read())
        .fsub(c(F1).fsub_m(p).fmul(a.fadd_m(ZERO_POINT_2617994.get())));
    bike.ride_anim_data().desired_lean_angle().write(v.to_f32());
    bike.ride_anim_data().lean_angle().write(v.to_f32());
}

fn physics(this: Bike, f: &mut Frame) {
    if !this.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) {
        v_process_control_collision_check(this.into(), 1);
    }
    if f.extra & 2 == 0 && !this.bike_flags().byte_intersects(BikeFlags::GETTING_PICKED_UP | BikeFlags::ON_SIDE_STAND) {
        let rz = ld(mat(this.into()), 8);
        let steer = ld(this.into(), 0x494);
        let k = f32::from_bits(0x3C0E_FA35);
        if ge(rz, X87::zero()) {
            if !ge(steer, c(0x3EDF_66F3)) {
                this.steer_angle().write(x(ts()).fmul_m(k).fadd_m(this.steer_angle().read()).to_f32());
            }
        } else if !le(steer, c(0xBEDF_66F3)) {
            this.steer_angle().write(x(ts()).fmul_m(k).fsubr_m(this.steer_angle().read()).to_f32());
        }
    }
    // L134: the air resistance to restore
    let l134 = this.air_resistance().read().to_bits();
    pedal_push(this.into());
    let was_submerged = (this.physical_flags().read().bits() >> 8) & 1 != 0;
    physical_process_control(this.into());
    this.air_resistance().write(f32::from_bits(l134));
    bike_process_buoyancy(this.into());
    if !was_submerged && this.physical_flags().read().bits() & 0x100 != 0 {
        let d = this.driver().get();
        if !d.is_null() && ped_is_player(d.into()) != 0 {
            reset_player_breath(this.driver().get().ptr());
        } else if this.max_passengers().read() > 0 {
            let mut i = 0u32;
            loop {
                let p = rd::<GPtr<u8>>(this.ptr(), 0x464 + 4 * i as isize);
                if !p.is_null() && ped_is_player(p) != 0 {
                    reset_player_breath(rd::<GPtr<u8>>(this.ptr(), 0x464 + 4 * i as isize));
                }
                i += 1;
                if i >= u32::from(this.max_passengers().read()) {
                    break;
                }
            }
        }
    }
    for i in 0..4isize {
        let r = ld(this.into(), 0x770 + 4 * i)
            .fdiv_m(this.line_length().at(i as usize).read())
            .fsubr_m(ONE.get());
        let num = ld(this.into(), 0x710 + 4 * i).fsub(r);
        this.wheel_ratios().at(i as usize).write(num.fdiv(c(F1).fsub(r)).to_f32());
    }
    suspension(this.into(), f);
    wheels(this.into(), f);
}

fn pedal_push(this: GPtr<u8>) {
    let bike = Bike::from(this);
    if bike.info().status().get() != 0 {
        return;
    }
    let d = GPtr::<u8>::from(bike.driver().read());
    if d.is_null() {
        return;
    }
    let a = get_association(Ped::from(d).rw_object().read(), 0xC7);
    if a.is_null()
        || le(ld(a, 0x18), c(0x3F00_0000))
        || le(ld(a, 0x20), c(0x3D75_C28F))
        || ge(ld(a, 0x20), c(0x3E0F_5C29))
    {
        return;
    }
    let k = if do_extra_air_resistance_for_player() != 0 {
        f32::from_bits(0x3F59_999A)
    } else {
        f32::from_bits(0x3F19_999A)
    };
    bike.air_resistance().write(ld(this, 0x98).fmul_m(k).to_f32());
    if le(ld(this, 0x49C), c(0x3F00_0000)) {
        return;
    }
    let m = mat(this.into());
    if le(
        st0(dot_product(this.byte_add(0x44), m.byte_add(0x10)).to_f64()),
        c(0x3E80_0000),
    ) {
        return;
    }
    let s = x(ts())
        .fmul_m(bike.mass().read())
        .fmul_m(ZERO_POINT_0016000001.get())
        .to_f32();
    let mut out = CVector::default();
    let force = rv(scalar_mul_vector(gp(&mut out), s, m.byte_add(0x10)), 0);
    apply_move_force(this, force);
    bike.bike_flags().update(|f| f | BikeFlags::PLAYER_BOOST);
}

fn suspension(this: GPtr<u8>, f: &mut Frame) {
    let one = c(0x3F80_0000);
    let comp = |i: usize| ld(this, 0x710 + 4 * i as isize);
    for i in 0..4usize {
        if ge(comp(i), one) {
            continue;
        }
        let ii = i as isize;
        let p = pos_ptr(this);
        let cp = this.byte_add(0x660 + 0x2C * ii);
        f.points[i] = CVector::new(
            ld(cp, 0).fsub_m(rd::<f32>(p, 0)).to_f32(),
            ld(cp, 4).fsub_m(rd::<f32>(p, 4)).to_f32(),
            ld(cp, 8).fsub_m(rd::<f32>(p, 8)).to_f32(),
        );
        let line = rd::<GPtr<u8>>(f.col_data, 0x10).byte_add(0x20 * ii);
        let mut d = CVector::new(
            ld(line, 0x10).fsub_m(rd::<f32>(line, 0)).to_f32(),
            ld(line, 0x14).fsub_m(rd::<f32>(line, 4)).to_f32(),
            ld(line, 0x18).fsub_m(rd::<f32>(line, 8)).to_f32(),
        );
        let mut out = CVector::default();
        f.dirs[i] = rv(multiply3x3(gp(&mut out), mat(this.into()), gp(&mut d)), 0);
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(gp(&mut f.dirs[i])));
    }
    wr::<u32>(this, 0x748, 0);
    wr::<u32>(this, 0x744, 0);
    wr::<u8>(this, 0x74F, 0);
    wr::<u8>(this, 0x74E, 0);
    for i in 0..4usize {
        let ii = i as isize;
        if ge(comp(i), one) {
            let line = rd::<GPtr<u8>>(f.col_data, 0x10).byte_add(0x20 * ii + 0x10);
            let mut out = CVector::default();
            f.points[i] = rv(multiply3x3(gp(&mut out), mat(this.into()), line), 0);
            continue;
        }
        let h = rd::<GPtr<u8>>(this, 0x384);
        let mut bias = rd::<f32>(h, 0xC0);
        if i == 2 || i == 3 {
            bias = c(F1).fsub_m(bias).to_f32();
        }
        let normal = this.byte_add(0x670 + 0x2C * ii);
        let len = rd::<f32>(this, 0x710 + 4 * ii);
        let level = rd::<f32>(h, 0xAC);
        let out = GPtr::from_raw(&mut f.springs[i]);
        if !le(ld(normal, 8), c(0x3EB3_3333)) {
            apply_spring_collision_alt(
                this,
                level,
                gp(&mut f.dirs[i]),
                gp(&mut f.points[i]),
                len,
                bias,
                normal,
                out,
            );
        } else {
            apply_spring_collision(
                this,
                level,
                gp(&mut f.dirs[i]),
                gp(&mut f.points[i]),
                len,
                bias,
                out,
            );
        }
        let k = usize::from(i >= 2);
        let t = get_skidmark_type(GPtr::from_addr(SURFACE_INFOS), u32::from(rd::<u8>(normal, 0x13)));
        wr::<u32>(this, 0x744 + 4 * k as isize, t);
        if t == 2 {
            wr::<u8>(this, 0x74E + k as isize, 1);
        }
    }
    contact_speeds(this, f);
    // the steep-ground direction overrides (a pair's normal steeper than 0.35 becomes its direction)
    let pick = |this: GPtr<u8>, a: usize, own: isize, other: isize| -> CVector {
        if !ge(ld(this, 0x710 + 4 * a as isize), c(F1)) {
            rv(this, own)
        } else {
            rv(this, other)
        }
    };
    if !ge(comp(0), one) || !ge(comp(1), one) {
        let n = pick(this, 0, 0x670, 0x69C);
        if !le(x(n.z), c(0x3EB3_3333)) {
            f.dirs[0] = CVector::new(
                x(n.x).fchs().to_f32(),
                x(n.y).fchs().to_f32(),
                x(n.z).fchs().to_f32(),
            );
        }
        let n = pick(this, 1, 0x69C, 0x670);
        if !le(x(n.z), c(0x3EB3_3333)) {
            f.dirs[1] = CVector::new(
                x(n.x).fchs().to_f32(),
                x(n.y).fchs().to_f32(),
                x(n.z).fchs().to_f32(),
            );
        }
    }
    if !ge(comp(2), one) || !ge(comp(3), one) {
        let n = pick(this, 2, 0x6C8, 0x6F4);
        if !le(x(n.z), c(0x3EB3_3333)) {
            f.dirs[2] = CVector::new(
                x(n.x).fchs().to_f32(),
                x(n.y).fchs().to_f32(),
                x(n.z).fchs().to_f32(),
            );
        }
        let n = pick(this, 3, 0x6F4, 0x6C8);
        if !le(x(n.z), c(0x3EB3_3333)) {
            f.dirs[3] = CVector::new(
                x(n.x).fchs().to_f32(),
                x(n.y).fchs().to_f32(),
                x(n.z).fchs().to_f32(),
            );
        }
    }
    for i in 0..4usize {
        if ge(comp(i), one) {
            continue;
        }
        let h = rd::<GPtr<u8>>(this, 0x384);
        apply_spring_dampening(
            this,
            rd::<f32>(h, 0xB0),
            f.springs[i],
            gp(&mut f.dirs[i]),
            gp(&mut f.points[i]),
            gp(&mut f.speeds[i]),
        );
    }
    contact_speeds(this, f);
}

/// The contact speed pass (0x6BA120.. / 0x6BA521..): `GetSpeed` at each point minus the wheel
/// entity's speed at its collision position (the entity pointers are kept).
fn contact_speeds(this: GPtr<u8>, f: &mut Frame) {
    let bike = Bike::from(this);
    for i in 0..4usize {
        let ii = i as isize;
        let mut tmp = CVector::default();
        f.speeds[i] = rv(get_speed(this, GPtr::from_raw(&mut tmp), f.points[i]).cast(), 0);
        let e = GPtr::<u8>::from(bike.ground_physical_ptrs().at(ii as usize).read());
        if !e.is_null() {
            let mut t2 = CVector::default();
            let s = rv(
                get_speed(e, GPtr::from_raw(&mut t2), rv(this, 0x7D0 + 0xC * ii)).cast(),
                0,
            );
            f.speeds[i] = CVector::new(
                x(f.speeds[i].x).fsub_m(s.x).to_f32(),
                x(f.speeds[i].y).fsub_m(s.y).to_f32(),
                x(f.speeds[i].z).fsub_m(s.z).to_f32(),
            );
        }
    }
}

struct WheelInputs {
    accel: f32,
    brake: f32,
    /// L188 / L134: front / rear brake bias, L164 / L10c: front / rear traction bias
    brake_front: f32,
    brake_rear: f32,
    trac_front: f32,
    trac_rear: f32,
    traction: f32,
    front: usize,
    rear: usize,
    /// L108.., Lfc..: the front / rear wheel points in world axes
    front_point: CVector,
    rear_point: CVector,
}

fn wheels(this: GPtr<u8>, f: &mut Frame) {
    let bike = Bike::from(this);
    let m = mat(this.into());
    // L118: speed along forward
    let mut fwd_speed = ld(this, 0x4C)
        .fmul_m(Matrix::from(m).forward().z().read())
        .fadd(ld(this, 0x48).fmul_m(Matrix::from(m).forward().y().read()))
        .fadd(ld(this, 0x44).fmul_m(Matrix::from(m).forward().x().read()))
        .to_f32();
    let cheat = u32::from(g::<u8>(0x96_914C).read());
    let h = GPtr::<u8>::from(bike.handling_data().read());
    let a = calculate_drive_acceleration(
        h.byte_add(0x2C),
        this.byte_add(0x49C),
        this.byte_add(0x4B4),
        this.byte_add(0x4B8),
        gp(&mut fwd_speed),
        GPtr::from_addr(0),
        GPtr::from_addr(0),
        u32::from(bike.num_drive_wheels_on_ground().read()),
        cheat,
    );
    let accel = st0(a).fdiv_m(bike.velocity_frequency().read()).to_f32();
    let h = GPtr::<u8>::from(bike.handling_data().read());
    let brake = ld(h, 0x94).fmul_m(bike.brake_pedal().read()).fmul_m(ts()).to_f32();
    let st = bike.info().status().get();
    let neutral = st != 0 && st != 8 && HandlingData::from(h).handling_flags().byte_intersects(HandlingFlags::NPC_NEUTRAL_HANDL);
    let (bf, br, tf, tr) = if neutral {
        (1.0, 1.0, 1.0, 1.0)
    } else {
        let tfv = ld(h, 0xA8).fadd(ld(h, 0xA8)).to_f32();
        (
            ld(h, 0x98).fadd(ld(h, 0x98)).to_f32(),
            c(F1)
                .fsub_m(HandlingData::from(h).brake_bias().read())
                .fadd(c(F1).fsub_m(HandlingData::from(h).brake_bias().read()))
                .to_f32(),
            tfv,
            c(0x4000_0000).fsub_m(tfv).to_f32(),
        )
    };
    bike.num_drive_wheels_on_ground_last_frame().write(bike.num_drive_wheels_on_ground().read());
    bike.no_of_contact_wheels().write(0);
    bike.num_drive_wheels_on_ground().write(0);
    for i in 0..4isize {
        let wc = 0x730 + 4 * i;
        if ge(ld(this, 0x710 + 4 * i), c(F1)) {
            let mut v = ld(this, wc).fsub_m(ts());
            if le(v, X87::zero()) {
                v = X87::zero();
            }
            wr::<f32>(this, wc, v.to_f32());
            if le(v, X87::zero()) {
                continue;
            }
        } else {
            wr::<u32>(this, wc, 0x4080_0000);
        }
        let n = bike.no_of_contact_wheels().read().wrapping_add(1);
        bike.no_of_contact_wheels().write(n);
        if i == 2 || i == 3 {
            bike.num_drive_wheels_on_ground().write(1);
        }
        let nrm = this.byte_add(0x670 + 0x2C * i);
        if n == 1 {
            wv(this, 0x618, rv(nrm, 0));
        } else {
            bike.ave_ground_normal().x().write(ld(this, 0x618).fadd_m(rd::<f32>(nrm, 0)).to_f32());
            bike.ave_ground_normal().y().write(ld(nrm, 4).fadd_m(bike.ave_ground_normal().y().read()).to_f32());
            bike.ave_ground_normal().z().write(ld(nrm, 8).fadd_m(bike.ave_ground_normal().z().read()).to_f32());
        }
    }
    let n = bike.no_of_contact_wheels().read();
    if n > 0 {
        let inv = c(F1).fdiv(xi(i32::from(n))).to_f32();
        let v = CVector::new(
            x(inv).fmul_m(bike.ave_ground_normal().x().read()).to_f32(),
            x(inv).fmul_m(bike.ave_ground_normal().y().read()).to_f32(),
            x(inv).fmul_m(bike.ave_ground_normal().z().read()).to_f32(),
        );
        wv(this, 0x618, v);
        let m = mat(this.into());
        let d = ld(m, 0x28)
            .fmul_m(v.z)
            .fadd(ld(m, 0x24).fmul_m(v.y))
            .fadd(ld(m, 0x20).fmul_m(v.x));
        if !ge(d, c(0xBF00_0000)) {
            for k in 0..3isize {
                wr::<f32>(this, 0x618 + 4 * k, ld(this, 0x618 + 4 * k).fmul_m(MINUS_ONE.get()).to_f32());
            }
        }
    } else {
        wv(this, 0x618, CVector::new(0.0, 0.0, 1.0));
    }
    // the wheel points: front on line 0, rear on line 2 (z) / line 3 (y), lowered by the radius
    let front = usize::from(ge(ld(this, 0x710), ld(this, 0x714)));
    let lines = rd::<GPtr<u8>>(f.col_data, 0x10);
    let mut fp = CVector::new(
        0.0,
        rd::<f32>(lines, 4),
        ld(this, 0x710 + 4 * front as isize)
            .fmul_m(bike.suspension_length().at(0).read())
            .fsubr_m(rd::<f32>(lines, 8))
            .fsub(ld(f.mi, 0x40).fmul_m(HALF.get()))
            .to_f32(),
    );
    let mut out = CVector::default();
    let front_point = rv(multiply3x3(gp(&mut out), mat(this.into()), gp(&mut fp)), 0);
    let rear = if !ge(ld(this, 0x718), ld(this, 0x71C)) {
        2
    } else {
        3
    };
    let lines = rd::<GPtr<u8>>(f.col_data, 0x10);
    let mut rp = CVector::new(
        0.0,
        rd::<f32>(lines, 0x64),
        ld(this, 0x710 + 4 * rear as isize)
            .fmul_m(bike.suspension_length().at(2).read())
            .fsubr_m(rd::<f32>(lines, 0x48))
            .fsub(ld(f.mi, 0x44).fmul_m(HALF.get()))
            .to_f32(),
    );
    let mut out = CVector::default();
    let rear_point = rv(multiply3x3(gp(&mut out), mat(this.into()), gp(&mut rp)), 0);
    let h = GPtr::<u8>::from(bike.handling_data().read());
    let traction = ld(h, 0x28)
        .fmul_m(bike.extra_traction_mult().read())
        .fmul_m(g::<f32>(0xC1_C818).read())
        .fmul_m(QUARTER.get())
        .to_f32();
    let mut wi = WheelInputs {
        accel,
        brake,
        brake_front: bf,
        brake_rear: br,
        trac_front: tf,
        trac_rear: tr,
        traction,
        front,
        rear,
        front_point,
        rear_point,
    };
    lean_target(this, &wi, fwd_speed);
    f.old_speed = rv(this, 0x44);
    let h = bike.handling_data().get();
    let rear_first = h.handling_flags().read().contains(HandlingFlags::PROC_REARWHEEL_FIRST);
    if !rear_first {
        front_wheel(this, f, &mut wi, false);
    }
    rear_wheel(this, f, &mut wi);
    if bike.brakes_on().read() != 0 && bike.wheel_states().at(1).read() as u32 == 1 {
        let v = x(ts())
            .fmul_m(ONE_OVER_500.get())
            .fsubr_m(bike.tyre_temp().read())
            .to_f32();
        bike.tyre_temp().write(v);
        if !ge(x(v), X87::zero()) {
            bike.tyre_temp().write(0.0);
        }
    } else if !ge(ld(this, 0x7AC), c(F1)) {
        wr::<f32>(
            this,
            0x7AC,
            x(ts())
                .fmul_m(ONE_OVER_200.get())
                .fadd_m(bike.tyre_temp().read())
                .to_f32(),
        );
    }
    if rear_first {
        front_wheel(this, f, &mut wi, true);
    }
    for k in 0..4isize {
        bike.ground_physical_ptrs().at(k as usize).clear();
    }
    lean_angle(this, f);
    bike.wheel_states().at(0).write((g::<u32>(FRONT_STATE).read()) as i32);
    bike.wheel_states().at(1).write((g::<u32>(REAR_STATE).read()) as i32);
    if !ge(ld(this, 0x49C), X87::zero()) && bike.wheel_states().at(1).read() as u32 == 1 {
        bike.wheel_states().at(1).write(0);
    }
    if bike.info().status().get() == 0 {
        process_siren_and_horn(this, 1);
    } else {
        let hc = bike.horn_counter().read();
        if hc > 0 {
            bike.horn_counter().write(hc - 1);
        }
    }
}

fn lean_target(this: GPtr<u8>, wi: &WheelInputs, fwd_speed: f32) {
    let bike = Bike::from(this);
    let st = bike.info().status().get();
    let flags = bike.bike_flags().read().bits();
    if st != 0 && flags & 0x10 != 0 && flags & 8 == 0 {
        if !ge(ld(this, 0x644), c(0x3EB2_B8C3)) {
            wr::<f32>(
                this,
                0x644,
                x(ts())
                    .fmul_m(sa_core::rdata::ONE_AND_A_HALF_DEGREES.get())
                    .fadd_m(bike.ride_anim_data().bar_steer_angle().read())
                    .to_f32(),
            );
        }
        return;
    }
    let small = c(0x3C23_D70A);
    if !ge(ld(this, 0x44).fabs(), small)
        && !ge(ld(this, 0x48).fabs(), small)
        && !ld(this, 0x494).fcom(X87::zero()).test_parity(0x44)
    {
        let p = pow(
            X87::from_f64_exact(f64::from_bits(0x3FEE_B851_E000_0000)),
            x(ts()),
        );
        bike.ride_anim_data().bar_steer_angle().write(p.fmul_m(bike.ride_anim_data().bar_steer_angle().read()).to_f32());
        return;
    }
    let one = c(F1);
    let lim = 'l: {
        if le(x(fwd_speed), small) {
            break 'l one;
        }
        if le(ld(this, 0x730), X87::zero()) && le(ld(this, 0x734), X87::zero()) {
            break 'l one;
        }
        if st != 0 {
            break 'l one;
        }
        let mut cp = [0u8; 0x2C];
        cp[0x20] = 0x3C;
        cp[0x23] = 1;
        let si = GPtr::from_addr(SURFACE_INFOS);
        let bh = bike.bike_handling().get();
        let l184 = st0(get_adhesive_limit(si, GPtr::from_raw(cp.as_mut_ptr())))
            .fmul_m(bh.speed_steer().read())
            .fmul_m(wi.traction)
            .fmul_m(FOUR.get())
            .to_f32();
        let surf = u32::from(rd::<u8>(this, 0x683 + 0x2C * wi.rear as isize));
        let gr = get_adhesion_group(si, surf);
        let a = if gr == 3 || get_adhesion_group(si, surf) == 4 {
            x(l184).fmul_m(bike.bike_handling().get().slip_steer().read())
        } else {
            x(l184)
        };
        let q = a.fdiv(x(fwd_speed).fmul_m(fwd_speed));
        let l120 = if ge(one, q) { q.to_f32() } else { 1.0 };
        let h = GPtr::<u8>::from(bike.handling_data().read());
        let mut v = asin(l120).fdiv(ld(h, 0xA0).fmul_m(PI_OVER_180.get()));
        let steer = ld(this, 0x494);
        let dbl = if !ge(steer, X87::zero()) && !ge(ld(this, 0x648), X87::zero()) {
            true
        } else {
            !le(steer, X87::zero()) && !le(ld(this, 0x648), X87::zero())
        };
        if dbl {
            v = v.fadd(v);
        }
        if ge(one, v) { v } else { one }
    };
    let lim = if bike.info().status().get() != 0 {
        one
    } else {
        lim
    };
    bike.ride_anim_data().bar_steer_angle().write(lim.fmul_m(bike.steer_angle().read()).to_f32());
}

fn wheel_axes(this: GPtr<u8>, mut fwd: CVector, normal: GPtr<u8>, upright: bool) -> (CVector, CVector) {
    let d = x(fwd.y)
        .fmul_m(rd::<f32>(normal, 4))
        .fadd(x(fwd.z).fmul_m(rd::<f32>(normal, 8)))
        .fadd(x(fwd.x).fmul_m(rd::<f32>(normal, 0)));
    let (dz, dy, dx) = (
        d.fmul_m(rd::<f32>(normal, 8)),
        d.fmul_m(rd::<f32>(normal, 4)),
        d.fmul_m(rd::<f32>(normal, 0)),
    );
    fwd.x = x(fwd.x).fsub(dx).to_f32();
    fwd.y = x(fwd.y).fsub(dy).to_f32();
    fwd.z = x(fwd.z).fsub(dz).to_f32();
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(gp(&mut fwd)));
    let mut out = CVector::default();
    let mut right = rv(cross_product(gp(&mut out), gp(&mut fwd), normal), 0);
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(gp(&mut right)));
    if upright {
        right.z = 0.0;
    }
    let _ = this;
    (fwd, right)
}

fn wheel_adhesion(this: GPtr<u8>, idx: usize, mult: f32, burst_off: isize) -> (f32, f32) {
    let bike = Bike::from(this);
    let cp = this.byte_add(0x660 + 0x2C * idx as isize);
    wr::<u8>(cp, 0x20, 0x3C);
    let si = GPtr::from_addr(SURFACE_INFOS);
    let mut adh = st0(get_adhesive_limit(si, cp)).fmul_m(mult).to_f32();
    let mut destab = 1.0f32;
    if !le(ld(this, 0x7B0), X87::zero()) {
        match get_adhesion_group(si, u32::from(rd::<u8>(cp, 0x23))) {
            1 | 3 => destab = f32::from_bits(0x3F66_6666),
            2 => destab = f32::from_bits(0x3F33_3333),
            _ => {}
        }
    }
    if bike.info().status().get() == 0 {
        adh = st0(get_wet_multiplier(si, u32::from(rd::<u8>(cp, 0x23))))
            .fmul_m(adh)
            .to_f32();
    }
    if rd::<u8>(this, burst_off) == 1 {
        adh = x(adh).fmul_m(TWO_FIFTHS_87128C.get()).to_f32();
    }
    (adh, destab)
}

/// The contact speed at a wheel point, minus the wheel entity's speed.
fn wheel_speed(this: GPtr<u8>, point: CVector, idx: usize) -> CVector {
    let mut t = CVector::default();
    let mut s = rv(get_speed(this, GPtr::from_raw(&mut t), point).cast(), 0);
    let e = rd::<GPtr<u8>>(this, 0x7C0 + 4 * idx as isize);
    if !e.is_null() {
        let mut t2 = CVector::default();
        let o = rv(
            get_speed(e, GPtr::from_raw(&mut t2), rv(this, 0x7D0 + 0xC * idx as isize)).cast(),
            0,
        );
        s = CVector::new(
            x(s.x).fsub_m(o.x).to_f32(),
            x(s.y).fsub_m(o.y).to_f32(),
            x(s.z).fsub_m(o.z).to_f32(),
        );
    }
    s
}

fn front_wheel(this: GPtr<u8>, f: &mut Frame, wi: &mut WheelInputs, second: bool) {
    let bike = Bike::from(this);
    if le(ld(this, 0x730), X87::zero()) && le(ld(this, 0x734), X87::zero()) {
        let v = ld(this, 0x758).fmul_m(NINETEEN_TWENTIETHS.get()).to_f32();
        bike.wheel_angular_velocity().at(0).write(v);
        let r = if second { x(v).fmul_m(ts()) } else { x(v) };
        bike.wheel_pitch_angles().at(0).write(r.fadd_m(bike.wheel_pitch_angles().at(0).read()).to_f32());
        return;
    }
    let lean = ld(this, 0x644);
    let mut d = CVector::new(lean.fsin().fchs().to_f32(), lean.fcos().to_f32(), 0.0);
    let mut out = CVector::default();
    let fwd0 = rv(multiply3x3(gp(&mut out), mat(this.into()), gp(&mut d)), 0);
    let idx = wi.front;
    let (mut fwd, mut right) = wheel_axes(this, fwd0, this.byte_add(0x670 + 0x2C * idx as isize), f.upright);
    g::<u32>(THRUST).write(0);
    let (adh, destab) = wheel_adhesion(this, idx, wi.traction, 0x65C);
    g::<u32>(FRONT_STATE).write(bike.wheel_states().at(0).read() as u32);
    let mut sp = wheel_speed(this, wi.front_point, idx);
    let mut pt = wi.front_point;
    process_bike_wheel(
        this,
        gp(&mut fwd),
        gp(&mut right),
        gp(&mut sp),
        gp(&mut pt),
        2,
        g::<f32>(THRUST).read(),
        x(wi.brake_front).fmul_m(wi.brake).to_f32(),
        x(adh).fmul_m(wi.trac_front).to_f32(),
        destab,
        0,
        this.byte_add(0x758),
        g::<i32>(FRONT_STATE),
        0,
        u32::from(bike.wheel_status().at(0).read()),
    );
    if f.extra & 4 != 0 {
        let s = g::<u32>(FRONT_STATE).read();
        if s == 1 || s == 2 {
            g::<u32>(FRONT_STATE).write(0);
        }
    }
}

fn rear_wheel(this: GPtr<u8>, f: &mut Frame, wi: &mut WheelInputs) {
    let bike = Bike::from(this);
    if le(ld(this, 0x738), X87::zero()) && le(ld(this, 0x73C), X87::zero()) {
        if bike.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
            bike.wheel_angular_velocity().at(1).write(0.0);
        } else if x(wi.accel).fcom(X87::zero()).test_parity(0x44) {
            if !le(x(wi.accel), X87::zero()) {
                if !ge(ld(this, 0x75C), c(F1)) {
                    wr::<f32>(
                        this,
                        0x75C,
                        ld(this, 0x75C).fsub_m(ONE_TENTH.get()).to_f32(),
                    );
                }
            } else if !le(ld(this, 0x75C), c(0xBF80_0000)) {
                wr::<f32>(
                    this,
                    0x75C,
                    ld(this, 0x75C).fadd_m(ONE_TWENTIETH.get()).to_f32(),
                );
            }
        }
        wr::<f32>(
            this,
            0x754,
            x(ts())
                .fmul_m(bike.wheel_angular_velocity().at(1).read())
                .fadd_m(bike.wheel_pitch_angles().at(1).read())
                .to_f32(),
        );
        return;
    }
    // L120: rear brake, L124: rear traction multiplier
    let mut rbrake = wi.brake;
    let mut rtrac = wi.traction;
    let m = mat(this.into());
    let idx = wi.rear;
    let (mut fwd, mut right) = wheel_axes(
        this,
        rv(m, 0x10),
        this.byte_add(0x670 + 0x2C * idx as isize),
        f.upright,
    );
    let tm_k = f32::from_bits(0xBA37_8034);
    let burnout_force = |this: GPtr<u8>, f: &Frame, k: X87| {
        let m = mat(this.into());
        let (rz, ry) = (
            k.fmul_m(rd::<f32>(m, 8)).to_f32(),
            k.fmul_m(rd::<f32>(m, 4)).to_f32(),
        );
        let rx = k.fmul_m(rd::<f32>(m, 0)).to_f32();
        let t = ts();
        let v = CVector::new(
            x(rx).fmul_m(t).to_f32(),
            x(ry).fmul_m(t).to_f32(),
            x(rz).fmul_m(t).to_f32(),
        );
        apply_turn_force(this, f.points[2], v);
    };
    if bike.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) {
        rbrake = f32::from_bits(0x469C_4000);
        bike.tyre_temp().bits().write(F1);
    } else if bike.brakes_on().read() != 0 {
        let k = ld(this, 0x494).fmul_m(bike.turn_mass().read()).fmul_m(tm_k);
        rbrake = 0.0;
        rtrac = 0.0;
        burnout_force(this, f, k);
    } else if !ge(ld(this, 0x7AC), c(F1)) && !le(ld(this, 0x49C), c(0x3F40_0000)) {
        rtrac = x(wi.traction).fmul_m(bike.tyre_temp().read()).to_f32();
        let k = c(F1)
            .fsub_m(bike.tyre_temp().read())
            .fmul_m(bike.steer_angle().read())
            .fmul_m(bike.turn_mass().read())
            .fmul_m(tm_k);
        burnout_force(this, f, k);
    }
    if !le(gf(THRUST), X87::zero()) && !le(x(wi.brake), X87::zero()) {
        wi.brake = 0.0;
    }
    g::<f32>(THRUST).write(wi.accel);
    let (adh, destab) = wheel_adhesion(this, idx, rtrac, 0x65D);
    wi.accel = destab;
    g::<u32>(REAR_STATE).write(bike.wheel_states().at(1).read() as u32);
    let mut sp = wheel_speed(this, wi.rear_point, idx);
    let mut pt = wi.rear_point;
    process_bike_wheel(
        this,
        gp(&mut fwd),
        gp(&mut right),
        gp(&mut sp),
        gp(&mut pt),
        2,
        g::<f32>(THRUST).read(),
        x(rbrake).fmul_m(wi.brake_rear).to_f32(),
        x(adh).fmul_m(wi.trac_rear).to_f32(),
        destab,
        1,
        this.byte_add(0x75C),
        g::<i32>(REAR_STATE),
        1,
        u32::from(bike.wheel_status().at(1).read()),
    );
    if f.extra & 4 != 0 {
        let s = g::<u32>(REAR_STATE).read();
        if s == 1 || s == 2 {
            g::<u32>(REAR_STATE).write(0);
        }
    }
}

fn lean_angle(this: GPtr<u8>, f: &mut Frame) {
    let bike = Bike::from(this);
    // L188: the rider's lean from animation 0xC3
    let mut anim = 0.0f32;
    let d = GPtr::<u8>::from(bike.driver().read());
    if !d.is_null() {
        let a = get_association(Ped::from(d).rw_object().read(), 0xC3);
        if !a.is_null() {
            anim = ld(a, 0x18).fmul_m(ZERO_POINT_17453294.get()).to_f32();
        }
    }
    if f.upright {
        wv(this, 0x618, CVector::new(0.0, 0.0, 1.0));
        let mut t = CVector::default();
        let tp = gp(&mut t);
        cross_product(tp, mat(this.into()).byte_add(0x10), this.byte_add(0x618));
        vector_normalise(tp.cast::<[f32;3]>());
        let mut o = CVector::default();
        let r = rv(cross_product(gp(&mut o), tp, mat(this.into()).byte_add(0x10)), 0);
        wv(this, 0x618, r);
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(this.byte_add(0x618)));
    }
    let v = if f.extra & 2 == 0 && !bike.bike_flags().read().contains(BikeFlags::GETTING_PICKED_UP) {
        if bike.bike_flags().read().contains(BikeFlags::ON_SIDE_STAND) {
            let p = pow(
                X87::from_f64_exact(f64::from_bits(0x3FEF_0A3D_8000_0000)),
                x(ts()),
            )
            .to_f32();
            let a = asin(rd::<f32>(mat(this.into()), 8));
            x(p).fmul_m(bike.ride_anim_data().desired_lean_angle().read()).fsub(
                c(F1)
                    .fsub_m(p)
                    .fmul(a.fadd_m(anim).fadd_m(ZERO_POINT_2617994.get())),
            )
        } else {
            pow(
                X87::from_f64_exact(f64::from_bits(0x3FEE_6666_6000_0000)),
                x(ts()),
            )
            .fmul_m(bike.ride_anim_data().desired_lean_angle().read())
        }
    } else {
        let mut o = CVector::default();
        let r = rv(
            cross_product(gp(&mut o), mat(this.into()).byte_add(0x10), this.byte_add(0x618)),
            0,
        );
        wv(this, 0x624, r);
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(this.byte_add(0x624)));
        let side = this.byte_add(0x624);
        let num = if bike.attached_to().is_some() {
            X87::zero()
        } else if bike.no_of_contact_wheels().read() == 0 {
            let h = GPtr::<u8>::from(bike.handling_data().read());
            ld(h, 0xA0)
                .fmul_m(PI_OVER_180.get())
                .fdivr_m(bike.steer_angle().read())
                .fmul_m(ts())
                .fmul_m(MINUS_ONE_OVER_250.get())
        } else {
            let (dx, dy, dz) = if bike.physical_flags().read().contains(PhysicalFlags::DISABLE_COLLISION_FORCE) {
                let d = (
                    x(f.old_speed.x).fsub_m(bike.old_speed_for_playback().x().read()),
                    x(f.old_speed.y).fsub_m(bike.old_speed_for_playback().y().read()),
                    x(f.old_speed.z).fsub_m(bike.old_speed_for_playback().z().read()),
                );
                wv(this, 0x630, f.old_speed);
                d
            } else {
                (
                    ld(this, 0x44).fsub_m(f.old_speed.x),
                    ld(this, 0x48).fsub_m(f.old_speed.y),
                    ld(this, 0x4C).fsub_m(f.old_speed.z),
                )
            };
            dy.fmul_m(Vector::from(side).y().read())
                .fadd(dz.fmul_m(Vector::from(side).z().read()))
                .fadd(dx.fmul_m(Vector::from(side).x().read()))
        };
        let step = if !c(0x3C23_D70A).fcom(x(ts())).test_any(0x41) {
            c(0x3C23_D70A)
        } else {
            x(ts())
        };
        let mut l184 = num.fdiv(step.fmul_m(ONE_OVER_125.get())).to_f32();
        let bh = GPtr::<u8>::from(bike.bike_handling().read());
        let lim = if bike.wheel_status().at(0).read() == 1 {
            c(0x3ECC_CCCD).fmul_m(BikeHandlingData::from(bh).max_lean().read())
        } else {
            ld(bh, 0x14)
        };
        if !le(x(l184), lim) {
            l184 = lim.to_f32();
        } else if !ge(x(l184), lim.fchs()) {
            l184 = lim.fchs().to_f32();
        }
        let p = pow(ld(bh, 0x1C), x(ts())).to_f32();
        asin(l184)
            .fsub_m(anim)
            .fmul(c(F1).fsub_m(p))
            .fadd(x(p).fmul_m(bike.ride_anim_data().desired_lean_angle().read()))
    };
    bike.ride_anim_data().desired_lean_angle().write(v.to_f32());
    bike.ride_anim_data().lean_angle().bits().write(bike.ride_anim_data().desired_lean_angle().bits().read());
}

fn after_physics(this: GPtr<u8>, f: &mut Frame) {
    let bike = Bike::from(this);
    if !ge(ld(this, 0x4C0), c(0x437A_0000)) && bike.info().status().get() != 5 {
        if bike.sub_kind().raw().read() as u32 != 0xA {
            let rw = bike.rw_object().read();
            let frame = if rw.is_null() {
                GPtr::from_addr(0)
            } else {
                rd::<GPtr<u8>>(rw, 4).byte_add(0x10)
            };
            if bike.fire_particle().bits().read() == 0 && !frame.is_null() {
                let vs = rd::<GPtr<u8>>(crate::common::model_info(i32::from(bike.model_index().read() as i16)), 0x5C);
                let mut off = rv(vs, 0x54);
                let fx = create_fx_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(0x85_AA5C), gp(&mut off), frame, 0);
                bike.fire_particle().write(fx);
                if !fx.is_null() {
                    fx_play(fx);
                    let mut ev = [0u32; 12];
                    let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
                    event_vehicle_on_fire_ctor(evp, this);
                    event_group_add(get_event_global_group(), evp, 0);
                    event_vehicle_on_fire_dtor(evp);
                }
            }
        }
        let ms = ftol32(x(ts()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get())) as u32;
        let t = X87::from_f64_exact(f64::from(ms))
            .fadd_m(bike.blow_up_timer().read())
            .to_f32();
        bike.blow_up_timer().write(t);
        if !le(x(t), c(0x459C_4000)) {
            v_blow_up_car(this, GPtr::<u8>::from(bike.damager().read()), 0);
        }
    } else {
        bike.blow_up_timer().write(0.0);
        let fx = bike.fire_particle().read();
        if !fx.is_null() {
            fx_kill(fx);
            bike.fire_particle().clear();
        }
    }
    process_delayed_explosion(this);
    pad_shake(this);
    bike.vehicle_flags().byte_remove(VehicleFlags::VEHICLE_COL_PROCESSED | VehicleFlags::AUDIO_CHANGING_GEAR);
    if !bike.vehicle_flags().byte_intersects(VehicleFlags::WARNED_PEDS) {
        scan_for_ped_danger(this);
    }
    let pf = bike.physical_flags().read().bits();
    if pf & 4 != 0 && pf & 8 != 0 {
        for off in (0x44isize..0x74).step_by(4) {
            wr::<u32>(this, off, 0);
        }
    } else if !f.skip
        && (!ld(this, 0x49C).fcom(X87::zero()).test_parity(0x44) || bike.info().status().get() == 5)
        && (0..3isize).all(|k| !ge(ld(this, 0x44 + 4 * k).fabs(), c(0x3BA3_D70A)))
        && (le(ld(this, 0xD8), X87::zero()) || GPtr::<u8>::from(bike.damage_entity().read()) != find_player_ped(-1))
    {
        bike.turn_speed().z().write(0.0);
        for off in [0x44isize, 0x48, 0x4C] {
            wr::<u32>(this, off, 0);
        }
    }
    if f.extra & 2 == 0 && bike.bike_flags().read().bits() & 0x18 == 0 {
        return;
    }
    alignment(this.into(), f);
    if bike.info().status().get() != 0 {
        return;
    }
    wheelie_control(this, f);
}

fn pad_shake(this: GPtr<u8>) {
    let bike = Bike::from(this);
    let ms2 = sq3(this, 0x44).to_f32();
    let mut susp = 0.0f32;
    let mut rough = 0.0f32;
    for i in 0..4isize {
        let comp = 0x710 + 4 * i;
        let change = ld(this, comp + 0x10).fsub_m(rd::<f32>(this, comp)).to_f32();
        let st = bike.info().status().get();
        if !le(x(change), c(0x3E99_999A))
            && (i == 0 || i == 2)
            && !le(x(ms2), c(0x3D23_D70B))
            && (st == 0 || st == 3)
            && !le(x(change), x(susp))
        {
            susp = change;
        }
        if !ge(ld(this, comp), c(0x3F80_0000)) && bike.info().status().get() == 0 {
            let r = get_roughness(
                GPtr::from_addr(SURFACE_INFOS),
                u32::from(bike.wheel_col_points().at(i as usize).surface_type_b().read()),
            );
            let rr = xi(r as i32).fmul_m(ONE_TENTH.get());
            if le(x(rough), rr) {
                rough = rr.to_f32();
            }
        }
        wr::<u32>(this, comp + 0x10, rd::<u32>(this, comp));
        wr::<u32>(this, comp, F1);
    }
    if TIME_MS.get() & 0x7FF > 0x320 {
        if !x(rough).fcom(c(0x3E94_7AE1)).test_any(1) {
            susp = 0.0;
        }
        rough = 0.0;
    }
    if le(x(susp), X87::zero()) && le(x(rough), X87::zero()) {
        return;
    }
    if bike.info().status().get() != 0 {
        return;
    }
    let s2 = sq3(this, 0x44);
    if le(s2, c(0x3C23_D70B)) {
        return;
    }
    let sp = s2.fsqrt().fdiv_m(bike.mass().read());
    let t = ts();
    let (freq, time) = if !le(x(susp), X87::zero()) {
        let mut fr = sp.fmul_m(susp).fmul_m(FOUR_HUNDRED_THOUSAND.get()).fadd_m(HUNDRED.get());
        if !ge(c(0x437A_0000), fr) {
            fr = c(0x437A_0000);
        }
        let fb = ftol32(fr) as u8;
        (fb, ftol32(x(t).fmul_m(TWENTY_THOUSAND.get()).fdiv(xi(i32::from(fb)))))
    } else {
        let mut fr = sp.fmul_m(rough).fmul_m(FOUR_HUNDRED_THOUSAND.get()).fadd_m(FORTY.get());
        if !ge(c(0x4316_0000), fr) {
            fr = c(0x4316_0000);
        }
        let fb = ftol32(fr) as u8;
        (fb, ftol32(x(t).fmul_m(FIVE_THOUSAND.get()).fdiv(xi(i32::from(fb)))))
    };
    start_shake(get_pad(0), time as u32, u32::from(freq), 0);
}

fn alignment(this: Bike, f: &mut Frame) {
    let m = mat(this.into());
    // L160: right . groundNormal clamped to [-1, 1]
    let d = ld(this.into(), 0x620)
        .fmul_m(Matrix::from(m).right().z().read())
        .fadd(ld(this.into(), 0x61C).fmul_m(Matrix::from(m).right().y().read()))
        .fadd(ld(m, 0).fmul_m(this.ave_ground_normal().x().read()));
    let l160 = if !le(d, c(F1)) {
        1.0
    } else if !ge(x(d.to_f32()), c(0xBF80_0000)) {
        -1.0
    } else {
        d.to_f32()
    };
    let mut out = CVector::default();
    let r = multiply3x3(gp(&mut out), m, this.ptr().byte_add(0xA4));
    f.old_speed = rv(r, 0);
    let m = mat(this.into());
    let point = CVector::new(
        x(f.old_speed.x).fadd_m(Matrix::from(m).right().x().read()).to_f32(),
        x(f.old_speed.y).fadd_m(Matrix::from(m).right().y().read()).to_f32(),
        x(f.old_speed.z).fadd_m(Matrix::from(m).right().z().read()).to_f32(),
    );
    let k = if f.extra & 2 != 0 {
        0xBD8F_5C29
    } else {
        0xBDCC_CCCD
    };
    let s = x(l160).fmul_m(this.turn_mass().read()).fmul_m(f32::from_bits(k));
    let ux = s.fmul_m(Matrix::from(m).up().x().read());
    let uy = s.fmul_m(Matrix::from(m).up().y().read()).to_f32();
    let uz = s.fmul_m(Matrix::from(m).up().z().read()).to_f32();
    let t = ts();
    let force = CVector::new(
        ux.fmul_m(t).to_f32(),
        x(uy).fmul_m(t).to_f32(),
        x(uz).fmul_m(t).to_f32(),
    );
    apply_turn_force(this.into(), force, point);
    if f.extra & 2 != 0 {
        this.bike_flags().write(BikeFlags::from_bits_retain(this.bike_flags().read().bits() & 0xEF));
    }
}

fn speed_capped(this: GPtr<u8>) -> X87 {
    if !le(sq3(this, 0x44).fsqrt(), c(0x3DCC_CCCD)) {
        c(0x3DCC_CCCD)
    } else {
        sq3(this, 0x44).fsqrt()
    }
}

fn wheelie_control(this: GPtr<u8>, f: &mut Frame) {
    let bike = Bike::from(this);
    let zero = X87::zero();
    let m = mat(this.into());
    // `fcomp 0; test ah, 0x41; jp` leaves the block for a positive counter
    let up = |off: isize| ld(this, off).fcom(zero).test_parity(0x41);
    let front_air = !up(0x730) && !up(0x734);
    let rear_air = !up(0x738) && !up(0x73C);
    let half = 0.5f32;
    // the pitch push around right at `com + forward`
    let pitch = |this: GPtr<u8>, f: &Frame, s: X87, bh_off: isize, mv: X87| {
        let bh = rd::<GPtr<u8>>(this, 0x63C);
        let l188 = s.fmul_m(rd::<f32>(bh, bh_off)).fmul(mv).to_f32();
        let modf = st0(get_fat_and_muscle_modifier(0xC)).fmul_m(l188);
        let m = mat(this.into());
        let point = CVector::new(
            x(f.old_speed.x).fadd_m(rd::<f32>(m, 0x10)).to_f32(),
            x(f.old_speed.y).fadd_m(rd::<f32>(m, 0x14)).to_f32(),
            x(f.old_speed.z).fadd_m(rd::<f32>(m, 0x18)).to_f32(),
        );
        let k = modf.fmul_m(rd::<f32>(this, 0x90)).fmul_m(ts()).fmul_m(half);
        let force = CVector::new(
            k.fmul_m(rd::<f32>(m, 0x20)).to_f32(),
            k.fmul_m(rd::<f32>(m, 0x24)).to_f32(),
            k.fmul_m(rd::<f32>(m, 0x28)).to_f32(),
        );
        apply_turn_force(this, force, point);
    };
    if front_air && !le(ld(m, 0x18), zero) && (!le(ld(this, 0x738), zero) || !le(ld(this, 0x73C), zero)) {
        let bh = GPtr::<u8>::from(bike.bike_handling().read());
        let t = ld(bh, 0x2C).fsub_m(Matrix::from(m).forward().z().read());
        let s = if !le(t, c(0x3E19_999A)) {
            let v = t.fsubr_m(THREE_TENTHS.get());
            if le(zero, v) { v } else { zero }
        } else if ge(t, c(0xBDA3_D70A)) {
            t
        } else {
            let v = t.fsubr_m(MINUS_SEVEN_FIFTIETHS.get());
            if ge(zero, v) { v } else { zero }
        };
        pitch(this, f, s, 0x38, speed_capped(this));
        // the steering roll around right at `com + forward`
        let m = mat(this.into());
        let point = CVector::new(
            x(f.old_speed.x).fadd_m(Matrix::from(m).forward().x().read()).to_f32(),
            x(f.old_speed.y).fadd_m(Matrix::from(m).forward().y().read()).to_f32(),
            x(f.old_speed.z).fadd_m(Matrix::from(m).forward().z().read()).to_f32(),
        );
        let bh = GPtr::<u8>::from(bike.bike_handling().read());
        let k = ld(bh, 0x34)
            .fmul_m(bike.ride_anim_data().bar_steer_angle().read())
            .fmul_m(bike.turn_mass().read())
            .fmul_m(ts())
            .fmul_m(half);
        let force = CVector::new(
            k.fmul_m(Matrix::from(m).right().x().read()).to_f32(),
            k.fmul_m(Matrix::from(m).right().y().read()).to_f32(),
            k.fmul_m(Matrix::from(m).right().z().read()).to_f32(),
        );
        apply_turn_force(this, force, point);
        let bh = bike.bike_handling().get();
        let m = mat(this.into());
        let k = sq3(this, 0x44)
            .fsqrt()
            .fmul_m(bike.mass().read())
            .fmul_m(bh.wheelie_steer().read())
            .fmul_m(bike.ride_anim_data().bar_steer_angle().read())
            .fmul_m(ts())
            .fmul_m(g::<f32>(0x8D_3288).read());
        let fx = k.fmul_m(Matrix::from(m).right().x().read());
        let fy = k.fmul_m(Matrix::from(m).right().y().read()).to_f32();
        let fz = k.fmul_m(Matrix::from(m).right().z().read()).to_f32();
        let sp = sq3(this, 0x44).fsqrt().to_f32();
        let force = CVector::new(
            fx.fmul_m(sp).to_f32(),
            x(fy).fmul_m(sp).to_f32(),
            x(fz).fmul_m(sp).to_f32(),
        );
        apply_move_force(this, force);
        wr::<f32>(
            this,
            0x648,
            x(ts())
                .fmul_m(bike.ride_anim_data().bar_steer_angle().read())
                .fmul_m(g::<f32>(0x8D_3284).read())
                .fadd_m(bike.ride_anim_data().lean_angle().read())
                .to_f32(),
        );
        return;
    }
    if !rear_air || ge(ld(m, 0x18), zero) || (le(ld(this, 0x730), zero) && le(ld(this, 0x734), zero)) {
        return;
    }
    let bh = GPtr::<u8>::from(bike.bike_handling().read());
    let t = ld(bh, 0x30).fsub_m(Matrix::from(m).forward().z().read());
    let s = if !le(t, c(0x3E19_999A)) {
        let v = t.fsubr_m(THREE_TENTHS.get());
        if le(zero, v) { v } else { zero }
    } else if ge(t, c(0xBE19_999A)) {
        t
    } else {
        let v = t.fsubr_m(MINUS_THREE_TENTHS.get());
        if ge(zero, v) { v } else { zero }
    };
    let sp = sq3(this, 0x44).fsqrt();
    let mv = if ge(c(0x3DCC_CCCD), sp) {
        sp
    } else {
        c(0x3DCC_CCCD)
    };
    pitch(this, f, s, 0x3C, mv);
    let m = mat(this.into());
    let l138 = ld(this, 0x4C)
        .fmul_m(Matrix::from(m).right().z().read())
        .fadd(ld(this, 0x48).fmul_m(Matrix::from(m).right().y().read()))
        .fadd(ld(m, 0).fmul_m(bike.move_speed().x().read()))
        .fmul_m(bike.turn_mass().read())
        .fmul_m(ts())
        .fmul_m(g::<f32>(0x8D_3280).read())
        .to_f32();
    let mut zup = CVector::new(0.0, 0.0, 1.0);
    let mut o = CVector::default();
    let op = gp(&mut o);
    cross_product(op, gp(&mut zup), mat(this.into()));
    vector_normalise(op.cast::<[f32;3]>());
    let o = rv(op, 0);
    let point = CVector::new(
        x(o.x).fchs().to_f32(),
        x(o.y).fchs().to_f32(),
        x(o.z).fchs().to_f32(),
    );
    let k = x(l138).fchs();
    let m = mat(this.into());
    let force = CVector::new(
        k.fmul_m(Matrix::from(m).right().x().read()).to_f32(),
        k.fmul_m(Matrix::from(m).right().y().read()).to_f32(),
        k.fmul_m(Matrix::from(m).right().z().read()).to_f32(),
    );
    apply_turn_force(this, force, point);
}

pub const HOOKS: &[HookReg] = &[HOOK_BIKE_PROCESS_CONTROL];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
