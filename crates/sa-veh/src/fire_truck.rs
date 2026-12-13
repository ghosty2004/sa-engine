//! `CAutomobile::FireTruckControl(CFire*)` (0x729B60): the water cannon of the
//! fire truck (and the SWAT van, model 0x259) — aimed by the player (camera or pad) or at a fire by the AI crew
//! (crossing scenario, 4000 frames). Ported from the 1.0 US bytes; gta-reversed `Automobile.cpp` as a reading aid.
//!
//! Fields: +0x94C cannon heading (relative to the vehicle), +0x950 cannon pitch, +0x698 the cannon's frame.

use sa_core::views::MatrixLink;
use sa_core::view::View;
use crate::views::Automobile;
use sa_core::abi::HookReg;
use sa_core::field::{gf as fc, rd3f as v3, v3_ptr as ptr};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::fpu::{fabs, ge_or_nan, gt, le_or_nan, lt};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::bindings::get_car_gun_left_right;
use crate::common::{f32_of, g, rand_at, rd, x, xi};
use sa_core::bindings::{find_player_vehicle, frame_get_ltm, get_pad, matrix_mul_vec};
use sa_pop::bindings::get_car_gun_up_down;
use sa_world::bindings::{multiply3x3, multiply3x3_vm, pad_get_car_gun_fired, physical_get_speed};
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::TIME_MS;
use sa_core::rdata::THREE_TENTHS;
use sa_core::rdata::PI;
use sa_core::rdata::TWO_PI;
use sa_core::rdata::THREE_TWENTIETHS;
use sa_core::rdata::ONE_OVER_128;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::MINUS_PI;
use sa_core::rdata::ONE_THOUSANDTH;
use sa_core::rdata::ZERO_POINT_0015332032;
use sa_core::rdata::ZERO_POINT_34906587_AT_872A30;
use sa_core::rdata::MINUS_ZERO_POINT_34906587;
use sa_core::rdata::ZERO_POINT_61086524_AT_872A3C;
use sa_core::rdata::MINUS_ZERO_POINT_17453294;
use sa_core::rdata::ONE_TWENTIETH_AT_872A48;
use sa_core::rdata::ONE_FIFTIETH_AT_872A4C;

orig! {
    fn water_cannons_update_one(id: GPtr<u8>, pos: GPtr<u8>, dir: GPtr<u8>) = cdecl 0x728CB0 => unported;
}

const SWAT_VAN: u16 = 0x259;
const TIME_STEP: usize = 0xB7CB5C;


/// An angle brought within pi of `around` (one 2pi step either way; `a > around + pi` → -2pi, `a <
/// around - pi` → +2pi), as the x87 sequences do it.
fn wrap_near(a: X87, around: f32) -> X87 {
    if gt(a, x(around).fadd_m(PI.get())) {
        a.fsub_m(TWO_PI.get())
    } else if lt(a, x(around).fsub_m(PI.get())) {
        a.fadd_m(TWO_PI.get())
    } else {
        a
    }
}

#[hook]
impl Automobile {
    /// The player's vehicle: with camera mode 0x12 the cannon turns towards the camera's front in
    /// the vehicle's frame (heading `atan2(-x, y)` wrapped within pi of the cannon heading, pitch
    /// `atan2(z, |xy|)` plus 0.384 (SWAT) / 0.262) by at most timestep × 0.05 / 0.02 per frame;
    /// otherwise the pad's car-gun left/right and up/down move it (× timestep × 0.05 / 0.02 / 128).
    /// The heading is wrapped to [-pi, pi], the pitch clamped (SWAT [-0.175, 0.611], else [-0.349,
    /// 0.349]); the cannon fires only while the car-gun button is held.
    #[hook(addr = 0x729B60, conv = thiscall, name = "CAutomobile::FireTruckControl", expect = "83 EC 34 53 56 57",
           this = "CAutomobile", route = "L2", hazards = "x87-transcendental,heap-writes",
           note = "rand site 0x72A1C9; FPATAN / FSIN / FCOS; crossing 4000 (the fire-truck crew)")]
    pub fn fire_truck_control(self, fire: GPtr<u8>) {
        let swat = self.model_index().read() == SWAT_VAN;
        let ts = || fc(TIME_STEP);
        if self == find_player_vehicle(-1, 0) {
            let cam = usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238;
            if g::<u16>(0xB6F1A8 + cam).read() == 0x12 {
                let mut front = v3(GPtr::from_addr(0xB6F32C + cam));
                let mut local = [0f32; 3];
                let r = multiply3x3_vm(ptr(&mut local), ptr(&mut front), GPtr::<u8>::from(self.matrix().read()));
                let v = v3(r);
                let heading = x(v[0]).fchs().fpatan(x(v[1]));
                let flat = x(v[0]).fmul_m(v[0]).fadd(x(v[1]).fmul_m(v[1])).fsqrt();
                let pitch = x(v[2]).fpatan(flat);
                let base = fc(if swat { 0x872A44 } else { 0x872A38 });
                let target_pitch = f32_of(x(base).fadd(pitch));
                let h = wrap_near(heading, self.doom_vertical_rotation().read());
                let d = h.fsub_m(self.doom_vertical_rotation().read());
                let step = f32_of(x(ts()).fmul_m(ONE_TWENTIETH_AT_872A48.get()));
                let nh = if gt(d, x(step)) {
                    x(step).fadd_m(self.doom_vertical_rotation().read())
                } else if !ge_or_nan(d, x(step).fchs()) {
                    x(self.doom_vertical_rotation().read()).fsub_m(step)
                } else {
                    h
                };
                self.doom_vertical_rotation().write(f32_of(nh));
                let d = x(target_pitch).fsub_m(self.doom_horizontal_rotation().read());
                let step = f32_of(x(ts()).fmul_m(ONE_FIFTIETH_AT_872A4C.get()));
                if gt(d, x(step)) {
                    self.doom_horizontal_rotation().write(f32_of(x(step).fadd_m(self.doom_horizontal_rotation().read())));
                } else if !ge_or_nan(d, x(step).fchs()) {
                    self.doom_horizontal_rotation().write(f32_of(x(self.doom_horizontal_rotation().read()).fsub_m(step)));
                } else {
                    self.doom_horizontal_rotation().write(target_pitch);
                }
            } else {
                let lr = get_car_gun_left_right(get_pad(0)) as i16;
                let v = xi(i32::from(lr)).fmul_m(ts()).fmul_m(ONE_TWENTIETH_AT_872A48.get()).fmul_m(ONE_OVER_128.get());
                self.doom_vertical_rotation().write(f32_of(v.fsubr_m(self.doom_vertical_rotation().read())));
                let ud = get_car_gun_up_down(get_pad(0));
                let v = xi(i32::from(ud)).fmul_m(ts()).fmul_m(ONE_FIFTIETH_AT_872A4C.get()).fmul_m(ONE_OVER_128.get());
                self.doom_horizontal_rotation().write(f32_of(v.fadd_m(self.doom_horizontal_rotation().read())));
            }
            let h = self.doom_vertical_rotation().read();
            if !ge_or_nan(x(h), x(MINUS_PI.get())) {
                self.doom_vertical_rotation().write(f32_of(x(h).fadd_m(TWO_PI.get())));
            } else if gt(x(h), x(PI.get())) {
                self.doom_vertical_rotation().write(f32_of(x(self.doom_vertical_rotation().read()).fsub_m(TWO_PI.get())));
            }
            let (lo, hi) = if swat { (MINUS_ZERO_POINT_17453294.get(), ZERO_POINT_61086524_AT_872A3C.get()) } else { (MINUS_ZERO_POINT_34906587.get(), ZERO_POINT_34906587_AT_872A30.get()) };
            if gt(x(lo), x(self.doom_horizontal_rotation().read())) {
                self.doom_horizontal_rotation().write(lo);
            } else if gt(x(self.doom_horizontal_rotation().read()), x(hi)) {
                self.doom_horizontal_rotation().write(hi);
            }
            if pad_get_car_gun_fired(get_pad(0)) == 0 {
                return;
            }
        } else {
            if self.info().status().get() != 3 || fire.is_null() {
                return;
            }
            let m: MatrixLink = self.matrix().get();
            let pos = if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            let a = x(rd::<f32>(fire, 4)).fsub_m(rd::<f32>(pos, 0)).fchs().fpatan(x(rd::<f32>(fire, 8)).fsub_m(rd::<f32>(pos, 4)));
            let vh = if m.is_null() {
                x(self.placement().heading().read())
            } else {
                x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read()))
            };
            let a = if gt(a, x(PI.get()).fadd(vh)) {
                a.fsub_m(TWO_PI.get())
            } else if lt(a, x(PI.get()).fsubr(vh)) {
                a.fadd_m(TWO_PI.get())
            } else {
                a
            };
            let rel = wrap_near(a.fsub(vh), self.doom_vertical_rotation().read());
            let f = f32_of(rel.fsub_m(self.doom_vertical_rotation().read()));
            let step = f32_of(x(ts()).fmul_m(ONE_HUNDREDTH.get()));
            let nh = if lt(fabs(x(f)), x(step)) {
                rel
            } else if le_or_nan(x(f), x(0.0)) {
                x(self.doom_vertical_rotation().read()).fsub_m(step)
            } else {
                x(step).fadd_m(self.doom_vertical_rotation().read())
            };
            self.doom_vertical_rotation().write(f32_of(nh));
            let t = (TIME_MS.get() & 0xFFF) as i32;
            self.doom_horizontal_rotation().write(f32_of(xi(t).fmul_m(ZERO_POINT_0015332032.get()).fsin().fmul_m(THREE_TWENTIETHS.get())));
        }
        let frame = self.car_nodes().at(20).read();
        let mut w = [0f32; 3];
        let src = if frame.is_none() {
            let mut v = [0.0, 1.5, f32::from_bits(0x3FE6_6666)];
            matrix_mul_vec(ptr(&mut w), GPtr::<u8>::from(self.matrix().read()), ptr(&mut v))
        } else {
            frame_get_ltm(frame.into()).byte_add(0x30)
        };
        let mut p = v3(src);
        let (hh, pp) = (self.doom_vertical_rotation().read(), self.doom_horizontal_rotation().read());
        let cp = x(pp).fcos();
        let mut v = [
            f32_of(x(hh).fsin().fmul(cp).fchs()),
            f32_of(x(hh).fcos().fmul(cp)),
            f32_of(x(pp).fsin()),
        ];
        let mut w2 = [0f32; 3];
        let r = multiply3x3(ptr(&mut w2), GPtr::<u8>::from(self.matrix().read()), ptr(&mut v));
        let mut d = v3(r);
        if !frame.is_none() {
            let k = fc(if swat { 0x872A54 } else { 0x872A50 });
            let zk = f32_of(x(d[2]).fmul_m(k));
            p[0] = f32_of(x(d[0]).fmul_m(k).fadd_m(p[0]));
            p[1] = f32_of(x(d[1]).fmul_m(k).fadd_m(p[1]));
            p[2] = f32_of(x(zk).fadd_m(p[2]));
            let m: MatrixLink = self.matrix().get();
            let o = if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            let rel = CVector {
                x: f32_of(x(p[0]).fsub_m(rd::<f32>(o, 0))),
                y: f32_of(x(p[1]).fsub_m(rd::<f32>(o, 4))),
                z: f32_of(x(p[2]).fsub_m(rd::<f32>(o, 8))),
            };
            let mut out = CVector::default();
            let s = physical_get_speed(self.into(), GPtr::from_raw(&mut out), rel).cast::<u8>();
            let s = v3(s);
            let sz = f32_of(x(s[2]).fmul_m(ts()));
            p[0] = f32_of(x(s[0]).fmul_m(ts()).fadd_m(p[0]));
            p[1] = f32_of(x(s[1]).fmul_m(ts()).fadd_m(p[1]));
            p[2] = f32_of(x(sz).fadd_m(p[2]));
        }
        let r = rand_at(0x72A1C9) & 0xF;
        let z = xi(r).fmul_m(ONE_THOUSANDTH.get()).fadd_m(d[2]);
        let s = x(fc(if swat { 0x872A5C } else { 0x872A58 }));
        let dxs = x(d[0]).fmul(s);
        d[1] = f32_of(x(d[1]).fmul(s));
        d[2] = f32_of(z.fmul(s));
        let ms = v3(self.ptr().byte_add(0x44));
        let msz = f32_of(x(ms[2]).fmul_m(THREE_TENTHS.get()));
        d[0] = f32_of(x(ms[0]).fadd(dxs));
        d[1] = f32_of(x(ms[1]).fadd_m(d[1]));
        d[2] = f32_of(x(msz).fadd_m(d[2]));
        water_cannons_update_one(self.into(), ptr(&mut p), ptr(&mut d));
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_FIRE_TRUCK_CONTROL];
