//! `CVehicle::ProcessBoatControl` (0x6DBCE0), the `boat`
//! scenario's blocker, and `CVehicle::DoBoatSplashes` (0x6DD130). Ported from the 1.0 US bytes; gta-reversed's
//! reading was an aid only. Where they differ the bytes win: the drowning flag (+0x42B bit 6) stays set while the
//! hull is upside down (gta-reversed clears it at once), the Skimmer's take-off timer resets only once the time is
//! strictly past it, the thrust depth is clamped by comparing the depth (not its square) with 1, a negative
//! post-collision z force becomes 0 (not `max`), and the wave strength is `(int16)_ftol(...)`, not `floorf`.
//! Unverified (docs/verify/HOWTO.md).

use crate::rdata::{THREE_HUNDRED_871DD4, ZERO_POINT_000080000005, HALF_871DEC, MINUS_SEVENTEEN_OVER_100000, MINUS_HALF_871DD0, ONE_871DE4, THREE_871DE8, TWO_AND_THREE_FIFTHS, ZERO_POINT_00080000004, ONE_OVER_125, THREE_FORTIETHS_871DE0, TWO_FIFTHS_871DD8, ELEVEN_TWENTIETHS};
use sa_core::rdata::{EIGHTY, FIVE, HALF, MINUS_ONE, MINUS_ONE_HUNDREDTH, MINUS_ONE_TENTH, MINUS_THREE_QUARTERS, ONE, ONE_HUNDRED_TWENTY_EIGHT, ONE_OVER_255, ONE_AND_ONE_FIFTH, ONE_THIRTIETH, THOUSAND, TEN, TEN_THOUSAND, THREE_QUARTERS, ZERO, ONE_THOUSANDTH, ONE_HUNDREDTH, ONE_TENTH, ONE_FIFTH, THREE_TENTHS};
use sa_core::view::View;
use sa_core::views::PhysicalFlags;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::bindings::{
    cross_product, matrix_mul_vec, random_float_in_range, vector_dot_product as dot, vector_magnitude_sqr,
};
use sa_core::field::{ptr_of as buf, rd3f as rd3, v3_ptr as vp};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::fpu::{ge_or_nan, gt, le_or_nan, lt};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::bindings::pad_get_hand_brake;
use crate::common::{entity_get_col_model as col_model, f32_of, ftol32, g, rd, wr, x};
use sa_pop::carctrl3::{time_ms, time_step as ts};
use sa_world::bindings::{
    audio_add_event, fx_add_particle, fx_prt_mult_ctor, get_pad_from_player, get_water_level, multiply3x3, multiply3x3_vm,
    physical_apply_move_force_5429f0 as apply_move_force, physical_apply_turn_force as apply_turn_force,
    vec_mul_assign, vector_add_assign, vector_mul_scalar, vector_scale, vector_sub, vector_sub_assign,
};
use sa_stream::bindings::{entity_is_visible, ped_is_player};
use sa_world::physical::shared::{ci_pow, cv};
use sa_world::world::common::entity_pos;
use crate::views::Boat;
use sa_world::views::VehicleFlags;
use sa_world::views::Ped;
use sa_core::timer::FRAME_COUNTER;

orig! {
    fn process_buoyancy_boat(b: GPtr<u8>, v: GPtr<u8>, buoyancy: f32, turn: GPtr<u8>, force: GPtr<u8>, under: u32) -> u8
        = thiscall 0x6C3030 => sa_world::physical::buoyancy_boat::process_buoyancy_boat;
    fn add_wake_point(b: GPtr<u8>, x: u32, y: u32, z: u32) = thiscall 0x6F2550 => crate::views::Boat::add_wake_point_port;
    fn apply_boat_water_resistance(v: GPtr<u8>, h: GPtr<u8>, depth: f32) = thiscall 0x6D2740
        => crate::vehicle2::apply_boat_water_resistance;
}

const MOD_BUOYANCY: usize = 0xC1_C890;
const MODEL_SKIMMER: u16 = 0x1CC;

/// Per component (f32 stores), the original's inlined scale of a matrix row.
fn scaled(k: X87, v: GPtr<u8>) -> [f32; 3] {
    [f32_of(k.fmul_m(rd::<f32>(v, 0))), f32_of(k.fmul_m(rd::<f32>(v, 4))), f32_of(k.fmul_m(rd::<f32>(v, 8)))]
}

/// , the original's inlined dot product of the move speed with a matrix row.
fn move_dot(this: Vehicle, row: GPtr<u8>) -> X87 {
    x(this.move_speed().z().read()).fmul_m(rd::<f32>(row, 8))
        .fadd(x(this.move_speed().y().read()).fmul_m(rd::<f32>(row, 4)))
        .fadd(x(rd::<f32>(row, 0)).fmul_m(this.move_speed().x().read()))
}

fn mul_s(out: &mut [f32; 3], v: GPtr<u8>, s: f32) -> [f32; 3] {
    rd3(vector_mul_scalar(vp(out), v, s))
}

/// The Skimmer's take-off: a nose-down dive (or a running timer) pitches it up, brakes it along its
/// nose and runs the 300 ms timer. The aquaplane lift `|v|^2 * aqForce * ts * force.z * 0.5` (by
/// the throttle; capped at `ts * aqLimit * mass * 0.008`) pushes along up at the aquaplane offset.
/// Then the keel's side force (suspension bias), the handbrake drag, the water resistance, the turn
/// resistance by `pow(turnRes, ts)`, the wave hits (audio event 0x63, a lift and a brake along the
/// nose); the force is kept for the boat (+0x630) or as the automobile's +0x950.
#[hook(addr = 0x6DBCE0, conv = thiscall, name = "CVehicle::ProcessBoatControl", this = "CVehicle",
       expect = "6A FF 68 E3 87 84 00 64 A1 00 00 00 00",
       unverified = "frontier2-b16", route = "L2", hazards = "x87-transcendental,heap-writes",
       note = "FSIN / FCOS of the steering, FSQRT, _CIpow via orig::x87_binary; the damage event and the calculator live on the Rust stack; the SEH frame is not reproduced; the bool arguments are tested on their low byte")]
pub fn process_boat_control(this: Vehicle, h: GPtr<u8>, last_depth: GPtr<u8>, collided: u32, post: u32) {
    let collided = collided & 0xFF != 0;
    let post = post & 0xFF != 0;
    let boat = if (this.sub_kind().read().into_raw() as u32) == 5 { this.ptr() } else { GPtr::NULL };
    let mut turn = [0f32; 3];
    let mut force = [0f32; 3];
    let ok = process_buoyancy_boat(GPtr::from_addr(MOD_BUOYANCY), this.into(), this.buoyancy_constant().read(), vp(&mut turn),
        vp(&mut force), u32::from(collided));
    let mut on_water = false;
    if ok != 0 {
        on_water = control(this, h, last_depth, collided, post, boat, turn, force);
    } else {
        this.physical_flags().update(|f| f.difference(PhysicalFlags::SUBMERGED_IN_WATER));
    }
    if !boat.is_null() {
        wr::<u8>(boat, 0x5AC, (rd::<u8>(boat, 0x5AC) & !1) | u8::from(on_water));
    }
}

/// The in-water body of [`process_boat_control`]; returns the "on water" flag.
#[allow(clippy::too_many_arguments)]
fn control(this: Vehicle, h: GPtr<u8>, last_depth: GPtr<u8>, collided: bool, post: bool, boat: GPtr<u8>,
    turn: [f32; 3], force: [f32; 3]) -> bool {
    let mat = || GPtr::<u8>::from(this.matrix().read());
    let mass = || this.mass().read();
    let model = || this.model_index().read();
    let up_z = || x(rd::<f32>(mat(), 0x28));
    let mut on_water;
    // in water, drowning
    if lt(x(ts()).fmul_m(mass()).fmul_m(ZERO_POINT_00080000004.get()), x(force[2])) {
        this.physical_flags().update(|f| f | PhysicalFlags::SUBMERGED_IN_WATER);
        on_water = true;
        let still = |o: isize| lt(x(rd::<f32>(this.into(), o)).fabs(), X87::from_f64_exact(0.05));
        if lt(up_z(), x(-0.6)) && still(0x44) && still(0x48) {
            this.vehicle_flags().byte_insert(VehicleFlags::IS_DROWNING);
            let driver = GPtr::<u8>::from(this.driver().read());
            if !driver.is_null() {
                Ped::from(driver).physical_flags().write(PhysicalFlags::from_bits_retain(Ped::from(driver).physical_flags().read().bits() | 0x800_0000));
                crate::mvpd_v5::drown_occupant(this.into(), driver);
            }
        } else {
            this.vehicle_flags().byte_remove(VehicleFlags::IS_DROWNING);
        }
    } else {
        this.physical_flags().update(|f| f.difference(PhysicalFlags::SUBMERGED_IN_WATER));
        on_water = false;
        this.vehicle_flags().byte_remove(VehicleFlags::IS_DROWNING);
    }
    let imm = g::<f32>(MOD_BUOYANCY + 0xBC).read();
    let mut force = force;
    let fp = vp(&mut force);
    let slow = |lim: f32| lt(x(this.move_speed().x().read()).fabs(), x(lim)) && lt(x(this.move_speed().y().read()).fabs(), x(lim));
    let used = if model() == MODEL_SKIMMER && lt(up_z(), x(-0.5)) && slow(0.2) {
        let mut t = [0f32; 3];
        rd3(vector_scale(vp(&mut t), 0.03, fp))
    } else {
        force
    };
    apply_move_force(this.into(), cv(used));
    if collided {
        let k = |v: f32| f32_of(x(v).fmul_m(TWO_FIFTHS_871DD8.get()));
        apply_turn_force(this.into(), CVector::new(k(force[0]), k(force[1]), k(force[2])), cv(turn));
    }
    // the Skimmer's take-off
    if model() == MODEL_SKIMMER {
        let steer2 = || x(this.f2nd_steer_angle().read());
        let go = if steer2().fcom(x(ZERO.get())).test_parity(0x44) {
            true
        } else if lt(x(rd::<f32>(mat(), 0x18)), x(-0.5)) && gt(up_z(), x(-0.5))
            && lt(x(this.move_speed().z().read()), x(-0.15))
        {
            let m = x(ts()).fmul_m(mass());
            lt(x(ZERO_POINT_000080000005.get()).fmul(m), x(force[2]))
                && lt(x(force[2]), x(0.4).fmul(m).fmul_m(ONE_OVER_125.get()))
        } else {
            false
        };
        if go {
            let m = mat();
            let k = x(rd::<f32>(m, 0x18)).fmul_m(this.turn_mass().read()).fmul_m(ts())
                .fmul_m(MINUS_SEVENTEEN_OVER_100000.get()).fmul_m(force[2]);
            apply_turn_force(this.into(), cv(scaled(k, m.byte_add(0x10))), cv(rd3(m.byte_add(0x20))));
            on_water = false;
            let s = move_dot(this, m.byte_add(0x10)).fmul_m(MINUS_HALF_871DD0.get()).fmul_m(mass());
            apply_move_force(this.into(), cv(scaled(s, m.byte_add(0x10))));
            let now = X87::from_f64_exact(f64::from(time_ms()));
            if !steer2().fcom(x(ZERO.get())).test_parity(0x44) {
                this.f2nd_steer_angle().write(f32_of(now.fadd_m(THREE_HUNDRED_871DD4.get())));
            } else if !le_or_nan(now, steer2()) {
                this.f2nd_steer_angle().write(0.0);
            }
        }
    }
    // the aquaplane lift
    if !post && on_water && gt(up_z(), x(ZERO.get())) {
        let (vx, vy, vz) = (x(this.move_speed().x().read()), x(this.move_speed().y().read()), x(this.move_speed().z().read()));
        let f = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fmul_m(rd::<f32>(h, 0x10)).fmul_m(ts())
            .fmul_m(force[2]).fmul_m(HALF.get());
        let gas = x(this.gas_pedal().read());
        let f = if model() == MODEL_SKIMMER {
            f.fmul(gas.fadd_m(ONE.get()))
        } else if le_or_nan(gas, x(0.05)) {
            x(ZERO.get())
        } else {
            f.fmul_m(this.gas_pedal().read())
        };
        let lim = f32_of(x(ts()).fmul_m(rd::<f32>(h, 0x14)).fmul_m(mass()).fmul_m(ONE_OVER_125.get()));
        let f = if le_or_nan(f, x(lim)) { f } else { x(lim) };
        let m = mat();
        let lift = scaled(f, m.byte_add(0x20));
        apply_move_force(this.into(), cv(lift));
        let o = x(rd::<f32>(h, 0x18));
        let ofy = f32_of(o.fmul_m(rd::<f32>(m, 0x14)));
        let ofz = f32_of(o.fmul_m(rd::<f32>(m, 0x18)));
        let ofx = o.fmul_m(rd::<f32>(m, 0x10));
        let point = [f32_of(x(turn[0]).fsub(ofx)), f32_of(x(turn[1]).fsub_m(ofy)), f32_of(x(turn[2]).fsub_m(ofz))];
        apply_turn_force(this.into(), cv(lift), cv(point));
    }
    let player = this.info().status().get() == 0;
    let mut pad = GPtr::<u8>::NULL;
    if player {
        let driver = GPtr::<u8>::from(this.driver().read());
        if !driver.is_null() && ped_is_player(driver) != 0 {
            pad = get_pad_from_player(driver);
        }
    }
    if gt(up_z(), x(-0.6)) {
        thrust(this.into(), h, post, boat, on_water, player, pad);
    }
    let hd = || this.handling_data().read();
    // the keel's side force
    if x(rd::<f32>(hd(), 0xC0)).fcom(x(ZERO.get())).test_parity(0x44) {
        let mut zax = [0.0, 0.0, 1.0];
        let mut r = [0f32; 3];
        cross_product(vp(&mut r), mat().byte_add(0x10), vp(&mut zax));
        let m = x(r[1]).fmul_m(this.move_speed().y().read()).fadd(x(r[2]).fmul_m(this.move_speed().z().read()))
            .fadd(x(r[0]).fmul_m(this.move_speed().x().read()))
            .fmul_m(rd::<f32>(hd(), 0xC0)).fmul_m(ts()).fmul_m(imm).fmul_m(mass()).fmul_m(ONE_TENTH.get());
        let ny = f32_of(x(r[1]).fchs().fmul_m(THREE_TENTHS.get()));
        let rx3 = x(r[0]).fmul_m(THREE_TENTHS.get());
        let rx = f32_of(x(ny).fadd_m(r[0]));
        let ry = f32_of(rx3.fadd_m(r[1]));
        let m = m.fchs();
        apply_move_force(this.into(), CVector::new(f32_of(x(rx).fmul(m)), f32_of(x(ry).fmul(m)), f32_of(x(r[2]).fmul(m))));
    }
    // the handbrake drag
    if player && pad_get_hand_brake(pad) != 0 {
        let m = mat();
        let d = move_dot(this, m.byte_add(0x10));
        if gt(d, x(ZERO.get())) {
            let s = d.fmul_m(rd::<f32>(hd(), 0xBC)).fmul_m(ts()).fmul_m(imm).fmul_m(mass()).fmul_m(MINUS_ONE_TENTH.get());
            apply_move_force(this.into(), cv(scaled(s, m.byte_add(0x10))));
        }
    }
    if on_water && !post && !collided {
        apply_boat_water_resistance(this.into(), h, imm);
    }
    // the turn resistance
    if (model() != MODEL_SKIMMER || !x(this.f2nd_steer_angle().read()).fcom(x(ZERO.get())).test_parity(0x44)) && !collided {
        let p = |o: isize| f32_of(ci_pow(x(rd::<f32>(h, o)), x(ts())));
        let tr = [p(0x30), p(0x34), p(0x38)];
        let tsp = this.ptr().byte_add(0x50);
        let mut t = [0f32; 3];
        let r = rd3(multiply3x3_vm(vp(&mut t), tsp, mat()));
        for (i, v) in r.into_iter().enumerate() {
            wr::<f32>(tsp, 4 * i as isize, v);
        }
        let sx = x(rd::<f32>(tsp, 0));
        let k = f32_of(sx.fmul(sx).fmul_m(THOUSAND.get()).fadd_m(ONE.get()).fdivr_m(tr[0]).fmul_m(rd::<f32>(tsp, 0))
            .fsub_m(rd::<f32>(tsp, 0)));
        wr::<f32>(tsp, 4, f32_of(x(tr[1]).fmul_m(rd::<f32>(tsp, 4))));
        wr::<f32>(tsp, 8, f32_of(x(tr[2]).fmul_m(rd::<f32>(tsp, 8))));
        let r = rd3(multiply3x3(vp(&mut t), mat(), tsp));
        for (i, v) in r.into_iter().enumerate() {
            wr::<f32>(tsp, 4 * i as isize, v);
        }
        let k = x(k).fmul_m(this.turn_mass().read());
        let m = mat();
        let tf = scaled(k, m.byte_add(0x20));
        let com = rd3(multiply3x3(vp(&mut t), m, this.ptr().byte_add(0xA4)));
        let point = [
            f32_of(x(rd::<f32>(m, 0x10)).fadd_m(com[0])),
            f32_of(x(rd::<f32>(m, 0x14)).fadd_m(com[1])),
            f32_of(x(rd::<f32>(m, 0x18)).fadd_m(com[2])),
        ];
        apply_turn_force(this.into(), cv(tf), cv(point));
    }
    // the waves
    let wave = ftol32(x(imm).fsub_m(rd::<f32>(last_depth, 0)).fmul_m(TEN_THOUSAND.get())) as i16;
    if !post && on_water && gt(up_z(), x(ZERO.get())) {
        let wf = f32_of(X87::from_i32(i32::from(wave)));
        let vol = x(wf).fmul_m(rd::<f32>(h, 0x1C));
        if gt(vol, x(200.0)) {
            audio_add_event(this.ptr().byte_add(0x138), 0x63, f32_of(vol));
        }
        if wave > 200 {
            let mut w = [0f32; 3];
            let hd = hd();
            w[2] = f32_of(vector_magnitude_sqr(this.ptr().byte_add(0x44)).fmul_m(wf).fmul_m(ONE_THOUSANDTH.get()));
            if gt(x(w[2]).fadd_m(this.move_speed().z().read()), x(rd::<f32>(hd, 0x94))) {
                w[2] = f32_of(x(rd::<f32>(hd, 0x94)).fsub_m(this.move_speed().z().read()));
            }
            if lt(x(w[2]), x(ZERO.get())) {
                w[2] = 0.0;
            }
            let fwd = mat().byte_add(0x10);
            let d = f32_of(dot(this.ptr().byte_add(0x44), fwd));
            let s = f32_of(x(wf).fmul_m(rd::<f32>(hd, 0x98)).fmul_m(MINUS_ONE_HUNDREDTH.get()));
            let (mut t1, mut t2) = ([0f32; 3], [0f32; 3]);
            let sf = vector_scale(vp(&mut t1), s, fwd);
            let b = vector_mul_scalar(vp(&mut t2), sf, d);
            vector_add_assign(vp(&mut w), b);
            vec_mul_assign(vp(&mut w), mass());
            apply_move_force(this.into(), cv(w));
            apply_turn_force(this.into(), cv(w), cv(turn));
        }
    }
    if !boat.is_null() {
        for (i, v) in force.into_iter().enumerate() {
            wr::<f32>(boat, 0x630 + 4 * i as isize, v);
        }
    } else if (this.kind().read().into_raw() as u32) == 0 {
        wr::<f32>(this.into(), 0x950, f32_of(cv(force).magnitude_x87()));
    }
    wr::<f32>(last_depth, 0, imm);
    on_water
}

#[allow(clippy::too_many_arguments)]
fn thrust(this: GPtr<u8>, h: GPtr<u8>, post: bool, boat: GPtr<u8>, on_water: bool, player: bool, pad: GPtr<u8>) {
    let boat_view = Boat::from(this);
    let mat = || GPtr::<u8>::from(boat_view.matrix().read());
    let gas = || x(boat_view.gas_pedal().read());
    let hd = || GPtr::<u8>::from(boat_view.handling_data().read());
    let mut speed = 1.0f32;
    if le_or_nan(gas().fabs(), x(0.05)) {
        let v = CVector::new(boat_view.move_speed().x().read(), boat_view.move_speed().y().read(), 0.0).magnitude_2d_x87();
        speed = f32_of(v);
        if le_or_nan(v, x(ONE_HUNDREDTH.get())) {
            return;
        }
    }
    if !boat.is_null() && on_water && gt(x(speed), X87::from_f64_exact(0.05)) {
        let p = entity_pos(this);
        let (px, py, pz) = (rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8));
        col_model(this);
        add_wake_point(boat, px, py, pz);
    }
    let mut traction = 1.0f32;
    if player {
        let t = f32_of(move_dot(this.into(), mat().byte_add(0x10)).fmul_m(rd::<f32>(hd(), 0xA8)));
        let t = if pad_get_hand_brake(pad) != 0 { x(t).fmul_m(HALF.get()) } else { x(t) };
        traction = f32_of(x(ONE.get()).fsub(t));
        if lt(x(traction), x(ZERO.get())) {
            traction = 0.0;
        } else if gt(x(traction), x(ONE.get())) {
            traction = 1.0;
        }
    }
    let cm = col_model(this);
    let mut tp_in = [0.0, f32_of(x(rd::<f32>(cm, 4)).fmul_m(rd::<f32>(h, 4))), f32_of(x(rd::<f32>(cm, 8)).fmul_m(rd::<f32>(h, 8)))];
    let mut t = [0f32; 3];
    let mut tp = rd3(multiply3x3(vp(&mut t), mat(), vp(&mut tp_in)));
    let p = entity_pos(this);
    let w = [
        f32_of(x(tp[0]).fadd_m(rd::<f32>(p, 0))),
        f32_of(x(tp[1]).fadd_m(rd::<f32>(p, 4))),
        f32_of(x(tp[2]).fadd_m(rd::<f32>(p, 8))),
    ];
    let a = x(traction).fmul_m(boat_view.steer_angle().read()).fchs();
    let sin = f32_of(a.fsin());
    let cos = f32_of(a.fcos());
    let mut level = 0f32;
    get_water_level(w[0], w[1], w[2], buf(&mut level), 1, GPtr::NULL);
    if ge_or_nan(x(w[2]).fsub_m(HALF.get()), x(level)) {
        if !boat.is_null() {
            wr::<u8>(boat, 0x5AC, rd::<u8>(boat, 0x5AC) & 0xFD);
        }
        return;
    }
    let d = x(level).fsub_m(w[2]).fadd_m(HALF.get());
    let depth = if le_or_nan(d, x(ONE.get())) { f32_of(d.fmul(d)) } else { 1.0 };
    if !boat.is_null() {
        wr::<u8>(boat, 0x5AC, rd::<u8>(boat, 0x5AC) | 2);
    }
    let g = gas().fabs();
    let mut slowing = false;
    let (mut t1, mut t2, mut t3) = ([0f32; 3], [0f32; 3], [0f32; 3]);
    if le_or_nan(g, x(ONE_HUNDREDTH.get())) || boat_view.model_index().read() == MODEL_SKIMMER {
        slowing = true;
    } else {
        if lt(g, x(0.5)) {
            slowing = true;
        }
        let st = x(boat_view.steer_angle().read());
        let st = if lt(st, x(ZERO.get())) { st.fchs() } else { st };
        let mut steer = [f32_of(x(sin).fchs()), cos, f32_of(st.fmul_m(MINUS_ONE.get()))];
        let mut f = multiply3x3(vp(&mut t1), mat(), vp(&mut steer));
        f = vector_scale(vp(&mut t2), depth, f);
        f = vector_mul_scalar(vp(&mut t3), f, boat_view.gas_pedal().read());
        f = vector_mul_scalar(vp(&mut t1), f, 40.0);
        f = vector_mul_scalar(vp(&mut t2), f, rd::<f32>(hd(), 0x7C));
        f = vector_mul_scalar(vp(&mut t3), f, boat_view.mass().read());
        let mut fv = rd3(f);
        if gt(x(fv[2]), x(0.2)) {
            let k = x(ONE_AND_ONE_FIFTH.get()).fsub_m(fv[2]);
            fv[2] = f32_of(k.fmul(k).fadd_m(ONE_FIFTH.get()));
        }
        if post {
            if lt(gas(), x(ZERO.get())) {
                fv[0] = f32_of(x(fv[0]).fmul_m(FIVE.get()));
                fv[1] = f32_of(x(fv[1]).fmul_m(FIVE.get()));
            }
            if lt(x(fv[2]), x(ZERO.get())) {
                fv[2] = 0.0;
            }
            apply_move_force(this, cv(mul_s(&mut t1, vp(&mut fv), ts())));
        } else {
            apply_move_force(this, cv(mul_s(&mut t1, vp(&mut fv), ts())));
            let m = mat();
            let a = vector_scale(vp(&mut t1), rd::<f32>(h, 0xC), m.byte_add(0x20));
            let point = rd3(vector_sub(vp(&mut t2), vp(&mut tp), a));
            let ft = mul_s(&mut t3, vp(&mut fv), ts());
            apply_turn_force(this, cv(ft), cv(point));
            let m = mat();
            let s = f32_of(x(fv[1]).fmul_m(rd::<f32>(m, 4)).fadd(x(fv[2]).fmul_m(rd::<f32>(m, 8)))
                .fadd(x(fv[0]).fmul_m(rd::<f32>(m, 0))).fmul_m(rd::<f32>(hd(), 0x28)).fchs());
            let side = vector_scale(vp(&mut t1), s, m);
            let side = mul_s(&mut t2, side, ts());
            apply_turn_force(this, cv(side), cv(rd3(m.byte_add(0x20))));
        }
        if gt(gas(), x(ZERO.get())) && boat_view.info().status().get() == 0 {
            // the stern point, transformed and dropped (gta-reversed: "this code does nothing")
            let cm = col_model(this);
            let mut v = [0.0, rd::<f32>(cm, 4), 0.0];
            multiply3x3(vp(&mut t1), mat(), vp(&mut v));
        }
    }
    if post || !slowing {
        return;
    }
    // the steering drag
    let mut tl = f32_of(dot(this.byte_add(0x44), mat().byte_add(0x10)).fmul_m(rd::<f32>(hd(), 0xA4)));
    let lim = x(boat_view.turn_mass().read()).fmul_m(ONE_HUNDREDTH.get());
    if !le_or_nan(x(tl), lim) {
        tl = f32_of(lim);
    }
    let g = gas().fabs();
    if !le_or_nan(g, x(ONE_HUNDREDTH.get())) {
        let k = x(ELEVEN_TWENTIETHS.get()).fsub(g).fmul_m(tl);
        tl = f32_of(if player { k.fmul_m(TWO_AND_THREE_FIFTHS.get()) } else { k.fmul_m(FIVE.get()) });
    }
    let flip = (lt(gas(), x(ZERO.get())) && gt(x(tl), x(ZERO.get()))) || (gt(gas(), x(ZERO.get())) && lt(x(tl), x(ZERO.get())));
    if flip {
        tl = f32_of(x(tl).fmul_m(MINUS_ONE.get()));
    }
    let m = mat();
    let mut v = [f32_of(x(sin).fchs()), 0.0, 0.0];
    let a = vector_mul_scalar(vp(&mut t1), vp(&mut v), tl);
    let b = multiply3x3(vp(&mut t2), m, a);
    let mut drag = rd3(vector_scale(vp(&mut t3), depth, b));
    apply_move_force(this, cv(mul_s(&mut t1, vp(&mut drag), ts())));
    apply_turn_force(this, cv(mul_s(&mut t1, vp(&mut drag), ts())), cv(tp));
    let step = if le_or_nan(x(ONE_HUNDREDTH.get()), x(ts())) { x(ts()) } else { x(ONE_HUNDREDTH.get()) };
    let s = f32_of(step.fdiv_m(traction).fmul_m(tl).fmul_m(sin).fmul_m(MINUS_THREE_QUARTERS.get()));
    let m = mat();
    let r = rd3(vector_scale(vp(&mut t1), s, m));
    apply_turn_force(this, cv(r), cv(rd3(m.byte_add(0x20))));
}

/// One splash particle of [`do_boat_splashes`]: velocity `((-forward * rand(0.8, 1.2)) -/+ right *
/// rand(0.3, 0.7) + up * rand(0.8, 1.2)) * k` (each step one of the original's CVector operator
/// calls), emitted at `pos`.
fn splash(this: Vehicle, pos: &mut [f32; 3], k: f32, side_sub: bool, mult: GPtr<u8>) {
    let m = this.matrix().get();
    let mut base = [
        f32_of(x(m.forward().x().read()).fchs()),
        f32_of(x(m.forward().y().read()).fchs()),
        f32_of(x(m.forward().z().read()).fchs()),
    ];
    let mut t = [0f32; 3];
    let r = f32_of(random_float_in_range(0.8, 1.2));
    let mut vel = mul_s(&mut t, vp(&mut base), r);
    let r = f32_of(random_float_in_range(0.3, 0.7));
    let side = vector_mul_scalar(vp(&mut t), this.matrix().get().ptr(), r);
    if side_sub {
        vector_sub_assign(vp(&mut vel), side);
    } else {
        vector_add_assign(vp(&mut vel), side);
    }
    let r = f32_of(random_float_in_range(0.8, 1.2));
    let up = vector_mul_scalar(vp(&mut t), this.matrix().get().ptr().byte_add(0x20), r);
    vector_add_assign(vp(&mut vel), up);
    vec_mul_assign(vp(&mut vel), k);
    fx_add_particle(g::<GPtr<u8>>(0xA9_AE04).read(), vp(pos), vp(&mut vel), 0, mult, 0xBF80_0000, 1.2, 0.6, 0);
}

/// Nothing when `|move|^2 <= 0.0025`, the hull is not upright, the camera looks forward in first
/// person, the vehicle is invisible, a cruising (mission 1) vehicle on a frame with bit 1 set, or
/// the camera is 80 m away (2D) or more. Strength `v = sqrt(|move|^2) * 0.075 * damping` (x3 capped
/// at 0.5 for the Skimmer, else capped at 1); none up to 0.15. `s = v * 0.75` (doubled, capped at
/// 1, for a cruising vehicle); alpha = `min((uint8)_ftol(s * 128), 64)`, faded by `(80 - d) *
/// (1/30)` beyond 50 m; size `min((s * 10 + 0.75) * 0.1, 1)`, life `min(rand(0.8, 1.2) * (2s + 0.3)
/// * 0.2, 1)`. Two `g_fx` boat splashes (0xA9AE04) at the hull's sides (`x = bbox.min.x / max.x *
/// 0.7`, `y = bbox.max.y / 2`, `z = 0`; the Skimmer's multipliers 0x8D3678 / 0x8D3674), both thrown
/// back along `-forward` (gta-reversed reads `-right.y, -right.z` there), the left one against
/// `right`, the right one along it.
#[hook(addr = 0x6DD130, conv = thiscall, name = "CVehicle::DoBoatSplashes", this = "CVehicle",
       expect = "81 EC 80 00 00 00 56 8B F1",
       unverified = "frontier2-b16", route = "L2", hazards = "x87-transcendental",
       note = "FSQRT of the speed; the particle multiplier lives on the Rust stack; the three GetRandomNumberInRange calls per splash write their argument slots in the original")]
pub fn do_boat_splashes(this: Vehicle, damping: f32) {
    let (vx, vy, vz) = (x(this.move_speed().x().read()), x(this.move_speed().y().read()), x(this.move_speed().z().read()));
    let sq_x = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz));
    let sq = f32_of(sq_x);
    if le_or_nan(sq_x, x(f32::from_bits(0x3B23_D70B))) || le_or_nan(x(this.matrix().get().up().z().read()), x(ZERO.get())) {
        return;
    }
    if crate::automobile_render::get_looking_forward_first_person(GPtr::from_addr(0xB6_F028)) != 0
        || entity_is_visible(this.into()) == 0
    {
        return;
    }
    let cruise = this.auto_pilot().car_mission().read() == 1;
    if cruise && FRAME_COUNTER.ptr().cast::<u8>().read() & 2 != 0 {
        return;
    }
    let mut d = [0f32; 3];
    vector_sub(vp(&mut d), entity_pos(this.into()), entity_pos(GPtr::from_addr(0xB6_F028)));
    d[2] = 0.0;
    let dist_x = cv(d).magnitude_x87();
    let dist = f32_of(dist_x);
    if ge_or_nan(dist_x, x(EIGHTY.get())) {
        return;
    }
    let skimmer = this.model_index().read() == MODEL_SKIMMER;
    let mut v = x(sq).fsqrt().fmul_m(THREE_FORTIETHS_871DE0.get()).fmul_m(damping);
    if skimmer {
        v = v.fmul_m(THREE_871DE8.get());
        if !le_or_nan(v, x(HALF_871DEC.get())) {
            v = x(HALF_871DEC.get());
        }
    } else if !le_or_nan(v, x(ONE_871DE4.get())) {
        v = x(ONE_871DE4.get());
    }
    if le_or_nan(v, x(0.15)) {
        return;
    }
    let mut s = f32_of(v.fmul_m(THREE_QUARTERS.get()));
    if cruise {
        let t = x(s).fadd(x(s));
        s = if ge_or_nan(t, x(ONE_871DE4.get())) { 1.0 } else { f32_of(t) };
    }
    let a = ftol32(x(s).fmul_m(ONE_HUNDRED_TWENTY_EIGHT.get())) as u8;
    let mut alpha = a.min(0x40);
    let k12 = x(s).fmul_m(TEN.get());
    let k = f32_of(k12);
    let size = f32_of(k12.fadd_m(THREE_QUARTERS.get()));
    let r = random_float_in_range(0.8, 1.2);
    let life = f32_of(r.fmul(x(s).fadd(x(s)).fadd_m(THREE_TENTHS.get())));
    if !le_or_nan(x(dist), x(50.0)) {
        alpha = ftol32(x(EIGHTY.get()).fsub_m(dist).fmul_m(ONE_THIRTIETH.get()).fmul(X87::from_i32(i32::from(alpha))))
            as u8;
    }
    let mut mult_b = [0u32; 7];
    let mult = buf(&mut mult_b);
    fx_prt_mult_ctor(mult, 1.0, 1.0, 1.0, 1.0, 1.0, 0.0, 1.0);
    let clamp1 = |v: X87| if ge_or_nan(v, x(ONE_871DE4.get())) { 1.0 } else { f32_of(v) };
    wr::<f32>(mult, 0xC, clamp1(X87::from_i32(i32::from(alpha)).fmul_m(ONE_OVER_255.get())));
    wr::<f32>(mult, 0x10, clamp1(x(size).fmul_m(ONE_TENTH.get())));
    wr::<f32>(mult, 0x18, clamp1(x(life).fmul_m(ONE_FIFTH.get())));
    let cm = col_model(this.into());
    let (min_x, min_z) = (rd::<f32>(cm, 0), rd::<f32>(cm, 8));
    let cm = col_model(this.into());
    let max_x = rd::<f32>(cm, 0xC);
    let max_y = rd::<f32>(cm, 0x10);
    let (xm, zm) = if skimmer { (g::<f32>(0x8D_3678).read(), x(g::<f32>(0x8D_3674).read())) } else { (0.7, x(ZERO.get())) };
    let half_y = f32_of(x(max_y).fmul_m(HALF.get()));
    let z = f32_of(zm.fmul_m(min_z));
    let mut t = [0f32; 3];
    let mut v0 = [f32_of(x(min_x).fmul_m(xm)), half_y, z];
    let mut p0 = rd3(matrix_mul_vec(vp(&mut t), GPtr::<u8>::from(this.matrix().read()), vp(&mut v0)));
    splash(this, &mut p0, k, true, mult);
    let mut v1 = [f32_of(x(max_x).fmul_m(xm)), half_y, z];
    let mut p1 = rd3(matrix_mul_vec(vp(&mut t), GPtr::<u8>::from(this.matrix().read()), vp(&mut v1)));
    splash(this, &mut p1, k, false, mult);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PROCESS_BOAT_CONTROL, HOOK_DO_BOAT_SPLASHES];
