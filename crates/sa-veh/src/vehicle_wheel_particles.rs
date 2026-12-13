//! `CVehicle::AddSingleWheelParticles`, a wheel's sparks, dirt /
//! water / smoke particles and skid marks. Ported from the 1.0 US bytes; gta-reversed as a
//! structural guide only.

use sa_core::views::{EntityFlags, PhysicalFlags};
use sa_core::rdata::{HALF, ONE, THIRTY_TWO, TWO_AND_A_HALF, ONE_OVER_10000, ONE_FIFTH, THREE_TENTHS, FOUR_FIFTHS};
use sa_core::views::{Entity};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_world::world::common::{find_player_ped, find_player_vehicle};

use crate::common::{ftol32, g, rand_at, rd, x, xi};

use sa_core::bindings::vector_magnitude;
use sa_world::bindings::fx_prt_mult_ctor;
use sa_world::bindings::get_friction_effect;
use sa_world::bindings::vector_sub;
use sa_world::bindings::fx_add_particle;
use sa_world::bindings::fx_add_sparks as add_sparks;
use sa_world::bindings::get_water_level;
use sa_world::bindings::surface_is_water as is_water;
use sa_world::bindings::vector_add_assign;
use sa_world::bindings::vector_mul_scalar;
use sa_world::bindings::vector_sub_assign;
use sa_world::bindings::report_collision;
use sa_core::bindings::random_float_in_range as random_in_range;
use sa_core::bindings::vector_normalise_and_mag as normalise_and_mag;
use sa_core::views::Vector;
use sa_world::views::ColPoint;
use sa_world::views::VehicleFlags2;
orig! {
    fn make_dirty(v: GPtr<u8>, cp: GPtr<u8>) = thiscall 0x6D2BF0 => crate::vehicle2::make_dirty;
    fn add_wheel_dirt_and_water(v: GPtr<u8>, cp: GPtr<u8>, below: u32, band: u32, in_water: u32) -> u32 = thiscall 0x6D2D50 => crate::vehicle2::add_wheel_dirt_and_water;
    fn skidmarks_register_one(id: u32, pos: GPtr<u8>, dx: u32, dy: u32, kind: u32, blood: GPtr<u8>, length: f32) = cdecl 0x720930 => unported;
    fn v_find_wheel_width(v: GPtr<u8>, rear: u32) -> f64 = thiscall vslot 0xFC => unported;
}

fn rv(p: GPtr<u8>, off: isize) -> CVector {
    CVector::new(rd::<f32>(p, off), rd::<f32>(p, off + 4), rd::<f32>(p, off + 8))
}

use sa_core::field::ldx as ld;

use sa_math::fpu::xc as c;

use sa_math::fpu::st0;

use sa_math::fpu::le_or_nan as le;

use sa_math::fpu::ge_or_nan as ge;

use sa_world::world::common::entity_pos as pos_ptr;

fn pm(p: GPtr<u8>, k: isize) -> f32 {
    rd::<f32>(p, 4 * k)
}

fn set_pm(p: GPtr<u8>, k: isize, v: f32) {
    crate::common::wr::<f32>(p, 4 * k, v);
}

const SURFACE_INFOS: usize = 0xB7_9538;

/// Particles are allowed (`Lc5`) within 8 m (or 8..20 m for the player's car), else every second /
/// fourth frame by `(modelIndex low byte + frame)`. Nothing when `speedRatio >= 1`. Status 1
/// (sparking rim) on a sparking surface with `skidRatio > 0.1` or a spinning wheel: sparks along
/// `moveSpeed * -50 (+2.5 z)` (`skidRatio * 32` of them; spinning slowly: `forward * gas * -12`,
/// 10) and a collision sound.
#[hook(addr = 0x6de880, conv = thiscall, name = "CVehicle::AddSingleWheelParticles", this = "CVehicle",
       expect = "90 E9 F0 6F D2 FF",
       route = "split", hazards = "uninit-locals",
       recs = "driving,car-ai",
       note = "entry is `nop; jmp 0x405876` (frame setup in a protection fragment); rand site 0x6DF299 plus GetRandomNumberInRange calls; the ReportCollision surface dwords keep the original's float residue above the byte; AddWheelDirtAndWater's in-water dword is zero-extended (stack residue above the byte in the original)")]
#[allow(clippy::too_many_arguments)]
pub fn vehicle_add_single_wheel_particles(
    this: Vehicle,
    state: u32,
    status: u32,
    speed_ratio: f32,
    skid_ratio: f32,
    cp: GPtr<u8>,
    from: GPtr<u8>,
    _id: i32,
    wheel_id: i32,
    skid_type: u32,
    blood: GPtr<u8>,
    flags: u32,
) -> u8 {
    let col_point = ColPoint::from(cp);
    let vector = Vector::from(from);
    let pv = find_player_vehicle(-1, 0);
    if Entity::from(this).flags().read().contains(EntityFlags::OFFSCREEN) {
        return 0;
    }
    let (cam, pos) = (cam_pos(), pos_ptr(this.into()));
    let (dx, dy, dz) = (
        ld(cam, 0).fsub_m(rd::<f32>(pos, 0)),
        ld(cam, 4).fsub_m(rd::<f32>(pos, 4)),
        ld(cam, 8).fsub_m(rd::<f32>(pos, 8)),
    );
    let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    if !le(d2, c(0x441C_4000)) && !this.vehicle_flags2().byte_intersects(VehicleFlags2::ALWAYS_SKID_MARKS) {
        return 0;
    }
    let fc = FRAME_COUNTER.get();
    let mlow = u32::from(rd::<u8>(this.into(), 0x22));
    // Lc5: particles allowed this frame
    let particles = if !le(d2, c(0x43C8_0000)) {
        (mlow.wrapping_add(fc) as u8) & 3 == 0
    } else if !le(d2, c(0x4280_0000)) || pv.is_null() {
        (mlow.wrapping_add(fc) as u8) & 1 == 0
    } else {
        true
    };
    if !x(speed_ratio).fcom(c(0x3F80_0000)).test_any(1) {
        return 0;
    }
    let si = GPtr::from_addr(SURFACE_INFOS);
    // Lb0: in water
    let mut in_water = (is_water(si, u32::from(col_point.surface_type_b().read())) as u32) as u8 != 0;
    if !in_water && this.physical_flags().read().contains(PhysicalFlags::TOUCHING_WATER) {
        let mut level = 0f32;
        if get_water_level(
            vector.x().read(),
            vector.y().read(),
            vector.z().read(),
            GPtr::<f32>::cast::<u8>(GPtr::from_raw(&mut level)),
            1,
            GPtr::NULL,
        ) != 0
            && !x(level).fcom(x(vector.z().read())).test_any(1)
        {
            in_water = true;
        }
    }
    let below = !ge(x(skid_ratio), c(0x3F80_0000));
    if status == 1
        && (!le(x(skid_ratio), c(0x3DCC_CCCD)) || state == 1)
        && get_friction_effect(si, u32::from(col_point.surface_type_b().read())) == 1
    {
        sparks(this, state, skid_ratio, cp, from);
    }
    make_dirty(this.into(), cp);
    let ts = TIME_STEP.get();
    let skid_section = |this: GPtr<u8>| {
        if status == 1 {
            return;
        }
        skid_mark(this.into(), from, wheel_id, skid_type, blood, in_water);
    };
    match state {
        1 => {
            if add_wheel_dirt_and_water(this.into(), cp, u32::from(below), 1, u32::from(in_water)) != 0 && particles
            {
                spin_smoke(this, from);
            }
            skid_section(this.into());
        }
        2 => {
            if flags & 4 != 0 {
                return 0;
            }
            if !le(x(skid_ratio), c(0x3CF5_C28F))
                && add_wheel_dirt_and_water(this.into(), cp, u32::from(below), 0, u32::from(in_water)) != 0
                && particles
            {
                skid_smoke(this, from, ts);
            }
            skid_section(this.into());
        }
        3 => {
            if !le(x(skid_ratio), c(0x3CF5_C28F))
                && add_wheel_dirt_and_water(this.into(), cp, u32::from(below), 0, u32::from(in_water)) != 0
                && particles
            {
                skid_smoke(this, from, ts);
            }
            skid_section(this.into());
        }
        _ => {
            if !le(x(skid_ratio), c(0x3CF5_C28F)) {
                add_wheel_dirt_and_water(this.into(), cp, u32::from(below), 0, u32::from(in_water));
            }
            let sliding = this.vehicle_flags2().byte_intersects(VehicleFlags2::ALWAYS_SKID_MARKS) && wheel_id & 1 != 0 && {
                let (vx, vy) = (ld(this.into(), 0x44), ld(this.into(), 0x48));
                !le(vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt(), c(0x3D23_D70A))
            };
            if !sliding && blood.read() == 0 && flags & 2 == 0 {
                return 0;
            }
            skid_section(this.into());
        }
    }
    0
}

use sa_world::world::mvpd_w3::cam_position as cam_pos;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::TIME_STEP;
use sa_core::view::View;
fn sparks(this: Vehicle, state: u32, skid_ratio: f32, cp: GPtr<u8>, from: GPtr<u8>) {
    let k = f32::from_bits(0xC248_0000);
    let mut d = CVector::new(
        ld(this.into(), 0x44).fmul_m(k).to_f32(),
        ld(this.into(), 0x48).fmul_m(k).to_f32(),
        ld(this.into(), 0x4C).fmul_m(k).fadd_m(TWO_AND_A_HALF.get()).to_f32(),
    );
    // Lc4: the spark amount as a float
    let mut amount = x(skid_ratio).fmul_m(THIRTY_TWO.get()).to_f32();
    if state == 1 && !ge(x(skid_ratio), c(0x3E4C_CCCD)) {
        let m = this.matrix().get();
        let mut t = CVector::default();
        let tp = vector_mul_scalar(
            GPtr::from_raw(&mut t).cast(),
            m.ptr().byte_add(0x10),
            this.gas_pedal().read(),
        );
        let mut t2 = CVector::default();
        let r = rv(vector_mul_scalar(GPtr::from_raw(&mut t2).cast(), tp, -12.0), 0);
        d = CVector::new(r.x, r.y, x(r.z).fadd_m(TWO_AND_A_HALF.get()).to_f32());
        amount = 10.0;
    }
    let force = st0(normalise_and_mag(GPtr::from_raw(&mut d).cast()).to_f64()).to_f32();
    let ms = rv(this.into(), 0x44);
    add_sparks(
        GPtr::from_addr(0xA9_AE00),
        from,
        GPtr::from_raw(&mut d).cast(),
        force,
        ftol32(x(amount)),
        ms,
        1,
        f32::from_bits(0x3DCC_CCCD),
        f32::from_bits(0x3E99_999A),
    );
    let s2 = (force.to_bits() & 0xFFFF_FF00) | u32::from(rd::<u8>(cp, 0x23));
    let s1 = (amount.to_bits() & 0xFFFF_FF00) | u32::from(rd::<u8>(cp, 0x20));
    let ped = find_player_ped(0);
    report_collision(GPtr::from_addr(0xB6_BC90), this.into(), ped, s1, s2, from, GPtr::NULL, 1.0, 1.0, 0, 1);
}

fn spin_smoke(this: Vehicle, from: GPtr<u8>) {
    let mut m = [0f32; 7];
    let mp = GPtr::from_raw(m.as_mut_ptr()).cast::<u8>();
    let k9 = f32::from_bits(0x3F66_6666);
    fx_prt_mult_ctor(mp, k9, k9, 1.0, 0.5, 1.0, 1.0, 0.5);
    if !le(st0(vector_magnitude(GPtr::<u8>::cast::<u32>(this.ptr().byte_add(0x44)))), c(0x3E19_999A)) {
        set_pm(mp, 3, f32::from_bits(0x3E99_999A));
        set_pm(mp, 4, 0.5);
    }
    scale_by_class(this.into(), mp);
    let gas = ld(this.into(), 0x49C).fabs().to_f32();
    let k = f32::from_bits(0xC1F0_0000);
    let vx = st0(random_in_range(0.0, x(gas).fmul_m(this.move_speed().x().read()).fmul_m(k).to_f32()).to_f64())
    .to_f32();
    let vy = st0(random_in_range(0.0, x(gas).fmul_m(this.move_speed().y().read()).fmul_m(k).to_f32()).to_f64())
    .to_f32();
    let r = rand_at(0x6D_F299) % 10000;
    let vz = xi(r)
        .fmul_m(ONE_OVER_10000.get())
        .fmul_m(FOUR_FIFTHS.get())
        .to_f32();
    let mut vel = CVector::new(vx, vy, vz);
    let b = st0(random_in_range(0.5, 1.0).to_f64());
    set_pm(mp, 2, b.to_f32());
    let gg = b.fmul_m(k_09());
    set_pm(mp, 1, gg.to_f32());
    set_pm(mp, 0, gg.to_f32());
    fx_add_particle(
        g::<GPtr<u8>>(0xA9_AE24).read(),
        from,
        GPtr::from_raw(&mut vel).cast(),
        0.0f32.to_bits(),
        mp,
        (-1.0f32).to_bits(),
        f32::from_bits(this.contact_surface_brightness().read().to_bits()),
        f32::from_bits(0x3F19_999A),
        0,
    );
}

fn k_09() -> f32 {
    f32::from_bits(0x3F66_6666)
}

fn scale_by_class(this: GPtr<u8>, m: GPtr<u8>) -> bool {
    let vehicle = Vehicle::from(this);
    match vehicle.sub_kind().raw().read() as u32 {
        9 | 2 => {
            set_pm(m, 4, x(pm(m, 4)).fmul_m(HALF.get()).to_f32());
            true
        }
        10 => {
            set_pm(m, 4, x(pm(m, 4)).fmul_m(ONE_FIFTH.get()).to_f32());
            set_pm(m, 6, x(pm(m, 6)).fmul_m(THREE_TENTHS.get()).to_f32());
            true
        }
        _ => false,
    }
}

fn skid_smoke(this: Vehicle, from: GPtr<u8>, ts: f32) {
    let mut m = [0f32; 7];
    let mp = GPtr::from_raw(m.as_mut_ptr()).cast::<u8>();
    fx_prt_mult_ctor(
        mp,
        k_09(),
        k_09(),
        1.0,
        0.5,
        1.0,
        f32::from_bits(0x3F33_3333),
        f32::from_bits(0x3E99_999A),
    );
    let mut vel = CVector::new(0.0, 0.0, 0.5);
    let factor = if scale_by_class(this.into(), mp) { 3.0f32 } else { 2.0 };
    let mut travel = CVector::default();
    let tp = GPtr::from_raw(&mut travel).cast::<u8>();
    vector_mul_scalar(tp, this.ptr().byte_add(0x44), ts);
    let n = ftol32(st0(vector_magnitude(tp.cast::<u32>())).fmul_m(factor)).max(1);
    let nf = xi(n).to_f32();
    for i in 0..n {
        let b = st0(random_in_range(0.5, 1.0).to_f64());
        set_pm(mp, 2, b.to_f32());
        let gg = b.fmul_m(k_09());
        set_pm(mp, 1, gg.to_f32());
        set_pm(mp, 0, gg.to_f32());
        let t = xi(i).fdiv_m(nf).fsubr_m(ONE.get()).to_f32();
        let mut s = CVector::default();
        let sp = vector_mul_scalar(GPtr::from_raw(&mut s).cast(), tp, t);
        let mut p = CVector::default();
        let pp = GPtr::from_raw(&mut p).cast::<u8>();
        vector_sub(pp, from, sp);
        fx_add_particle(
            g::<GPtr<u8>>(0xA9_AE24).read(),
            pp,
            GPtr::from_raw(&mut vel).cast(),
            f32::from_bits(0x3E99_999A).to_bits(),
            mp,
            (-1.0f32).to_bits(),
            f32::from_bits(this.contact_surface_brightness().read().to_bits()),
            f32::from_bits(0x3F19_999A),
            0,
        );
    }
}

fn skid_mark(this: Vehicle, from: GPtr<u8>, wheel_id: i32, skid_type: u32, blood: GPtr<u8>, in_water: bool) {
    let mut p = rv(from, 0);
    let pp = GPtr::from_raw(&mut p).cast::<u8>();
    if this.model_index().read() == 0x1D7 {
        let mut o = CVector::default();
        let op = vector_mul_scalar(
            GPtr::from_raw(&mut o).cast(),
            this.matrix().get().ptr(),
            f32::from_bits(0x3E19_999A),
        );
        if wheel_id < 2 {
            vector_add_assign(pp, op);
        } else {
            vector_sub_assign(pp, op);
        }
    }
    if in_water {
        return;
    }
    let m = this.matrix().get();
    let width = st0(v_find_wheel_width(this.into(), (wheel_id as u32) & 1)).to_f32();
    skidmarks_register_one(
        (this.ptr().addr() as u32).wrapping_add(wheel_id as u32),
        pp,
        m.forward().x().read().to_bits(),
        m.forward().y().read().to_bits(),
        skid_type,
        blood,
        width,
    );
}

pub const HOOKS: &[HookReg] = &[HOOK_VEHICLE_ADD_SINGLE_WHEEL_PARTICLES];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
