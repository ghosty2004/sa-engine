//! `CBike::ProcessRiderAnims` (0x6B7280): the rider's lean / pitch anims, the stop and
//! wheelie anims and the knock-off checks of a bike (or quad) rider. Not reversed in gta-reversed; ported from the
//! 1.0 US bytes. Every x87 value kept on the register stack is an `X87`, every value stored to the frame an `f32`.
//! Unverified (docs/verify/HOWTO.md).
#![allow(
    clippy::unreadable_literal,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::many_single_char_names
)]

use crate::rdata::{SIX_871338, THREE_TENTHS_871358, FOURTEEN_TWENTY_FIFTHS};
use sa_core::rdata::{HALF, ONE, ONE_OVER_32767, THREE_AND_A_HALF, ONE_FIFTIETH, THREE_FIFTHS};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{f32_of, rand_at, rd, wr, x, xi};

use crate::bindings::ped_get_bike_riding_skill;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::add_animation;
use sa_world::bindings::event_group_add;
use sa_world::bindings::kob_ctor;
use crate::bindings::kob_dtor;
use sa_anim::bindings::assoc_set_current_time;
use sa_core::bindings::clump_get_association;
use sa_core::bindings::rt_quat_rotate;
use sa_world::bindings::anim_blend_animation as blend_animation;


use sa_core::field::rdf as rf;
use sa_core::timer::TIME_STEP_NON_CLIPPED;
use sa_core::view::View;
use sa_world::views::Vehicle;
use sa_core::timer::TIME_STEP;
use sa_core::timer::TIME_MS;
use sa_world::views::PedFlags2;
use sa_world::views::Ped;
use crate::views::RideAnimData;

fn z0() -> X87 {
    X87::zero()
}

fn jp(v: f32, m: f32, mask: u8) -> bool {
    x(v).fcom(x(m)).test_parity(mask)
}

fn jne(v: f32, m: f32, mask: u8) -> bool {
    x(v).fcom(x(m)).test_any(mask)
}

fn pow(base: f32, exp: f32) -> X87 {
    X87::from_f64_exact(sa_core::orig::x87_binary(
        0x822130,
        x(base).to_f64(),
        x(exp).to_f64(),
    ))
}

fn knock_off(rider: GPtr<u8>, veh: Vehicle) {
    let ped = Ped::from(rider);
    let mut ev = [0u32; 0x40 / 4];
    let mut impact = [0f32, 0.0, 1.0];
    let evp: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
    kob_ctor(
        evp,
        veh.into(),
        veh.ptr().byte_add(0x44),
        GPtr::from_raw(impact.as_mut_ptr()).cast(),
        0,
        f32::from_bits(0),
        0x36,
        2,
        0,
        GPtr::NULL,
        1,
        0,
    );
    event_group_add(ped.intelligence().read().byte_add(0x68), evp, 0);
    let other = veh.passengers().at(0).get();
    if !other.is_null() && other != rider {
        let mut ev2 = [0u32; 0x40 / 4];
        let mut impact2 = [0f32, 0.0, 1.0];
        let evp2: GPtr<u8> = GPtr::from_raw(ev2.as_mut_ptr()).cast();
        kob_ctor(
            evp2,
            veh.into(),
            veh.ptr().byte_add(0x44),
            GPtr::from_raw(impact2.as_mut_ptr()).cast(),
            0,
            f32::from_bits(0),
            0x36,
            2,
            0,
            GPtr::NULL,
            0,
            0,
        );
        event_group_add(veh.passengers().at(0).get().intelligence().read().byte_add(0x68), evp2, 0);
        kob_dtor(evp2);
    }
    kob_dtor(evp);
}

fn blend_in(assoc: GPtr<u8>, clump: GPtr<u8>, group: u32, id: u32, delta: f32) -> GPtr<u8> {
    if !assoc.is_null() && (jp(rf(assoc, 0x18), 1.0, 0x05) || jp(rf(assoc, 0x1C), 0.0, 0x41)) {
        return assoc;
    }
    blend_animation(clump, group, id, f32::from_bits(delta.to_bits()))
}

/// (the register value is replaced by `blend` when `blend` is below it).
fn take_blend(assoc: GPtr<u8>, blend: f32) -> f32 {
    let mut v = x(TIME_STEP_NON_CLIPPED.get())
        .fmul_m(ONE_FIFTIETH.get())
        .fmul_m(rf(assoc, 0x1C))
        .fadd_m(rf(assoc, 0x18));
    if !x(blend).fcom(v).test_parity(0x05) {
        v = x(blend);
    }
    x(blend).fsub(v).to_f32()
}

/// One lean / pitch anim pair: the positive anim gets `amount` and the time `len * v`, the other
/// amount 0; for `v` below 0 (or unordered) the negative anim gets `amount` and the time `-(len *
/// v)`.
fn set_pair(pos: GPtr<u8>, neg: GPtr<u8>, v: f32, amount: f32) {
    let (on, off, t) = if jne(v, 0.0, 0x01) {
        (neg, pos, x(rf(rd::<GPtr<u8>>(neg, 0x14), 0x10)).fmul_m(v).fchs())
    } else {
        (pos, neg, x(rf(rd::<GPtr<u8>>(pos, 0x14), 0x10)).fmul_m(v))
    };
    wr::<f32>(on, 0x18, amount);
    assoc_set_current_time(on, f32::from_bits(f32_of(t).to_bits()));
    wr::<u8>(on, 0x2E, rd::<u8>(on, 0x2E) & 0xFE);
    wr::<u32>(off, 0x18, 0);
}

/// x87.
///
/// Fwd = f32((ms.z*f.z + ms.y*f.y) + ms.x*f.x) (move speed · forward). Turn speed |w|² above
/// ((skill + 1) * 0.3)² → knock off.
///
/// No still anim and |fwd| below 0.02: the stop anim blended in (group `ride[0]`, delta 2).
/// Otherwise a negative steer (+0x49C) with 1.5 * handling +0x8C below fwd blends in the back anim
/// (delta 4); else a player whose fwd is below that marks the lean control -1. Stop / back anims
/// not already fading out get delta -4.
///
/// Blend = 1 - min(1, timeStepNC*0.02*delta + amount of the stop anim), then less the same of the
/// still and the back anims (each clamped to blend).
///
/// With |target| above 0.3 the control is scaled by max(0, 1 - (|t| - 0.3) / (0.56 - 0.3)).
/// Otherwise the control is 0 and the bike's bit 7 is cleared.
#[hook(addr = 0x6B7280, conv = cdecl, name = "CBike::ProcessRiderAnims", expect = "6A FF 68 99 82 84 00",
       route = "L2", hazards = "x87-transcendental,heap-writes", recs = "driving",
       note = "rand sites 0x6B7EDD / 0x6B7F28; `_CIpow` 0x822130 via x87_binary; knock-off events on the Rust stack")]
pub fn bike_process_rider_anims(
    rider: GPtr<u8>,
    veh: GPtr<u8>,
    ride: GPtr<u8>,
    handling: GPtr<u8>,
    _a5: i32,
) {
    let ride_anim_data = RideAnimData::from(ride);
    let ped = Ped::from(rider);
    let vehicle = Vehicle::from(veh);
    let is_player = ped_is_player(rider) != 0;
    let mut bike = GPtr::<u8>::NULL;
    let mut quad = GPtr::<u8>::NULL;
    let mut wheelie_state: i16 = 0;
    match vehicle.kind().raw().read() as u32 {
        9 => {
            bike = veh;
            wheelie_state = i16::from(rd::<u8>(veh, 0x804));
        }
        0 => {
            quad = veh;
            wheelie_state = i16::from(rd::<u8>(veh, 0x960));
        }
        _ => {}
    }
    let clump = || ped.rw_object().read();
    let group = || ride_anim_data.anim_group().read() as u32;
    let mut blend = 1.0f32;
    let mut control = 0.0f32;
    let a_c4 = clump_get_association(clump(), 0xC4);
    let a_c5 = clump_get_association(clump(), 0xC5);
    let mut a_c3 = clump_get_association(clump(), 0xC3);
    let (mut a_c7, mut a_c6) = (GPtr::<u8>::NULL, GPtr::<u8>::NULL);
    if is_player {
        a_c7 = clump_get_association(clump(), 0xC7);
        a_c6 = clump_get_association(clump(), 0xC6);
    }
    let mut a_c8 = clump_get_association(clump(), 0xC8);
    let mut a_still = clump_get_association(clump(), 0xCA);
    if a_still.is_null() {
        a_still = clump_get_association(clump(), 0xCB);
        if a_still.is_null() {
            a_still = clump_get_association(clump(), 0xCC);
        }
    }
    let m = GPtr::<u8>::from(vehicle.matrix().read());
    let fwd = x(rf(veh, 0x4C))
        .fmul_m(rf(m, 0x18))
        .fadd(x(rf(veh, 0x48)).fmul_m(rf(m, 0x14)))
        .fadd(x(rf(veh, 0x44)).fmul_m(rf(m, 0x10)))
        .to_f32();
    if vehicle.sub_kind().raw().read() as u32 == 10 && (!a_c8.is_null() || !a_still.is_null()) {
        wr::<u8>(veh, 0x7B5, 0);
    }
    let t = X87::from_f64_exact(ped_get_bike_riding_skill(rider))
        .fadd_m(ONE.get())
        .fmul_m(0.3);
    let (wx, wy, wz) = (x(rf(veh, 0x50)), x(rf(veh, 0x54)), x(rf(veh, 0x58)));
    let w2 = wx.fmul(wx).fadd(wy.fmul(wy)).fadd(wz.fmul(wz));
    if !t.fmul(t).fcom(w2).test_parity(0x05) {
        knock_off(rider, veh.into());
    }

    'anims: {
        if a_still.is_null() && !x(fwd).fabs().fcom(x(0.02)).test_parity(0x05) {
            a_c3 = blend_in(a_c3, clump(), group(), 0xC3, 2.0);
            break 'anims;
        }
        if !jp(fwd, 0.0, 0x05) {
            let mut s = X87::from_f64_exact(ped_get_bike_riding_skill(rider))
                .fadd_m(ONE.get())
                .fmul_m(THREE_AND_A_HALF.get());
            if vehicle.sub_kind().raw().read() as u32 == 2 {
                s = s.fadd(s);
            }
            let h2 = vehicle.handling_data().read();
            let knock = !s.fmul_m(rf(h2, 0x8C)).fcom(x(fwd)).test_any(0x41)
                && (wheelie_state > 0
                    || (!jp(rf(GPtr::<u8>::from(vehicle.matrix().read()), 0x28), -0.5, 0x05)
                        && TIME_MS.get().wrapping_sub(vehicle.last_collision_time().read()) < 100));
            if knock {
                knock_off(rider, veh.into());
                break 'anims;
            }
            let back_limit = || x(rf(h2, 0x8C)).fmul(X87::from_f64_exact(1.5));
            if !jp(rf(veh, 0x49C), 0.0, 0x05) && !back_limit().fcom(x(fwd)).test_parity(0x05) {
                a_c8 = blend_in(a_c8, clump(), group(), 0xC8, 4.0);
                break 'anims;
            }
            if is_player && !back_limit().fcom(x(fwd)).test_any(0x41) {
                control = -1.0;
            }
        }
        for a in [a_c3, a_c8] {
            if !a.is_null() && !jne(rf(a, 0x1C), 0.0, 0x01) {
                wr::<u32>(a, 0x1C, 0xC080_0000);
            }
        }
    }

    if !a_c3.is_null() {
        let mut v = x(TIME_STEP_NON_CLIPPED.get())
            .fmul_m(ONE_FIFTIETH.get())
            .fmul_m(rf(a_c3, 0x1C))
            .fadd_m(rf(a_c3, 0x18));
        if !X87::one().fcom(v).test_parity(0x05) {
            v = X87::one();
        }
        blend = X87::one().fsub(v).to_f32();
    }
    if !a_still.is_null() {
        blend = take_blend(a_still, blend);
    }
    if !a_c8.is_null() {
        blend = take_blend(a_c8, blend);
    }

    let mut target = x(rf(ride, 8)).fdiv_m(rf(handling, 0x18)).to_f32();
    if !x(control).fcom(x(-1.0)).test_parity(0x44) {
        target = 0.0;
    } else if !jne(target, 1.0, 0x41) {
        target = 1.0;
    } else if !jp(target, -1.0, 0x05) {
        target = -1.0;
    }
    let p = pow(0.86, TIME_STEP.get());
    let lean = X87::one().fsub(p).fmul_m(target).fadd(p.fmul_m(rf(ride, 0x14)));
    ride_anim_data.anim_lean_left().write(lean.to_f32());

    if !is_player || !GPtr::<u8>::from(vehicle.passengers().at(0).read()).is_null() {
        control = 0.0;
        if !bike.is_null() {
            wr::<u8>(bike, 0x614, rd::<u8>(bike, 0x614) & 0x7F);
        }
    } else if !jne(control, -1.0, 0x41) {
        control = rf(ride, 0x10);
        // The wheelie height margin left on the register stack for the 0.15 test (None: no wheelie).
        let mut margin: Option<X87> = None;
        if !bike.is_null() {
            let mut cl = rd::<u8>(bike, 0x614) & 0x7F;
            wr::<u8>(bike, 0x614, cl);
            let fz = || rf(rd::<GPtr<u8>>(bike, 0x14), 0x18);
            let pos = |off: isize| !jne(rf(bike, off), 0.0, 0x41);
            let front_up = !jp(rf(bike, 0x730), 0.0, 0x41) && !jp(rf(bike, 0x734), 0.0, 0x41);
            if front_up
                && !jne(fz(), 0.0, 0x41)
                && (pos(0x738) || !x(rf(bike, 0x73C)).fcom(X87::zero()).test_any(0x41))
            {
                let a = x(rf(handling, 0x2C)).fsub_m(fz());
                let half = x(rf(handling, 0x2C)).fmul_m(HALF.get());
                if !a.fcom(half).test_parity(0x05) {
                    cl |= 0x80;
                    wr::<u8>(bike, 0x614, cl);
                }
                margin = Some(a);
            } else if !jp(rf(bike, 0x738), 0.0, 0x41)
                && !jp(rf(bike, 0x73C), 0.0, 0x41)
                && !jp(fz(), 0.0, 0x05)
                && (pos(0x730) || pos(0x734))
            {
                let a = x(rf(handling, 0x30)).fsub_m(fz());
                let lim = x(rf(handling, 0x30)).fmul_m(THREE_FIFTHS.get());
                if !lim.fcom(a).test_parity(0x05) {
                    wr::<u8>(bike, 0x614, cl | 0x80);
                }
            }
        } else if !quad.is_null() {
            let fz = rf(rd::<GPtr<u8>>(quad, 0x14), 0x18);
            if !jp(rf(quad, 0x7F4), 0.0, 0x41)
                && !jp(rf(quad, 0x7F8), 0.0, 0x41)
                && !jne(fz, 0.0, 0x41)
                && (!jne(rf(quad, 0x7FC), 0.0, 0x41) || !jne(rf(quad, 0x800), 0.0, 0x41))
            {
                margin = Some(x(rf(handling, 0x2C)).fsub_m(fz));
            }
        }
        if margin.is_some_and(|a| !a.fcom(x(0.15)).test_parity(0x05)) {
            if jne(control, 0.25, 0x41) {
                control = 0.25;
            }
        } else if !jne(rf(veh, 0x4A0), 0.5, 0x41) && !jne(fwd, 0.01, 0x41) {
            if jne(control, 0.1, 0x41) {
                control = 0.1;
            }
        } else if !jne(rf(veh, 0x49C), 0.5, 0x41)
            && !jp(control, 0.0, 0x41)
            && !x(rf(vehicle.handling_data().read(), 0x88))
                .fmul_m(0.3)
                .fcom(x(fwd))
                .test_any(0x41)
            && jp(control, -0.3, 0x05)
        {
            control = -0.3;
        }
        let l = x(target).fabs();
        if !l.fcom(x(0.3)).test_any(0x41) {
            let mut f = l.fsub_m(THREE_TENTHS_871358.get()).fdiv(x(FOURTEEN_TWENTY_FIFTHS.get()).fsub_m(THREE_TENTHS_871358.get())).fsubr(X87::one());
            if !z0().fcom(f).test_any(0x41) {
                f = z0();
            }
            control = f.fmul_m(control).to_f32();
        }
    }
    if is_player {
        let p = pow(0.89, TIME_STEP.get());
        wr::<f32>(
            ride,
            0x18,
            X87::one()
                .fsub(p)
                .fmul_m(control)
                .fadd(p.fmul_m(rf(ride, 0x18)))
                .to_f32(),
        );
    } else {
        ride_anim_data.anim_lean_fwd().write(0.0);
    }

    let (r14, r18) = (rf(ride, 0x14), rf(ride, 0x18));
    // (pitch weight, lean weight) before the blend.
    let (wp, wl) = if !x(r14).fabs().fcom(x(FOURTEEN_TWENTY_FIFTHS.get())).test_any(0x41) || !is_player {
        (z0(), X87::one())
    } else if !x(r18).fabs().fcom(x(FOURTEEN_TWENTY_FIFTHS.get())).test_any(0x41) {
        (X87::one(), z0())
    } else {
        let b = x(r18);
        let len = x(r14).fmul_m(r14).fadd(b.fmul(b)).fsqrt();
        if len.fcom(x(0.01)).test_any(0x41) {
            (b.fabs(), x(r14).fabs())
        } else {
            let inv = X87::one().fdiv(len).to_f32();
            (b.fmul_m(inv).fabs(), x(inv).fmul_m(r14).fabs())
        }
    };
    let pitch_amount = wp.fmul_m(blend).to_f32();
    let lean_amount = wl.fmul_m(blend).to_f32();
    if is_player {
        if a_c7.is_null() {
            a_c7 = add_animation(clump(), group(), 0xC7);
        }
        if a_c6.is_null() {
            a_c6 = add_animation(clump(), group(), 0xC6);
        }
        set_pair(a_c7, a_c6, rf(ride, 0x18), pitch_amount);
    }
    let a_c4 = if a_c4.is_null() {
        add_animation(clump(), group(), 0xC4)
    } else {
        a_c4
    };
    let a_c5 = if a_c5.is_null() {
        add_animation(clump(), group(), 0xC5)
    } else {
        a_c5
    };
    set_pair(a_c5, a_c4, rf(ride, 0x14), lean_amount);

    if !jne(fwd, 0.3, 0x41) {
        let q = GPtr::<u8>::from(ped.bones().at(2).get().key_frame().read());
        for (site, axis) in [(0x6B_7EDD_u32, 0x8D232C_u32), (0x6B_7F28, 0x8D2338)] {
            let hi = x(SIX_871338.get()).fmul_m(fwd);
            let hi_f = hi.to_f32();
            let lo = hi.fchs().to_f32();
            let r = xi(rand_at(site)).fmul_m(ONE_OVER_32767.get());
            let angle = x(hi_f).fsub_m(lo).fmul(r).fadd_m(lo).to_f32();
            rt_quat_rotate(q, GPtr::from_addr(axis as usize), f32::from_bits(angle.to_bits()), 2);
        }
        ped.ped_flags2().update(|f| f | PedFlags2::UPDATE_MATRICES_REQUIRED);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_BIKE_PROCESS_RIDER_ANIMS];
