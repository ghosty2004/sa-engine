//! Vehicle functions on the MVP call path. Ported from
//! the 1.0 US bytes; gta-reversed and docs/re/specs/VEH as reading aids. Where they differ, the bytes
//! win.

use crate::views::HandlingData;
use sa_world::views::HandlingFlags;
use crate::rdata::{FOUR_AND_A_HALF, ONE_HUNDRED_NINETY_FIVE, TWO_HUNDRED_TEN, ZERO_POINT_6667};
use sa_core::rdata::{FIVE, FOUR, HALF, MINUS_ONE, ONE, ONE_HUNDRED_FIFTY, ONE_HUNDRED_NINETY, ONE_OVER_150, THREE, TWO_HUNDRED_FIFTY_FIVE, ZERO, ONE_TENTH, THREE_TENTHS, TWO_FIFTHS};
use sa_core::views::MatrixLink;
use sa_world::views::VehicleRenderLightsFlags;
use sa_core::view::View;
use crate::views::Automobile;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, g, rd, x, xi};

use crate::bindings::vehicle_render;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::register_corona;
use sa_core::bindings::vector_normalise_and_mag as normalise_and_mag;

use sa_math::fpu::gt;

use sa_math::fpu::lt;
use sa_core::views::Matrix;
use crate::globals::FRONT_SIZE_ROT_MULT;

const VEL: usize = 0xC1CB40;
const MULT: usize = 0xC1CB3C;
const LAST: usize = 0xC1CB38;

/// Gear change loop: above the gear's change-up velocity the gear goes up (from 0 only with gas >
/// 0), below its change-down velocity down (not from 0; from 1 only with gas < 0); after a change
/// the original zeroes its inertia2, wheels and cheat argument slots and its EBP copy of inertia1,
/// re-checks the reverse limit and loops. The gear factor (x87): 1 gear -> 1; gear 0 -> 4.5; else
/// `(1 - (g-1)/(n-1))² * (5|4|3 by +0x4C bits 0/1) + 1`; cheat 1 -> multiplier [0x8D3480] (else 1.0
/// in 0xC1CB3C), cheat 2 -> the "1.0" factor becomes [0x8D3484].
#[hook(addr = 0x6D05E0, conv = thiscall, name = "cTransmission::CalculateDriveAcceleration", this = "cTransmission", expect = "8B 44 24 10 8B 10 89 15 40 CB C1 00",
       route = "L2", hazards = "none",
       note = "the original reuses its own argument slots as locals (cheat slot gets 1.0f, wheels/inertia2 zeroed after a gear change); the port uses locals")]
#[allow(clippy::too_many_arguments)]
pub fn calculate_drive_acceleration(this: Transmission,
    gas: GPtr<f32>,
    gear: GPtr<u8>,
    _gear_change_count: GPtr<f32>,
    velocity: GPtr<f32>,
    inertia1: GPtr<f32>,
    inertia2: GPtr<f32>,
    wheels: u8,
    cheat: u8) -> X87 {
    let vel = || x(g::<f32>(VEL).read());
    g::<u32>(VEL).write(velocity.cast::<u32>().read());
    if lt(vel(), x(this.max_reverse_velocity().read())) {
        return x(ZERO.get());
    }
    let (mut i1, mut i2, mut wheels, mut cheat) = (inertia1, inertia2, wheels, cheat);
    loop {
        if gt(vel(), x(this.max_velocity().read())) {
            return x(ZERO.get());
        }
        this.velocity().write(f32::from_bits(g::<u32>(VEL).read()));
        let mut dl = gear.read();
        let e = this.ptr().byte_add(isize::from(dl) * 0xC);
        if gt(vel(), x(rd::<f32>(e, 4))) {
            if dl == 0 && !gt(x(gas.read()), x(ZERO.get())) {
                break;
            }
            dl = dl.wrapping_add(1);
        } else {
            if !lt(vel(), x(rd::<f32>(e, 8))) || dl == 0 {
                break;
            }
            if dl == 1 && !lt(x(gas.read()), x(ZERO.get())) {
                break;
            }
            dl -= 1;
        }
        gear.write(dl);
        i1 = GPtr::NULL;
        cheat = 0;
        wheels = 0;
        i2 = GPtr::NULL;
        if lt(vel(), x(this.max_reverse_velocity().read())) {
            return x(ZERO.get());
        }
    }
    let n = this.number_of_gears().read();
    let (mut a, b);
    if n == 1 {
        b = x(ONE.get());
        a = x(ONE.get());
    } else if gear.read() < 1 {
        b = x(FOUR_AND_A_HALF.get());
        a = x(ONE.get());
    } else {
        let t = xi(i32::from(gear.read())).fsub_m(ONE.get()).fdiv(xi(i32::from(n)).fsub_m(ONE.get())).fsubr_m(ONE.get());
        let t = t.fmul(t);
        let flags = this.handling_flags().read();
        let t = if flags & 1 != 0 {
            t.fmul_m(FIVE.get())
        } else if flags & 2 != 0 {
            t.fmul_m(FOUR.get())
        } else {
            t.fmul_m(THREE.get())
        };
        b = t.fadd_m(ONE.get());
        a = x(ONE.get());
    }
    g::<f32>(MULT).write(1.0);
    if cheat == 1 {
        g::<u32>(MULT).write(g::<u32>(0x8D3480).read());
    } else if cheat == 2 {
        a = x(g::<f32>(0x8D3484).read());
    }
    let k = x(g::<f32>(MULT).read()).fmul_m(this.engine_acceleration().read());
    let mut acc = b
        .fmul(k)
        .fmul(a)
        .fmul_m(TWO_FIFTHS.get())
        .fmul_m(gas.read())
        .fmul_m(TIME_STEP.get());
    g::<f32>(LAST).write(f32_of(acc));
    if !i1.is_null() && !i2.is_null() {
        if wheels == 0 {
            let mut t = x(gas.read())
                .fabs()
                .fdiv_m(this.engine_inertia().read())
                .fmul_m(TIME_STEP.get())
                .fmul_m(g::<f32>(0x8D3478).read())
                .fadd_m(i1.read());
            if lt(x(ONE.get()), t) {
                t = x(ONE.get());
            }
            i1.write(f32_of(t));
            i2.write(f32::from_bits(0x3DCC_CCCD));
        } else {
            let g0 = gear.read();
            let (num, den) = if g0 <= 1 {
                let u = xi(i32::from(n))
                    .fdivr_m(this.max_velocity().read())
                    .fmul(x(ONE.get()).fsub_m(ZERO_POINT_6667.get()));
                if g0 == 0 {
                    (u.fsub(vel()), u.fsub_m(this.gears().at(0).change_down_velocity().read()))
                } else {
                    (vel().fadd(u), u.fadd_m(this.gears().at(1).change_up_velocity().read()))
                }
            } else {
                let e = this.ptr().byte_add(isize::from(g0) * 0xC);
                (vel().fsub_m(rd::<f32>(e, 8)), x(rd::<f32>(e, 4)).fsub_m(rd::<f32>(e, 8)))
            };
            let r = num.fdiv(den);
            let mut d = r.fsub_m(i1.read());
            if cheat == 1 {
                d = d.fmul_m(g::<f32>(0x8D3488).read());
            } else if cheat == 2 {
                d = d.fmul_m(g::<f32>(0x8D348C).read());
            }
            let mut q = d.fmul_m(this.engine_inertia().read()).fsubr_m(ONE.get());
            let lo = x(ONE_TENTH.get());
            if !lt(x(ONE.get()), q) && gt(lo, q) {
                q = lo;
            } else if lt(x(ONE.get()), q) {
                q = x(ONE.get());
            }
            let kk = g::<f32>(0x8D347C).read();
            let nn = q.fmul(x(ONE.get()).fsub_m(kk)).fadd(x(kk).fmul_m(i2.read()));
            acc = acc.fmul(nn);
            g::<f32>(LAST).write(f32_of(acc));
            i2.write(f32_of(nn));
            i1.write(f32_of(r));
        }
    }
    let e = this.ptr().byte_add(isize::from(gear.read()) * 0xC);
    let over = if lt(x(rd::<f32>(e, 0)), x(ZERO.get())) {
        let lim = x(g::<f32>(MULT).read()).fmul_m(rd::<f32>(e, 0));
        if lt(vel(), lim) { Some(lim.fsub_m(g::<f32>(VEL).read())) } else { None }
    } else {
        None
    };
    let over = match over {
        Some(v) => v,
        None => {
            if !gt(x(rd::<f32>(e, 0)), x(ZERO.get())) {
                return acc;
            }
            let lim = x(g::<f32>(MULT).read()).fmul_m(rd::<f32>(e, 0));
            if !gt(vel(), lim) {
                return acc;
            }
            lim.fsubr_m(g::<f32>(VEL).read())
        }
    };
    let mut t = over.fdiv_m(g::<f32>(0x8D3494).read());
    if lt(x(ONE.get()), t) {
        t = x(ONE.get());
    }
    acc = acc.fmul(x(ONE.get()).fsub(t));
    g::<f32>(LAST).write(f32_of(acc));
    acc
}

/// `F` = the matrix forward (no matrix: `(-sin h, cos h, 0)` of the placement heading +0x10, x kept
/// on the x87 stack); `Q = P + F * 0.05` (x87 per component), `Q.x -= P.x + P.x` on the left side;
/// `W = m * Q`; `D = cam - W` normalised (`mag`); `dot = (Dz * fz + Dy * fy) + Dx * fx` with the
/// matrix forward. Otherwise the result is true; nothing is registered when `dot <= 0` or the
/// active camera is in mode 0x10 on the player's own vehicle. `dot = sqrt(dot)` (f32).
#[hook(addr = 0x6E0A50, conv = thiscall, name = "CVehicle::DoHeadLightEffect", this = "CVehicle", expect = "83 EC 24 53 8B 5C 24 2C",
       route = "L2", hazards = "x87-transcendental",
       note = "the original keeps mag/dot/size in its own argument slots (entry esp+4/+8/+0xC); the port uses locals")]
pub fn do_head_light_effect(this: Vehicle, id: i32, mat: GPtr<u8>, right: u8, forced_off: u8) -> u8 {
    let matrix_view = Matrix::from(mat);
    let vs = rd::<GPtr<u8>>(crate::common::model_info((this.model_index().read() as i16) as i32), 0x5C);
    let pp = vs.byte_add(id as isize * 0x18);
    let p = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)];
    let ne = |v: f32| x(v).fcom(x(0.0)).test_parity(0x44);
    if id == 1 && !ne(p[0]) && !ne(p[1]) && !ne(p[2]) {
        return 0;
    }
    let m: MatrixLink = this.matrix().get();
    let (fx, fy, fz) = if !m.is_null() {
        (x(m.forward().x().read()), m.forward().y().read(), m.forward().z().read())
    } else {
        let h = this.placement().heading().read();
        let sx = x(h).fsin().fchs();
        (sx, f32_of(x(h).fcos()), 0.0)
    };
    let c = f32::from_bits(0x3D4C_CCCD);
    let cx = fx.fmul_m(c);
    let cy = x(fy).fmul_m(c);
    let tz = f32_of(x(fz).fmul_m(c));
    let mut q = [f32_of(cx.fadd_m(p[0])), f32_of(cy.fadd_m(p[1])), f32_of(x(tz).fadd_m(p[2]))];
    if right == 0 {
        q[0] = f32_of(x(p[0]).fadd(x(p[0])).fsubr_m(q[0]));
    }
    let cam = sa_world::world::common::cam_pos();
    let mut wv = [0f32; 3];
    let qptr = GPtr::from_raw(q.as_mut_ptr()).cast::<u8>();
    let w = matrix_mul_vec(GPtr::from_raw(wv.as_mut_ptr()).cast(), mat, qptr);
    let dz = f32_of(x(cam.wrapping_index(2).read()).fsub_m(rd::<f32>(w, 8)));
    let dy = f32_of(x(cam.wrapping_index(1).read()).fsub_m(rd::<f32>(w, 4)));
    let dx = f32_of(x(cam.read()).fsub_m(rd::<f32>(w, 0)));
    let mut d = [dx, dy, dz];
    let mag = normalise_and_mag(GPtr::from_raw(d.as_mut_ptr()).cast()).to_f32();
    let dot = f32_of(
        x(d[2])
            .fmul_m(matrix_view.forward().z().read())
            .fadd(x(d[1]).fmul_m(matrix_view.forward().y().read()))
            .fadd(x(d[0]).fmul_m(matrix_view.forward().x().read())),
    );
    let base = (this.ptr().addr() as u32).wrapping_add(u32::from(right)).wrapping_add((id as u32).wrapping_mul(2));
    if forced_off != 0 {
        return 0;
    }
    if !gt(x(dot), x(0.0)) {
        return 1;
    }
    let active = usize::from(CAMERA_ACTIVE_CAM.get());
    if g::<u16>(0xB6F1A8 + active * 0x238).read() == 0x10 && sa_world::world::common::find_player_vehicle(-1, 0) == this.ptr() {
        return 1;
    }
    let sub = this.sub_kind().read().into_raw() as u32;
    let sdot = f32_of(x(dot).fsqrt());
    let trailer = || sub == 6 && this.model_index().read() != 0x1C1;
    let thr = if trailer() { f32::from_bits(0x3F59_999A) } else { f32::from_bits(0x3F66_6666) };
    let blue = || HandlingData::from(this.handling_data().read()).handling_flags().read().contains(HandlingFlags::HALOGEN_LIGHTS);
    if gt(x(sdot), x(thr)) && lt(x(mag), x(40.0)) {
        let (rg, b) = if blue() { (0x96, 0xC3) } else { (0xA0, 0x8C) };
        let size = if trailer() { f32::from_bits(0x3E99_999A) } else { f32::from_bits(0x3D99_999A) };
        let far = f32_of(x(LOD_DIST_MULTIPLIER.get()).fmul_m(ONE_HUNDRED_FIFTY.get()));
        register_corona(base.wrapping_add(4), GPtr::from_addr((this.ptr().addr() as u32) as usize), rg, rg, b, 0xFF, qptr, size.to_bits(), far.to_bits(), 4, 0, 0, 0, 0, sdot.to_bits(), 0,
            f32::from_bits(0x3E99_999A).to_bits(), 0, 15.0f32.to_bits(), 0, 0);
    }
    let mut a = x(sdot).fmul_m(HALF.get()).fadd_m(THREE_TENTHS.get());
    let mut size = f32_of(
        x(mag)
            .fmul_m(ONE_OVER_150.get())
            .fsubr_m(ONE.get())
            .fmul_m(FRONT_SIZE_ROT_MULT.get())
            .fmul_m(sdot),
    );
    if (this.sub_kind().read().into_raw() as u32) == 6 && this.model_index().read() != 0x1C1 {
        a = a.fadd(a);
        if lt(x(ONE.get()), a) {
            a = x(ONE.get());
        }
        size = f32_of(x(size).fmul_m(FOUR.get()));
    }
    let (rg, b) = if blue() {
        (crate::common::ftol32(x(ONE_HUNDRED_NINETY.get()).fmul(a)) as u32, crate::common::ftol32(a.fmul_m(TWO_HUNDRED_FIFTY_FIVE.get())) as u32)
    } else {
        (crate::common::ftol32(x(TWO_HUNDRED_TEN.get()).fmul(a)) as u32, crate::common::ftol32(a.fmul_m(ONE_HUNDRED_NINETY_FIVE.get())) as u32)
    };
    let far = f32_of(x(LOD_DIST_MULTIPLIER.get()).fmul_m(ONE_HUNDRED_FIFTY.get()));
    register_corona(base, GPtr::from_addr((this.ptr().addr() as u32) as usize), rg, rg, b, 0x80, qptr, size.to_bits(), far.to_bits(), 1, 0, 1, 0, 0, sdot.to_bits(), 0, 0.5f32.to_bits(), 0, 15.0f32.to_bits(), 0, 0);
    1
}

use sa_rwcore::bindings::rw_frame_update_objects;
use sa_stream::bindings::get_first_object;
use sa_world::bindings::entity_get_col_model as get_col_model;
use sa_core::bindings::rw_matrix_translate;
use crate::bindings::do_head_light_beam;
use crate::bindings::get_vehicle_appearance;
use crate::views::Transmission;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::TIME_MS;
use sa_core::timer::TIME_STEP;
use sa_stream::modelinfo::atomic::LOD_DIST_MULTIPLIER;
use sa_world::views::VehicleFlags2;
orig! {
    fn rw_render_state_get(state: u32, out: GPtr<u32>) -> u32 = cdecl table 0xC97B24 0x24 => unported;
    fn rw_render_state_set(state: u32, v: u32) -> u32 = cdecl table 0xC97B24 0x20 => unported;
    fn atomic_render_callback(f: u32, a: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
}

/// Twice (callback from the first, argument from the second) and `a->renderCallBack(a)`, as the
/// original's call sequences do.
fn render_first_object(frame: GPtr<u8>) {
    let a = get_first_object(frame);
    let b = get_first_object(frame);
    atomic_render_callback(rd::<u32>(a, 0x48), b);
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A2B10, conv = thiscall, name = "CAutomobile::Render", this = "CAutomobile", expect = "83 EC 74 A1 84 CB B7 00",
           route = "L2", hazards = "heap-writes")]
    pub fn render(self) {
        self.time_till_we_need_this_car().write(TIME_MS.get().wrapping_add(0xBB8));
        let mut saved = [1u32; 1];
        rw_render_state_get(0x1E, GPtr::from_raw(saved.as_mut_ptr()));
        rw_render_state_set(0x1E, 1);
        if g::<u8>(0x96914B).read() != 0 {
            for off in [0x658, 0x664, 0x650, 0x65C] {
                render_first_object(rd::<GPtr<u8>>(self.ptr(), off));
            }
            for off in [0x654, 0x660] {
                if !rd::<GPtr<u8>>(self.ptr(), off).is_null() {
                    render_first_object(rd::<GPtr<u8>>(self.ptr(), off));
                }
            }
        } else {
            vehicle_render(self.into());
        }
        if self.model_index().read() == 0x1B0 {
            let cd = rd::<GPtr<u8>>(get_col_model(self.into()), 0x2C);
            let ex = [0x618, 0x61C, 0x624, 0x628, 0x630, 0x634, 0x63C, 0x640].map(|o| rd::<f32>(self.ptr(), o));
            for (k, exk) in ex.iter().enumerate() {
                let mut c = x(self.suspension_line_length().at(0).read())
                    .fsub_m(self.suspension_spring_length().at(0).read())
                    .fdiv_m(self.suspension_line_length().at(0).read())
                    .fsubr_m(*exk);
                if !x(ZERO.get()).fcom(c).test_any(0x41) {
                    c = x(ZERO.get());
                }
                let t = x(ONE.get()).fsub(c);
                let line = rd::<GPtr<u8>>(cd, 0x10).byte_add(0x80 + 0x20 * k as isize);
                let a = f32_of(t.fmul_m(rd::<f32>(line, 0)));
                let b = f32_of(t.fmul_m(rd::<f32>(line, 4)));
                let tz = t.fmul_m(rd::<f32>(line, 8));
                let cx = c.fmul_m(rd::<f32>(line, 0x10));
                let cy = c.fmul_m(rd::<f32>(line, 0x14));
                let cz = f32_of(c.fmul_m(rd::<f32>(line, 0x18)));
                let px = f32_of(cx.fadd_m(a));
                let py = f32_of(cy.fadd_m(b));
                let pz = f32_of(x(cz).fadd(tz));
                let off = if k < 4 { 0x664 } else { 0x658 };
                let frame = rd::<GPtr<u8>>(self.ptr(), off);
                let r = [rd::<f32>(frame, 0x40), rd::<f32>(frame, 0x44), rd::<f32>(frame, 0x48)];
                let mut d = [f32_of(x(px).fsub_m(r[0])), f32_of(x(py).fsub_m(r[1])), f32_of(x(pz).fsub_m(r[2]))];
                let dp = GPtr::from_raw(d.as_mut_ptr()).cast::<u8>();
                rw_matrix_translate(frame.byte_add(0x10), dp, 2);
                rw_frame_update_objects(rd::<GPtr<u8>>(self.ptr(), off));
                render_first_object(rd::<GPtr<u8>>(self.ptr(), off));
                let frame = rd::<GPtr<u8>>(self.ptr(), off);
                for v in d.iter_mut() {
                    *v = f32_of(x(*v).fmul_m(MINUS_ONE.get()));
                }
                rw_matrix_translate(frame.byte_add(0x10), dp, 2);
            }
        }
        rw_render_state_set(0x1E, saved[0]);
        let mi = self.model_index().read();
        if mi == 0x1B9 || mi == 0xFFFE || mi == 0x1B0 || self.vehicle_flags2().byte_intersects(VehicleFlags2::IS_RC_VEHICLE) {
            return;
        }
        if get_vehicle_appearance(self.into()) == 3 {
            return;
        }
        if self.render_lights_flags().read().contains(VehicleRenderLightsFlags::RIGHT_FRONT) {
            do_head_light_beam(self.into(), 0, GPtr::<u8>::from(self.matrix().read()), 1);
        }
        if self.render_lights_flags().read().contains(VehicleRenderLightsFlags::LEFT_FRONT) {
            do_head_light_beam(self.into(), 0, GPtr::<u8>::from(self.matrix().read()), 0);
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_CALCULATE_DRIVE_ACCELERATION, HOOK_DO_HEAD_LIGHT_EFFECT, HOOK_AUTOMOBILE_RENDER];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
