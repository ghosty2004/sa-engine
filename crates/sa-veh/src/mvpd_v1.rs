//! The per-wheel force functions of `CVehicle`.
//! Ported from the 1.0 US bytes; gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::rdata::{BURST_BIKE_TYRE_MOD, ONE_TENTH_870FF4};
use sa_core::rdata::{HALF, MINUS_ONE, ONE, ONE_OVER_32767, QUARTER, TWO_HUNDRED, ZERO, ONE_TENTH, ONE_FIFTH, THREE_FIFTHS};
use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::Automobile;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, g, rand_at, rd, x, xi};

use sa_pop::bindings::fabsf as fabsf_call;
use sa_world::bindings::apply_spring_collision;
use sa_world::bindings::apply_spring_collision_alt;
use sa_world::bindings::apply_spring_dampening;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_core::bindings::cross_product;
use sa_core::bindings::vector_normalise as normalise;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::bindings::physical_get_speed as get_speed;
use sa_core::shared_globals::REPLAY_MODE;

const TIME_STEP: usize = 0xB7_CB5C;
const WHEEL_FRICTION: usize = 0xC2_B9CC;

use sa_core::field::gf;

use sa_core::field::gr8 as gb;

pub fn sb(addr: usize, v: u8) {
    g::<u8>(addr).write(v)
}

pub(crate) fn vf(p: GPtr<u8>, i: isize) -> f32 {
    rd::<f32>(p, 4 * i)
}

fn player_or_remote(this: Vehicle) -> bool {
    let s = this.info().status().get();
    s == 0 || s == 8
}

fn spin_loss(this: Vehicle, k_addr: usize) -> X87 {
    x(this.gas_pedal().read()).fabs().fmul_m(gf(k_addr)).fsubr_m(ONE.get())
}

fn inline_get_mass(this: Vehicle, point: GPtr<u8>, dir: &mut [f32; 3]) -> X87 {
    let mut c = CVector::default();
    cross_product(GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut c)), GPtr::<sa_math::vector::CVector>::cast::<u8>(point.cast()), GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(dir.as_mut_ptr()).cast()));
    let (cx, cy, cz) = (x(c.x), x(c.y), x(c.z));
    cx.fmul(cx)
        .fadd(cy.fmul(cy))
        .fadd(cz.fmul(cz))
        .fdiv_m(this.turn_mass().read())
        .fadd(x(ONE.get()).fdiv_m(this.mass().read()))
        .fdivr_m(ONE.get())
}

/// The common tail of `ProcessWheel`/`ProcessBikeWheel`: `moveVec = fwd * wheelFwd + right *
/// wheelRight`, the anti-dive turn vector, both normalised (length 0 gives x = 1.0 with y/z kept),
/// and the two forces `ApplyMoveForce(moveDir * m_fMass * speed)`, `ApplyTurnForce(turnDir *
/// GetMass(point, turnDir) * turnSpeed, point)`. `anti_dive` is `Some(factor register)` when the
/// handling anti-dive multiplier applies.
fn apply_wheel_forces(this: Vehicle, wf: GPtr<u8>, wrt: GPtr<u8>, point: GPtr<u8>, fwd: f32, right: X87, anti_dive: Option<X87>) {
    let f40 = f32_of(x(fwd).fmul_m(vf(wf, 0)));
    let f44 = f32_of(x(fwd).fmul_m(vf(wf, 1)));
    let f48 = f32_of(x(fwd).fmul_m(vf(wf, 2)));
    let r4c = f32_of(right.fmul_m(vf(wrt, 0)));
    let r50 = f32_of(right.fmul_m(vf(wrt, 1)));
    let rz = right.fmul_m(vf(wrt, 2));
    let mx = f32_of(x(r4c).fadd_m(f40));
    let my = f32_of(x(r50).fadd_m(f44));
    let mz = f32_of(rz.fadd_m(f48));
    let (mut tx, mut ty, mut tz) = (mx, my, mz);
    let sep = anti_dive.is_some();
    if let Some(a) = anti_dive {
        let ax = a.fmul_m(vf(wf, 0));
        let s50 = f32_of(a.fmul_m(vf(wf, 1)));
        let s54 = f32_of(a.fmul_m(vf(wf, 2)));
        let big_x = ax.fmul_m(fwd);
        let big_y = x(s50).fmul_m(fwd);
        let s54 = f32_of(x(s54).fmul_m(fwd));
        tx = f32_of(x(mx).fsub(big_x));
        ty = f32_of(x(my).fsub(big_y));
        tz = f32_of(x(mz).fsub_m(s54));
    }
    let speed = f32_of(x(mz).fmul_m(mz).fadd(x(my).fmul_m(my)).fadd(x(mx).fmul_m(mx)).fsqrt());
    let turn_speed = if sep { f32_of(x(tz).fmul_m(tz).fadd(x(ty).fmul_m(ty)).fadd(x(tx).fmul_m(tx)).fsqrt()) } else { speed };
    // `test ah, 0x41; jp` taken: speed > 0 or unordered
    let md = if x(speed).fcom(x(ZERO.get())).test_parity(0x41) {
        let inv = x(ONE.get()).fdiv_m(speed);
        [f32_of(x(mx).fmul(inv)), f32_of(x(my).fmul(inv)), f32_of(x(mz).fmul(inv))]
    } else {
        [1.0, my, mz]
    };
    let mut td = if !sep {
        md
    } else if x(turn_speed).fcom(x(ZERO.get())).test_parity(0x41) {
        let inv = x(ONE.get()).fdiv_m(turn_speed);
        [f32_of(x(tx).fmul(inv)), f32_of(x(ty).fmul(inv)), f32_of(x(tz).fmul(inv))]
    } else {
        [1.0, ty, tz]
    };
    let mass = this.mass().read();
    let ms = x(mass).fmul_m(speed);
    let tms = inline_get_mass(this, point, &mut td).fmul_m(turn_speed);
    let move_force = CVector::new(f32_of(ms.fmul_m(md[0])), f32_of(x(md[1]).fmul(ms)), f32_of(x(md[2]).fmul(ms)));
    let turn_force = CVector::new(f32_of(x(td[0]).fmul(tms)), f32_of(x(td[1]).fmul(tms)), f32_of(x(td[2]).fmul(tms)));
    apply_move_force(this.into(), move_force);
    let p = CVector::new(vf(point, 0), vf(point, 1), vf(point, 2));
    apply_turn_force(this.into(), turn_force, p);
}

/// The flags are function statics: `bBraking` 0xC1CDAE = brake != 0, `bDriving` 0xC1CDAD = !braking
/// && thrust != 0, `bAlreadySkidding` 0xC1CDAC is set (never cleared) when the incoming state is
/// not NORMAL. Driving: fwd = thrust, right clamped to ±adhesion. Else, when contactSpeedFwd != 0:
/// fwd = -contactSpeedFwd / wheelsOnGround; not braking and |gas| < 0.01 replaces brake by the
/// wheel friction: bike `fWheelFriction * 0.6 / (mass + 200)`, plane subclass (+0x594 == 4) 0, else
/// `fWheelFriction / mass` times 0.1 below mass 500 or 0.2 for the RC bandit (0x1B9); brake >
/// adhesion (or NaN) gives FIXED when |contactSpeedFwd| > 0.005, else fwd is clamped to ±brake.
/// When `right^2 + fwd^2 > adhesion^2`: a non-FIXED state becomes SPINNING when driving and `limit
/// * adhesion < |fwd|` (limit 0.3 @0x8D34C0, doubled for wheels 0/2 when contactSpeedFwd > 0.15),
/// else SKIDDING; both are scaled by `trLoss / sqrt(slip) * adhesion`, where (as compiled, unlike
/// gta-reversed) trLoss is 1.0 when bAlreadySkidding is set and the handling traction loss
/// otherwise, times `1 - |gas| * 0.2` for SPINNING with player/remote status.
#[hook(addr = 0x6D6C00, conv = thiscall, name = "CVehicle::ProcessWheel", this = "CVehicle", expect = "83 EC 48 D9 05 50 8B 85 00",
       route = "L2", hazards = "stack-residue,x87-transcendental",
       recs = "driving",
       note = "the original keeps temporaries in its own argument slots (contactSpeedFwd in wheelFwd, contactSpeedRight/min in contactSpeed, adhesion*ts then the mass in adhesion, speed in wheelId, rand in state, slip/turnSpeed in wheelStatus); fsqrt of the slip and the speeds")]
#[allow(clippy::too_many_arguments)]
pub fn vehicle_process_wheel(
    this: Vehicle,
    wheel_fwd: GPtr<u8>,
    wheel_right: GPtr<u8>,
    contact_speed: GPtr<u8>,
    contact_point: GPtr<u8>,
    wheels_on_ground: i32,
    thrust: f32,
    brake: f32,
    adhesion: f32,
    wheel_id: u32,
    _wheel_speed: GPtr<u8>,
    state: GPtr<i32>,
    wheel_status: u32,
) {
    let wf = wheel_fwd;
    let wrt = wheel_right;
    let cs = contact_speed;
    let csf = f32_of(x(vf(wf, 1)).fmul_m(vf(cs, 1)).fadd(x(vf(wf, 0)).fmul_m(vf(cs, 0))).fadd(x(vf(cs, 2)).fmul_m(vf(wf, 2))));
    // `fcom brake, 0.0; test ah, 0x44; jnp` taken: brake == 0
    if x(brake).fcom(x(ZERO.get())).test_parity(0x44) {
        sb(0xC1_CDAE, 1);
        sb(0xC1_CDAD, 0);
    } else {
        sb(0xC1_CDAE, 0);
        sb(0xC1_CDAD, 1);
        if !x(thrust).fcom(x(ZERO.get())).test_parity(0x44) {
            sb(0xC1_CDAD, 0);
        }
    }
    let mut adh = f32_of(x(gf(TIME_STEP)).fmul_m(adhesion));
    let handling = this.handling_data().read();
    let st = state.read();
    if st != 0 {
        adh = f32_of(x(adh).fmul_m(rd::<f32>(handling, 0xA4)));
        sb(0xC1_CDAC, 1);
        if st == 1 && player_or_remote(this) {
            adh = f32_of(spin_loss(this, 0x8D_34C4).fmul_m(adh));
        }
    }
    state.write(0);
    let csr = x(vf(wrt, 1)).fmul_m(vf(cs, 1)).fadd(x(vf(wrt, 2)).fmul_m(vf(cs, 2))).fadd(x(vf(wrt, 0)).fmul_m(vf(cs, 0)));
    let csr_m = f32_of(csr);
    // the 0.0 pushed at entry is `right` until the dot is not 0
    let mut right = x(ZERO.get());
    if csr.fcom(x(ZERO.get())).test_parity(0x44) {
        let r = xi(wheels_on_ground).fdivr_m(csr_m).fchs();
        right = r;
        if wheel_status as u16 == 1 {
            let right_m = f32_of(r);
            let max = if x(csf).fcom(x(BURST_SPEED_MAX.get())).test_parity(0x05) { BURST_SPEED_MAX.get() } else { csf };
            let m = BURST_TYRE_MOD.get();
            let neg = f32_of(x(m).fmul_m(MINUS_ONE.get()));
            let rnd = rand_at(0x6D_6D7B);
            right = xi(rnd).fmul_m(ONE_OVER_32767.get()).fmul(x(m).fsub_m(neg)).fadd_m(neg).fmul_m(max).fadd_m(right_m);
        }
    }
    let driving = gb(0xC1_CDAD);
    let mut fwd = 0.0f32;
    if driving != 0 {
        fwd = thrust;
        if !right.fcom(x(ZERO.get())).test_any(0x41) {
            if !right.fcom(x(adh)).test_any(0x41) {
                right = x(adh);
            }
        } else {
            let n = f32_of(x(adh).fchs());
            if !right.fcom(x(n)).test_parity(0x05) {
                right = x(n);
            }
        }
    } else if x(csf).fcom(x(ZERO.get())).test_parity(0x44) {
        let mut brk = x(brake);
        fwd = f32_of(xi(wheels_on_ground).fdivr_m(csf).fchs());
        if gb(0xC1_CDAE) == 0 && !x(this.gas_pedal().read()).fabs().fcom(x(0.01)).test_parity(0x05) {
            let mass = rd::<f32>(handling, 4);
            brk = if (this.kind().read().into_raw() as u32) == 9 {
                x(gf(WHEEL_FRICTION)).fmul_m(THREE_FIFTHS.get()).fdiv(x(mass).fadd_m(TWO_HUNDRED.get()))
            } else if (this.sub_kind().read().into_raw() as u32) == 4 {
                x(ZERO.get())
            } else {
                let light = !x(mass).fcom(x(500.0)).test_parity(0x05);
                let q = x(gf(WHEEL_FRICTION)).fdiv_m(mass);
                if light {
                    q.fmul_m(ONE_TENTH.get())
                } else if this.model_index().read() == 0x1B9 {
                    q.fmul_m(f32::from_bits(0x3E4C_CCCD))
                } else {
                    q
                }
            };
        }
        if brk.fcom(x(adh)).test_parity(0x41) {
            if !x(csf).fabs().fcom(x(f32::from_bits(0x3BA3_D70A))).test_any(0x41) {
                state.write(3);
            }
        } else if !x(fwd).fcom(x(ZERO.get())).test_any(0x41) {
            if !x(fwd).fcom(brk).test_any(0x41) {
                fwd = f32_of(brk);
            }
        } else {
            let nb = brk.fchs();
            if !x(fwd).fcom(nb).test_parity(0x05) {
                fwd = f32_of(nb);
            }
        }
    }
    let slip = right.fmul(right).fadd(x(fwd).fmul_m(fwd));
    let slip_m = f32_of(slip);
    if !slip.fcom(x(adh).fmul_m(adh)).test_any(0x41) {
        if state.read() != 3 {
            let mut lim = x(WS_TRAC_FRAC_LIMIT.get());
            if !x(csf).fcom(x(f32::from_bits(0x3E19_999A))).test_any(0x41) {
                let id = wheel_id as u8;
                if id == 0 || id == 2 {
                    lim = lim.fadd(lim);
                }
            }
            let spinning = driving != 0 && !lim.fmul_m(adh).fcom(x(fwd).fabs()).test_parity(0x05);
            state.write(if spinning { 1 } else { 2 });
        }
        let mut tl = x(rd::<f32>(handling, 0xA4));
        if gb(0xC1_CDAC) != 0 {
            tl = x(ONE.get());
        } else if state.read() == 1 && player_or_remote(this) {
            tl = tl.fmul(spin_loss(this, 0x8D_34C4));
        }
        let t = tl.fdiv(x(slip_m).fsqrt()).fmul_m(adh);
        fwd = f32_of(x(fwd).fmul(t));
        right = right.fmul(t);
    }
    if !x(fwd).fcom(x(ZERO.get())).test_parity(0x44) && !right.fcom(x(ZERO.get())).test_parity(0x44) {
        return;
    }
    let ad = rd::<f32>(handling, 0xC4);
    let anti_dive = if !x(ad).fcom(x(ZERO.get())).test_any(0x41) {
        if gb(0xC1_CDAE) != 0 {
            Some(x(ad))
        } else if gb(0xC1_CDAD) != 0 {
            Some(x(ad).fmul_m(HALF.get()))
        } else {
            None
        }
    } else {
        None
    };
    apply_wheel_forces(this, wf, wrt, contact_point, fwd, right, anti_dive);
}

/// The driving clamp of `right` to ±adhesion (`fcom 0`, then `fcom adhesion` / `fcom -adhesion`,
/// the negated adhesion stored to f32 first).
fn clamp_right(right: X87, adh: f32) -> X87 {
    if !right.fcom(x(ZERO.get())).test_any(0x41) {
        if !right.fcom(x(adh)).test_any(0x41) {
            return x(adh);
        }
    } else {
        let n = f32_of(x(adh).fchs());
        if !right.fcom(x(n)).test_parity(0x05) {
            return x(n);
        }
    }
    right
}

/// The brake tail: brake > adhesion (or NaN) gives FIXED (3) when |contactSpeedFwd| > 0.005, else
/// the stored fwd is clamped to ±brake (register compares).
fn brake_clamp(brk: X87, adh: f32, csf: f32, fwd: &mut f32, state: GPtr<i32>) {
    if brk.fcom(x(adh)).test_parity(0x41) {
        if !x(csf).fabs().fcom(x(f32::from_bits(0x3BA3_D70A))).test_any(0x41) {
            state.write(3);
        }
    } else if !x(*fwd).fcom(x(ZERO.get())).test_any(0x41) {
        if !x(*fwd).fcom(brk).test_any(0x41) {
            *fwd = f32_of(brk);
        }
    } else {
        let nb = brk.fchs();
        if !x(*fwd).fcom(nb).test_parity(0x05) {
            *fwd = f32_of(nb);
        }
    }
}

/// Statics: `bBraking` 0xC1CDB2 = brake != 0, `bDriving` 0xC1CDB1 = !braking && thrust != 0,
/// `bReversing` 0xC1CDB0 = !braking && thrust < 0, `bAlreadySkidding` 0xC1CDAF set (never cleared)
/// for a non-NORMAL incoming state. adhesion *= the time step, and by the handling traction loss
/// when bAlreadySkidding. Special 2/3 skip the lateral term; otherwise `right = -(contactSpeed .
/// wheelRight) / wheelsOnGround` when the dot is not 0, plus `min(contactSpeedFwd, 0.12 @0x8D34CC)
/// * rand(-0.05, 0.05 @0x8D34C8)` for a burst tyre. Driving: fwd = thrust, right clamped to
/// ±adhesion. When `right^2 + fwd^2 > (adhesion^2 as f32)`: a non-FIXED state becomes SPINNING when
/// driving and contactSpeedFwd < 0.1, else SKIDDING; both are scaled by `trLoss / sqrt(slip) *
/// adhesion` (trLoss 1.0 when bAlreadySkidding, else the traction loss), right also by
/// destabTraction when it is < 1. Otherwise with destabTraction < 1 (times the traction loss unless
/// bAlreadySkidding) and `adhesion^2 * d * d < slip`, right *= `adhesion * d / sqrt(slip)`.
/// matRight`; then always `ApplyTurnForce(rc * matRight, (cp . matFwd) * matFwd)`.
#[hook(addr = 0x6D73B0, conv = thiscall, name = "CVehicle::ProcessBikeWheel", this = "CVehicle", expect = "83 EC 40 D9 05 50 8B 85 00",
       route = "L2", hazards = "stack-residue,x87-transcendental",
       recs = "driving",
       note = "the original keeps temporaries in its own argument slots (contactSpeedFwd in wheelFwd, right/min in wheelRight/contactSpeed, adhesion^2 in brake, the mass then cp.matRight in adhesion, destab*tl then cp.matFwd in destabTraction, rand in state, the burst mod in special, speed/slip/rc in wheelStatus)")]
#[allow(clippy::too_many_arguments)]
pub fn vehicle_process_bike_wheel(
    this: Vehicle,
    wheel_fwd: GPtr<u8>,
    wheel_right: GPtr<u8>,
    contact_speed: GPtr<u8>,
    contact_point: GPtr<u8>,
    wheels_on_ground: i32,
    thrust: f32,
    brake: f32,
    adhesion: f32,
    destab_traction: f32,
    wheel_id: u32,
    _wheel_speed: GPtr<u8>,
    state: GPtr<i32>,
    special: u32,
    wheel_status: u32,
) {
    let wf = wheel_fwd;
    let wrt = wheel_right;
    let cs = contact_speed;
    let csf = f32_of(x(vf(wf, 1)).fmul_m(vf(cs, 1)).fadd(x(vf(cs, 2)).fmul_m(vf(wf, 2))).fadd(x(vf(wf, 0)).fmul_m(vf(cs, 0))));
    if x(brake).fcom(x(ZERO.get())).test_parity(0x44) {
        sb(0xC1_CDB2, 1);
        sb(0xC1_CDB1, 0);
        sb(0xC1_CDB0, 0);
    } else {
        sb(0xC1_CDB2, 0);
        sb(0xC1_CDB1, 1);
        if !x(thrust).fcom(x(ZERO.get())).test_parity(0x44) {
            sb(0xC1_CDB1, 0);
        }
        sb(0xC1_CDB0, 1);
        if x(thrust).fcom(x(ZERO.get())).test_parity(0x05) {
            sb(0xC1_CDB0, 0);
        }
    }
    let skid = if state.read() != 0 {
        sb(0xC1_CDAF, 1);
        1
    } else {
        gb(0xC1_CDAF)
    };
    state.write(0);
    let handling = this.handling_data().read();
    let mut adh = f32_of(x(gf(TIME_STEP)).fmul_m(adhesion));
    if skid != 0 {
        adh = f32_of(x(adh).fmul_m(rd::<f32>(handling, 0xA4)));
    }
    let mut right = x(ZERO.get());
    if special != 2 && special != 3 {
        let csr = x(vf(wrt, 2)).fmul_m(vf(cs, 2)).fadd(x(vf(wrt, 1)).fmul_m(vf(cs, 1))).fadd(x(vf(wrt, 0)).fmul_m(vf(cs, 0)));
        let csr_m = f32_of(csr);
        if csr.fcom(x(ZERO.get())).test_parity(0x44) {
            let r = xi(wheels_on_ground).fdivr_m(csr_m).fchs();
            right = r;
            if wheel_status as u16 == 1 {
                let right_m = f32_of(r);
                let max = if x(csf).fcom(x(BURST_BIKE_SPEED_MAX.get())).test_parity(0x05) { BURST_BIKE_SPEED_MAX.get() } else { csf };
                let m = BURST_BIKE_TYRE_MOD.get();
                let neg = f32_of(x(m).fmul_m(MINUS_ONE.get()));
                let rnd = rand_at(0x6D_7548);
                right = xi(rnd).fmul_m(ONE_OVER_32767.get()).fmul(x(m).fsub_m(neg)).fadd_m(neg).fmul_m(max).fadd_m(right_m);
            }
        }
    }
    let driving = gb(0xC1_CDB1);
    let mut fwd = 0.0f32;
    if driving != 0 {
        fwd = thrust;
        right = clamp_right(right, adh);
    } else if x(csf).fcom(x(ZERO.get())).test_parity(0x44) {
        let mut brk = x(brake);
        fwd = f32_of(xi(wheels_on_ground).fdivr_m(csf).fchs());
        if gb(0xC1_CDB2) == 0 {
            let gas = x(this.gas_pedal().read());
            let gas = if !gas.fcom(x(ZERO.get())).test_parity(0x05) { gas.fchs() } else { gas };
            if !gas.fcom(x(0.01)).test_parity(0x05) {
                if (this.sub_kind().read().into_raw() as u32) == 10 {
                    if !x(fwd).fcom(x(f32::from_bits(0xBD4C_CCCD))).test_any(0x41)
                        && !x(fwd).fcom(x(BURST_BIKE_TYRE_MOD.get())).test_parity(0x05)
                    {
                        brk = x(gf(WHEEL_FRICTION)).fmul_m(HALF.get()).fdiv(x(rd::<f32>(handling, 4)).fadd_m(TWO_HUNDRED.get()));
                    }
                } else if (this.kind().read().into_raw() as u32) == 9 {
                    brk = x(gf(WHEEL_FRICTION)).fmul_m(THREE_FIFTHS.get()).fdiv(x(rd::<f32>(handling, 4)).fadd_m(TWO_HUNDRED.get()));
                } else {
                    let mass = rd::<f32>(handling, 4);
                    let light = !x(mass).fcom(x(500.0)).test_parity(0x05);
                    let q = x(gf(WHEEL_FRICTION)).fdiv_m(mass);
                    brk = if light || this.model_index().read() == 0x1B9 { q.fmul_m(ONE_FIFTH.get()) } else { q };
                }
            }
        }
        brake_clamp(brk, adh, csf, &mut fwd, state);
    }
    let adh2 = f32_of(x(adh).fmul_m(adh));
    let slip = right.fmul(right).fadd(x(fwd).fmul_m(fwd));
    let slip_m = f32_of(slip);
    if !slip.fcom(x(adh2)).test_any(0x41) {
        if state.read() != 3 {
            let spinning = gb(0xC1_CDB1) != 0 && !x(csf).fcom(x(f32::from_bits(0x3DCC_CCCD))).test_parity(0x05);
            state.write(if spinning { 1 } else { 2 });
        }
        let tl = if skid != 0 { x(ONE.get()) } else { x(rd::<f32>(handling, 0xA4)) };
        let t = tl.fdiv(x(slip_m).fsqrt()).fmul_m(adh);
        fwd = f32_of(x(fwd).fmul(t));
        right = right.fmul(t);
        if !x(destab_traction).fcom(x(ONE.get())).test_parity(0x05) {
            right = right.fmul_m(destab_traction);
        }
    } else if !x(destab_traction).fcom(x(ONE.get())).test_parity(0x05) {
        let mut d = destab_traction;
        if skid == 0 {
            d = f32_of(x(d).fmul_m(rd::<f32>(handling, 0xA4)));
        }
        if !x(adh2).fmul_m(d).fmul_m(d).fcom(x(slip_m)).test_parity(0x05) {
            let t = x(adh).fmul_m(d);
            right = right.fmul(t.fdiv(x(slip_m).fsqrt()));
        }
    }
    if !x(fwd).fcom(x(ZERO.get())).test_parity(0x44) && !right.fcom(x(ZERO.get())).test_parity(0x44) {
        return;
    }
    let f20 = f32_of(x(fwd).fmul_m(vf(wf, 0)));
    let f24 = f32_of(x(fwd).fmul_m(vf(wf, 1)));
    let f28 = f32_of(x(fwd).fmul_m(vf(wf, 2)));
    let r2c = f32_of(right.fmul_m(vf(wrt, 0)));
    let r30 = f32_of(right.fmul_m(vf(wrt, 1)));
    let rz = right.fmul_m(vf(wrt, 2));
    let mx = f32_of(x(r2c).fadd_m(f20));
    let my = f32_of(x(r30).fadd_m(f24));
    let mz = f32_of(rz.fadd_m(f28));
    let mut dir = CVector::new(mx, my, mz);
    normalise(GPtr::<sa_math::vector::CVector>::cast::<[f32;3]>(GPtr::from_raw(&mut dir)));
    let speed = f32_of(x(mz).fmul_m(mz).fadd(x(my).fmul_m(my)).fadd(x(mx).fmul_m(mx)).fsqrt());
    let mass = this.mass().read();
    let mut d3 = [dir.x, dir.y, dir.z];
    let tms = inline_get_mass(this, contact_point, &mut d3).fmul_m(speed);
    let ms = x(mass).fmul_m(speed);
    let move_force = CVector::new(f32_of(x(dir.x).fmul(ms)), f32_of(x(dir.y).fmul(ms)), f32_of(x(dir.z).fmul(ms)));
    let tf = [f32_of(x(dir.x).fmul(tms)), f32_of(x(dir.y).fmul(tms)), f32_of(x(dir.z).fmul(tms))];
    apply_move_force(this.into(), move_force);
    let mat: MatrixLink = this.matrix().get();
    let cp = contact_point;
    let rc = f32_of(x(tf[2]).fmul_m(vf(mat.into(), 2)).fadd(x(tf[1]).fmul_m(vf(mat.into(), 1))).fadd(x(tf[0]).fmul_m(vf(mat.into(), 0))));
    let cp_r = f32_of(x(vf(mat.into(), 1)).fmul_m(vf(cp, 1)).fadd(x(vf(mat.into(), 2)).fmul_m(vf(cp, 2))).fadd(x(vf(cp, 0)).fmul_m(vf(mat.into(), 0))));
    let cp_f = f32_of(x(vf(mat.into(), 5)).fmul_m(vf(cp, 1)).fadd(x(vf(mat.into(), 6)).fmul_m(vf(cp, 2))).fadd(x(vf(cp, 0)).fmul_m(vf(mat.into(), 4))));
    if wheel_id as u8 != 1 || (gb(0xC1_CDB2) == 0 && gb(0xC1_CDB0) == 0) {
        let a = x(cp_r).fmul_m(vf(mat.into(), 0));
        let b = x(cp_r).fmul_m(vf(mat.into(), 1));
        let c = f32_of(x(cp_r).fmul_m(vf(mat.into(), 2)));
        let point = CVector::new(f32_of(x(vf(cp, 0)).fsub(a)), f32_of(x(vf(cp, 1)).fsub(b)), f32_of(x(vf(cp, 2)).fsub_m(c)));
        let p = x(rc).fmul_m(vf(mat.into(), 0));
        let q = x(rc).fmul_m(vf(mat.into(), 1));
        let r = f32_of(x(rc).fmul_m(vf(mat.into(), 2)));
        let fx = f32_of(x(tf[0]).fsub(p));
        let k = TWEAK_BIKE_WHEEL_TURN_FORCE.get();
        let force = CVector::new(
            f32_of(x(fx).fmul_m(k)),
            f32_of(x(tf[1]).fsub(q).fmul_m(k)),
            f32_of(x(tf[2]).fsub_m(r).fmul_m(k)),
        );
        apply_turn_force(this.into(), force, point);
    }
    let point = CVector::new(
        f32_of(x(cp_f).fmul_m(vf(mat.into(), 4))),
        f32_of(x(cp_f).fmul_m(vf(mat.into(), 5))),
        f32_of(x(cp_f).fmul_m(vf(mat.into(), 6))),
    );
    let force = CVector::new(
        f32_of(x(rc).fmul_m(vf(mat.into(), 0))),
        f32_of(x(rc).fmul_m(vf(mat.into(), 1))),
        f32_of(x(rc).fmul_m(vf(mat.into(), 2))),
    );
    apply_turn_force(this.into(), force, point);
}

pub(crate) fn vptr(v: &mut CVector) -> GPtr<u8> {
    GPtr::from_raw(v).cast()
}

pub(crate) fn read_vec(p: GPtr<u8>) -> CVector {
    CVector::new(vf(p, 0), vf(p, 1), vf(p, 2))
}

use sa_math::fpu::lt;

#[hook]
impl Automobile {
    /// GetForward()|` (z, y, x). right| < 0.6`: `ApplyTurnForce(up * (roll * turnMass * dir), right
    /// * bboxMax.x)` and `ApplyMoveForce((Z x fwd) * (roll * mass * dir))`.
    #[hook(addr = 0x6AFB10, conv = thiscall, name = "CAutomobile::ProcessSuspension", this = "CAutomobile", expect = "81 EC 40 01 00 00",
           route = "L2", hazards = "none",
           recs = "driving")]
    pub fn process_suspension(self) {
        let mut spring = [0f32; 4];
        for (i, s) in spring.iter_mut().enumerate() {
            *s = rd::<f32>(self.into(), 0x7D4 + 4 * i as isize);
        }
        let mut damp = [0f32; 4];
        let m0: MatrixLink = self.matrix().get();
        let fwd_speed = f32_of(
            x(self.move_speed().z().read())
                .fmul_m(vf(m0.into(), 6))
                .fadd(x(self.move_speed().y().read()).fmul_m(vf(m0.into(), 5)))
                .fadd(x(self.move_speed().x().read()).fmul_m(vf(m0.into(), 4)))
                .fabs(),
        );
        let model = self.model_index().read();
        let mut loops: i32 = if model == 0x1B0 && REPLAY_MODE.get() != 1 { 3 } else { 1 };
        let mut cp = [CVector::default(); 4];
        let mut dir = [CVector::default(); 4];
        let mut cs = [CVector::default(); 4];
        let mut idx: [isize; 4];
        loop {
            let mat: MatrixLink = self.matrix().get();
            for i in 0..4 {
                dir[i] = CVector::new(f32_of(x(vf(mat.into(), 8)).fmul_m(MINUS_ONE.get())), f32_of(x(vf(mat.into(), 9)).fmul_m(MINUS_ONE.get())), f32_of(x(vf(mat.into(), 10)).fmul_m(MINUS_ONE.get())));
                if lt(x(spring[i]), x(1.0)) {
                    let pos = if mat.is_null() { self.ptr().byte_add(4) } else { mat.ptr().byte_add(0x30) };
                    let p = self.ptr().byte_add(0x724 + 0x2C * i as isize);
                    cp[i] = CVector::new(
                        f32_of(x(vf(p, 0)).fsub_m(vf(pos, 0))),
                        f32_of(x(vf(p, 1)).fsub_m(vf(pos, 1))),
                        f32_of(x(vf(p, 2)).fsub_m(vf(pos, 2))),
                    );
                } else {
                    cp[i] = CVector::default();
                }
            }
            for i in 0..4 {
                if !lt(x(spring[i]), x(1.0)) {
                    continue;
                }
                let h = Vehicle::from(self).handling_data().read();
                let mut bias = rd::<f32>(h, 0xC0);
                if i == 1 || i == 3 {
                    bias = f32_of(x(1.0).fsub_m(bias));
                }
                let fl = self.handling_flags_int_value().read() as u32;
                let geom = fl & 0x1_0000 != 0;
                if geom && fl & 0x2_0000 != 0 && fl & 8 != 0 && self.info().status().get() == 3 {
                    bias = 0.5;
                }
                let mut level = rd::<f32>(h, 0xAC);
                if fl & 0x2_0000 != 0 && lt(X87::from_f64_exact(fabsf_call(fwd_speed)), x(f32::from_bits(0x3E19_999A))) {
                    let k = if geom { 1.5 } else { 1.0 };
                    level = f32_of(x(k).fmul_m(level));
                } else if model == 0x21B {
                    level = f32_of(x(rd::<f32>(self.into(), 0x994)).fabs().fmul_m(QUARTER.get()).fadd_m(ONE.get()).fmul_m(level));
                }
                let dp = vptr(&mut dir[i]);
                let cpp = vptr(&mut cp[i]);
                let lim = GPtr::from_raw(&mut damp[i]);
                if gb(0x96_9152) != 0 || model == 0x21B {
                    apply_spring_collision(self.into(), level, dp, cpp, spring[i], bias, lim);
                } else {
                    let normal = self.ptr().byte_add(0x734 + 0x2C * i as isize);
                    apply_spring_collision_alt(self.into(), level, dp, cpp, spring[i], bias, normal, lim);
                }
            }
            for i in 0..4 {
                let mut out = CVector::default();
                cs[i] = read_vec(get_speed(self.into(), GPtr::from_raw(&mut out), cp[i]).cast());
                let e = rd::<GPtr<u8>>(self.into(), 0x8E8 + 4 * i as isize);
                if !e.is_null() {
                    let mut out2 = CVector::default();
                    let r = read_vec(get_speed(e, GPtr::from_raw(&mut out2), read_vec(self.ptr().byte_add(0x8F8 + 12 * i as isize))).cast());
                    cs[i].x = f32_of(x(cs[i].x).fsub_m(r.x));
                    cs[i].y = f32_of(x(cs[i].y).fsub_m(r.y));
                    cs[i].z = f32_of(x(cs[i].z).fsub_m(r.z));
                }
                if lt(x(rd::<f32>(self.into(), 0x7D4 + 4 * i as isize)), x(1.0)) {
                    let n = self.ptr().byte_add(0x734 + 0x2C * i as isize);
                    if !x(vf(n, 2)).fcom(x(f32::from_bits(0x3EB3_3333))).test_any(0x41) {
                        dir[i] = CVector::new(f32_of(x(vf(n, 0)).fchs()), f32_of(x(vf(n, 1)).fchs()), f32_of(x(vf(n, 2)).fchs()));
                    }
                }
            }
            for i in 0..4 {
                let h = Vehicle::from(self).handling_data().read();
                let mut damping = rd::<f32>(h, 0xB0);
                if (self.handling_flags_int_value().read() as u32) & 0x2_0000 != 0
                    && lt(x(ONE_TENTH_870FF4.get()), x(damping))
                    && lt(X87::from_f64_exact(fabsf_call(fwd_speed)), x(f32::from_bits(0x3E19_999A)))
                {
                    damping = f32::from_bits(0x3DCC_CCCD);
                }
                if lt(x(spring[i]), x(f32::from_bits(0x3F7F_FF58))) && rd::<i8>(self.into(), 0x868) >= 0 {
                    apply_spring_dampening(self.into(), damping, damp[i], vptr(&mut dir[i]), vptr(&mut cp[i]), vptr(&mut cs[i]));
                }
            }
            loops -= 1;
            if model == 0x1B0 {
                if loops <= 0 {
                    break;
                }
                let cd = rd::<GPtr<u8>>(get_col_model(self.into()), 0x2C);
                if loops == 2 {
                    for (s, off) in spring.iter_mut().zip([0x618, 0x628, 0x630, 0x640]) {
                        *s = rd::<f32>(self.into(), off);
                    }
                    idx = [4, 7, 8, 11];
                } else if loops == 1 {
                    for (s, off) in spring.iter_mut().zip([0x61C, 0x624, 0x634, 0x63C]) {
                        *s = rd::<f32>(self.into(), off);
                    }
                    idx = [5, 6, 9, 10];
                } else {
                    continue;
                }
                for i in 0..4 {
                    let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(idx[i] * 32);
                    let len = rd::<f32>(self.into(), 0x888 + 4 * i as isize);
                    let z = f32_of(x(len).fmul_m(spring[i]).fchs().fadd_m(vf(line, 2)));
                    let mut v = CVector::new(vf(line, 0), f32_of(x(vf(line, 1))), z);
                    let mut out = CVector::default();
                    cp[i] = read_vec(GPtr::<u8>::cast::<sa_math::vector::CVector>(multiply3x3(GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut out)), GPtr::<u8>::from(self.matrix().read()), GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut v)))).cast());
                    let t = x(rd::<f32>(self.into(), 0x878 + 4 * i as isize)).fdiv_m(len).fsubr_m(ONE.get());
                    spring[i] = f32_of(x(spring[i]).fsub(t).fdiv(x(1.0).fsub(t)));
                }
            }
            if loops <= 0 {
                break;
            }
        }
        let st = self.info().status().get();
        let mut thr = f32::from_bits(0x3CA3_D70A);
        let mut roll = gf(0x8D_3170);
        if st != 0 && st != 8 {
            thr = f32::from_bits(0x3D23_D70A);
            roll = f32_of(x(roll).fdouble());
        }
        if !lt(x(fwd_speed), x(thr)) {
            return;
        }
        let one = 0x3F80_0000u32;
        let cb = |k: isize| self.wheels_suspension_compression().at(k as usize).bits().read();
        let cl = |k: isize| lt(x(self.wheels_suspension_compression().at(k as usize).read()), x(1.0));
        let d = if cb(0) == one && cb(1) == one && (cl(2) || cl(3)) {
            1.0f32
        } else if lt(x(fwd_speed), x(thr)) && cb(2) == one && cb(3) == one && (cl(0) || cl(1)) {
            -1.0
        } else {
            return;
        };
        let mut z = CVector::new(0.0, 0.0, 1.0);
        let mut r = CVector::default();
        let mat: MatrixLink = self.matrix().get();
        cross_product(GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut r)), GPtr::<sa_math::vector::CVector>::cast::<u8>(mat.ptr().byte_add(0x10).cast()), GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut z)));
        let m: MatrixLink = self.matrix().get();
        let dot = x(r.y).fmul_m(vf(m.into(), 1)).fadd(x(r.z).fmul_m(vf(m.into(), 2))).fadd(x(r.x).fmul_m(vf(m.into(), 0))).fabs();
        if !lt(dot, x(f32::from_bits(0x3F19_999A))) {
            return;
        }
        let colm = rd::<GPtr<u8>>(crate::common::model_info(i32::from(model as i16)), 0x14);
        let k = x(roll).fmul_m(self.turn_mass().read()).fmul_m(d);
        let force = CVector::new(f32_of(k.fmul_m(vf(m.into(), 8))), f32_of(k.fmul_m(vf(m.into(), 9))), f32_of(k.fmul_m(vf(m.into(), 10))));
        let b = x(rd::<f32>(colm, 0xC));
        let point = CVector::new(f32_of(b.fmul_m(vf(m.into(), 0))), f32_of(b.fmul_m(vf(m.into(), 1))), f32_of(b.fmul_m(vf(m.into(), 2))));
        apply_turn_force(self.into(), force, point);
        let mut a = CVector::new(0.0, 0.0, 1.0);
        let mut out = CVector::default();
        let r2 = read_vec(GPtr::<u8>::cast::<sa_math::vector::CVector>(cross_product(GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut out)), GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::from_raw(&mut a)), GPtr::<sa_math::vector::CVector>::cast::<u8>(GPtr::<u8>::from(self.matrix().read()).byte_add(0x10).cast()))).cast());
        let k2 = x(roll).fmul_m(self.mass().read()).fmul_m(d);
        apply_move_force(self.into(), CVector::new(f32_of(k2.fmul_m(r2.x)), f32_of(k2.fmul_m(r2.y)), f32_of(k2.fmul_m(r2.z))));
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_VEHICLE_PROCESS_WHEEL,
    HOOK_VEHICLE_PROCESS_BIKE_WHEEL,
    HOOK_AUTOMOBILE_PROCESS_SUSPENSION,
];

sa_core::globals! {
    list GLOBALS;
    /// `fBurstTyreMod`
    pub(crate) static BURST_TYRE_MOD @ 0x8D34B4: f32 = 0.13;
    /// `fBurstSpeedMax`
    pub(crate) static BURST_SPEED_MAX @ 0x8D34B8: f32 = 0.3;
    /// `WS_TRAC_FRAC_LIMIT`
    pub(crate) static WS_TRAC_FRAC_LIMIT @ 0x8D34C0: f32 = 0.3;
    /// `fBurstBikeSpeedMax`
    pub(crate) static BURST_BIKE_SPEED_MAX @ 0x8D34CC: f32 = 0.12;
    /// `fTweakBikeWheelTurnForce`
    pub(crate) static TWEAK_BIKE_WHEEL_TURN_FORCE @ 0x8D34D0: f32 = 2.0;
}
