//! `CHeli::PreRender`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_core::views::{PhysicalFlags};
use sa_core::rdata::{ONE, THREE_QUARTERS, TWO_AND_THREE_TENTHS};
use sa_core::view::View;
use crate::views::{Heli};
use sa_world::views::{Vehicle};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, g, jne_mask, jp5, model_info, rd, wr, x};

use crate::bindings::store_shadow_for_vehicle;
use crate::bindings::vehicle_pre_render;
use sa_core::bindings::matrix_attach;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::matrix_set_rotate_x;
use sa_core::bindings::matrix_set_rotate_z;
use sa_core::bindings::matrix_update_rw;
use sa_stream::bindings::get_wheel_posn;
use sa_stream::bindings::clock_get_is_time_in_range;
use sa_world::bindings::entity_get_col_model;
use crate::bindings::update_wheel_matrix;
orig! {
    fn add_heli_search_light(origin: GPtr<u8>, target: GPtr<u8>, radius: f32, power: u32, corona: u32, a: u32, shadow: u32) = cdecl 0x6C45B0 => unported;
    pub(crate) fn v_slot_d0(v: GPtr<u8>) = thiscall vslot 0xD0 => unported;
    pub(crate) fn do_heli_dust_effect(v: GPtr<u8>, a: f32, b: f32) = thiscall 0x6B0690 => unported;
}

use sa_core::field::ptr_of as buf;
use sa_core::timer::TIME_STEP;
use sa_world::views::VehicleFlags;

/// Rotates a frame through the shared `CMatrix`: attached to the frame's matrix, the rotation
/// replaced (`rotate`: `SetRotateX` / `SetRotateY` / `SetRotateZ` with the angle), the position
/// kept, the RW matrix updated. Shared by the heli rotors and the quad's axles.
pub(crate) fn spin(m: GPtr<u8>, frame: GPtr<u8>, angle: f32, rotate: fn(GPtr<u8>, f32)) {
    if frame.is_null() {
        return;
    }
    matrix_attach(m, frame.byte_add(0x10), 0);
    let saved = [rd::<f32>(m, 0x30), rd::<f32>(m, 0x34), rd::<f32>(m, 0x38)];
    rotate(m, angle);
    for (k, o) in [(0usize, 0x30isize), (1, 0x34), (2, 0x38)] {
        wr::<f32>(m, o, f32_of(x(rd::<f32>(m, o)).fadd_m(saved[k])));
    }
    matrix_update_rw(m);
}

#[hook]
impl Heli {
    #[hook(addr = 0x6C5420, conv = thiscall, name = "CHeli::PreRender", this = "CHeli",
           expect = "6A FF 68 88 84 84 00",
           route = "L2", hazards = "heap-writes",
           recs = "driving",
           note = "the rotor CMatrix lives on the Rust stack; writes the rotor frames' RwMatrix and the shadow list; the corona index passed to AddHeliSearchLight is `this + 0xB` as the original computes it; the SEH frame is not reproduced")]
    pub fn pre_render(self) {
        vehicle_pre_render(self.into());
        let mi = model_info(i32::from(self.model_index().read() as i16));
        let mut mat = [0u32; 0x12];
        let m = buf(&mut mat);
        if self.search_light_enabled().read_raw() != 0
            && !jne_mask(x(self.search_light_intensity().read()), x(0.0), 0x41)
            && clock_get_is_time_in_range(0x13, 6) != 0
        {
            let mut target = [self.search_light_target().x().read().to_bits(), self.search_light_target().y().read().to_bits(), self.search_light_target().z().read().to_bits()];
            let mut offset = [0u32, 0x4060_0000, 0xBE99_999A];
            let mut out = [0u32; 3];
            let r = matrix_mul_vec(buf(&mut out), GPtr::<u8>::from(self.matrix().read()), buf(&mut offset));
            add_heli_search_light(r, buf(&mut target), 20.0, self.search_light_intensity().read().to_bits(), (self.ptr().addr() as u32).wrapping_add(0xB), 1, 1);
        }
        entity_get_col_model(self.into());
        if self.vehicle_flags().byte_intersects(VehicleFlags::VEHICLE_COL_PROCESSED) {
            v_slot_d0(self.into());
            let handling = || Vehicle::from(self).handling_data().read();
            for wheel in 0..4i32 {
                let o = 4 * wheel as isize;
                let t = x(rd::<f32>(self.ptr(), 0x878 + o)).fdiv_m(rd::<f32>(self.ptr(), 0x888 + o)).fsubr_m(ONE.get());
                let v = f32_of(x(rd::<f32>(self.ptr(), 0x7D4 + o)).fsub(t).fdiv(x(ONE.get()).fsub(t)));
                let mut pos = [0u32; 3];
                get_wheel_posn(mi, wheel, buf(&mut pos), 1);
                let mut z = x(f32::from_bits(pos[2])).fadd_m(rd::<f32>(handling(), 0xB8));
                if !jne_mask(x(v), x(0.0), 0x41) {
                    z = z.fsub(x(v).fmul_m(rd::<f32>(self.ptr(), 0x878 + o)));
                }
                let cur = rd::<f32>(self.ptr(), 0x838 + o);
                if z.fcom(x(cur)).test_any(0x41)
                    && !(self.physical_flags().read().contains(PhysicalFlags::ADD_MOVING_COLLISION_SPEED) && (self.handling_flags_int_value().read() as u32) & 0x2_0000 != 0)
                {
                    z = z.fsub_m(cur).fmul_m(THREE_QUARTERS.get()).fadd_m(cur);
                }
                wr::<f32>(self.ptr(), 0x838 + o, f32_of(z));
            }
        }
        for node in [4, 7, 2, 5] {
            update_wheel_matrix(self.into(), node, 1);
        }
        let model = self.model_index().read() as i16;
        if model != 0x1D1 && model != 0x1F5 {
            do_heli_dust_effect(self.into(), 1.0, 1.0);
        }
        let ts = || TIME_STEP.get();
        let mut d = x(ts()).fmul_m(self.wheel_speed().at(1).read());
        if matches!(model, 0x1D5 | 0x1BF | 0x1E7 | 0x1E8 | 0x1F1) {
            d = d.fmul_m(g::<f32>(0x8D_33A0).read());
        }
        self.rotor_z().write((f32_of(d.fsubr_m(self.rotor_z().read() as f32))) as i32);
        let low = f32::from_bits(0xC0C9_0FDB);
        let two_pi = f32::from_bits(0x40C9_0FDB);
        if !jp5(x(self.rotor_z().read() as f32), x(low)) {
            let mut v = x(self.rotor_z().read() as f32);
            loop {
                v = v.fadd_m(two_pi);
                if jp5(v, x(low)) {
                    break;
                }
            }
            self.rotor_z().write((f32_of(v)) as i32);
        }
        let d = x(ts()).fmul_m(self.wheel_speed().at(1).read());
        let d = if model == 0x1A1 { d.fdouble() } else { d.fmul_m(TWO_AND_THREE_TENTHS.get()) };
        self.second_rotor_z().write((f32_of(d.fsubr_m(self.second_rotor_z().read() as f32))) as i32);
        if !jne_mask(x(self.second_rotor_z().read() as f32), x(two_pi), 0x41) {
            let mut v = x(self.second_rotor_z().read() as f32);
            loop {
                v = v.fsub_m(two_pi);
                if jne_mask(v, x(two_pi), 0x41) {
                    break;
                }
            }
            self.second_rotor_z().write((f32_of(v)) as i32);
        }
        spin(m, self.car_nodes().at(12).read().into(), self.rotor_z().read() as f32, matrix_set_rotate_z);
        spin(m, self.car_nodes().at(13).read().into(), self.rotor_z().read() as f32, matrix_set_rotate_z);
        spin(m, self.car_nodes().at(14).read().into(), self.second_rotor_z().read() as f32, matrix_set_rotate_x);
        spin(m, self.car_nodes().at(15).read().into(), self.second_rotor_z().read() as f32, matrix_set_rotate_x);
        store_shadow_for_vehicle(self.into(), 2);
        matrix_dtor(m);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_HELI_PRE_RENDER];
