//! The particles of a car hitting something
//! (`CAutomobile::dmgDrawCarCollidingParticles`). Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_core::rdata::{FOUR, MINUS_TEN};
use sa_core::views::{MatrixLink};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{ftol32, g, rd, x, xi};

use sa_world::bindings::entity_get_is_on_screen;
use sa_core::bindings::vector_normalise_and_mag;
use sa_world::bindings::fx_prt_mult_ctor;
use sa_world::bindings::fx_add_particle;
use sa_world::bindings::fx_add_sparks;
use sa_core::timer::TIME_STEP;
use sa_world::world::common::FX_SMOKE_HUGE;
use sa_core::views::Vector;
orig! {
    fn fx_add_debris(fx: GPtr<u8>, pos: GPtr<u8>, col: GPtr<u8>, scale: f32, amount: i32) = thiscall 0x49F750 => unported;
}

#[hook]
impl Automobile {
    /// Unless the weapon is 0 or 14: sparks at `pos` along the normalised move speed (`amount =
    /// (ftol(force) / 10 + 4) & 63`, force = |move speed| x -10).
    #[hook(addr = 0x6A6DC0, conv = thiscall, name = "CAutomobile::dmgDrawCarCollidingParticles", this = "CAutomobile",
           expect = "83 EC 4C 53 55",
           route = "L2", hazards = "x87-transcendental,heap-writes",
           recs = "driving",
           note = "fsqrt; creates particles (fx pools); the original keeps the spark force and the debris colour in its argument slots")]
    pub fn dmg_draw_car_colliding_particles(self, pos: GPtr<u8>, force: f32, weapon: u32) {
        let vector = Vector::from(pos);
        if entity_get_is_on_screen(self.into()) == 0 {
            return;
        }
        let f = ftol32(x(force));
        let fx: GPtr<u8> = GPtr::from_addr(0xA9_AE00);
        if weapon != 0 && weapon != 0xE {
            let mut dir = [self.move_speed().x().read().to_bits(), self.move_speed().y().read().to_bits(), self.move_speed().z().read().to_bits()];
            let dp: GPtr<u8> = GPtr::from_raw(&mut dir as *mut [u32; 3]).cast();
            let mag = X87::from_f64_exact(vector_normalise_and_mag(dp).to_f64());
            let mut p = [vector.x().bits().read(), vector.y().bits().read(), vector.z().bits().read()];
            let across = CVector::new(self.move_speed().x().read(), self.move_speed().y().read(), self.move_speed().z().read());
            let amount = ((f / 10) + 4) & 0x3F;
            let sf = mag.fmul_m(MINUS_TEN.get()).to_f32();
            fx_add_sparks(fx, GPtr::from_raw(&mut p as *mut [u32; 3]).cast(), dp, sf, amount, across, 1, f32::from_bits(0x3E99_999A), 1.0);
        }
        let mut mult = [0u32; 8];
        let mp: GPtr<u8> = GPtr::from_raw(&mut mult as *mut [u32; 8]).cast();
        let c4 = f32::from_bits(0x3ECC_CCCD);
        fx_prt_mult_ctor(mp, c4, c4, c4, f32::from_bits(0x3F19_999A), c4, 1.0, f32::from_bits(0x3DCC_CCCD));
        let mut vel = [0u32; 3];
        let m: MatrixLink = self.matrix().get();
        let vp = if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
        let a = x(vector.x().read()).fsub_m(rd::<f32>(vp, 0));
        let b = x(vector.y().read()).fsub_m(rd::<f32>(vp, 4));
        let c = x(vector.z().read()).fsub_m(rd::<f32>(vp, 8)).to_f32();
        let k = f32::from_bits(0x3F33_3333);
        let ax = a.fmul_m(k).to_f32();
        let by = b.fmul_m(k).to_f32();
        let cz = x(c).fmul_m(k);
        let mut pt = [
            x(ax).fadd_m(rd::<f32>(vp, 0)).to_f32(),
            x(by).fadd_m(rd::<f32>(vp, 4)).to_f32(),
            cz.fadd_m(rd::<f32>(vp, 8)).to_f32(),
        ];
        let ptp: GPtr<u8> = GPtr::from_raw(&mut pt as *mut [f32; 3]).cast();
        let ts = TIME_STEP.get();
        let sx = x(ts).fmul_m(self.move_speed().x().read());
        let sy = x(ts).fmul_m(self.move_speed().y().read());
        let sz = x(ts).fmul_m(self.move_speed().z().read());
        let len = sz.fmul(sz).fadd(sy.fmul(sy)).fadd(sx.fmul(sx)).fsqrt();
        let n = ftol32(len.fmul_m(FOUR.get())).max(1);
        for _ in 0..n {
            fx_add_particle(
                FX_SMOKE_HUGE.get(),
                ptp,
                GPtr::from_raw(&mut vel as *mut [u32; 3]).cast(),
                0.0f32.to_bits(),
                mp,
                (-1.0f32).to_bits(),
                f32::from_bits(0x3F99_999A),
                f32::from_bits(0x3F19_999A),
                0,
            );
        }
        let mx = x(self.move_speed().x().read());
        let my = x(self.move_speed().y().read());
        let mz = x(self.move_speed().z().read());
        let s2 = mx.fmul(mx).fadd(my.fmul(my)).fadd(mz.fmul(mz));
        if s2.fcom(x(0.0625)).test_any(0x41) {
            return;
        }
        let mut col = g::<u32>(0xB4_E480 + 4 * usize::from(self.primary_color().read())).read().to_le_bytes();
        let light = self.contact_surface_brightness().read();
        for ch in col.iter_mut().take(3) {
            *ch = ftol32(xi(i32::from(*ch)).fmul_m(light)) as u8;
        }
        fx_add_debris(fx, ptp, GPtr::from_raw(&mut col as *mut [u8; 4]).cast(), f32::from_bits(0x3D75_C28F), f / 100 + 1);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_DMG_DRAW_CAR_COLLIDING_PARTICLES];
