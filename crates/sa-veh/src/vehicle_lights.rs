//! `CVehicle::DoVehicleLights`, head / tail light state, the
//! headlight coronas and the light point lights. Ported from the 1.0 US bytes; gta-reversed as a
//! structural guide only.

use crate::views::HandlingData;
use sa_world::views::HandlingFlags;
use crate::rdata::{ONE_HUNDRED_NINETY_FIVE, ONE_HUNDREDTH_871E2C};
use sa_core::rdata::{FOUR, HALF, ONE, ONE_HUNDRED_FIFTY, ONE_OVER_150, TWO_HUNDRED_FIFTY_FIVE, THREE_TENTHS};
use crate::views::Automobile;
use sa_world::views::VehicleRenderLightsFlags;
use sa_core::view::View;
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;
use sa_world::world::common::find_player_vehicle;

use crate::common::{ftol32, g, rd, wr, x};

use crate::bindings::get_light_status;
use crate::bindings::has_valid_45c;
use sa_world::bindings::register_corona;
use sa_world::bindings::add_light;
use sa_core::bindings::matrix_mul_vec as matrix_mul_vector;
use sa_core::bindings::vector_normalise_and_mag as normalise_and_mag;
use sa_world::bindings::max_f;
use sa_world::views::VehicleFlags;
use sa_core::mvpa_game2::FORCE_VEHICLE_LIGHTS_OFF;
use crate::globals::FRONT_SIZE_ROT_MULT;
orig! {
    fn get_vehicle_lights_status(v: GPtr<u8>) -> u8 = thiscall 0x6D55C0 => crate::vehicle2::get_vehicle_lights_status;
    fn do_tail_light_effect(v: GPtr<u8>, id: i32, m: GPtr<u8>, right: u8, forced_off: u8, flags: u32, on: u8) -> u8 = thiscall 0x6E1780 => crate::mvpb_a2::do_tail_light_effect;
    fn do_head_light_effect(v: GPtr<u8>, id: i32, m: GPtr<u8>, right: u8, forced_off: u8) -> u8 = thiscall 0x6E0A50 => crate::mvpb_a3::do_head_light_effect;
    fn do_head_light_reflection(v: GPtr<u8>, m: GPtr<u8>, flags: u32, left: u32, right: u32) = thiscall 0x6E1720 => crate::vehicle2::do_head_light_reflection;
}

pub fn matrix_mul_vector_native(out: GPtr<u8>, m: GPtr<u8>, v: GPtr<u8>) -> GPtr<u8> {
    let mat = sa_math::matrix::CMatrix {
        right: rv(m, 0),
        forward: rv(m, 0x10),
        up: rv(m, 0x20),
        pos: rv(m, 0x30),
        ..Default::default()
    };
    let r = sa_math::vector::matrix_mul_vector(&mat, &rv(v, 0));
    wv(out, r);
    out
}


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

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

use sa_world::world::common::entity_pos as pos_ptr;

use sa_world::world::mvpd_w3::cam_position as cam_pos;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::timer::TIME_MS;
use sa_stream::modelinfo::atomic::LOD_DIST_MULTIPLIER;
use sa_core::timer::TIME_STEP;
use sa_core::views::MatrixLink;
/// The original reuses its matrix argument slot for the facing value (`A4`).
#[hook(addr = 0x6e1a60, conv = thiscall, name = "CVehicle::DoVehicleLights", this = "CVehicle",
       expect = "A0 18 CC C1 00",
       route = "L2", hazards = "x87-transcendental,stack-residue",
       recs = "driving,car-ai,grove-walk",
       note = "fsin/fcos of the heading without a matrix via X87; the DoTailLightEffect/DoHeadLightReflection bool dwords carry register / stack residue above the byte in the original (zero-extended here)")]
pub fn vehicle_do_vehicle_lights(this: Vehicle, matrix: GPtr<u8>, flags: u32) {
    if FORCE_VEHICLE_LIGHTS_OFF.get() != 0 {
        return;
    }
    let on = get_vehicle_lights_status(this.into());
    let bl = rd::<u8>(this.into(), 0x428);
    let cur = (bl >> 6) & 1;
    if on != cur {
        let st = this.info().status().get();
        if st == 5 {
        } else if st == 4 && (this.sub_kind().read().into_raw() as u32) != 6 {
            if cur != 0 {
                let (cam, pos) = (cam_pos(), pos_ptr(this.into()));
                let dx = ld(cam, 0).fsub_m(rd::<f32>(pos, 0));
                let dx = if ge(dx, X87::zero()) { dx } else { dx.fchs() };
                let dy = ld(cam, 4).fsub_m(rd::<f32>(pos, 4));
                let dy = if ge(dy, X87::zero()) { dy } else { dy.fchs() };
                if !le(dy.fadd(dx), c(0x42C8_0000)) {
                    wr::<u8>(this.into(), 0x428, bl & 0xBF);
                }
            }
        } else {
            wr::<u8>(this.into(), 0x428, (((on << 6) ^ bl) & 0x40) ^ bl);
        }
    }
    // L39: flashing, L3a: horn off phase
    let mut flash = false;
    let mut off_phase = false;
    let bomb = (rd::<u8>(this.into(), 0x4A8) >> 3) & 3;
    if bomb == 1 {
        this.vehicle_flags().byte_remove(VehicleFlags::LIGHTS_ON);
    }
    if bomb == 2 {
        flash = true;
    }
    let horn = this.alarm_state().read();
    if horn != 0 && horn != 0xFFFF && this.info().status().get() != 5 {
        if TIME_MS.get() & 0x100 != 0 {
            flash = true;
        } else {
            off_phase = true;
            flash = false;
        }
    }
    if this.model_index().read() == 0x1DD
        && this.info().status().get() != 5
        && this.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON)
    {
        let ts = TIME_STEP.get();
        if !this.vehicle_flags().byte_intersects(VehicleFlags::LIGHTS_ON) && !flash && has_valid_45c(this.into()) as u8 == 0 {
            if !le(x(Automobile::from(this.ptr()).prop_rotate().read()), X87::zero()) {
                let v = x(ts)
                    .fmul_m(ONE_HUNDREDTH_871E2C.get())
                    .fsubr_m(Automobile::from(this.ptr()).prop_rotate().read())
                    .to_f32();
                let r = X87::from_f64_exact(max_f(0.0, v).to_f64());
                Automobile::from(this.ptr()).prop_rotate().write(r.to_f32());
            }
        } else {
            let mut v = x(ts)
                .fmul_m(ONE_HUNDREDTH_871E2C.get())
                .fadd_m(Automobile::from(this.ptr()).prop_rotate().read());
            let k = c(0x3F32_B8C3);
            if !ge(k, v) {
                v = k;
            }
            Automobile::from(this.ptr()).prop_rotate().write(v.to_f32());
            if !ge(v, k) {
                return;
            }
        }
    }
    this.render_lights_flags().update(|f| f.difference(VehicleRenderLightsFlags::RIGHT_FRONT | VehicleRenderLightsFlags::LEFT_FRONT | VehicleRenderLightsFlags::RIGHT_REAR | VehicleRenderLightsFlags::LEFT_REAR));
    let dm_of = if (this.kind().read().into_raw() as u32) == 0 {
        this.ptr()
    } else {
        GPtr::from_addr(0)
    };
    let force = flags & 4 != 0;
    let ok = |light: u32| -> bool {
        if force {
            return true;
        }
        if dm_of.is_null() {
            return false;
        }
        get_light_status(dm_of.byte_add(0x5A0), light) == 0
    };
    // L38/L34: front lights, L3c/L3b: rear lights; L30: the second light of each pair exists
    let pair = flags & 1 != 0;
    let mut front_l = ok(1);
    let mut front_r = pair && ok(0);
    let mut rear_l = ok(3);
    let mut rear_r = pair && ok(3);
    if flags & 0x10 != 0 {
        front_r = false;
        front_l = false;
    }
    if flags & 0x20 != 0 {
        rear_r = false;
        rear_l = false;
    }
    if !this.vehicle_flags().byte_intersects(VehicleFlags::ENGINE_ON) {
        return;
    }
    let set_bit = |this: Vehicle, bit: u8, al: u8| {
        let cl = rd::<u8>(this.into(), 0x584);
        wr::<u8>(this.into(), 0x584, ((((al << bit) ^ cl) & (1 << bit)) ^ cl) as u8);
        rd::<u8>(this.into(), 0x584) & (1 << bit) != 0
    };
    if !this.vehicle_flags().byte_intersects(VehicleFlags::LIGHTS_ON) && !flash && !off_phase {
        if set_bit(
            this,
            2,
            do_tail_light_effect(this.into(), 0, matrix, 1, u8::from(!rear_l), flags, 0),
        ) {
            do_tail_light_effect(this.into(), 1, matrix, 1, u8::from(!rear_l), flags, 0);
        }
        if pair
            && set_bit(
                this,
                3,
                do_tail_light_effect(this.into(), 0, matrix, 0, u8::from(!rear_r), flags, 0),
            )
        {
            do_tail_light_effect(this.into(), 1, matrix, 0, u8::from(!rear_r), flags, 0);
        }
        return;
    }
    let l_off = off_phase || !front_l;
    set_bit(this, 0, do_head_light_effect(this.into(), 0, matrix, 1, u8::from(l_off)));
    let r_off = off_phase || !front_r;
    set_bit(this, 1, do_head_light_effect(this.into(), 0, matrix, 0, u8::from(r_off)));
    if this.render_lights_flags().read().contains(VehicleRenderLightsFlags::RIGHT_FRONT) {
        headlight_coronas(this.into(), matrix, l_off, false);
    }
    if this.render_lights_flags().read().contains(VehicleRenderLightsFlags::LEFT_FRONT) {
        headlight_coronas(this.into(), matrix, r_off, true);
    }
    let rl = off_phase || !rear_l;
    if set_bit(
        this,
        2,
        do_tail_light_effect(this.into(), 0, matrix, 1, u8::from(rl), flags, 1),
    ) {
        do_tail_light_effect(this.into(), 1, matrix, 1, u8::from(off_phase || !rear_l), flags, 1);
    }
    if pair {
        let rr = off_phase || !rear_r;
        if set_bit(
            this,
            3,
            do_tail_light_effect(this.into(), 0, matrix, 0, u8::from(rr), flags, 1),
        ) {
            do_tail_light_effect(this.into(), 1, matrix, 0, u8::from(off_phase || !rear_r), flags, 1);
        }
    }
    if off_phase {
        return;
    }
    if (this.sub_kind().read().into_raw() as u32) != 6 {
        do_head_light_reflection(this.into(), matrix, flags, u32::from(front_r), u32::from(front_l));
    }
    if front_l || front_r {
        let (vx, vy) = (ld(this.into(), 0x44), ld(this.into(), 0x48));
        let slow = !ge(vx.fmul(vx).fadd(vy.fmul(vy)), c(0x3E4F_5C28));
        let p = rv(pos_ptr(this.into()), 0);
        let d = rv(matrix, 0x10);
        add_light(
            1,
            f32::from_bits(p.x.to_bits()),
            f32::from_bits(p.y.to_bits()),
            f32::from_bits(p.z.to_bits()),
            f32::from_bits(d.x.to_bits()),
            f32::from_bits(d.y.to_bits()),
            f32::from_bits(d.z.to_bits()),
            f32::from_bits(0x41A0_0000),
            f32::from_bits(0x3F80_0000),
            f32::from_bits(0x3F80_0000),
            f32::from_bits(0x3F80_0000),
            u32::from(slow),
            0,
            GPtr::NULL,
        );
    }
    // the brake light point behind the car
    let (fx, fy) = (ld(matrix, 0x10).fmul_m(FOUR.get()), ld(matrix, 0x14).fmul_m(FOUR.get()));
    let fz = ld(matrix, 0x18).fmul_m(FOUR.get()).to_f32();
    let pos = pos_ptr(this.into());
    let behind = CVector::new(
        ld(pos, 0).fsub(fx).to_f32(),
        ld(pos, 4).fsub(fy).to_f32(),
        ld(pos, 8).fsub_m(fz).to_f32(),
    );
    if !rear_l && !rear_r {
        return;
    }
    if le(ld(this.into(), 0x4A0), X87::zero()) || this.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON) || !this.driver().is_some() {
        return;
    }
    let dir = CVector::new(
        ld(matrix, 0x10).fchs().to_f32(),
        ld(matrix, 0x14).fchs().to_f32(),
        ld(matrix, 0x18).fchs().to_f32(),
    );
    add_light(
        1,
        f32::from_bits(behind.x.to_bits()),
        f32::from_bits(behind.y.to_bits()),
        f32::from_bits(behind.z.to_bits()),
        f32::from_bits(dir.x.to_bits()),
        f32::from_bits(dir.y.to_bits()),
        f32::from_bits(dir.z.to_bits()),
        f32::from_bits(0x4120_0000),
        f32::from_bits(g::<u32>(0x8D_368C).read()),
        f32::from_bits(g::<u32>(0x8D_3690).read()),
        f32::from_bits(g::<u32>(0x8D_3694).read()),
        0,
        0,
        GPtr::from_addr((this.ptr().addr() as u32) as usize),
    );
}

fn headlight_coronas(this: GPtr<u8>, matrix: GPtr<u8>, off: bool, right: bool) {
    let vehicle = Vehicle::from(this);
    let vs = rd::<GPtr<u8>>(crate::common::model_info(i32::from(vehicle.model_index().read() as i16)), 0x5C);
    let hp = rv(vs, 0x18);
    let z = X87::zero();
    if !x(hp.x).fcom(z).test_parity(0x44)
        && !x(hp.y).fcom(z).test_parity(0x44)
        && !x(hp.z).fcom(z).test_parity(0x44)
    {
        return;
    }
    let m = GPtr::<u8>::from(vehicle.matrix().read());
    let (fx, fy, fz): (X87, f32, f32) = if m.is_null() {
        let h = ld(this, 0x10);
        (h.fsin().fchs(), h.fcos().to_f32(), 0.0)
    } else {
        (ld(m, 0x10), MatrixLink::from(m).forward().y().read(), MatrixLink::from(m).forward().z().read())
    };
    let k = f32::from_bits(0x3D4C_CCCD);
    let oz = x(fz).fmul_m(k).to_f32();
    // the corona's local position (Lc / L18)
    let mut local = CVector::new(
        fx.fmul_m(k).fadd_m(hp.x).to_f32(),
        x(fy).fmul_m(k).fadd_m(hp.y).to_f32(),
        x(oz).fadd_m(hp.z).to_f32(),
    );
    if right {
        local.x = x(hp.x).fadd(x(hp.x)).fsubr_m(local.x).to_f32();
    }
    let lp = GPtr::from_raw(&mut local).cast::<u8>();
    let mut world = CVector::default();
    let w = matrix_mul_vector(GPtr::from_raw(&mut world).cast(), matrix, lp);
    let cam = cam_pos();
    let mut dir = CVector::new(
        ld(cam, 0).fsub_m(rd::<f32>(w, 0)).to_f32(),
        ld(cam, 4).fsub_m(rd::<f32>(w, 4)).to_f32(),
        ld(cam, 8).fsub_m(rd::<f32>(w, 8)).to_f32(),
    );
    let dist = X87::from_f64_exact(normalise_and_mag(GPtr::from_raw(&mut dir).cast()).to_f64()).to_f32();
    let facing = x(dir.z)
        .fmul_m(rd::<f32>(matrix, 0x18))
        .fadd(x(dir.y).fmul_m(rd::<f32>(matrix, 0x14)))
        .fadd(x(dir.x).fmul_m(rd::<f32>(matrix, 0x10)))
        .to_f32();
    if off || le(x(facing), z) {
        return;
    }
    let cam_mode = usize::from(CAMERA_ACTIVE_CAM.get()) * 0x238;
    if g::<u16>(0xB6_F1A8 + cam_mode).read() == 0x10 && find_player_vehicle(-1, 0) == this {
        return;
    }
    let facing = x(facing).fsqrt().to_f32();
    let sub6 = vehicle.sub_kind().raw().read() as u32 == 6 && vehicle.model_index().read() != 0x1C1;
    let th = if sub6 { c(0x3F59_999A) } else { c(0x3F66_6666) };
    let angle = facing.to_bits();
    let bright = HandlingData::from(vehicle.handling_data().read()).handling_flags().read().contains(HandlingFlags::HALOGEN_LIGHTS);
    let range = || x(LOD_DIST_MULTIPLIER.get()).fmul_m(ONE_HUNDRED_FIFTY.get()).to_f32().to_bits();
    let (id_far, id_glow) = if right { (6u32, 2u32) } else { (7, 3) };
    if !le(x(facing), th) && !ge(x(dist), c(0x4220_0000)) {
        let (rg, b) = if bright { (0x96, 0xC3) } else { (0xA0, 0x8C) };
        let size = if sub6 { 0x3E99_999A } else { 0x3D99_999A };
        register_corona(
            (this.addr() as u32).wrapping_add(id_far),
            this,
            rg,
            rg,
            b,
            0xFF,
            lp,
            f32::from_bits(size).to_bits(),
            f32::from_bits(range()).to_bits(),
            4,
            0,
            0,
            0,
            0,
            f32::from_bits(angle).to_bits(),
            0,
            f32::from_bits(0x3E99_999A).to_bits(),
            0,
            f32::from_bits(0x4170_0000).to_bits(),
            0,
            0,
        );
    }
    let mut s = x(facing).fmul_m(HALF.get()).fadd_m(THREE_TENTHS.get());
    let mut size = x(dist)
        .fmul_m(ONE_OVER_150.get())
        .fsubr_m(ONE.get())
        .fmul_m(facing)
        .fmul_m(FRONT_SIZE_ROT_MULT.get())
        .to_f32();
    if sub6 {
        s = s.fadd(s);
        if !ge(c(0x3F80_0000), s) {
            s = c(0x3F80_0000);
        }
        size = x(size).fmul_m(FOUR.get()).to_f32();
    }
    let (rg, b) = if bright {
        (ftol32(c(0x433E_0000).fmul(s)), ftol32(s.fmul_m(TWO_HUNDRED_FIFTY_FIVE.get())))
    } else {
        (ftol32(c(0x4352_0000).fmul(s)), ftol32(s.fmul_m(ONE_HUNDRED_NINETY_FIVE.get())))
    };
    register_corona(
        (this.addr() as u32).wrapping_add(id_glow),
        this,
        rg as u32,
        rg as u32,
        b as u32,
        0x80,
        lp,
        f32::from_bits(size.to_bits()).to_bits(),
        f32::from_bits(range()).to_bits(),
        1,
        0,
        1,
        0,
        0,
        f32::from_bits(angle).to_bits(),
        0,
        f32::from_bits(0x3F00_0000).to_bits(),
        0,
        f32::from_bits(0x4170_0000).to_bits(),
        0,
        0,
    );
}

pub const HOOKS: &[HookReg] = &[HOOK_VEHICLE_DO_VEHICLE_LIGHTS];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
