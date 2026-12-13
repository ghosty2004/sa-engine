//! The tow link forces, `CVehicle::UpdateTrailerLink`
//! (0x6DFC50) and `CVehicle::UpdateTractorLink` (0x6E0050). Ported from the 1.0 US bytes; gta-reversed's shared
//! `UpdateVehicleLinkImpl` is a reading aid only (it multiplies by `max(1, timeStep)` where the bytes divide, and
//! its trailer path breaks the link in cases the bytes merely return from).

use sa_core::rdata::ONE;
use sa_core::views::MatrixLink;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::Automobile;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::bindings::{cross_product, vector_dot_product, vector_normalise};
use sa_core::field::{gf, ptr_of as vp};
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::fpu::{le_or_nan, lt};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::entity_pos;

use crate::common::{f32_of, rd, x};
use crate::mvpd_v1::read_vec;

use sa_world::bindings::apply_force;
use sa_world::bindings::max_f;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::physical_get_speed as get_speed;
use sa_world::bindings::vector_div;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::vector_mul_scalar;
use sa_world::bindings::vector_scale;
use sa_world::bindings::vector_sub_assign;
use sa_math::fpu::{ftol32, ge_or_nan, xi};
use sa_pop::bindings::{fabsf, get_car_gun_up_down};
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::{find_objects_in_range, get_pad_from_player};
use sa_core::rdata::ZERO;
use sa_core::rdata::TEN;
use sa_core::rdata::SEVEN_TENTHS;
use sa_core::rdata::MINUS_THREE_TENTHS;
use sa_core::rdata::HALF_AT_871094;
use sa_core::rdata::ONE_AT_871098;
use sa_core::rdata::ONE_AT_871DF0;
use sa_core::rdata::THREE_TENTHS_AT_871DF4;
use sa_core::rdata::HALF_AT_871DF8;
use sa_core::rdata::ONE_TENTH_AT_871DFC;
use crate::globals::HOIST_DOWN_LIMIT;
use crate::globals::HOIST_UP_LIMIT;

orig! {
    fn v_get_tow_hitch_pos(v: GPtr<u8>, out: GPtr<u8>, b: u32, other: GPtr<u8>) -> u8 = thiscall vslot 0xEC => unported;
    fn v_get_tow_bar_pos(v: GPtr<u8>, out: GPtr<u8>, b: u32, other: GPtr<u8>) -> u8 = thiscall vslot 0xF0 => unported;
    fn v_set_tow_link(v: GPtr<u8>, other: GPtr<u8>, b: u32) -> u8 = thiscall vslot 0xF4 => unported;
    fn v_break_tow_link(v: GPtr<u8>) -> u8 = thiscall vslot 0xF8 => unported;
}

const TIME_STEP: usize = 0xB7_CB5C;
const K_DOWN_SPEED: usize = 0x87_1090;
const K_UP_SPEED: usize = 0x87_108C;

fn sub3(a: CVector, b: CVector) -> CVector {
    CVector::new(f32_of(x(a.x).fsub_m(b.x)), f32_of(x(a.y).fsub_m(b.y)), f32_of(x(a.z).fsub_m(b.z)))
}

fn speed_at(e: GPtr<u8>, point: CVector) -> CVector {
    let mut out = CVector::default();
    read_vec(get_speed(e, GPtr::from_raw(&mut out), point).cast())
}

fn hoist_up(v: GPtr<u8>) -> bool {
    let vehicle = Vehicle::from(v);
    let m = vehicle.model_index().read();
    (m == 0x20D || m == 0x213) && i32::from(rd::<u16>(v, 0x86C)) > i32::from(HOIST_DOWN_LIMIT.get()) - 0x64
}

/// `sd = (k * d) / max(1.0, timeStep)` through the temporaries the bytes use (`d` is overwritten
/// with the result).
fn dist_speed(d: &mut CVector, k: f32) -> CVector {
    let m = f32_of(max_f(1.0, gf(TIME_STEP)));
    let mut tmp = CVector::default();
    let t = vector_scale(vp(&mut tmp), k, vp(d));
    read_vec(vector_div(vp(d), t, m))
}

fn drop_up_component(v: GPtr<u8>, sd: &mut CVector) {
    let up = rd::<GPtr<u8>>(v, 0x14).byte_add(0x20);
    let dot = f32_of(
        x(sd.z).fmul_m(rd::<f32>(up, 8)).fadd(x(sd.y).fmul_m(rd::<f32>(up, 4))).fadd(x(sd.x).fmul_m(rd::<f32>(up, 0))),
    );
    let mut tmp = CVector::default();
    let t = vector_scale(vp(&mut tmp), dot, up);
    vector_sub_assign(vp(sd), t);
}

fn arm_cross(this: Vehicle, point: CVector, sd: CVector, cross: &mut CVector) -> GPtr<u8> {
    let mut com = CVector::default();
    let c = read_vec(multiply3x3(vp(&mut com), this.matrix().get().ptr(), this.ptr().byte_add(0xA4)));
    let mut n = sd;
    vector_normalise(vp(&mut n).cast());
    let mut r = sub3(point, c);
    cross_product(vp(cross), vp(&mut r), vp(&mut n))
}

/// With `q = |r x n|^2 / turnMass`, in x87 order.
fn link_mass(this: Vehicle, cross_sq: X87) -> X87 {
    let q = cross_sq.fdiv_m(this.turn_mass().read());
    let inv = x(1.0).fdiv_m(this.mass().read());
    q.fadd(inv).fdivr_m(ONE.get())
}

/// A tow truck / tractor with its hoist up returns without a force. Else, with both ends relative
/// to their vehicles, `sd = towing.GetSpeed(bar) - GetSpeed(hitch)`, replaced with `(0.3 * d) /
/// max(1, timeStep)` for `!applyFull && applyDist`, its up component dropped for a baggage trailer,
/// and `ApplyForce(sd * m, hitch, true)` with `m = 1 / (1 / mass + |r x n|^2 / turnMass)` stored as
/// an f32.
#[hook(addr = 0x6DFC50, conv = thiscall, name = "CVehicle::UpdateTrailerLink", this = "CVehicle",
       expect = "83 EC 70 53 56 8B F1 90 E9", route = "L2", hazards = "none",
       note = "entry chunk 0x406886 (`mov ecx, [esi+0x4C4]`)")]
#[allow(clippy::too_many_lines)]
pub fn update_trailer_link(this: Vehicle, apply_full: u32, apply_dist: u32) {
    let towing: Vehicle = this.towing_vehicle().get();
    let mut bar = CVector::default();
    let mut hitch = CVector::default();
    let st = this.info().status().get();
    if towing.is_null()
        || (st != 10 && st != 11)
        || v_get_tow_hitch_pos(this.into(), vp(&mut hitch), 1, towing.into()) == 0
        || v_get_tow_bar_pos(GPtr::<u8>::from(this.towing_vehicle().read()), vp(&mut bar), 1, this.into()) == 0
    {
        v_break_tow_link(this.into());
        return;
    }
    let mut d = CVector::new(f32_of(x(bar.x).fsub_m(hitch.x)), f32_of(x(bar.y).fsub_m(hitch.y)), 0.0);
    let dz = x(bar.z).fsub_m(hitch.z);
    d.z = f32_of(dz);
    let sq = f32_of(dz.fmul_m(d.z).fadd(x(d.y).fmul_m(d.y)).fadd(x(d.x).fmul_m(d.x)));
    let ts = gf(TIME_STEP);
    let seven = SEVEN_TENTHS.get();
    let t = if le_or_nan(x(ts), x(seven)) { x(seven) } else { x(ts) };
    // fld 1.0; fmul st(2); fcompp against the root: `test ah, 5; jnp` breaks when 1.0 * t < |d|
    if lt(x(ONE_AT_871DF0.get()).fmul(t), x(sq).fsqrt()) {
        v_break_tow_link(this.into());
        return;
    }
    let tw: Vehicle = this.towing_vehicle().get();
    let tm = GPtr::<u8>::from(tw.matrix().read());
    let m: MatrixLink = this.matrix().get();
    let fwd = x(rd::<f32>(tm, 0x18))
        .fmul_m(m.forward().z().read())
        .fadd(x(rd::<f32>(tm, 0x14)).fmul_m(m.forward().y().read()))
        .fadd(x(rd::<f32>(tm, 0x10)).fmul_m(m.forward().x().read()));
    if lt(fwd, x(MINUS_THREE_TENTHS.get())) || lt(vector_dot_product(tm.byte_add(0x20), m.ptr().byte_add(0x20)), x(0.0)) {
        v_break_tow_link(this.into());
        return;
    }
    if hoist_up(tw.into()) {
        return;
    }
    vector_sub_assign(vp(&mut hitch), entity_pos(this.into()));
    vector_sub_assign(vp(&mut bar), entity_pos(tw.into()));
    let s1 = speed_at(this.into(), hitch);
    let s2 = speed_at(GPtr::<u8>::from(this.towing_vehicle().read()), bar);
    let mut sd = sub3(s2, s1);
    if apply_full as u8 == 0 && apply_dist as u8 != 0 {
        sd = dist_speed(&mut d, THREE_TENTHS_AT_871DF4.get());
    }
    if (this.sub_kind().read().into_raw() as u32) == 0xB && crate::vehicle2::field_9ec_is_minus_1000(this) != 0 {
        drop_up_component(this.into(), &mut sd);
    }
    let mut cross = CVector::default();
    let c = arm_cross(this, hitch, sd, &mut cross);
    let k = f32_of(link_mass(this, vector_magnitude_sqr(c)));
    let mut out = CVector::default();
    let f = read_vec(vector_mul_scalar(vp(&mut out), vp(&mut sd), k));
    apply_force(this.into(), f, hitch, 1);
}

/// Else, with `d = hitch - bar` and both ends relative to their vehicles, `sd =
/// towed.GetSpeed(hitch) - GetSpeed(bar)`; unless `applyFull` it is scaled by `(1 - mass / (towed
/// mass + mass)) * 0.5` and, with `applyDist`, replaced with `(0.1 * d) / max(1, timeStep)`; a
/// baggage trailer's up component is dropped; `ApplyForce(sd * m, bar, true)` with `m = 1 / (1 /
/// mass + |r x n|^2 / turnMass)` kept in x87 (the squared magnitude summed x, y, z inline), and
/// `m_nFakePhysics` (+0xB8) = 0.
#[hook(addr = 0x6E0050, conv = thiscall, name = "CVehicle::UpdateTractorLink", this = "CVehicle",
       expect = "83 EC 6C 56 8B F1", route = "L2", hazards = "none")]
pub fn update_tractor_link(this: Vehicle, apply_full: u32, apply_dist: u32) {
    let towed: Vehicle = this.vehicle_being_towed().get();
    if towed.is_null() {
        return;
    }
    let mut bar = CVector::default();
    let mut hitch = CVector::default();
    if v_get_tow_hitch_pos(towed.into(), vp(&mut hitch), 1, this.into()) == 0
        || v_get_tow_bar_pos(this.into(), vp(&mut bar), 1, GPtr::<u8>::from(this.vehicle_being_towed().read())) == 0
    {
        return;
    }
    let mut d = sub3(hitch, bar);
    if hoist_up(this.into()) {
        return;
    }
    let tw: Vehicle = this.vehicle_being_towed().get();
    hitch = sub3(hitch, read_vec(entity_pos(tw.into())));
    bar = sub3(bar, read_vec(entity_pos(this.into())));
    let s1 = speed_at(tw.into(), hitch);
    let s2 = speed_at(this.into(), bar);
    let mut sd = sub3(s1, s2);
    if apply_full as u8 == 0 {
        let k = x(this.vehicle_being_towed().get().mass().read())
            .fadd_m(this.mass().read())
            .fdivr_m(this.mass().read())
            .fsubr_m(ONE.get())
            .fmul_m(HALF_AT_871DF8.get());
        sd = CVector::new(f32_of(x(sd.x).fmul(k)), f32_of(x(sd.y).fmul(k)), f32_of(x(sd.z).fmul(k)));
        if apply_dist as u8 != 0 {
            sd = dist_speed(&mut d, ONE_TENTH_AT_871DFC.get());
        }
    }
    let tw: Vehicle = this.vehicle_being_towed().get();
    if (tw.sub_kind().read().into_raw() as u32) == 0xB && rd::<u32>(tw.into(), 0x9EC) == 0xC47A_0000 {
        drop_up_component(tw.into(), &mut sd);
    }
    let mut cross = CVector::default();
    let c = read_vec(arm_cross(this, bar, sd, &mut cross));
    let (cx, cy, cz) = (x(c.x), x(c.y), x(c.z));
    let k = link_mass(this, cx.fmul(cx).fadd(cy.fmul(cy)).fadd(cz.fmul(cz)));
    let f = CVector::new(f32_of(x(sd.x).fmul(k)), f32_of(x(sd.y).fmul(k)), f32_of(x(sd.z).fmul(k)));
    apply_force(this.into(), f, bar, 1);
    this.fake_physics().write(0);
}

#[hook]
impl Automobile {
    /// This module's registrations.
    #[hook(addr = 0x6A40F0, conv = thiscall, name = "CAutomobile::TowTruckControl", this = "CAutomobile",
           expect = "83 EC 6C 56 8B F1", route = "L2", hazards = "none",
           note = "the tow link of the hitched vehicle")]
    pub fn tow_truck_control(self) {
        if self.info().status().get() != 0 {
            return;
        }
        let driver: Ped = self.driver().get();
        if driver.is_null() || ped_is_player(driver.into()) == 0 {
            return;
        }
        let pad = get_pad_from_player(GPtr::<u8>::from(self.driver().read()));
        if pad.is_null() {
            return;
        }
        let ud = || xi(i32::from(get_car_gun_up_down(pad)));
        if !le_or_nan(ud().fabs(), x(TEN.get())) {
            let ts = gf(TIME_STEP);
            let step = |k: usize| ftol32(ud().fmul_m(gf(k)).fmul_m(ts)) as i16 as i32;
            let angle = || i32::from(self.misc_component_angle().read());
            if !le_or_nan(ud(), x(ZERO.get())) {
                let floor = if self.vehicle_being_towed().is_some() { i32::from(HOIST_UP_LIMIT.get()) } else { 0 };
                let a = if floor > angle() - step(K_DOWN_SPEED) { floor } else { angle() - step(K_DOWN_SPEED) };
                self.misc_component_angle().write(a as u16);
            } else if self.misc_component_angle().read() < HOIST_DOWN_LIMIT.get() {
                let limit = i32::from(HOIST_DOWN_LIMIT.get());
                let a = if limit < angle() - step(K_UP_SPEED) { limit } else { angle() - step(K_UP_SPEED) };
                self.misc_component_angle().write(a as u16);
            }
        }
        if self.misc_component_angle().read() != HOIST_DOWN_LIMIT.get() || self.vehicle_being_towed().is_some() {
            return;
        }
        let mut bar = CVector::default();
        let mut hitch = CVector::default();
        if v_get_tow_bar_pos(self.into(), vp(&mut bar), 0, self.into()) == 0 {
            return;
        }
        let mut count: i16 = 0;
        let mut list = [0u32; 16];
        find_objects_in_range(
            vp(&mut bar),
            10.0,
            1,
            GPtr::from_raw(&mut count as *mut i16).cast(),
            16,
            GPtr::from_raw(list.as_mut_ptr()).cast(),
            0,
            1,
            0,
            0,
            0,
        );
        let mut i: i16 = 0;
        while i < count {
            let c: GPtr<u8> = GPtr::from_addr(list[i as usize] as usize);
            i = i.wrapping_add(1);
            if c == self.ptr() || v_get_tow_hitch_pos(c, vp(&mut hitch), 1, self.into()) == 0 || rd::<u8>(c, 0x428) & 8 != 0 {
                continue;
            }
            let dx = x(hitch.x).fsub_m(bar.x);
            let dy = x(hitch.y).fsub_m(bar.y);
            let dz = f32_of(x(hitch.z).fsub_m(bar.z));
            if ge_or_nan(dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt(), x(HALF_AT_871094.get())) {
                continue;
            }
            if !ge_or_nan(X87::from_f64_exact(fabsf(dz)), x(ONE_AT_871098.get())) {
                v_set_tow_link(c, self.into(), 0);
                self.misc_component_angle().write(self.misc_component_angle().read().wrapping_add(0xFF9C));
                return;
            }
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_UPDATE_TRAILER_LINK, HOOK_UPDATE_TRACTOR_LINK, HOOK_AUTOMOBILE_TOW_TRUCK_CONTROL];
