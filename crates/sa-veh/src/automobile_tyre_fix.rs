//! `CAutomobile::BurstTyre` and `CAutomobile::Fix`. Ported from the
//! 1.0 US bytes; gta-reversed as a reading aid (the bytes win).

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::views::{PhysicalFlags};
use sa_core::views::{MatrixLink};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{rd};

use crate::bindings::dm_reset_damage_status;
use sa_world::bindings::dm_set_door_status;
use sa_world::bindings::dm_set_wheel_status;
use sa_world::bindings::get_wheel_status as dm_get_wheel_status;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_set_translate;
use sa_core::bindings::matrix_update_rw;
use sa_core::bindings::random_float_in_range;
use sa_rwcore::bindings::rp_clump_for_all_atomics;
use sa_world::bindings::stats_increment_stat;
use sa_world::bindings::audio_add_event;
use sa_core::bindings::matrix_ctor_rw;
use sa_pop::bindings::switch_vehicle_to_real_physics;
use sa_world::bindings::vector_scale as scalar_mul_vector;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_world::bindings::physical_apply_turn_force as apply_turn_force;
use sa_world::views::VehicleFlags;

fn kick(this: Automobile, mass_off: isize) -> CVector {
    let c = f32::from_bits(0x3CF5_C28F);
    let k = X87::from_f64_exact(random_float_in_range(-c, c).to_f64()).fmul_m(rd::<f32>(this.ptr(), mass_off)).to_f32();
    let mut out = [0f32; 3];
    let r = scalar_mul_vector(GPtr::from_raw(&mut out as *mut [f32; 3]).cast(), k, this.matrix().get().ptr());
    CVector::new(rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8))
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A32B0, conv = thiscall, name = "CAutomobile::BurstTyre", this = "CAutomobile",
           expect = "83 EC 0C 53 56",
           route = "L2", hazards = "none",
           recs = "driving", note = "GetRandomNumberInRange consumes rand() (its own call site)")]
    pub fn burst_tyre(self, comp: u8, apply_forces: u8) -> u8 {
        if self.model_index().read() == 0x1B0 || (rd::<u8>(self.ptr(), 0x42B) as i8) < 0 || self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            return 0;
        }
        let w = match comp {
            13 => 0,
            14 => 2,
            15 => 1,
            16 => 3,
            c => c,
        };
        let dm = self.ptr().byte_add(0x5A0);
        if dm_get_wheel_status(dm, i32::from(w) as u32) != 0 {
            return 0;
        }
        dm_set_wheel_status(dm, i32::from(w), 1);
        stats_increment_stat(0x81, 1.0);
        audio_add_event(self.ptr().byte_add(0x138), 0x5A, 0.0);
        if self.info().status().get() == 2 {
            switch_vehicle_to_real_physics(self.into());
        }
        if apply_forces != 0 {
            let f = kick(self, 0x8C);
            apply_move_force(self.into(), f);
            let t = kick(self, 0x90);
            let m: MatrixLink = self.matrix().get();
            let p = CVector::new(m.forward().x().read(), m.forward().y().read(), m.forward().z().read());
            apply_turn_force(self.into(), t, p);
            self.fake_physics().write(0);
        }
        1
    }

    #[hook(addr = 0x6A3440, conv = thiscall, name = "CAutomobile::Fix", this = "CAutomobile",
           expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the RwFrame modelling matrices and the atomic flags; the SEH frame is not reproduced")]
    pub fn fix(self) {
        let dm = self.ptr().byte_add(0x5A0);
        dm_reset_damage_status(dm);
        if HandlingData::from(Vehicle::from(self).handling_data().read()).model_flags().read().contains(HandlingModelFlags::NO_DOORS) {
            for d in 2..6 {
                dm_set_door_status(dm, d as u32, 4);
            }
        }
        self.vehicle_flags().byte_remove(VehicleFlags::IS_DAMAGED);
        rp_clump_for_all_atomics(self.rw_object().read(), 0x004C_7790, GPtr::<u8>::addr(GPtr::from_addr(2)) as u32);
        for k in 0..0x11isize {
            let node = rd::<GPtr<u8>>(self.ptr(), 0x668 + 4 * k);
            if node.is_null() {
                continue;
            }
            let mut buf = [0u32; 0x12];
            let m: GPtr<u8> = GPtr::from_raw(&mut buf as *mut [u32; 0x12]).cast();
            matrix_ctor_rw(m, node.byte_add(0x10), 0);
            matrix_set_translate(m, f32::from_bits(rd::<u32>(m, 0x30)), f32::from_bits(rd::<u32>(m, 0x34)), f32::from_bits(rd::<u32>(m, 0x38)));
            matrix_update_rw(m);
            matrix_dtor(m);
        }
        for w in 0..4 {
            dm_set_wheel_status(dm, w, 0);
        }
        for k in 0..4isize {
            self.panels().at(k as usize).frame_id().write(0xFFFF);
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_BURST_TYRE, HOOK_AUTOMOBILE_FIX];
