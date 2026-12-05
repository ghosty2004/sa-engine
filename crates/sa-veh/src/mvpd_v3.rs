//! `CBike` water handling. Ported from the 1.0 US
//! bytes; gta-reversed as a reading aid. Where they differ, the bytes win.

use crate::rdata::{ONE_AND_ONE_TWENTIETH, ONE_OVER_125};
use sa_core::rdata::{HALF, ONE, ONE_AND_A_HALF, ONE_HUNDREDTH, ONE_TWENTIETH};
use sa_core::view::View;
use sa_world::views::{Ped};
use crate::views::{Bike};
use sa_core::views::{PhysicalFlags};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, g, rd, wr, x};

use sa_stream::bindings::ped_is_player;
use sa_world::bindings::buoyancy_process;
use sa_world::bindings::damage_calc_compute_damage_response;
use sa_world::bindings::damage_calc_ctor;
use sa_world::bindings::damage_calc_dtor;
use sa_world::bindings::event_damage_affects_ped;
use sa_world::bindings::event_damage_ctor;
use sa_world::bindings::event_damage_dtor;
use sa_world::bindings::event_group_add;
use sa_world::bindings::kob_ctor;
use crate::bindings::kob_dtor;
use sa_world::bindings::player_handle_breath;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;

const TIME_STEP: usize = 0xB7_CB5C;

/// Compressions is below 1.0 (`test ah, 5; jnp`).
fn any_compressed(this: GPtr<u8>) -> bool {
    (0..4).any(|k| !x(rd::<f32>(this, 0x710 + 4 * k)).fcom(x(1.0)).test_parity(0x05))
}

fn occupant_in_water(this: GPtr<u8>, ped: GPtr<u8>, is_driver: bool) {
    wr::<u32>(ped, 0x40, rd::<u32>(ped, 0x40) | 0x800_0000);
    if is_driver {
        if ped_is_player(ped) == 0 && rd::<u8>(this, 0x614) & 4 != 0 {
            return;
        }
        if ped_is_player(ped) != 0 {
            player_handle_breath(ped, 1, 0x3F80_0000);
        }
    } else {
        if ped_is_player(ped) != 0 {
            player_handle_breath(ped, 1, 0x3F80_0000);
        }
        if ped_is_player(ped) == 0 && rd::<u8>(this, 0x614) & 4 != 0 {
            return;
        }
    }
    let group = |p: GPtr<u8>| rd::<GPtr<u8>>(p, 0x47C).byte_add(0x68);
    if !any_compressed(this) {
        let mut ev = [0u32; 0x20];
        let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
        kob_ctor(
            evp,
            this,
            this.byte_add(0x44),
            this.byte_add(0xE0),
            rd::<u32>(this, 0xD8),
            f32::from_bits(0),
            0x35,
            0,
            0,
            GPtr::NULL,
            u32::from(is_driver),
            0,
        );
        event_group_add(group(ped), evp, 0);
        if is_driver {
            wr::<u8>(this, 0x428, rd::<u8>(this, 0x428) & 0xEF);
        }
        kob_dtor(evp);
        return;
    }
    if ped_is_player(ped) != 0 {
        return;
    }
    let mut calc = [0u32; 8];
    let cp = GPtr::from_raw(calc.as_mut_ptr()).cast::<u8>();
    damage_calc_ctor(cp, this.addr() as u32, f32::from_bits(g::<u32>(TIME_STEP).read()).to_bits(), 0x35, 3, 0);
    let mut ev = [0u32; 0x20];
    let evp = GPtr::from_raw(ev.as_mut_ptr()).cast::<u8>();
    event_damage_ctor(evp, this, g::<u32>(0xB7_CB84).read(), 0x35, 3, 0, 0, 1);
    if event_damage_affects_ped(evp, ped) != 0 {
        damage_calc_compute_damage_response(cp, ped, evp.byte_add(0x38), 1);
    } else {
        wr::<u8>(evp, 0x42, 1);
    }
    event_group_add(group(ped), evp, 0);
    event_damage_dtor(evp);
    damage_calc_dtor(cp);
}

#[hook]
impl Bike {
    #[hook(addr = 0x6B5FB0, conv = thiscall, name = "CBike::ProcessBuoyancy", this = "CBike", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "x87-transcendental",
           recs = "driving",
           note = "pow through orig::x87_binary(0x822130); event objects on the Rust stack (sizes assumed <= 0x80)")]
    pub fn process_buoyancy(self) {
        let mut centre = CVector::default();
        let mut force = CVector::default();
        let ok = buoyancy_process(
            GPtr::from_addr(0xC1_C890),
            self.into(),
            f32::from_bits(self.buoyancy_constant().read().to_bits()),
            GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut centre).cast()),
            GPtr::<u8>::cast::<sa_math::vector::CVector>(GPtr::from_raw(&mut force).cast()),
        );
        if ok == 0 {
            wr::<u8>(self.into(), 0x42B, rd::<u8>(self.into(), 0x42B) & 0xBF);
            self.physical_flags().update(|f| f.difference(PhysicalFlags::SUBMERGED_IN_WATER | PhysicalFlags::TOUCHING_WATER));
            return;
        }
        self.physical_flags().update(|f| f | PhysicalFlags::TOUCHING_WATER);
        apply_move_force(self.into(), force);
        apply_turn_force(self.into(), force, centre);
        let ts = g::<f32>(TIME_STEP).read();
        let t = if x(ONE_HUNDREDTH.get()).fcom(x(ts)).test_any(0x41) { x(ts) } else { x(ONE_HUNDREDTH.get()) };
        let mut imm = f32_of(t.fmul_m(self.mass().read()).fmul_m(ONE_OVER_125.get()).fdivr_m(force.z));
        let lim = x(self.mass().read()).fmul_m(ONE_OVER_125.get());
        if !lim.fcom(x(self.buoyancy_constant().read())).test_any(0x41) {
            imm = f32_of(lim.fdiv_m(self.buoyancy_constant().read()).fmul_m(imm).fmul_m(ONE_AND_ONE_TWENTIETH.get()));
        }
        if rd::<u8>(self.into(), 0x40) & 1 != 0 {
            imm = f32_of(x(imm).fmul_m(ONE_AND_A_HALF.get()));
        }
        let k = x(imm).fmul_m(ONE_TWENTIETH.get()).fsubr_m(ONE.get());
        let damp = if x(HALF.get()).fcom(k).test_any(0x41) { f32_of(k) } else { 0.5 };
        let p = X87::from_f64_exact(sa_core::orig::x87_binary(0x82_2130, x(damp).to_f64(), x(ts).to_f64()));
        for off in [0x44, 0x48, 0x4C, 0x50, 0x54, 0x58] {
            wr::<f32>(self.into(), off, f32_of(p.fmul_m(rd::<f32>(self.into(), off))));
        }
        let in_water = if !x(imm).fcom(x(0.8)).test_any(0x41) {
            true
        } else if x(imm).fcom(x(0.4)).test_any(0x41) {
            false
        } else {
            (0..4).any(|k| !x(rd::<f32>(self.into(), 0x710 + 4 * k)).fcom(x(1.0)).test_parity(0x44))
        };
        if !in_water {
            self.physical_flags().update(|f| f.difference(PhysicalFlags::SUBMERGED_IN_WATER));
            wr::<u8>(self.into(), 0x42B, rd::<u8>(self.into(), 0x42B) & 0xBF);
            return;
        }
        wr::<u8>(self.into(), 0x42B, rd::<u8>(self.into(), 0x42B) | 0x40);
        self.physical_flags().update(|f| f | PhysicalFlags::SUBMERGED_IN_WATER);
        if !x(self.move_speed().z().read()).fcom(x(f32::from_bits(0xBDCC_CCCD))).test_parity(0x05) {
            self.move_speed().z().write(f32::from_bits(0xBDCC_CCCD));
        }
        let driver: Ped = self.driver().get();
        if driver.is_null() {
            wr::<u8>(self.into(), 0x428, rd::<u8>(self.into(), 0x428) & 0xEF);
        } else {
            occupant_in_water(self.into(), driver.into(), true);
        }
        let mut i = 0u32;
        while i < u32::from(self.max_passengers().read()) {
            let p = rd::<GPtr<u8>>(self.into(), 0x464 + 4 * i as isize);
            if !p.is_null() {
                occupant_in_water(self.into(), p, false);
            }
            i += 1;
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_BIKE_PROCESS_BUOYANCY];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];
