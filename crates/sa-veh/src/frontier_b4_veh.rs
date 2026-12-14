//! Monster truck, plane and boat virtuals. Ported from the 1.0 US
//! bytes; gta-reversed as a reading aid only (the bytes win). Unverified (docs/verify/HOWTO.md).

use crate::views::MonsterTruck;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;

use crate::automobile_render::set_transmission_rotation;
use crate::bindings::set_component_rotation;
use crate::common::{f32_of, xi};
use sa_math::fpu::le_or_nan;

sa_core::globals! {
    list GLOBALS;
    /// `DUMPER_COL_ANGLEMULT`
    pub(crate) static DUMPER_COL_ANGLEMULT @ 0x8D33A8: f32 = 0.0002;
}

#[hook]
impl MonsterTruck {
    /// (copied when greater; a NaN keeps its value); `CAutomobile::PreRender`; the transmissions:
    /// frame +0x694 from +0x838 / +0x840 and wheel 0's position (`SetTransmissionRotation(...,
    /// true)`), frame +0x698 from +0x83C / +0x844 and wheel 1's (`false`); the dumper (model 406)
    /// turns its bed frame +0x6A0 about x by `+0x86C (u16) * 0x8D33A8`. A default-constructed stack
    /// `CMatrix` is destroyed at the end.
    #[hook(addr = 0x6C7DE0, conv = thiscall, name = "CMonsterTruck::PreRender", this = "CMonsterTruck", expect = "64 A1 00 00 00 00 6A FF 68 08 85 84 00",
           route = "L2", hazards = "heap-writes",
           note = "writes the frames' RwMatrix; the SEH frame is not reproduced")]
    pub fn pre_render(self) {
        use sa_stream::bindings::get_wheel_posn;
        use sa_world::bindings::matrix_dtor;
        for k in 0..4isize {
            let cur = crate::common::x(self.wheel_position().at(k as usize).read());
            let max = crate::common::x(self.suspension_spring_length().at(k as usize).read());
            if !le_or_nan(cur, max) {
                self.wheel_position().at(k as usize).bits().write(self.suspension_spring_length().at(k as usize).bits().read());
            }
        }
        crate::trailer_ai::automobile_pre_render(self.into());
        let mi = crate::common::model_info(i32::from(self.model_index().read() as i16));
        let mut mat = [0u32; 0x12];
        let m = sa_core::field::ptr_of(&mut mat);
        let mut w = [0f32; 3];
        let wp = GPtr::from_raw(w.as_mut_ptr()).cast::<u8>();
        get_wheel_posn(mi, 0, wp, 0);
        set_transmission_rotation(self.into(), self.car_nodes().at(19).read().into(), self.wheel_position().at(0).read(), self.wheel_position().at(2).read(), w[0], w[1], w[2], 1);
        get_wheel_posn(mi, 1, wp, 0);
        set_transmission_rotation(self.into(), self.car_nodes().at(20).read().into(), self.wheel_position().at(1).read(), self.wheel_position().at(3).read(), w[0], w[1], w[2], 0);
        if (self.model_index().read() as i16) == 0x196 {
            let bed = self.car_nodes().at(22).read();
            if !bed.is_none() {
                let angle = f32_of(xi(i32::from(self.misc_component_angle().read())).fmul_m(DUMPER_COL_ANGLEMULT.get()));
                set_component_rotation(self.into(), bed.into(), 0, angle, 1);
            }
        }
        matrix_dtor(m);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_MONSTER_TRUCK_PRE_RENDER];
