//! `CAutomobile::ProcessCarWheelPair`. The original is an
//! unoptimised (`/Od`-style, EBP frame) build: every intermediate goes through an f32 local and the
//! small accessors are real calls. Ported from the 1.0 US bytes; gta-reversed matches its structure.
//!
//! Inlined (pure accessors without side effects, never hooked): `GetMatrix` 0x41BD80, the identity
//! casts 0x41BD00 / 0x404350, `GetForward` 0x41BD10, `CColPoint` normal 0x411BA0 and surface-B
//! 0x47E050 getters, the surface-A setter 0x411BF0, `GetStatus` 0x4043E0, `GetModelIndex` 0x404420,
//! the time-step getter 0x41BD50, `min` 0x404330 and the `fsin`/`fcos` wrappers 0x41BCE0/0x41BCF0
//! (modelled with `X87::fsin`/`fcos`). The vector helpers are `orig!` calls.

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::rdata::{FOUR, ONE, ONE_AND_THREE_TWENTIETHS, ONE_AND_TWO_FIFTHS, TWO, ONE_THOUSANDTH, ONE_TWENTIETH, ONE_TENTH, NINETEEN_TWENTIETHS};
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{rd, wr, x};

use sa_world::bindings::get_wheel_status;
use sa_world::bindings::get_adhesion_group;
use sa_world::bindings::get_adhesive_limit;
use sa_world::bindings::get_wet_multiplier;
use sa_world::bindings::vector_sub;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_world::bindings::vector_sub_assign;
use sa_core::bindings::cross_product;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_core::game::G_HANDLING_DATA_MGR;
orig! {
    fn has_front_wheel_drive(mgr: GPtr<u8>, id: u32) -> u32 = thiscall 0x6A0480 => crate::handling::has_front_wheel_drive;
    fn has_rear_wheel_drive(mgr: GPtr<u8>, id: u32) -> u32 = thiscall 0x6A04B0 => crate::handling::has_rear_wheel_drive;
    fn treat_as_player_for_collisions(e: GPtr<u8>) -> u8 = thiscall 0x541F70 => sa_world::world::entity::treat_as_player_for_collisions;
    fn process_wheel(v: GPtr<u8>, fwd: GPtr<u8>, right: GPtr<u8>, speed: GPtr<u8>, point: GPtr<u8>, wheels: i32, thrust: f32, brake: f32, adhesion: f32, wheel: u32, wheel_speed: GPtr<u8>, state: GPtr<i32>, status: u32) = thiscall 0x6D6C00 => crate::mvpd_v1::vehicle_process_wheel;
}

const SURFACE_INFOS: usize = 0xB7_9538;
const F1: u32 = 0x3F80_0000;
const F2: u32 = 0x4000_0000;

fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

pub fn wv(p: GPtr<u8>, v: CVector) {
    wr::<f32>(p, 0, v.x);
    wr::<f32>(p, 4, v.y);
    wr::<f32>(p, 8, v.z);
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

fn ts() -> f32 {
    TIME_STEP.get()
}

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;
use sa_core::timer::TIME_STEP;

fn min_f(a: f32, b: f32) -> f32 {
    if ge(x(a), x(b)) { b } else { a }
}

fn smul(s: f32, v: &mut CVector) -> CVector {
    let mut out = CVector::default();
    rv(
        scalar_mul_vector(GPtr::from_raw(&mut out).cast(), s, GPtr::from_raw(v).cast()),
        0,
    )
}

#[allow(clippy::too_many_arguments)]
fn wheel(
    this: GPtr<u8>,
    i: i32,
    steer: Option<(f32, f32)>,
    hydra_check: bool,
    drive: bool,
    accel: f32,
    traction: f32,
    brake: f32,
    bias: f32,
    brake_bias: f32,
    traction_bias: f32,
    speeds: GPtr<u8>,
    points: GPtr<u8>,
) {
    let automobile = Automobile::from(this);
    let ii = i as isize;
    let thrust = if drive { accel } else { 0.0 };
    let m = GPtr::<u8>::from(automobile.matrix().read());
    let cp = this.byte_add(0x724 + 0x2C * ii);
    let normal = cp.byte_add(0x10);
    // V20: wheel forward, V4c: wheel right
    let mut fwd = rv(m, 0x10);
    let fp = GPtr::from_raw(&mut fwd).cast::<u8>();
    let d = X87::from_f64_exact(dot_product(fp, normal).to_f64()).to_f32();
    let mut tmp = CVector::default();
    let t = scalar_mul_vector(GPtr::from_raw(&mut tmp).cast(), d, normal);
    vector_sub_assign(fp, t);
    vector_normalise(fp.cast::<[f32;3]>());
    let mut out = CVector::default();
    let mut right = rv(cross_product(GPtr::from_raw(&mut out).cast(), fp, normal), 0);
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(&mut right).cast()));
    if let Some((sin, cos)) = steer
        && (!hydra_check || automobile.model_index().read() != 0x208)
    {
        {
            let mut a = smul(sin, &mut right);
            let mut b = smul(cos, &mut fwd);
            let mut o1 = CVector::default();
            let new_fwd = rv(
                vector_sub(
                    GPtr::from_raw(&mut o1).cast(),
                    GPtr::from_raw(&mut b).cast(),
                    GPtr::from_raw(&mut a).cast(),
                ),
                0,
            );
            let mut a2 = smul(cos, &mut right);
            let mut b2 = smul(sin, &mut fwd);
            let mut o2 = CVector::default();
            right = rv(
                vector_add(
                    GPtr::from_raw(&mut o2).cast(),
                    GPtr::from_raw(&mut b2).cast(),
                    GPtr::from_raw(&mut a2).cast(),
                ),
                0,
            );
            fwd = new_fwd;
        }
    }
    wr::<u8>(cp, 0x20, 0x3C);
    let si = GPtr::from_addr(SURFACE_INFOS);
    // V50: adhesion
    let mut adh = X87::from_f64_exact(get_adhesive_limit(si, cp))
        .fmul_m(traction)
        .to_f32();
    if treat_as_player_for_collisions(this) != 0 {
        let surf = u32::from(rd::<u8>(cp, 0x23));
        adh = X87::from_f64_exact(get_wet_multiplier(si, surf))
            .fmul_m(adh)
            .to_f32();
        let h = automobile.handling_data().get();
        let k = c(F1)
            .fsub_m(automobile.wheels_suspension_compression().at(ii as usize).read())
            .fmul_m(FOUR.get())
            .fmul_m(h.suspension_force_level().read())
            .fmul_m(bias)
            .to_f32();
        adh = x(min_f(2.0, k)).fmul_m(adh).to_f32();
        let flags = automobile.handling_flags_int_value().read() as u32;
        if flags & 0x20_0000 != 0 && get_adhesion_group(si, u32::from(rd::<u8>(cp, 0x23))) as i32 > 2 {
            adh = x(adh).fmul_m(ONE_AND_TWO_FIFTHS.get()).to_f32();
        } else if automobile.handling_flags_int_value().read() as u32 & 0x10_0000 != 0
            && get_adhesion_group(si, u32::from(rd::<u8>(cp, 0x23))) as i32 > 2
        {
            adh = x(adh).fmul_m(ONE_AND_THREE_TWENTIETHS.get()).to_f32();
        }
    }
    // V34: the wheel state ProcessWheel updates
    let mut state = automobile.wheel_states().at(ii as usize).read();
    let burst = get_wheel_status(this.byte_add(0x5A0), i as u32) == 1;
    let adhesion = if burst {
        x(adh)
            .fmul_m(automobile.damage_manager().wheel_damage_effect().read())
            .fmul_m(traction_bias)
            .to_f32()
    } else {
        x(adh).fmul_m(traction_bias).to_f32()
    };
    let brk = x(brake).fmul_m(brake_bias).to_f32();
    process_wheel(
        this,
        GPtr::from_raw(&mut fwd).cast(),
        GPtr::from_raw(&mut right).cast(),
        speeds.byte_add(0xC * ii),
        points.byte_add(0xC * ii),
        i32::from(automobile.num_contact_wheels().read()),
        thrust,
        brk,
        adhesion,
        i as u32 & 0xFF,
        this.byte_add(0x858 + 4 * ii),
        GPtr::from_raw(&mut state),
        u32::from(burst),
    );
    let st = if drive && !ge(ld(this, 0x49C), X87::zero()) && state == 1 {
        0
    } else {
        state
    };
    automobile.wheel_states().at(ii as usize).write(st);
}

fn air_spin(this: GPtr<u8>, i: i32, drive: bool, accel: f32) {
    let ii = i as isize;
    let sp = 0x848 + 4 * ii;
    if !ld(this, 0x7F4 + 4 * ii).fcom(X87::zero()).test_parity(0x41) {
        if drive && x(accel).fcom(X87::zero()).test_parity(0x44) {
            if !le(x(accel), X87::zero()) {
                if !ge(ld(this, sp), c(F1)) {
                    wr::<f32>(
                        this,
                        sp,
                        ld(this, sp).fsub_m(ONE_TENTH.get()).to_f32(),
                    );
                }
            } else if !le(ld(this, sp), c(0xBF80_0000)) {
                wr::<f32>(
                    this,
                    sp,
                    ld(this, sp).fadd_m(ONE_TWENTIETH.get()).to_f32(),
                );
            }
        } else {
            wr::<f32>(
                this,
                sp,
                ld(this, sp).fmul_m(NINETEEN_TWENTIETHS.get()).to_f32(),
            );
        }
        let rot = 0x828 + 4 * ii;
        wr::<f32>(
            this,
            rot,
            x(ts())
                .fmul_m(rd::<f32>(this, sp))
                .fadd_m(rd::<f32>(this, rot))
                .to_f32(),
        );
    }
}

/// Then the rear pair updates the tyre temperature (burnout heats by `timeStep * 0.001` up to 3,
/// else it decays `pow(0.995, timeStep) * (t - 1) + 1`), and (not for helis) airborne wheels spin
/// up (-0.1 below 1, +0.05 above -1) or slow down (* 0.95) and rotate by `timeStep * speed`.
///
/// The original writes `brake` and `traction` into its own argument slots (kept as locals here).
#[hook(addr = 0x6a4ec0, conv = thiscall, name = "CAutomobile::ProcessCarWheelPair", this = "CAutomobile",
       expect = "55 8B EC 90 E9 A8 E9 D5 FF",
       route = "L2", hazards = "x87-transcendental,stack-residue",
       recs = "driving,car-ai",
       note = "entry is `push ebp; mov ebp, esp; nop; jmp 0x403871` (frame setup in a protection fragment); fsin/fcos via X87, pow via orig::x87_binary(0x822130); brake/traction argument slots are rewritten by the original; ProcessWheel's wheel-id dword carries ECX garbage above the byte in the original (zero-extended here)")]
#[allow(clippy::too_many_arguments)]
pub fn automobile_process_car_wheel_pair(
    this: Automobile,
    left: i32,
    right: i32,
    steer: f32,
    speeds: GPtr<u8>,
    points: GPtr<u8>,
    traction: f32,
    accel: f32,
    brake: f32,
    front: u32,
) {
    let front = front as u8 != 0;
    let mgr = G_HANDLING_DATA_MGR.ptr().cast();
    let id = |this: GPtr<u8>| u32::from(rd::<u8>(Vehicle::from(this).handling_data().read(), 0));
    let drive = if front {
        has_front_wheel_drive(mgr, id(this.into())) as u8 != 0
    } else {
        has_rear_wheel_drive(mgr, id(this.into())) as u8 != 0
    };
    let (mut traction, mut brake) = (traction, brake);
    let mut bias = c(F2)
        .fmul_m(rd::<f32>(Vehicle::from(this).handling_data().read(), 0xC0))
        .to_f32();
    if !front {
        bias = c(F2).fsub_m(bias).to_f32();
        if (rd::<u8>(this.into(), 0x428) >> 5) & 1 != 0 && (this.handling_flags_int_value().read() as u32) & 0x40 == 0 {
            brake = f32::from_bits(0x469C_4000);
        } else if drive && rd::<u16>(this.into(), 0x86A) != 0 {
            brake = 0.0;
            traction = 0.0;
            let tm = this.turn_mass().read();
            let k = c(0xBB03_126F).fmul_m(tm).to_f32();
            let r = c(0x453B_8000).fdiv_m(tm).to_f32();
            let s1 = x(min_f(1.0, r)).fmul_m(k).to_f32();
            let s = x(s1).fmul_m(this.steer_angle().read()).to_f32();
            let mut out = CVector::default();
            let force = rv(
                scalar_mul_vector(GPtr::from_raw(&mut out).cast(), s, GPtr::<u8>::from(this.matrix().read())),
                0,
            );
            let point = rv(points, 0xC * left as isize);
            apply_turn_force(this.into(), point, force);
        } else if (this.handling_flags_int_value().read() as u32) & 0x8_0000 == 0 && has_rear_wheel_drive(mgr, id(this.into())) as u8 != 0 {
            traction = x(traction).fmul_m(this.tire_temperature().read()).to_f32();
        }
    }

    let wc = |i: i32| ld(this.into(), 0x7F4 + 4 * i as isize);
    if !le(wc(left), X87::zero()) || !le(wc(right), X87::zero()) {
        let can_steer = !le(x(steer), c(0xC2C8_0000));
        let trig = if can_steer {
            let sin = x(steer).fsin().to_f32();
            let cos = x(steer).fcos().to_f32();
            Some((sin, cos))
        } else {
            None
        };
        let st = u32::from(rd::<u8>(this.into(), 0x36)) >> 3;
        let neutral = st != 0 && st != 8 && (this.handling_flags_int_value().read() as u32) & 8 != 0;
        let h = Vehicle::from(this).handling_data().read();
        let bias_of = |off: isize| -> f32 {
            if neutral {
                1.0
            } else if front {
                c(F2).fmul_m(rd::<f32>(h, off)).to_f32()
            } else {
                c(F2).fmul_m(rd::<f32>(h, off)).fsubr_m(TWO.get()).to_f32()
            }
        };
        let brake_bias = bias_of(0x98);
        let traction_bias = bias_of(0xA8);
        if !le(wc(left), X87::zero()) {
            wheel(
                this.into(),
                left,
                trig,
                true,
                drive,
                accel,
                traction,
                brake,
                bias,
                brake_bias,
                traction_bias,
                speeds,
                points,
            );
        }
        if !le(wc(right), X87::zero()) {
            wheel(
                this.into(),
                right,
                trig,
                false,
                drive,
                accel,
                traction,
                brake,
                bias,
                brake_bias,
                traction_bias,
                speeds,
                points,
            );
        }
    }

    if !front && (this.handling_flags_int_value().read() as u32) & 0x8_0000 == 0 {
        if rd::<u16>(this.into(), 0x86A) != 0
            && drive
            && ((this.wheel_states().at(1).read() as u32) == 1 || (this.wheel_states().at(3).read() as u32) == 1)
        {
            let t = x(ts())
                .fmul_m(ONE_THOUSANDTH.get())
                .fadd_m(this.tire_temperature().read())
                .to_f32();
            this.tire_temperature().write(t);
            if !le(x(t), c(0x4040_0000)) {
                this.tire_temperature().write(f32::from_bits(0x4040_0000));
            }
        } else if !le(ld(this.into(), 0x8A4), c(F1)) {
            let d = ld(this.into(), 0x8A4).fsub_m(ONE.get()).to_f32();
            let p = X87::from_f64_exact(sa_core::orig::x87_binary(
                0x82_2130,
                c(0x3F7E_B852).to_f64(),
                x(ts()).to_f64(),
            ));
            this.tire_temperature().write(p.fmul_m(d).fadd_m(ONE.get()).to_f32());
        }
    }
    if HandlingData::from(Vehicle::from(this).handling_data().read()).model_flags().read().contains(HandlingModelFlags::IS_HELI) {
        return;
    }
    air_spin(this.into(), left, drive, accel);
    air_spin(this.into(), right, drive, accel);
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_PROCESS_CAR_WHEEL_PAIR];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
