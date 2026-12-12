//! The sand / soft-ground drag of cars and bikes
//! (`DoSoftGroundResistance`). Ported from the 1.0 US bytes; gta-reversed as a reading aid (the bytes
//! win: the x87 operand order, the f32 stores of the intermediate vectors and the argument slot used
//! as a temporary are reproduced).

use sa_world::views::Vehicle;
use crate::rdata::{RAIL_TRACK_RESISTANCE, ONE_OVER_200_87102C, ONE_FIFTIETH_871330, THREE_TENTHS_871320};
use sa_core::rdata::{ONE, ONE_AND_ONE_FIFTH, ONE_FIFTH, THREE_FIFTHS};
use sa_core::views::{MatrixLink};
use crate::views::{AutomobileFlags};
use crate::views::{Automobile, Bike};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{rd, x};

use sa_world::bindings::get_adhesion_group;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_core::timer::TIME_STEP;
use sa_world::collision::surface::WET_ROADS;
use sa_core::view::View;

fn any_wheel(this: GPtr<u8>, ratio: isize, surface: isize, mut pred: impl FnMut(u8) -> bool) -> bool {
    (0..4isize).any(|k| {
        !x(rd::<f32>(this, ratio + 4 * k)).fcom(x(ONE.get())).test_parity(0x05) && pred(rd::<u8>(this, surface + 0x2C * k))
    })
}

fn is_sand(s: u8) -> bool {
    get_adhesion_group(GPtr::from_addr(0xB7_9538), u32::from(s)) == 4
}

fn exempt(this: Automobile) -> bool {
    let m = this.model_index().read();
    m == 0x1B9 || m == 0x1B0
}

fn dot_row(this: Vehicle, ms: [X87; 3], row: isize) -> X87 {
    let m = this.matrix().get();
    ms[2]
        .fmul_m(rd::<f32>(m.ptr(), row + 8))
        .fadd(ms[1].fmul_m(rd::<f32>(m.ptr(), row + 4)))
        .fadd(ms[0].fmul_m(rd::<f32>(m.ptr(), row)))
}

fn move_speed(this: GPtr<u8>) -> [X87; 3] {
    [x(rd::<f32>(this, 0x44)), x(rd::<f32>(this, 0x48)), x(rd::<f32>(this, 0x4C))]
}

/// The "mud" drag (surface 178): the horizontal move speed (the part along up.z removed) times
/// `-(timestep * mass * 0.003)` (the factor rounded to f32 through the argument slot).
fn mud_drag(this: Automobile) {
    let m = this.matrix().get();
    let ms = move_speed(this.into());
    let d = dot_row(this.into(), ms, 0x20);
    let dy = d.fmul_m(m.up().y().read()).to_f32();
    let dz = d.fmul_m(m.up().z().read()).to_f32();
    let hx = d.fmul_m(m.up().x().read()).fsubr_m(this.move_speed().x().read());
    let hy = x(this.move_speed().y().read()).fsub_m(dy);
    let hz = x(this.move_speed().z().read()).fsub_m(dz).to_f32();
    let k = x(TIME_STEP.get())
        .fmul_m(this.mass().read())
        .fmul_m(RAIL_TRACK_RESISTANCE.get())
        .fchs()
        .to_f32();
    let f = CVector::new(hx.fmul_m(k).to_f32(), hy.fmul_m(k).to_f32(), x(hz).fmul_m(k).to_f32());
    apply_move_force(this.into(), f);
}

#[hook]
impl Automobile {
    /// Otherwise on surface 178 the mud drag.
    #[hook(addr = 0x6A4AF0, conv = thiscall, name = "CAutomobile::DoSoftGroundResistance", this = "CAutomobile",
           expect = "83 EC 28 56 8B F1",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving", note = "fsqrt; the mud path keeps its factor in the argument slot")]
    pub fn do_soft_ground_resistance(self, flags: GPtr<u32>) {
        if !any_wheel(self.into(), 0x7D4, 0x747, is_sand) {
            if any_wheel(self.into(), 0x7D4, 0x747, |s| s == 0xB2) && !exempt(self) {
                mud_drag(self);
            }
            return;
        }
        // the exempt models fall through to the mud test, which exempts them again
        if exempt(self) {
            return;
        }
        let m: MatrixLink = self.matrix().get();
        let ms = move_speed(self.into());
        let d = dot_row(self.into(), ms, 0x20);
        let dx = d.fmul_m(m.up().x().read());
        let dy = d.fmul_m(m.up().y().read()).to_f32();
        let dz = d.fmul_m(m.up().z().read()).to_f32();
        let mut h = [
            ms[0].fsub(dx).to_f32(),
            x(self.move_speed().y().read()).fsub_m(dy).to_f32(),
            0.0,
        ];
        let hz80 = x(self.move_speed().z().read()).fsub_m(dz);
        h[2] = hz80.to_f32();
        let sum = hz80.fmul_m(h[2]).fadd(x(h[1]).fmul_m(h[1])).fadd(x(h[0]).fmul_m(h[0]));
        let c = f32::from_bits(0x3E99_999A);
        let mut f = if !sum.fcom(x(c).fmul_m(c)).test_any(0x41) {
            let s = sum.fsqrt();
            let hx = x(h[0]).fmul_m(c);
            let hy = x(h[1]).fmul_m(c);
            let hz = x(h[2]).fmul_m(c).to_f32();
            let inv = x(ONE.get()).fdiv(s);
            let inv32 = inv.to_f32();
            h[0] = inv.fmul(hx).to_f32();
            h[1] = hy.fmul_m(inv32).to_f32();
            h[2] = x(hz).fmul_m(inv32).to_f32();
            let mut v = s.fadd(s).fsubr_m(ONE.get());
            let lo = f32::from_bits(0x3E4C_CCCD);
            if !x(lo).fcom(v).test_any(0x41) {
                v = x(lo);
            }
            v.fmul_m(ONE_OVER_200_87102C.get())
        } else {
            self.automobile_flags().update(|f| f | AutomobileFlags::IS_BOGGED_DOWN_IN_SAND);
            x(ONE_OVER_200_87102C.get())
        };
        let hf = self.handling_flags_int_value().read() as u32;
        if hf & 0x20_0000 != 0 {
            f = f.fmul_m(f32::from_bits(0x3E99_999A));
        } else if hf & 0x10_0000 != 0 {
            f = f.fmul_m(THREE_FIFTHS.get());
        }
        let storm = WET_ROADS.get();
        if !x(storm).fcom(x(ONE_FIFTH.get())).test_any(0x41) {
            f = f.fmul(x(ONE_AND_ONE_FIFTH.get()).fsub_m(storm));
        }
        let tm = x(TIME_STEP.get()).fmul_m(self.mass().read());
        let k = f.fmul(tm).fchs();
        let force = CVector::new(x(h[0]).fmul(k).to_f32(), x(h[1]).fmul(k).to_f32(), x(h[2]).fmul(k).to_f32());
        apply_move_force(self.into(), force);
        flags.write(flags.read() | 8);
    }
}

fn bike_mud(this: GPtr<u8>) {
    mud_drag(this.into());
}

#[hook]
impl Bike {
    /// Otherwise on surface 178 the mud drag.
    #[hook(addr = 0x6B6D40, conv = thiscall, name = "CBike::DoSoftGroundResistance", this = "CBike",
           expect = "83 EC 18 56 8B F1",
           route = "L2", hazards = "none",
           recs = "driving", note = "the factor is kept in the argument slot")]
    pub fn do_soft_ground_resistance(self, flags: GPtr<u32>) {
        if !any_wheel(self.into(), 0x710, 0x683, is_sand) {
            if any_wheel(self.into(), 0x710, 0x683, |s| s == 0xB2) {
                bike_mud(self.into());
            }
            return;
        }
        let m: MatrixLink = self.matrix().get();
        let ms = move_speed(self.into());
        let d = dot_row(self.into(), ms, 0x20);
        let l4 = d.fmul_m(m.up().x().read()).to_f32();
        let l8 = d.fmul_m(m.up().y().read()).to_f32();
        let lc = d.fmul_m(m.up().z().read()).to_f32();
        let mut hx = x(self.move_speed().x().read()).fsub_m(l4);
        let mut hy = x(self.move_speed().y().read()).fsub_m(l8);
        let mut hz = x(self.move_speed().z().read()).fsub_m(lc).to_f32();
        if !x(self.gas_pedal().read()).fcom(x(THREE_TENTHS_871320.get())).test_any(0x41) {
            let sum = x(hz).fmul_m(hz).fadd(hy.fmul(hy)).fadd(hx.fmul(hx));
            let c = f32::from_bits(0x3E99_999A);
            if !x(c).fmul_m(c).fcom(sum).test_any(0x41) {
                flags.write(flags.read().wrapping_add(4));
            }
            let d2 = x(hz)
                .fmul_m(m.forward().z().read())
                .fadd(hy.fmul_m(m.forward().y().read()))
                .fadd(hx.fmul_m(m.forward().x().read()));
            let l10 = d2.fmul_m(m.forward().x().read()).to_f32();
            let l14 = d2.fmul_m(m.forward().y().read()).to_f32();
            let dz = d2.fmul_m(m.forward().z().read());
            hx = hx.fsub_m(l10);
            hy = hy.fsub_m(l14);
            hz = x(hz).fsub(dz).to_f32();
        }
        let k = x(TIME_STEP.get())
            .fmul_m(self.mass().read())
            .fmul_m(ONE_FIFTIETH_871330.get())
            .fchs();
        let k32 = k.to_f32();
        let force = CVector::new(k.fmul(hx).to_f32(), hy.fmul_m(k32).to_f32(), x(hz).fmul_m(k32).to_f32());
        apply_move_force(self.into(), force);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_DO_SOFT_GROUND_RESISTANCE, HOOK_BIKE_DO_SOFT_GROUND_RESISTANCE];
