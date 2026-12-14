//! Hydraulics and vehicle generation. Ported from the
//! 1.0 US bytes; gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::rdata::{ONE_870FF8, ONE_TENTH_870FE8, SEVEN_TENTHS_870FE4};
use sa_core::rdata::{HALF, ONE, ONE_OVER_128};
use sa_world::views::{Ped};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, g, model_info, rd, wr, x};

use crate::bindings::get_car_gun_left_right;
use sa_pop::bindings::get_car_gun_up_down;
use sa_stream::bindings::get_wheel_posn;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::audio_add_event;
use sa_world::bindings::get_pad_from_player;
use sa_world::bindings::get_special_col_model;
use sa_world::bindings::max_f;
orig! {
    pub fn horn_just_down(p: GPtr<u8>) -> u8 = thiscall 0x53FF30 => unported;
    fn get_hydraulic_jump(p: GPtr<u8>) -> u8 = thiscall 0x53FF70 => unported;
}

fn hyd(this: Automobile) -> GPtr<u8> {
    let idx = i32::from(this.vehicle_special_col_index().read());
    GPtr::from_addr((0xC1_CB60 + 0x28 * idx) as u32 as usize)
}

use sa_math::fpu::lt;

use sa_math::fpu::gt;
use sa_core::timer::TIME_STEP;
use sa_world::world::gamelogic::GAME_STATE;

#[allow(clippy::too_many_arguments)]
fn hyd_wheel(this: GPtr<u8>, mi: GPtr<u8>, cd: GPtr<u8>, i: isize, factor: f32, scale: f32, base: f32, zk: f32, zb: f32, half: f32, md: f32, old_z: &mut [f32; 4]) -> f32 {
    let automobile = Automobile::from(this);
    let t = f32_of(x(scale).fmul_m(factor).fadd_m(base));
    let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
    old_z[i as usize] = f32_of(x(automobile.suspension_line_length().at(i as usize).read()).fmul_m(automobile.wheels_suspension_compression().at(i as usize).read()).fsubr_m(rd::<f32>(line, 8)));
    let mut wp = [0f32; 3];
    get_wheel_posn(mi, i as i32, GPtr::from_raw(wp.as_mut_ptr()).cast(), 0);
    wp[2] = f32_of(x(zk).fmul_m(factor).fadd_m(zb).fadd_m(wp[2]));
    let u = x(t).fadd_m(half);
    let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
    wr::<f32>(line, 0, wp[0]);
    wr::<f32>(line, 4, wp[1]);
    wr::<f32>(line, 8, wp[2]);
    wp[2] = f32_of(x(wp[2]).fsub(u));
    let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
    let delta = x(wp[2]).fsub_m(rd::<f32>(line, 0x18));
    let md = if lt(x(md).fabs(), delta.fabs()) { f32_of(delta) } else { md };
    wr::<f32>(line, 0x10, wp[0]);
    wr::<f32>(line, 0x14, wp[1]);
    wr::<f32>(line, 0x18, wp[2]);
    automobile.suspension_line_length().at(i as usize).write(f32_of(u));
    automobile.suspension_spring_length().at(i as usize).write(t);
    if lt(x(automobile.wheels_suspension_compression().at(i as usize).read()), x(ONE.get())) {
        let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
        let c = x(rd::<f32>(line, 8)).fsub_m(old_z[i as usize]).fdiv(u);
        automobile.wheels_suspension_compression().at(i as usize).write(f32_of(c));
        if gt(c, x(ONE.get())) {
            automobile.wheels_suspension_compression().at(i as usize).write(1.0);
        }
    }
    md
}

#[allow(clippy::too_many_arguments)]
fn hyd_toggle(this: GPtr<u8>, mi: GPtr<u8>, cd: GPtr<u8>, raise: bool, len: f32, zoff: f32, spring: f32) {
    let automobile = Automobile::from(this);
    let mut old_z = [0f32; 4];
    for i in 0..4isize {
        let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
        let ll = automobile.suspension_line_length().at(i as usize).read();
        let c = automobile.wheels_suspension_compression().at(i as usize).read();
        let p = if raise { x(ll).fmul_m(c) } else { x(c).fmul_m(ll) };
        old_z[i as usize] = f32_of(p.fsubr_m(rd::<f32>(line, 8)));
        let mut wp = [0f32; 3];
        get_wheel_posn(mi, i as i32, GPtr::from_raw(wp.as_mut_ptr()).cast(), 0);
        wp[2] = f32_of(x(zoff).fadd_m(wp[2]));
        let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
        wr::<f32>(line, 0, wp[0]);
        wr::<f32>(line, 4, wp[1]);
        wr::<f32>(line, 8, wp[2]);
        wp[2] = f32_of(x(wp[2]).fsub_m(len));
        let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
        wr::<f32>(line, 0x10, wp[0]);
        wr::<f32>(line, 0x14, wp[1]);
        wr::<f32>(line, 0x18, wp[2]);
        automobile.suspension_spring_length().at(i as usize).write(spring);
        automobile.suspension_line_length().at(i as usize).write(len);
        if lt(x(automobile.wheels_suspension_compression().at(i as usize).read()), x(ONE.get())) {
            let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(32 * i);
            let c = x(rd::<f32>(line, 8)).fsub_m(old_z[i as usize]).fdiv_m(len);
            automobile.wheels_suspension_compression().at(i as usize).write(f32_of(c));
            if gt(c, x(ONE.get())) {
                automobile.wheels_suspension_compression().at(i as usize).write(1.0);
            }
        }
    }
}

#[hook]
impl Automobile {
    /// Only for the player status, or the physics status (3) with +0x4A4 == 2 and a hydraulic slot
    /// (+0x48B >= 0); never with handling flag 0x40000. Otherwise the four wheel factors (1.0; the
    /// slot's stored factors +0x18.. for physics; the gun stick's polar direction `max(0,
    /// ±cos/sin(atan2(lr, ud) - pi/4)) * |stick| * 1.5/128` for the player unless hydraulic jump)
    /// drive the lines between the two states (raised: +0x86C counts to 504; lowered: all-zero
    /// factors reload the normal limits, a non-zero factor while 0 zeroes them and sets 60),
    /// tracking the largest end delta; its ratio to the extension range decides the sounds (0x6D /
    /// 0x6B) and whether the compressions are rescaled (`(c - t) / (1 - t)` into +0x7E4..). The
    /// slot's factors are cleared at the end.
    #[hook(addr = 0x6A07A0, conv = thiscall, name = "CAutomobile::HydraulicControl", this = "CAutomobile", expect = "83 EC 60 55 8B E9",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           recs = "driving",
           note = "fpatan/fsin/fcos/fsqrt on the gun stick; writes the special col model's lines (heap) and the hydraulic data table 0xC1CB60")]
    pub fn hydraulic_control(self) {
        let mi = model_info(i32::from(self.model_index().read() as i16));
        let half = f32_of(x(rd::<f32>(mi, 0x40)).fmul_m(HALF.get()));
        let status = self.info().status().get();
        if status != 0 && (status != 3 || self.created_by().read() != 2 || self.vehicle_special_col_index().read() < 0) {
            return;
        }
        if (self.handling_flags_int_value().read() as u32) & 0x4_0000 != 0 {
            return;
        }
        let mut player = GPtr::<u8>::NULL;
        if status == 0 {
            let d: Ped = self.driver().get();
            if !d.is_null() && ped_is_player(d.into()) != 0 {
                player = GPtr::<u8>::from(self.driver().read());
            }
            if GAME_STATE.get() != 0 {
                return;
            }
        }
        if get_special_col_model(self.into()) == 0 {
            return;
        }
        let slot = i32::from(self.vehicle_special_col_index().read());
        let cd = g::<GPtr<u8>>((0xC1_CCA4 + 0x30 * slot) as u32 as usize).read();
        let h = hyd(self);
        let (mut a, mut b, mut c, mut d, e, low);
        if !lt(x(rd::<f32>(h, 8)), x(100.0)) {
            let mut lowest = 0f32;
            let n = i32::from(rd::<i16>(cd, 0));
            let spheres = rd::<GPtr<u8>>(cd, 8);
            for j in 0..n.max(0) as isize {
                let s = spheres.byte_add(0x14 * j);
                let v = x(rd::<f32>(s, 8)).fsub_m(rd::<f32>(s, 0xC));
                if lt(v, x(lowest)) {
                    lowest = f32_of(v);
                }
            }
            let mut wp = [0f32; 3];
            get_wheel_posn(mi, 0, GPtr::from_raw(wp.as_mut_ptr()).cast(), 0);
            let t = x(lowest).fsub_m(wp[2]);
            let hd = Vehicle::from(self).handling_data().read();
            b = rd::<f32>(hd, 0xBC);
            let geom = (self.handling_flags_int_value().read() as u32) & 0x1_0000 != 0;
            let r = x(rd::<f32>(hd, 0xB8)).fsub_m(b);
            d = f32_of(if geom { r.fmul_m(1.5) } else { r.fmul_m(ONE_870FF8.get()) });
            a = f32_of(x(d).fadd_m(b));
            wr::<f32>(h, 0, a);
            wr::<f32>(h, 4, b);
            let k = if (self.handling_flags_int_value().read() as u32) & 0x1_0000 != 0 { 0.4 } else { 0.2 };
            c = f32_of(x(a).fsub_m(k));
            let lowx = x(b).fsub_m(k);
            low = f32_of(lowx);
            let tt = x(0.0).fadd(t);
            if lt(x(c), tt) {
                c = f32_of(tt);
            }
            e = f32_of(x(c).fsub(lowx));
            wr::<f32>(h, 8, c);
            wr::<f32>(h, 0xC, f32_of(lowx));
            let q = x(ONE.get()).fsub_m(SEVEN_TENTHS_870FE4.get()).fmul_m(d).fmul_m(HALF.get());
            wr::<f32>(h, 0x10, f32_of(x(a).fsub(q)));
            wr::<f32>(h, 0x14, f32_of(q.fadd_m(b)));
            let m = t.fadd_m(half).fsub_m(ONE_TENTH_870FE8.get());
            if lt(m, x(rd::<f32>(h, 0x14))) {
                let dl = m.fsubr_m(rd::<f32>(h, 0x14));
                wr::<f32>(h, 0x10, f32_of(x(rd::<f32>(h, 0x10)).fsub(dl)));
                wr::<f32>(h, 0x14, f32_of(x(rd::<f32>(h, 0x14)).fsub(dl)));
            }
        } else {
            a = rd::<f32>(h, 0);
            b = rd::<f32>(h, 4);
            d = f32_of(x(a).fsub_m(b));
            c = rd::<f32>(h, 8);
            low = rd::<f32>(h, 0xC);
            e = f32_of(x(c).fsub_m(low));
        }
        let mut sound = false;
        let cx = self.misc_component_angle().read();
        if cx < 0x14
            && gt(x(self.prev_speed().read()), x(f32::from_bits(0x3CA3_D70A)))
            && x(self.gas_pedal().read()).fcom(x(0.0)).test_parity(0x44)
        {
            if cx == 0 {
                self.misc_component_angle().write(0x14);
                audio_add_event(self.ptr().byte_add(0x138), 0x6E, 0.0);
                sound = true;
            } else {
                self.misc_component_angle().write(cx + 1);
            }
        } else if cx > 0 && cx < 0x3D && lt(x(self.prev_speed().read()), x(f32::from_bits(0x3C23_D70A))) {
            self.misc_component_angle().write(cx - 1);
            if cx - 1 == 0 {
                audio_add_event(self.ptr().byte_add(0x138), 0x6F, 0.0);
            }
        }
        let audio = self.ptr().byte_add(0x138);
        if !player.is_null() && horn_just_down(get_pad_from_player(player)) != 0 {
            let ncx: u16 = if self.misc_component_angle().read() < 0x1F4 { 0x1F4 } else { 0x3C };
            self.misc_component_angle().write(ncx);
            if ncx >= 0x1F4 {
                let len = f32_of(x(e).fadd_m(half));
                hyd_toggle(self.into(), mi, cd, true, len, c, e);
                audio_add_event(audio, 0x6D, 0.0);
                rescale(self.into());
            } else {
                let len = f32_of(x(d).fadd_m(half));
                hyd_toggle(self.into(), mi, cd, false, len, a, d);
                audio_add_event(audio, 0x6B, 0.0);
                if sound {
                    rescale(self.into());
                }
            }
            clear_factors(self.into());
            return;
        }
        let mut f = [1.0f32; 4];
        let mut md = 0f32;
        if self.info().status().get() == 3 {
            for (k, v) in f.iter_mut().enumerate() {
                *v = rd::<f32>(h, 0x18 + 4 * k as isize);
            }
        } else if !player.is_null() && get_hydraulic_jump(get_pad_from_player(player)) == 0 {
            let lr = f32_of(X87::from_i32(i32::from(get_car_gun_left_right(get_pad_from_player(player)) as u16 as i16)));
            let ud = X87::from_i32(i32::from((get_car_gun_up_down(get_pad_from_player(player)) as u32) as u16 as i16));
            let mag = ud.fmul(ud).fadd(x(lr).fmul_m(lr)).fsqrt().fmul_m(1.5).fmul_m(ONE_OVER_128.get());
            let ang = x(lr).fpatan(ud).fadd_m(g::<f32>(0x8D_31BC).read());
            let cosv = f32_of(ang.fcos().fmul(mag));
            let sinv = f32_of(ang.fsin().fmul(mag));
            f[0] = f32_of(X87::from_f64_exact(max_f(0.0, f32_of(x(cosv).fchs())).to_f64()));
            f[1] = f32_of(X87::from_f64_exact(max_f(0.0, f32_of(x(sinv).fchs())).to_f64()));
            f[2] = f32_of(X87::from_f64_exact(max_f(0.0, sinv).to_f64()));
            f[3] = f32_of(X87::from_f64_exact(max_f(0.0, cosv).to_f64()));
        }
        let mut old_z = [0f32; 4];
        let cx = self.misc_component_angle().read();
        if cx >= 0x1F4 {
            if cx < 0x1F8 {
                self.misc_component_angle().write(cx + 1);
            }
            let r = f32_of(x(d).fsub_m(e));
            let ac = f32_of(x(a).fsub_m(c));
            for i in 0..4isize {
                let k = i as usize;
                if gt(x(f[k]), x(ONE.get())) {
                    f[k] = 1.0;
                }
                md = hyd_wheel(self.into(), mi, cd, i, f[k], r, e, ac, c, half, md, &mut old_z);
            }
        } else {
            if f.iter().all(|v| !x(*v).fcom(x(0.0)).test_parity(0x44)) {
                if cx == 0 {
                    a = rd::<f32>(h, 0x10);
                    b = rd::<f32>(h, 0x14);
                    d = f32_of(x(a).fsub_m(b));
                }
            } else {
                if cx == 0 {
                    f = [0.0; 4];
                }
                self.misc_component_angle().write(0x3C);
            }
            let r2 = f32_of(x(e).fsub_m(d));
            let ca = f32_of(x(c).fsub_m(a));
            for i in 0..4isize {
                let k = i as usize;
                if gt(x(f[k]), x(ONE.get())) {
                    f[k] = 1.0;
                }
                md = hyd_wheel(self.into(), mi, cd, i, f[k], r2, d, ca, a, half, md, &mut old_z);
            }
        }
        let span = x(low).fsub_m(b);
        let span_m = f32_of(span);
        if span.fcom(x(0.0)).test_parity(0x44) && gt(x(md).fdiv_m(span_m).fabs(), X87::from_f64_exact(0.01)) {
            let mut v = x(span_m).fadd_m(md).fmul_m(HALF.get()).fdiv_m(span_m);
            if lt(v, x(0.0)) {
                v = x(0.0);
                sound = true;
            } else if gt(v, x(ONE.get())) {
                v = x(ONE.get());
                sound = true;
            } else if lt(v, x(0.4)) || gt(v, x(0.6)) {
                sound = true;
            }
            let ts = TIME_STEP.get();
            let lo = x(ts).fmul_m(g::<f32>(0x8D_31B8).read()).fsubr_m(HALF.get());
            if lt(v, lo) {
                audio_add_event(audio, 0x6B, 0.0);
            } else {
                let hi = x(ts).fmul_m(g::<f32>(0x8D_31B4).read()).fadd_m(HALF.get());
                if gt(v, hi) {
                    audio_add_event(audio, 0x6D, 0.0);
                } else {
                    let hi2 = x(ts).fmul_m(g::<f32>(0x8D_31B0).read()).fadd_m(HALF.get());
                    if gt(v, hi2) {
                        audio_add_event(audio, 0x6B, 0.0);
                    }
                }
            }
        }
        if sound {
            rescale(self.into());
        }
        clear_factors(self.into());
    }
}

fn rescale(this: GPtr<u8>) {
    let automobile = Automobile::from(this);
    for i in 0..4isize {
        let t = x(automobile.suspension_spring_length().at(i as usize).read()).fdiv_m(automobile.suspension_line_length().at(i as usize).read()).fsubr_m(ONE.get());
        let v = x(automobile.wheels_suspension_compression().at(i as usize).read()).fsub(t).fdiv(x(ONE.get()).fsub(t));
        automobile.wheels_suspension_compression_prev().at(i as usize).write(f32_of(v));
    }
}

fn clear_factors(this: GPtr<u8>) {
    for k in 0..4isize {
        wr::<u32>(hyd(this.into()), 0x18 + 4 * k, 0);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_HYDRAULIC_CONTROL];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
