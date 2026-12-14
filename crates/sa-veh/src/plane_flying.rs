//! The plane's per-frame flight and render bodies,
//! `CPlane::ProcessFlyingCarStuff` (0x6CB7C0) and `CPlane::PreRender` (0x6C94A0). Ported from the 1.0 US bytes
//! (gta-reversed only calls the original); docs/re/specs/VEH/CPlane.md was a reading aid (where it differs, the bytes
//! win: the Hydra's hover call passes `-leftRight`, not `-upDown`). Unverified (docs/verify/HOWTO.md).

use sa_core::views::PhysicalFlags;
use crate::rdata::{THREE_HUNDREDTHS_871928, ZERO_POINT_20000005, THREE_TENTHS_871924};
use sa_core::rdata::{HALF, MINUS_ONE, ONE, THOUSAND, QUARTER, SIX_THOUSAND_FOUR_HUNDRED, TEN, THIRTY_TWO, THREE, THREE_QUARTERS, TWO_PI, ZERO, ONE_THOUSANDTH, THREE_THOUSANDTHS, ONE_FIFTIETH, ONE_OVER_25, ONE_TENTH, THREE_TWENTIETHS, NINE_TENTHS, NINETEEN_TWENTIETHS};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::Plane;
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::field::v3_ptr as vp;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_core::crt::rand_at;
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt};
use sa_math::x87::X87;

use crate::common::{f32_of, ftol32, g, rd, wr, x, xi};
use crate::flying_control::{height_above_ceiling, pos_z};
use crate::mvpb_a1::flying_control;
use crate::plane_damage::{get_aeroplane_comp_status, set_aeroplane_comp_status};
use crate::automobile_render::process_panel;
use crate::bike_render::quaternion_set;
use crate::bindings::{
    get_flying_pointer, set_component_atomic_alpha, set_component_rotation, store_shadow_for_vehicle, update_wheel_matrix,
    vehicle_pre_render,
};
use crate::boat_pre_render::do_boat_splashes;
use crate::common::model_info;
use crate::heli_pre_render::{do_heli_dust_effect, v_slot_d0};
use crate::mvpd_v4::ci_asin as asin;
use sa_core::bindings::{
    fx_play, frame_for_all_objects, matrix_attach, matrix_dtor, matrix_mul, matrix_mul_vec, matrix_set_translate_only,
    matrix_update, matrix_update_rw, quat_get, vector_normalise,
};
use sa_core::field::ptr_of as buf;
use sa_stream::bindings::get_wheel_posn;
use sa_world::bindings::{
    entity_get_col_model, fx_add_particle, fx_copy_parent_matrix, fx_create_system as create_fx_system, fx_kill,
    fx_prt_mult_ctor, fx_set_const_time, register_streak, fx_set_local_particles, fx_set_offset_pos, fx_system_set_matrix,
};
use sa_world::world::mvpe_ent1::ci_pow as pow;
use sa_world::world::common::entity_pos;
use sa_world::world::break_object::rand_unit as rand01;
use sa_world::world::stats_travel::speed_sq;
use sa_core::field::gf;
use sa_pop::carctrl3::time_step as ts;
use sa_world::views::VehicleFlags;
use sa_world::world::common::FX_SMOKE_HUGE;
use crate::globals::PLANE_MIN_PROP_SPEED;
use crate::globals::PLANE_STD_PROP_SPEED;
use crate::globals::PLANE_MAX_PROP_SPEED;
use crate::globals::PLANE_ROC_PROP_SPEED;

orig! {
    fn placeable_get_roll(p: GPtr<u8>) -> X87 = reg("args = ecx") 0x420B30 => sa_world::world::entity::get_roll;
    fn v_slot_114(v: GPtr<u8>) = thiscall vslot 0x114 => unported;
    fn get_original_comp_position(mi: GPtr<u8>, out: GPtr<u8>, comp: i32) -> u8 = thiscall 0x4C7DD0 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `ANDROM_COL_ANGLE_MULT`
    pub(crate) static ANDROM_COL_ANGLE_MULT @ 0x8D33C0: f32 = 0.00015;
    /// `PLANE_DAMAGE_WAVE_COUNTER_VAR`
    pub(crate) static PLANE_DAMAGE_WAVE_COUNTER_VAR @ 0x8D33E0: f32 = 0.75;
}

/// Of a value the original then fixes up with `+ 4294967296.0` when negative: the u32 as a float.
fn xu(v: u32) -> X87 {
    X87::from_f64_exact(f64::from(v))
}
/// With `lo` and `hi` as the f32 the original keeps in its locals.
fn lerp(hi: f32, lo: f32, r: X87) -> X87 {
    x(hi).fsub_m(lo).fmul(r).fadd_m(lo)
}

struct Surface {
    field: isize,
    hi: usize,
    hi2: usize,
    ten: usize,
    /// Of the status rounded through the f32 slot first (rudder) or kept extended (elevators,
    /// ailerons)
    rounded_damp: bool,
    site: u32,
    site2: u32,
}

#[allow(clippy::too_many_arguments)]
fn surface(this: GPtr<u8>, s: &Surface, st: i32, comp: u32, pi: i32, sf: f32, copy: &mut f32) {
    let stf = xi(st);
    let damp = if s.rounded_damp {
        x(ONE.get()).fsub_m(f32_of(stf.fmul_m(f32::from_bits(0x3E4C_CCCD))))
    } else {
        stf.fmul_m(f32::from_bits(0x3E4C_CCCD)).fsubr_m(ONE.get())
    };
    wr::<f32>(this, s.field, f32_of(damp.fmul_m(rd::<f32>(this, s.field))));
    let hi = gf(s.hi);
    let lo = f32_of(x(hi).fchs());
    let r = rand01(s.site);
    let st2 = f32_of(xi(st.wrapping_mul(st)));
    let v = lerp(hi, lo, r).fmul_m(st2).fmul_m(ts()).fmul_m(sf).fadd_m(rd::<f32>(this, s.field));
    wr::<f32>(this, s.field, f32_of(v));
    *copy = f32_of(v);
    if pi < 0 {
        return;
    }
    let panel = this.byte_add(pi as isize * 0x20);
    let hi2 = gf(s.hi2);
    let lo2 = f32_of(x(hi2).fchs());
    let r2 = rand01(s.site2);
    let p = lerp(hi2, lo2, r2).fmul_m(st2).fmul_m(ts()).fmul_m(sf).fadd_m(rd::<f32>(panel, 0x6C4));
    wr::<f32>(panel, 0x6C4, f32_of(p));
    let t = x(gf(s.ten)).fmul_m(rd::<f32>(panel, 0x6B8));
    *copy = if comp == 0x13 { f32_of(t.fadd_m(*copy)) } else { f32_of(t.fsubr_m(*copy)) };
}

const RUDDER: Surface =
    Surface { field: 0x988, hi: 0x8D_3440, hi2: 0x8D_343C, ten: 0x8D_3438, rounded_damp: true, site: 0x6C_BAF9, site2: 0x6C_BB67 };
const ELEVATOR: Surface =
    Surface { field: 0x98C, hi: 0x8D_3434, hi2: 0x8D_3430, ten: 0x8D_342C, rounded_damp: false, site: 0x6C_BC12, site2: 0x6C_BC80 };
const AILERON: Surface =
    Surface { field: 0x990, hi: 0x8D_3428, hi2: 0x8D_3424, ten: 0x8D_3420, rounded_damp: false, site: 0x6C_BD37, site2: 0x6C_BDA5 };

fn smoke_puff(this: GPtr<u8>, comp: u32, smoke: f32, sf: f32) {
    let plane = Plane::from(this);
    if plane.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) {
        return;
    }
    if le_or_nan(x(sf), x(f32::from_bits(0x3E99_999A))) && rand_at(0x6C_BE43) & 7 != 0 {
        return;
    }
    let cam = entity_pos(GPtr::from_addr(0xB6_F028));
    let vp_ = entity_pos(this);
    let dx = x(rd::<f32>(vp_, 0)).fsub_m(rd::<f32>(cam, 0));
    let dy = x(rd::<f32>(vp_, 4)).fsub_m(rd::<f32>(cam, 4));
    let dz = x(rd::<f32>(vp_, 8)).fsub_m(rd::<f32>(cam, 8));
    let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    if !lt(d2, x(6400.0)) && plane.info().status().get() != 0 {
        return;
    }
    let node = rd::<GPtr<u8>>(this, 0x648 + comp as isize * 4);
    if node.is_null() {
        return;
    }
    let mut np = [rd::<f32>(node, 0x40), rd::<f32>(node, 0x44), rd::<f32>(node, 0x48)];
    let mut tmp = [0f32; 3];
    let r = matrix_mul_vec(vp(&mut tmp), GPtr::<u8>::from(plane.matrix().read()), vp(&mut np));
    let mut p = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
    let mut mult = [0u32; 7];
    let mp: GPtr<u8> = GPtr::from_raw(mult.as_mut_ptr()).cast();
    fx_prt_mult_ctor(mp, 0.0, 0.0, 0.0, f32::from_bits(0x3E4C_CCCD), 1.0, 1.0, smoke);
    let q = f32::from_bits(0x3E80_0000);
    let k50 = 50.0f32;
    let mut vel = [
        f32_of(x(plane.move_speed().x().read()).fmul_m(q).fmul_m(k50)),
        f32_of(x(plane.move_speed().y().read()).fmul_m(q).fmul_m(k50)),
        f32_of(x(f32_of(x(plane.move_speed().z().read()).fmul_m(q))).fmul_m(k50)),
    ];
    for (i, site) in [0x6C_BF80u32, 0x6C_BFA7, 0x6C_BFCE].into_iter().enumerate() {
        let j = rand01(site).fmul_m(ZERO_POINT_20000005.get()).fadd_m(NINE_TENTHS.get());
        vel[i] = f32_of(j.fmul_m(vel[i]));
    }
    wr::<f32>(mp, 0x18, f32_of(rand01(0x6C_BFF5)));
    let lo = f32_of(x(smoke).fchs());
    for (i, site) in [0x6C_C01Du32, 0x6C_C050, 0x6C_C083].into_iter().enumerate() {
        let r = rand01(site);
        p[i] = f32_of(lerp(smoke, lo, r).fadd_m(p[i]));
    }
    let fx = FX_SMOKE_HUGE.get();
    fx_add_particle(fx, vp(&mut p), vp(&mut vel), 0, mp, 0xBF80_0000, f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
}

#[hook]
impl Plane {
    /// Nothing for a time step `<= 0`. Except for the RC Baron (464) every damaged component 12..24
    /// with a frame then disturbs its control (propellers: the throttle by a sine of the wave;
    /// rudder / elevators / ailerons: see [`surface`]) and may puff smoke ([`smoke_puff`]). Not
    /// driven (status other than 0 / 3 / 8): the propeller runs down (the engine is switched off
    /// when it stops).
    #[hook(addr = 0x6CB7C0, conv = thiscall, name = "CPlane::ProcessFlyingCarStuff", this = "CPlane", expect = "D9 05 5C CB B7 00 81 EC 98 00 00 00",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "FSIN of the damage wave, FSQRT of the speed; rand at_site 0x6CB805 .. 0x6CC083 (16 sites); adds smoke particles")]
    pub fn process_flying_car_stuff(self) {
        if le_or_nan(x(ts()), x(ZERO.get())) && !x(ts()).is_nan() {
            return;
        }
        // damage wave
        let var = PLANE_DAMAGE_WAVE_COUNTER_VAR.get();
        let hi = f32_of(x(var).fadd(X87::from_f64_exact(1.0)));
        let lo = f32_of(x(ONE.get()).fsub_m(var));
        let r = rand01(0x6C_B805);
        let v = lerp(hi, lo, r);
        let n = ftol32(x(ts()).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
        let add = ftol32(v.fmul(xu(n as u32)));
        self.plane_damage_wave().write(self.plane_damage_wave().read().wrapping_add(add));
        // speed factor
        let m3 = speed_sq(self.into()).fsqrt().fmul_m(THREE.get());
        let sf = if gt(m3, x(ONE.get())) { 1.0 } else { f32_of(speed_sq(self.into()).fsqrt().fmul_m(THREE.get())) };
        let mut c_skid = self.left_right_skid().read();
        let mut c_ud = self.steering_up_down().read();
        let mut c_lr = self.steering_left_right().read();
        if lt(x(self.health().read()), x(250.0)) && self.info().status().get() == 0 {
            let dm = self.ptr().byte_add(0x5A0);
            set_aeroplane_comp_status(dm, 0xC, 2);
            set_aeroplane_comp_status(dm, 0xD, 2);
            c_skid = f32_of(x(c_skid).fadd_m(HALF.get()));
            if lt(placeable_get_roll(self.into()).fabs(), x(f32::from_bits(0x4016_CBE4))) {
                c_lr = f32_of(x(c_lr).fadd_m(THREE_QUARTERS.get()));
            }
            if gt(placeable_get_roll(self.into()).fabs(), x(f32::from_bits(0x3FC9_0FDB))) {
                c_ud = f32_of(x(c_ud).fadd_m(HALF.get()));
            }
        }
        if self.model_index().read() != 0x1D0 {
            for comp in 12u32..25 {
                let st = get_aeroplane_comp_status(self.ptr().byte_add(0x5A0), comp) as i32;
                if rd::<u32>(self.ptr(), 0x648 + comp as isize * 4) == 0 || st <= 0 {
                    continue;
                }
                let pi = (0..4isize).find(|&i| i32::from(self.panels().at(i as usize).frame_id().read() as i16) == comp as i32).map_or(-1, |i| i as i32);
                let smoke: X87 = match comp {
                    12..=15 => {
                        if gt(x(self.acceleration_break_status().read()), x(ZERO.get())) {
                            let k = gf(0x8D_344C);
                            let ahi = f32_of(x(k).fadd_m(ONE.get()));
                            let alo = f32_of(x(ONE.get()).fsub_m(k));
                            let r = rand01(0x6C_BA2D);
                            let stf = xi(st);
                            let ang = xu(self.plane_damage_wave().read() as u32).fmul_m(TWO_PI.get()).fdiv(xu(g::<u32>(0x8D_3448).read()));
                            let s = ang.fsin().fsub_m(ONE.get());
                            let a = lerp(ahi, alo, r).fmul(s).fmul(stf).fmul(stf).fmul_m(ts()).fmul_m(gf(0x8D_3444));
                            self.acceleration_break_status().write(f32_of(a.fadd_m(self.acceleration_break_status().read())));
                        }
                        xi(st).fmul_m(HALF.get())
                    }
                    16 => {
                        surface(self.into(), &RUDDER, st, comp, pi, sf, &mut c_skid);
                        x(f32_of(xi(st).fmul_m(f32::from_bits(0x3E4C_CCCD))))
                    }
                    17 | 18 => {
                        surface(self.into(), &ELEVATOR, st, comp, pi, sf, &mut c_ud);
                        x(f32_of(xi(st))).fmul_m(THREE_TWENTIETHS.get())
                    }
                    19 | 20 => {
                        surface(self.into(), &AILERON, st, comp, pi, sf, &mut c_lr);
                        x(f32_of(xi(st))).fmul_m(0.25)
                    }
                    _ => continue,
                };
                if le_or_nan(smoke, x(ZERO.get())) {
                    continue;
                }
                smoke_puff(self.into(), comp, f32_of(smoke), sf);
            }
        }
        let status = self.info().status().get();
        if status != 0 && status != 8 && status != 3 {
            let thr = f32_of(x(ts()).fmul_m(ONE_THOUSANDTH.get()));
            if le_or_nan(x(self.prop_speed().read()), x(thr)) {
                self.prop_speed().write(0.0);
                self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
                return;
            }
            let dec = if le_or_nan(x(self.prop_speed().read()), x(PLANE_STD_PROP_SPEED.get())) {
                x(thr)
            } else {
                x(ts()).fmul_m(THREE_THOUSANDTHS.get())
            };
            self.fake_physics().write(0);
            self.prop_speed().write(f32_of(x(self.prop_speed().read()).fsub(dec)));
            return;
        }
        let std = PLANE_STD_PROP_SPEED.get();
        let mut target = std;
        let accel = x(self.acceleration_break_status().read());
        if gt(accel, x(ZERO.get())) {
            target = f32_of(x(PLANE_MAX_PROP_SPEED.get()).fsub_m(std).fmul_m(self.acceleration_break_status().read()).fadd_m(std));
        } else if lt(accel, x(ZERO.get())) {
            target = f32_of(x(std).fsub_m(PLANE_MIN_PROP_SPEED.get()).fmul_m(self.acceleration_break_status().read()).fadd_m(std));
        }
        if status == 0 || status == 8 {
            let fm = if self.model_index().read() != 0x1D0 { 3 } else { 1 };
            if gt(height_above_ceiling(self.into(), pos_z(self.into()), fm), x(ZERO.get())) {
                let mut h = height_above_ceiling(self.into(), pos_z(self.into()), fm).fmul_m(ONE_FIFTIETH.get());
                if !le_or_nan(x(ZERO.get()), h) {
                    h = x(ZERO.get());
                }
                target = f32_of(h.fmul_m(target));
                let mut a = height_above_ceiling(self.into(), pos_z(self.into()), fm).fmul_m(ONE_OVER_25.get()).fsubr_m(self.acceleration_break_status().read());
                if !le_or_nan(x(MINUS_ONE.get()), a) {
                    a = x(MINUS_ONE.get());
                }
                self.acceleration_break_status().write(f32_of(a));
            }
        }
        let prop = x(target).fsub_m(self.prop_speed().read()).fmul_m(ts()).fmul_m(PLANE_ROC_PROP_SPEED.get()).fadd_m(self.prop_speed().read());
        self.prop_speed().write(f32_of(prop));
        let drowning = self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING);
        if drowning {
            self.prop_speed().write(0.0);
            self.acceleration_break_status().write(0.0);
            self.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
        }
        let model = self.model_index().read();
        let engine_on = || self.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON);
        if model == 0x1D0 {
            if !drowning && engine_on() {
                flying_control(self.into(), 1, c_skid, c_ud, c_lr, self.acceleration_break_status().read());
            }
            return;
        }
        if !engine_on() {
            return;
        }
        if le_or_nan(x(self.prop_speed().read()), x(PLANE_MIN_PROP_SPEED.get())) && le_or_nan(speed_sq(self.into()), X87::from_f64_exact(0.05)) {
            return;
        }
        if model == 0x208
            && self.info().status().get() == 0
            && i32::from(self.misc_component_angle().read()) >= i32::from(g::<i16>(0x8D_33C8).read())
        {
            let saved = self.flying_handling_data().bits().read();
            let hunter = g::<GPtr<u8>>(0xA9_B76C).read();
            let fh = get_flying_pointer(GPtr::from_addr(0xC2_B9C8), u32::from(rd::<u8>(hunter, 0x4A)));
            Vehicle::from(self).flying_handling_data().write(fh);
            let up = gt(x(self.acceleration_break_status().read()), X87::from_f64_exact(0.0));
            if up || (self.num_contact_wheels().read() < 4 && !self.physical_flags().read().contains(PhysicalFlags::TOUCHING_WATER)) {
                let a = f32_of(x(gf(0x8D_341C)).fmul_m(self.acceleration_break_status().read()));
                flying_control(self.into(), 6, c_skid, c_ud, f32_of(x(c_lr).fchs()), a);
            }
            self.flying_handling_data().bits().write(saved);
            return;
        }
        flying_control(self.into(), 3, c_skid, c_ud, c_lr, self.acceleration_break_status().read());
    }
}

mod k {
    pub const DEG: f32 = f32::from_bits(0x3C8E_FA35);
    pub const RUDDER: f32 = 40.0;
    pub const AILERON: f32 = -30.0;
    pub const ELEVATOR: f32 = 25.0;
    pub const GEAR_A: f32 = f32::from_bits(0x3FBD_E44F);
    pub const HALF_PI_NEG: f32 = f32::from_bits(0xBFC9_0FDB);
    pub const GEAR_B: f32 = f32::from_bits(0xBFB2_B8C3);
    pub const GEAR_C: f32 = f32::from_bits(0x4011_361E);
    pub const GEAR_D: f32 = f32::from_bits(0x3FA7_8D36);
    pub const TWO_PI: f32 = f32::from_bits(0x40C9_0FDB);
    pub const HALF_PI: f32 = f32::from_bits(0x3FC9_0FDB);
}

struct Surf {
    mi: GPtr<u8>,
    mat: GPtr<u8>,
    q: GPtr<u8>,
    axis: [f32; 3],
}

impl Surf {
    fn attach(&self, node: GPtr<u8>) {
        matrix_attach(self.mat, node.byte_add(0x10), 0);
        matrix_update_rw(self.mat);
    }
    /// The rotation axis from vehicle-struct dummy `dummy`: `def` set to 1.0 when the dummy is all
    /// zero, else the dummy minus the attached frame's position, normalised.
    fn axis_from(&mut self, dummy: isize, def: usize) {
        let d = rd::<GPtr<u8>>(self.mi, 0x5C).byte_add(dummy * 0xC);
        self.axis = [rd::<f32>(d, 0), rd::<f32>(d, 4), rd::<f32>(d, 8)];
        let zero = |v: f32| !x(v).fcom(x(ZERO.get())).test_parity(0x44);
        if zero(self.axis[0]) && zero(self.axis[1]) && zero(self.axis[2]) {
            self.axis[def] = 1.0;
            return;
        }
        for (i, o) in [(0usize, 0x30isize), (1, 0x34), (2, 0x38)] {
            self.axis[i] = f32_of(x(self.axis[i]).fsub_m(rd::<f32>(self.mat, o)));
        }
        vector_normalise(GPtr::from_raw(&mut self.axis as *mut [f32; 3]));
    }
    fn apply(&mut self, angle: f32) {
        quaternion_set(self.q, vp(&mut self.axis), angle);
        quat_get(self.q, rd::<GPtr<u8>>(self.mat, 0x40));
    }
    /// The aileron's stretch with the landing gear out (`s > 1`): `forward.y *= s` when the axis is
    /// the default one, else the frame moved by `(1 - s) * bbox.max.y * 0.03` along y from its
    /// original position.
    fn stretch(&self, s: f32, unit: f32, comp: i32, col: GPtr<u8>) {
        if le_or_nan(x(s), x(ONE.get())) {
            return;
        }
        matrix_update(self.mat);
        if !x(self.axis[0]).fcom(x(unit)).test_parity(0x44) {
            wr::<f32>(self.mat, 0x14, f32_of(x(rd::<f32>(self.mat, 0x14)).fmul_m(s)));
        } else {
            let mut out = [0f32; 3];
            if get_original_comp_position(self.mi, vp(&mut out), comp) != 0 {
                let y = x(ONE.get()).fsub_m(s).fmul_m(rd::<f32>(col, 0x10)).fmul_m(THREE_HUNDREDTHS_871928.get()).fadd_m(out[1]);
                matrix_set_translate_only(self.mat, out[0], f32_of(y), out[2]);
            }
        }
        matrix_update_rw(self.mat);
    }
}

fn dot_speed(this: Plane, row: GPtr<u8>) -> X87 {
    x(this.move_speed().z().read())
        .fmul_m(rd::<f32>(row, 8))
        .fadd(x(this.move_speed().y().read()).fmul_m(rd::<f32>(row, 4)))
        .fadd(x(this.move_speed().x().read()).fmul_m(rd::<f32>(row, 0)))
}
/// As the Vortex's tilt code tests it (upper bound first, NaN kept).
fn clamp_tilt(v: X87, lim: f32) -> f32 {
    let first = if gt(v, x(lim)) { x(lim) } else { v };
    let lo = f32_of(x(lim).fchs());
    if gt(x(lo), first) {
        lo
    } else if gt(v, x(lim)) {
        lim
    } else {
        f32_of(v)
    }
}
fn clamp_x87(a: X87, hi: f32) -> X87 {
    if gt(a, x(hi)) {
        return x(hi);
    }
    let lo = f32_of(x(hi).fchs());
    if lt(a, x(lo)) { x(lo) } else { a }
}

#[hook]
impl Plane {
    /// See docs/re/specs/VEH/CPlane.md §A-L: the vehicle pre-render, the suspension (Andromada
    /// wheel tilt), wheel matrices, the propeller angle, the control surfaces (status 0..3), the
    /// propeller frames, the landing gear by model, the model specials (Andromada cargo door, Hydra
    /// nozzles / jet thrust / dust, Vortex skirt), the bouncing panels and the move / turn force
    /// copies, the shadow, the wing-tip streaks, the smoke ejector (Cropduster, Stuntplane) and the
    /// Skimmer's splashes.
    #[hook(addr = 0x6C94A0, conv = thiscall, name = "CPlane::PreRender", this = "CPlane", expect = "6A FF 68 AB 85 84 00",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "_CIasin / _CIpow via orig::x87_*; the stack CMatrix / CQuaternion live on the Rust stack; the SEH frame is not reproduced; RegisterStreak's alpha dword carries stack garbage above its low byte in the original (the callee reads the byte)")]
    pub fn pre_render(self) {
        let mut mat_b = [0u32; 0x12];
        let mat = buf(&mut mat_b);
        let mut q_b = [0u32; 4];
        let mi = model_info(i32::from(self.model_index().read() as i16));
        let col = entity_get_col_model(self.into());
        vehicle_pre_render(self.into());
        let model = || self.model_index().read();
        if model() == 0x21B {
            v_slot_114(self.into());
        }
        // B: suspension
        if self.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) {
            v_slot_d0(self.into());
            for wheel in 0..4i32 {
                let o = 4 * wheel as isize;
                let r = x(rd::<f32>(self.ptr(), 0x878 + o)).fdiv_m(rd::<f32>(self.ptr(), 0x888 + o)).fsubr_m(ONE.get());
                let c = f32_of(x(rd::<f32>(self.ptr(), 0x7D4 + o)).fsub(r).fdiv(x(ONE.get()).fsub(r)));
                let mut pos = [0f32; 3];
                get_wheel_posn(mi, wheel, vp(&mut pos), 1);
                let mut z = x(pos[2]).fadd_m(rd::<f32>(Vehicle::from(self).handling_data().read(), 0xB8));
                if gt(x(c), x(ZERO.get())) {
                    z = z.fsub(x(c).fmul_m(rd::<f32>(self.ptr(), 0x878 + o)));
                }
                let cur = rd::<f32>(self.ptr(), 0x838 + o);
                if le_or_nan(z, x(cur)) && !(self.physical_flags().read().contains(PhysicalFlags::ADD_MOVING_COLLISION_SPEED) && (self.handling_flags_int_value().read() as u32) & 0x2_0000 != 0) {
                    z = z.fsub_m(cur).fmul_m(THREE_QUARTERS.get()).fadd_m(cur);
                }
                wr::<f32>(self.ptr(), 0x838 + o, f32_of(z));
                if model() == 0x250 {
                    let rot = if lt(x(rd::<f32>(self.ptr(), 0x7D4 + o)), x(ONE.get())) {
                        let m: MatrixLink = self.matrix().get();
                        let n = self.ptr().byte_add(0x734 + wheel as isize * 0x2C);
                        let d = x(m.forward().z().read())
                            .fmul_m(rd::<f32>(n, 8))
                            .fadd(x(rd::<f32>(n, 0)).fmul_m(m.forward().x().read()))
                            .fadd(x(m.forward().y().read()).fmul_m(rd::<f32>(n, 4)));
                        let dd = if gt(x(MINUS_ONE.get()), d) {
                            -1.0
                        } else if !ge_or_nan(x(ONE.get()), d) {
                            1.0
                        } else {
                            f32_of(d)
                        };
                        asin(x(dd)).fchs()
                    } else {
                        x(rd::<f32>(self.ptr(), 0x828 + o)).fmul_m(NINETEEN_TWENTIETHS.get())
                    };
                    wr::<f32>(self.ptr(), 0x828 + o, f32_of(rot));
                }
            }
        }
        // C: wheel matrices
        update_wheel_matrix(self.into(), 4, 1);
        update_wheel_matrix(self.into(), 7, 1);
        update_wheel_matrix(self.into(), 2, 1);
        update_wheel_matrix(self.into(), 5, if model() == 0x208 { 3 } else { 1 });
        // D: propeller angle
        let a = x(ts()).fmul_m(self.prop_speed().read()).fadd_m(self.field_9_c8().read());
        self.field_9_c8().write(f32_of(a));
        if gt(a, x(k::TWO_PI)) {
            let mut v = x(self.field_9_c8().read());
            loop {
                v = v.fsub_m(k::TWO_PI);
                if !gt(v, x(k::TWO_PI)) {
                    break;
                }
            }
            self.field_9_c8().write(f32_of(v));
        }
        let node = |i: isize| GPtr::<u8>::from(self.car_nodes().at(i as usize).read());
        let mut s = Surf { mi, mat, q: buf(&mut q_b), axis: [0.0; 3] };
        // E: control surfaces
        if rd::<u8>(self.ptr(), 0x36) & 0xF8 <= 0x18 {
            if !node(16).is_null() {
                s.attach(node(16));
                s.axis_from(11, 2);
                s.apply(f32_of(x(k::RUDDER).fmul_m(k::DEG).fmul_m(self.left_right_skid().read())));
                if model() == 0x21B && !node(24).is_null() {
                    s.attach(node(24));
                    quat_get(s.q, rd::<GPtr<u8>>(mat, 0x40));
                }
            }
            if !node(20).is_null() {
                let mut sc = 1.0f32;
                let mut off = 0.0f32;
                let gear = || x(self.landing_gear_angle().read()).fabs();
                if gt(x(rd::<f32>(Vehicle::from(self).flying_handling_data().read(), 0x34)), x(ONE.get()))
                    && lt(gear(), x(ONE.get()))
                    && (!node(21).is_null() || !node(22).is_null())
                {
                    sc = f32_of(gear().fsubr_m(ONE.get()).fmul_m(0.5).fadd_m(ONE.get()));
                    off = f32_of(gear().fsubr_m(ONE.get()).fmul_m(THREE_TENTHS_871924.get()));
                }
                s.attach(node(20));
                s.axis_from(9, 0);
                s.apply(f32_of(x(k::AILERON).fmul_m(k::DEG).fmul_m(self.steering_left_right().read()).fadd_m(off)));
                s.stretch(sc, 1.0, 20, col);
                if !node(19).is_null() {
                    s.attach(node(19));
                    s.axis[0] = f32_of(x(s.axis[0]).fmul_m(MINUS_ONE.get()));
                    s.apply(f32_of(x(k::AILERON).fmul_m(k::DEG).fmul_m(self.steering_left_right().read()).fsub_m(off)));
                    s.stretch(sc, -1.0, 19, col);
                }
            }
            if !node(18).is_null() {
                s.attach(node(18));
                s.axis_from(10, 0);
                s.apply(f32_of(x(k::ELEVATOR).fmul_m(k::DEG).fmul_m(self.steering_up_down().read()).fchs()));
                if !node(17).is_null() {
                    s.attach(node(17));
                    let ang = f32_of(x(k::ELEVATOR).fmul_m(k::DEG).fmul_m(self.steering_up_down().read()));
                    s.axis[0] = f32_of(x(s.axis[0]).fmul_m(MINUS_ONE.get()));
                    s.apply(ang);
                }
            }
        }
        // F: propellers
        for (st, mv, sign) in [(12isize, 13isize, 1.0f32), (14, 15, -1.0)] {
            for (n, alpha) in [(st, 0xFFu32), (mv, 0)] {
                let f = node(n);
                if f.is_null() {
                    continue;
                }
                let t = x(sign).fmul_m(self.field_9_c8().read());
                let angle = if alpha != 0 { t.fadd(t) } else { t.fchs() };
                set_component_rotation(self.into(), f, 1, f32_of(angle), 1);
                let mut atomic = [0u32; 1];
                frame_for_all_objects(node(n), 0x6A_0750, buf(&mut atomic).addr() as u32);
                if atomic[0] != 0 {
                    set_component_atomic_alpha(GPtr::from_addr(atomic[0] as usize), alpha);
                }
            }
        }
        // G: landing gear (axis, misc axis or -1, k gear L / R, k misc A / B)
        let gear_case = match model() {
            476 => Some((1u32, -1i32, -k::GEAR_A, k::GEAR_A, 0.0f32, 0.0f32)),
            519 | 577 => Some((1, 0, -k::GEAR_A, k::GEAR_A, k::GEAR_C, 0.0)),
            520 => Some((0, 0, k::HALF_PI_NEG, k::HALF_PI_NEG, k::GEAR_B, k::GEAR_C)),
            553 => Some((0, -1, k::GEAR_D, k::GEAR_D, 0.0, 0.0)),
            592 => Some((0, 0, k::GEAR_C, k::GEAR_C, -k::GEAR_C, 0.0)),
            _ => None,
        };
        if let Some((axis, misc_axis, kl, kr, ka, kb)) = gear_case {
            let g = || x(self.landing_gear_angle().read()).fabs();
            set_component_rotation(self.into(), node(21), axis, f32_of(g().fmul(x(kl))), 1);
            set_component_rotation(self.into(), node(22), axis, f32_of(g().fmul_m(kr)), 1);
            if misc_axis > -1 {
                set_component_rotation(self.into(), node(23), misc_axis as u32, f32_of(g().fmul_m(ka)), 1);
                if gt(x(kb), X87::from_f64_exact(0.0)) {
                    set_component_rotation(self.into(), node(24), misc_axis as u32, f32_of(g().fmul_m(kb)), 1);
                }
            }
        }
        // H: model specials
        let m = model();
        if m == 0x250 {
            let a = xi(i32::from(self.misc_component_angle().read())).fmul_m(ANDROM_COL_ANGLE_MULT.get());
            set_component_rotation(self.into(), node(24), 0, f32_of(a), 1);
        } else if m == 0x208 {
            hydra(self.into());
        } else if m == 0x21B && !node(23).is_null() {
            vortex(self.into(), mi, mat, node(23));
        }
        // I: panels, forces, shadow
        for p in 0..3isize {
            let panel = self.ptr().byte_add(0x6AC + p * 0x20);
            let id = rd::<i16>(panel, 0);
            if id <= -1 {
                continue;
            }
            let mf = [self.move_force().x().read().to_bits(), self.move_force().y().read().to_bits(), self.move_force().z().read().to_bits()];
            let tf = [self.turn_force().x().read().to_bits(), self.turn_force().y().read().to_bits(), self.turn_force().z().read().to_bits()];
            process_panel(panel, self.into(), node(isize::from(id)), mf[0], mf[1], mf[2], tf[0], tf[1], tf[2], g::<u32>(0x8D_33FC).read(), g::<u32>(0x8D_3400).read());
        }
        for (dst, a, b) in [(0x8B4isize, 0x44isize, 0x5Cisize), (0x8C0, 0x50, 0x68)] {
            let v = [0isize, 4, 8].map(|i| f32_of(x(rd::<f32>(self.ptr(), a + i)).fadd_m(rd::<f32>(self.ptr(), b + i))));
            for (i, val) in v.into_iter().enumerate() {
                wr::<f32>(self.ptr(), dst + i as isize * 4, val);
            }
        }
        let m = model();
        store_shadow_for_vehicle(self.into(), if m == 0x21B { 0 } else if m == 0x241 || m == 0x250 { 5 } else { 3 });
        // J: wing-tip streaks
        if !self.vehicle_flags().byte_intersects(VehicleFlags::IS_DROWNING) && m != 0x21B && m != 0x1D0 {
            let up = GPtr::<u8>::from(self.matrix().read()).byte_add(0x20);
            let mut v = dot_speed(self, up).fmul_m(rd::<f32>(Vehicle::from(self).flying_handling_data().read(), 0x2C)).fmul_m(SIX_THOUSAND_FOUR_HUNDRED.get()).fabs().fsub_m(THIRTY_TWO.get());
            if gt(x(ZERO.get()), v) {
                v = x(ZERO.get());
            }
            let alpha = ftol32(v) as u8;
            let d = rd::<GPtr<u8>>(mi, 0x5C).byte_add(0x90);
            let mut b = [rd::<f32>(d, 0), rd::<f32>(d, 4), rd::<f32>(d, 8)];
            let mut a = [f32_of(x(b[0]).fsub_m(ONE_TENTH.get())), b[1], b[2]];
            for side in 0..2u32 {
                if side == 1 {
                    b[0] = f32_of(x(b[0]).fchs());
                    a[0] = f32_of(x(a[0]).fchs());
                }
                let mut o1 = [0f32; 3];
                let r1 = matrix_mul_vec(vp(&mut o1), GPtr::<u8>::from(self.matrix().read()), vp(&mut b));
                let l = [rd::<u32>(r1, 0), rd::<u32>(r1, 4), rd::<u32>(r1, 8)];
                let mut o2 = [0f32; 3];
                let r2 = matrix_mul_vec(vp(&mut o2), GPtr::<u8>::from(self.matrix().read()), vp(&mut a));
                let r = [rd::<u32>(r2, 0), rd::<u32>(r2, 4), rd::<u32>(r2, 8)];
                let id = (self.ptr().addr() as u32).wrapping_add(side);
                register_streak(id, 0xFF, 0xFF, 0xFF, u32::from(alpha), l[0], l[1], l[2], r[0], r[1], r[2]);
            }
        }
        // K: smoke ejector
        if self.smoke_ejector_enabled().read_raw() != 0 && (m == 0x200 || m == 0x201) {
            let mut mult = [0u32; 7];
            let mp = buf(&mut mult);
            let crop = m == 0x200;
            let mut off = if crop {
                fx_prt_mult_ctor(mp, 1.0, 1.0, 1.0, f32::from_bits(0x3ECC_CCCD), 1.0, 1.0, f32::from_bits(0x3E4C_CCCD));
                [0.0f32, -0.5, -0.5]
            } else {
                fx_prt_mult_ctor(mp, 1.0, 0.0, 0.0, f32::from_bits(0x3ECC_CCCD), 1.0, 1.0, f32::from_bits(0x3E99_999A));
                [0.0f32, -5.0, 0.0]
            };
            let mut out = [0f32; 3];
            let r = matrix_mul_vec(vp(&mut out), GPtr::<u8>::from(self.matrix().read()), vp(&mut off));
            let mut pos = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
            let ten = |o: isize| x(rd::<f32>(self.ptr(), o)).fmul_m(TEN.get());
            let z = if crop { ten(0x4C).fsub_m(THREE.get()) } else { ten(0x4C) };
            let mut vel = [f32_of(ten(0x44)), f32_of(ten(0x48)), f32_of(z)];
            let fx = FX_SMOKE_HUGE.get();
            fx_add_particle(fx, vp(&mut pos), vp(&mut vel), 0, mp, 0xBF80_0000, f32::from_bits(0x3F99_999A), f32::from_bits(0x3F19_999A), 0);
        }
        // L: skimmer splashes
        if model() == 0x1CC && self.physical_flags().read().contains(PhysicalFlags::SUBMERGED_IN_WATER) {
            do_boat_splashes(self.into(), self.doom_horizontal_rotation().read());
        }
        matrix_dtor(mat);
    }
}

fn hydra(this: GPtr<u8>) {
    let plane = Plane::from(this);
    let ang = xi(i32::from(plane.misc_component_angle().read())).fmul_m(k::HALF_PI).fdiv(xi(i32::from(g::<i16>(0x8D_33C4).read())));
    let a = f32_of(ang);
    set_component_rotation(this, GPtr::<u8>::from(plane.car_nodes().at(6).read()), 0, a, 1);
    set_component_rotation(this, GPtr::<u8>::from(plane.car_nodes().at(3).read()), 0, a, 1);
    let kill_dust = || {
        let d = plane.dust_particle().read();
        if !d.is_null() {
            fx_kill(d);
            plane.dust_particle().clear();
            plane.heli_dust_fx_time_const().write(0.0);
        }
    };
    if !plane.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON) {
        for j in 0..4isize {
            let f = plane.jettrus_particles().at(j as usize).read();
            if !f.is_null() {
                fx_kill(f);
                plane.jettrus_particles().at(j as usize).clear();
            }
        }
        kill_dust();
        return;
    }
    let t = f32_of(x(plane.acceleration_break_status().read()).fadd_m(ONE.get()).fmul_m(0.5));
    if i32::from(plane.misc_component_angle().read()) >= i32::from(g::<i16>(0x8D_33C8).read()) {
        do_heli_dust_effect(this, t, 2.0);
    } else {
        kill_dust();
    }
    let f6 = GPtr::<u8>::from(plane.car_nodes().at(6).read()).byte_add(0x10);
    let f3 = GPtr::<u8>::from(plane.car_nodes().at(3).read()).byte_add(0x10);
    let mut v: [f32; 3];
    for j in 0..4isize {
        let rw = plane.rw_object().read();
        if rw.is_null() {
            continue;
        }
        let parent = rd::<u32>(rw, 4).wrapping_add(0x10);
        if parent == 0 || plane.jettrus_particles().at(j as usize).bits().read() != 0 {
            continue;
        }
        v = [0.0; 3];
        let f = create_fx_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(0x87_1A64), vp(&mut v), GPtr::from_addr(parent as usize), 0);
        plane.jettrus_particles().at(j as usize).write(f);
        if !f.is_null() {
            fx_play(f);
            fx_set_local_particles(plane.jettrus_particles().at(j as usize).read(), 1);
            fx_copy_parent_matrix(plane.jettrus_particles().at(j as usize).read());
        }
    }
    let offs: [[u32; 3]; 4] = [
        [0x3F33_3333, 0xBEE6_6666, 0x3D4C_CCCD],
        [0xBF51_EB85, 0xBEE6_6666, 0x3D4C_CCCD],
        [0x3F21_47AE, 0xBEE6_6666, 0x3D8F_5C29],
        [0xBF40_0000, 0xBEE6_6666, 0x3D8F_5C29],
    ];
    for (j, o) in offs.into_iter().enumerate() {
        let slot = 0x9E8 + j as isize * 4;
        if rd::<u32>(this, slot) == 0 {
            continue;
        }
        let frame = if j < 2 { f6 } else { f3 };
        v = o.map(f32::from_bits);
        let mut tmp_b = [0u32; 0x12];
        let tmp = buf(&mut tmp_b);
        matrix_mul(tmp, GPtr::<u8>::from(plane.matrix().read()), frame);
        fx_system_set_matrix(rd::<GPtr<u8>>(this, slot), tmp);
        fx_set_offset_pos(rd::<GPtr<u8>>(this, slot), vp(&mut v));
        fx_set_const_time(rd::<GPtr<u8>>(this, slot), 1, t);
        matrix_dtor(tmp);
    }
}

fn vortex(this: GPtr<u8>, mi: GPtr<u8>, mat: GPtr<u8>, n23: GPtr<u8>) {
    let plane = Plane::from(this);
    let cd = rd::<GPtr<u8>>(entity_get_col_model(this), 0x2C);
    let mut out = [0f32; 3];
    get_wheel_posn(mi, 0, vp(&mut out), 0);
    matrix_attach(mat, n23.byte_add(0x10), 0);
    let mm = GPtr::<u8>::from(plane.matrix().read());
    let lim = gf(0x8D_3414);
    let two = gf(0x8D_3418);
    wr::<f32>(mat, 0x24, clamp_tilt(dot_speed(this.into(), mm.byte_add(0x10)).fmul_m(two), lim));
    wr::<f32>(mat, 0x20, clamp_tilt(dot_speed(this.into(), mm).fmul_m(two), lim));
    let kk = pow(x(gf(0x8D_3410)), ts());
    let one_k = f32_of(x(ONE.get()).fsub(kk));
    let ease = |o: isize, v: X87| wr::<f32>(mat, o, f32_of(x(rd::<f32>(mat, o)).fmul(kk).fadd(x(one_k).fmul(v))));
    let w = |i: isize| plane.wheel_position().at(i as usize).read();
    let lines = rd::<GPtr<u8>>(cd, 0x10);
    let a = x(w(2)).fsub_m(w(3)).fadd(x(w(0)).fsub_m(w(1))).fmul_m(0.5).fdiv(x(rd::<f32>(lines, 4)).fsub_m(rd::<f32>(lines, 0x24)));
    ease(0x18, clamp_x87(a, gf(0x8D_340C)));
    let b = x(w(3)).fsub_m(w(1)).fadd(x(w(2)).fsub_m(w(0))).fmul_m(0.5).fdiv(x(rd::<f32>(lines, 0x60)).fsub_m(rd::<f32>(lines, 0x20)));
    ease(0x08, clamp_x87(b, gf(0x8D_3408)));
    let mut c = x(w(3))
        .fadd_m(w(1))
        .fadd_m(w(2))
        .fadd_m(w(0))
        .fmul_m(QUARTER.get())
        .fsub_m(out[2])
        .fdiv(x(rd::<f32>(mi, 0x40)).fmul_m(0.5))
        .fsubr_m(ONE.get());
    let hi = gf(0x8D_3404);
    if gt(c, x(hi)) {
        c = x(hi);
    }
    ease(0x28, c);
    matrix_update_rw(mat);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PLANE_PROCESS_FLYING_CAR_STUFF, HOOK_PLANE_PRE_RENDER];
