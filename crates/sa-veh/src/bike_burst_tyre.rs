//! `CBike::BurstTyre` (0x6BEB20, vtable +0xB0). Ported
//! from the 1.0 US bytes with docs/re/specs/VEH/CBike.md as reading aid (gta-reversed has no body).

use sa_core::views::{PhysicalFlags};
use sa_core::view::View;
use crate::views::{Bike};
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::fpu::fcom_parity;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, rd, wr, x};

use sa_core::bindings::random_float_in_range;
use sa_pop::bindings::switch_vehicle_to_real_physics;
use sa_world::bindings::audio_add_event;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::bindings::vector_scale as scalar_mul_vector;

fn kick(this: GPtr<u8>, mass_off: isize) -> CVector {
    let c = sa_core::field::gf(0x8D322C);
    let k: X87 = random_float_in_range(-c, c).fmul_m(rd::<f32>(this, mass_off));
    let kf = f32_of(k);
    let m = rd::<GPtr<u8>>(this, 0x14);
    let z = f32_of(k.fmul_m(rd::<f32>(m, 8)));
    let y = f32_of(x(kf).fmul_m(rd::<f32>(m, 4)));
    let xx = f32_of(x(kf).fmul_m(rd::<f32>(m, 0)));
    CVector::new(xx, y, z)
}

fn forward(this: GPtr<u8>) -> CVector {
    let m = rd::<GPtr<u8>>(this, 0x14);
    CVector::new(rd::<f32>(m, 0x10), rd::<f32>(m, 0x14), rd::<f32>(m, 0x18))
}

#[hook]
impl Bike {
    /// The wheel is the component with 13 -> 0 and 15 -> 1 (any other value used as is, no bounds
    /// check, at +0x65C); an intact wheel bursts (status 1): audio event 0x5A, a simple-physics
    /// bike switches to real physics, with forces a random push along `right` (x mass) and a random
    /// twist (x turn mass, at the forward point); the result is true.
    #[hook(addr = 0x6BEB20, conv = thiscall, name = "CBike::BurstTyre", expect = "6A FF 64 A1 00 00 00 00 68 63 83 84 00",
           this = "CBike", route = "L2", hazards = "none",
           note = "GetRandomNumberInRange consumes rand(); the unreachable knock-off event branch (wheel 13) is not ported")]
    pub fn burst_tyre(self, comp: u8, apply_forces: u8) -> u8 {
        if (rd::<u8>(self.into(), 0x42B) as i8) < 0 || self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            return 0;
        }
        let w = match comp {
            13 => 0,
            15 => 1,
            c => c,
        };
        let mut result = 0u8;
        let st = self.ptr().byte_add(0x65C + isize::from(w));
        if rd::<u8>(st, 0) == 0 {
            wr::<u8>(st, 0, 1);
            audio_add_event(self.ptr().byte_add(0x138), 0x5A, 0.0);
            if self.info().status().get() == 2 {
                switch_vehicle_to_real_physics(self.into());
            }
            if apply_forces != 0 {
                let f = kick(self.into(), 0x8C);
                apply_move_force(self.into(), f);
                let t = kick(self.into(), 0x90);
                apply_turn_force(self.into(), t, forward(self.into()));
            }
            result = 1;
        }
        if GPtr::<u8>::from(self.driver().read()).is_null() {
            return result;
        }
        let one = x(sa_core::field::gf(0x871284));
        // `fcomp 1.0; test ah, 5; jnp`: below 1.0
        let below = |off: isize| !fcom_parity(x(rd::<f32>(self.into(), off)), one, 5);
        let go = match w {
            13 => below(0x720) || below(0x724),
            14 => below(0x728) || below(0x72C),
            _ => false,
        };
        if !go {
            return result;
        }
        let ms = self.ptr().byte_add(0x44);
        let (vx, vy, vz) = (x(rd::<f32>(ms, 0)), x(rd::<f32>(ms, 4)), x(rd::<f32>(ms, 8)));
        let s = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fsqrt();
        if sa_math::fpu::le_or_nan(s, x(sa_core::field::gf(0x8D3230))) {
            return result;
        }
        if self.info().status().get() == 0 && sa_math::fpu::le_or_nan(s, x(sa_core::field::gf(0x8D3234))) {
            return result;
        }
        if w == 13 {
            // unreachable: component 13 was remapped to wheel 0 above
            return result;
        }
        // fld [0x8D322C]; fmul turnMass; fadd st0, st0; fstp (f32 argument)
        let a = x(sa_core::field::gf(0x8D322C)).fmul_m(self.turn_mass().read());
        let k = f32_of(a.fadd(a));
        let mut out = [0f32; 3];
        let r = scalar_mul_vector(sa_core::field::ptr_of(&mut out), k, GPtr::<u8>::from(self.matrix().read()));
        let force = CVector::new(rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8));
        apply_turn_force(self.into(), force, forward(self.into()));
        result
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_BIKE_BURST_TYRE];
