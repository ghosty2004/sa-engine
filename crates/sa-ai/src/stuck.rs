//! `CPedStuckChecker::TestPedStuck` (PORT-AI-5, helper A). Ported from the 1.0 US bytes (0x602C00-0x60347D); the
//! spec `docs/re/specs/AI/CPedStuckChecker.md` (medium confidence) was re-read branch by branch; where it differs
//! the bytes win (noted below). gta-reversed has no body for it. Every call to another catalogued function goes
//! through `orig!` at the original address.
//!
//! `CPedStuckChecker` (0x10): +0 last non-stuck point (CVector), +0xC u16 frame counter, +0xE u16 state (0 none,
//! 1 stuck, 2 pushed out).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::PedStuckChecker;
use sa_core::views::EntityFlags;
use sa_core::rdata::ZERO;
use sa_core::rdata::THREE_TENTHS;
use sa_core::rdata::ONE;
use sa_core::rdata::FOUR;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::FOUR_THOUSANDTHS;
use sa_core::rdata::FIVE_THOUSAND_ONE;
use sa_core::rdata::FIVE_THOUSAND;
use sa_core::timer::FRAME_COUNTER;

/// `CTimer::ms_fTimeStep` (owned by CTimer).
const TIME_STEP: usize = 0xB7CB5C;

use sa_core::bindings::general_get_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::event_group_get_event_of_type;
use sa_world::bindings::get_task_climb as intel_get_task_climb;
use sa_world::bindings::get_task_jet_pack as intel_get_task_jet_pack;
use sa_world::bindings::get_task_swim as intel_get_task_swim;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
use sa_world::bindings::placeable_set_posn;
use sa_world::bindings::set_orientation as placeable_set_orientation;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_magnitude_sqr as vector_squared_magnitude;
use sa_world::bindings::vector_sub;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use sa_world::bindings::world_process_vertical_line;
orig! {
    /// `CEventStuckInAir::CEventStuckInAir(CPed*)` (0x4B1490, `ret 4`)
    fn stuck_in_air_ctor(e: GPtr<u8>, ped: Ped) -> GPtr<u8> = thiscall 0x4B1490 => unported;
    /// `FUN_004b1520` (`CEventStuckInAir::~CEventStuckInAir`)
    fn stuck_in_air_dtor(e: GPtr<u8>) = thiscall 0x4B1520 => unported;
}

use sa_core::field::gx as cf;

use sa_core::field::rdata_one as one;
use sa_world::world::common::entity_pos as pos;

use sa_core::field::ptr_of as local;
use crate::views::EventGroup;
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;
use sa_core::rdata;

fn fv(b: &[u32], i: usize) -> f32 {
    f32::from_bits(b[i])
}

/// `t = (0.01f > ms_fTimeStep) ? 0.01f : ms_fTimeStep` (`fld [0.01]; fcomp [step]; test ah, 0x41; jne`).
fn time_step() -> X87 {
    if X87::from_f32(ONE_HUNDREDTH.get()).fcom(cf(TIME_STEP)).test_any(0x41) {
        cf(TIME_STEP)
    } else {
        X87::from_f32(ONE_HUNDREDTH.get())
    }
}

/// `cnt > 50.0f / (t + t)` and `cnt * 0.004f > |D.z|` (0x602DE5-0x602E3A and 0x602FED-0x603042).
fn stuck_vertically(cnt: f32, dz: f32) -> bool {
    let t = time_step();
    let q = t.fadd(t).fdivr_m(rdata::FIFTY.get());
    if x(cnt).fcom(q).test_any(0x41) {
        return false;
    }
    let adz = x(f32::from_bits(dz.to_bits() & 0x7FFF_FFFF)); // fld; fabs
    !x(cnt).fmul_m(FOUR_THOUSANDTHS.get()).fcom(adz).test_any(0x41)
}

/// "Hit by a ped going up": damage intensity > 0, a damage entity that is a ped (type 3) and an impact velocity z
/// > 0.3 (0x602EFA-0x602F33 and 0x60326A-0x6032A1).
fn hit_by_ped_upwards(ped: Ped) -> bool {
    if x(ped.damage_intensity().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41) {
        return false;
    }
    let e = ped.damage_entity().get();
    if e.is_null() || rd::<u8>(e.ptr(), 0x36) & 7 != 3 {
        return false;
    }
    !x(ped.last_collision_impact_velocity().z().read()).fcom(X87::from_f32(THREE_TENTHS.get())).test_any(0x41)
}

/// Outcome of the body before the tail.
enum Next {
    /// RESET then TAIL (0x602F6E)
    Reset,
    /// TAIL (0x602F76)
    Tail,
}

/// STUCK (0x602E40): one frame in 8 (`((u8)seed + m_FrameCounter + 3) & 7 == 0`) a vertical line from pos.z + 1
/// down to pos.z - 1 puts the ped on the ground (unless flagged +0x470 bit 0x200000 and the ground is not more
/// than 1.0 below, or hit upwards by a ped), and the ped becomes standing; on the other frames the state is 1.
fn stuck(this: GPtr<u8>, ped: GPtr<u8>) -> Next {
    let ped_stuck_checker = PedStuckChecker::from(this);
    let fc = FRAME_COUNTER.get();
    let seed = rd::<u8>(ped, 0x20) as u32;
    if seed.wrapping_add(fc).wrapping_add(3) & 7 != 0 {
        let _ = rd::<u32>(ped, 0x480); // dead store into a local (0x602FC1)
        ped_stuck_checker.state().write(1);
        return Next::Tail;
    }
    let p = pos(ped);
    let mut v = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
    v[2] = f32_of(x(fv(&v, 2)).fadd_m(one())).to_bits();
    let z = f32_of(x(rd::<f32>(p, 8)).fsub_m(one()));
    let mut cp1 = [0u32; 11];
    let mut ent = [0u32; 1];
    if world_process_vertical_line(local(&mut v), f32::from_bits(z.to_bits()), local(&mut cp1), local(&mut ent), 1, 1, 0, 1, 0, 0, GPtr::NULL) == 0 {
        return Next::Tail;
    }
    let ground_z = fv(&cp1, 2);
    let keep = rd::<u32>(ped, 0x470) & 0x20_0000 != 0
        && x(ground_z).fadd_m(one()).fcom(x(rd::<f32>(pos(ped), 8))).test_parity(5);
    if !keep && !hit_by_ped_upwards(Ped::from(ped)) {
        v[2] = f32_of(x(ground_z).fadd_m(one())).to_bits();
        placeable_set_posn(ped, GPtr::<u8>::cast::<f32>(local(&mut v)));
        let f = rd::<u32>(ped, 0x470);
        if f & 0x20_0000 != 0 {
            wr::<u32>(ped, 0x470, f & 0xFFDF_FFFF);
        }
    }
    wr::<u32>(ped, 0x46C, rd::<u32>(ped, 0x46C) | 1);
    Next::Reset
}

/// One probe of the push-out (0x60307A-0x6031A1): a vertical line from `pos ± V` down to z = -20.0 (absolute) and
/// the line of sight from pos to `pos ± V`; the ground z, or `miss` (5001.0f / 5002.0f) when either test fails.
fn probe(ped: GPtr<u8>, v: &mut [u32; 3], cp: &mut [u32; 11], ent: &mut [u32; 1], add: bool, miss: u32) -> u32 {
    let side = |out: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>| if add { vector_add(out, a, b) } else { vector_sub(out, a, b) };
    let mut tmp = [0u32; 3];
    let s = side(local(&mut tmp), pos(ped), local(v));
    if world_process_vertical_line(s, f32::from_bits(0xC1A0_0000), local(cp), local(ent), 1, 0, 0, 0, 0, 0, GPtr::NULL) == 0 {
        return miss;
    }
    let p = pos(ped);
    let s = side(local(&mut tmp), p, local(v));
    if world_get_is_line_of_sight_clear(p, s, 1, 1, 0, 1, 0, 0, 0) == 0 {
        return miss;
    }
    cp[2]
}

/// PUSH-OUT (0x602FD8): one collided building and stuck vertically: probe the ground on both sides across the
/// movement (`V = normalise(-D.y, D.x, 1)`), stand the ped on the better side, push it away from the higher side
/// (`ApplyMoveForce(4 V.x, 4 V.y, 4)`), move it by `V / 4` (with V.z = 1) and turn it to the push direction.
fn push_out(this: GPtr<u8>, ped: Ped, cnt: f32, d: &[u32; 3]) -> Next {
    let ped_stuck_checker = PedStuckChecker::from(this);
    let e = ped.collided_entities().at(0).get();
    if e.is_null() || rd::<u8>(e.ptr(), 0x36) & 7 != 1 || !stuck_vertically(cnt, fv(d, 2)) {
        return Next::Tail;
    }
    let mut v = [f32_of(x(fv(d, 1)).fchs()).to_bits(), d[0], 0x3F80_0000];
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(local(&mut v)));
    let mut cp1 = [0u32; 11];
    let mut cp2 = [0u32; 11];
    let mut ent = [0u32; 1];
    let z1 = x(f32::from_bits(probe(ped.into(), &mut v, &mut cp1, &mut ent, true, 0x459C_4800)));
    let z2 = x(f32::from_bits(probe(ped.into(), &mut v, &mut cp2, &mut ent, false, 0x459C_5000)));
    let choice: i16 = if !z1.fcom(X87::from_f32(FIVE_THOUSAND.get())).test_any(0x41) && !z2.fcom(X87::from_f32(FIVE_THOUSAND.get())).test_any(0x41) {
        -1
    } else if !x(rd::<f32>(pos(ped.into()), 8)).fsub_m(one()).fcom(z1).test_parity(5)
        && !z1.fcom(X87::from_f32(FIVE_THOUSAND.get())).test_parity(5)
        && (!z2.fcom(X87::from_f32(FIVE_THOUSAND_ONE.get())).test_parity(5) || !z1.fcom(z2).test_parity(5))
    {
        1
    } else if !x(rd::<f32>(pos(ped.into()), 8)).fsub_m(one()).fcom(z2).test_parity(5) && !z2.fcom(X87::from_f32(FIVE_THOUSAND_ONE.get())).test_parity(5) {
        2
    } else {
        0
    };
    if (choice == 1 || choice == 2) && ped.ped_flags2().read().bits() & 0x20_0000 == 0 && !hit_by_ped_upwards(ped) {
        placeable_set_posn(ped.into(), GPtr::<u8>::cast::<f32>(if choice == 2 { local(&mut cp2) } else { local(&mut cp1) }));
        let p = pos(ped.into());
        wr::<f32>(p, 8, f32_of(x(rd::<f32>(p, 8)).fadd_m(one())));
    }
    if !z1.fcom(z2).test_parity(5) {
        let m = rdata::MINUS_ONE.get();
        for c in v.iter_mut() {
            *c = f32_of(x(f32::from_bits(*c)).fmul_m(m)).to_bits();
        }
    }
    let four = rdata::FOUR.get();
    let fy = f32_of(x(fv(&v, 1)).fmul_m(four));
    let fx = f32_of(x(fv(&v, 0)).fmul_m(four));
    v[2] = 0x3F80_0000;
    physical_apply_move_force(ped.into(), sa_math::vector::CVector::new(f32::from_bits(fx.to_bits()), f32::from_bits(fy.to_bits()), f32::from_bits(0x4080_0000)));
    if choice > -1 {
        let q = rdata::QUARTER.get();
        let mut off = [0u32; 3];
        for (o, c) in off.iter_mut().zip(v.iter()) {
            *o = f32_of(x(f32::from_bits(*c)).fmul_m(q)).to_bits();
        }
        let mut tmp = [0u32; 3];
        let np = vector_add(local(&mut tmp), pos(ped.into()), local(&mut off));
        placeable_set_posn(ped.into(), np.cast::<f32>());
        let h = f32_of(X87::from_f64_exact(general_get_radian_angle_between_points(f32::from_bits(v[0]), f32::from_bits(v[1]), f32::from_bits(0), f32::from_bits(0)).to_f64()));
        ped.current_rotation().write(h);
        let h = f32_of(X87::from_f64_exact(general_limit_radian_angle(f32::from_bits(h.to_bits()))));
        ped.current_rotation().write(h);
        ped.aiming_rotation().write(h);
        placeable_set_orientation(ped.into(), f32::from_bits(0), f32::from_bits(0), f32::from_bits(h.to_bits()));
    }
    ped_stuck_checker.state().write(2);
    Next::Tail
}

/// Steps 2..8 of the spec (0x602C59-0x60341E).
fn body(this: GPtr<u8>, ped: GPtr<u8>) -> Next {
    let ped_view = Ped::from(ped);
    let ped_stuck_checker = PedStuckChecker::from(this);
    if ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING) || ped_view.ped_flags().read().contains(PedFlags::WAS_STANDING) {
        return Next::Reset;
    }
    let damaged = !GPtr::<u8>::from(ped_view.damage_entity().read()).is_null() && !x(ped_view.damage_intensity().read()).fcom(X87::from_f32(ZERO.get())).test_any(0x41);
    if !damaged && (ped_is_player(ped) == 0 || !ped_view.flags().read().contains(EntityFlags::IS_STUCK)) {
        return Next::Reset;
    }
    if !intel_get_task_swim(ped_view.intelligence().read()).is_null()
        || !intel_get_task_jet_pack(ped_view.intelligence().read()).is_null()
        || !intel_get_task_climb(ped_view.intelligence().read()).is_null()
    {
        return Next::Reset;
    }
    let mut d = [0u32; 3];
    let n = ped_stuck_checker.radius().read();
    if n > 10000 || n == 0 {
        ped_stuck_checker.radius().write(1);
        ped_stuck_checker.state().write(0);
        let p = pos(ped);
        for k in 0..3isize {
            wr::<u32>(this, 4 * k, rd::<u32>(p, 4 * k));
        }
    } else {
        let mut tmp = [0u32; 3];
        let r = vector_sub(local(&mut tmp), pos(ped), this);
        d = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
        ped_stuck_checker.radius().write(n.wrapping_add(1));
    }
    let t = time_step();
    let cnt = ped_stuck_checker.radius().read() as f32; // fild; fstp dword (exact)
    let q = X87::from_f32(FOUR.get()).fmul(t).fdivr_m(rdata::FIFTY.get());
    if !x(cnt).fcom(q).test_any(0x41) {
        let m = X87::from_f64_exact(vector_squared_magnitude(local(&mut d)).to_f64());
        if !x(cnt).fmul_m(rdata::ONE_HUNDREDTH.get()).fcom(m).test_any(0x41) {
            return stuck(this, ped);
        }
    }
    match ped_view.num_entities_collided().read() {
        0 => Next::Tail,
        1 => push_out(this, Ped::from(ped), cnt, &d),
        _ => {
            if stuck_vertically(cnt, fv(&d, 2)) {
                stuck(this, ped)
            } else {
                Next::Tail
            }
        }
    }
}

/// `CPedStuckChecker::TestPedStuck(CPed*, CEventGroup*)` (0x602C00, `ret 8`, AL).
///
/// Without collision, attached, or in ped state 0x36 / 0x37: reset, false. Standing peds, peds neither damaged
/// (damage entity and intensity > 0) nor a player with bIsStuck, swimming / jet-pack / climbing peds: reset. Else
/// the frame counter runs (restarting at 1 with the current position after 10000 frames) and D = pos - last
/// non-stuck point; STUCK when `cnt > 50 / (4 t)` and `cnt * 0.01 > |D|²` (0x406DA0 returns the SQUARED length:
/// the spec's "sqrt" is not in the bytes), or with two or more collided entities when `cnt > 50 / (2 t)` and
/// `cnt * 0.004 > |D.z|`; one collided building tries the push-out. Tail: with a non-zero state, an existing event
/// 0x42 whose +0xC exceeds 1.0 clears bIsStanding (false); otherwise a `CEventStuckInAir(ped)` is added to `events`
/// (a stack object in the original, 0x10 bytes: a zeroed local here) and the result is true.
#[hook(addr = 0x602C00, conv = thiscall, name = "CPedStuckChecker::TestPedStuck", expect = "6A FF 64 A1 00 00 00 00")]
pub fn test_ped_stuck(this: GPtr<u8>, ped: Ped, events: GPtr<u8>) -> u8 {
    let ped_stuck_checker = PedStuckChecker::from(this);
    let st = ped.ped_state().read();
    if !ped.flags().byte_intersects(EntityFlags::USES_COLLISION) || !ped.attached_to().get().is_null() || st == 0x36 || st == 0x37 {
        ped_stuck_checker.radius().write(0);
        ped_stuck_checker.state().write(0);
        return 0;
    }
    if let Next::Reset = body(this, ped.into()) {
        ped_stuck_checker.radius().write(0);
        ped_stuck_checker.state().write(0);
    }
    if ped_stuck_checker.state().read() == 0 {
        return 0;
    }
    if !event_group_get_event_of_type(events, 0x42).is_null() {
        let e = event_group_get_event_of_type(events, 0x42);
        if !x(rd::<f32>(e, 0xC)).fcom(X87::from_f32(ONE.get())).test_any(0x41) {
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FFFE));
            return 0;
        }
    }
    let mut ev = [0u32; 4];
    stuck_in_air_ctor(local(&mut ev), ped);
    EventGroup::from(events).add(local(&mut ev).into(), 0);
    stuck_in_air_dtor(local(&mut ev));
    1
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_TEST_PED_STUCK];
