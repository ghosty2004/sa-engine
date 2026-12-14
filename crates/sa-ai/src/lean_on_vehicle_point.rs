//! WRITER-NATIVE (batch `native-13`): 0x664770, `CTaskGoToVehicleAndLean`'s lean-point helper (called by its
//! `CreateFirstSubTask` 0x664D40 and `ControlSubTask` 0x664E60). Ported from the 1.0 US bytes.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_core::bindings::matrix_mul_vec;
use sa_world::views::Vehicle;
use crate::views::TaskGoToVehicleAndLean;

/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8)
const MODEL_INFO_PTRS: usize = 0xA9_B0C8;

use sa_world::world::common::entity_pos as pos;
use sa_world::views::Ped;

/// `CVector CTaskGoToVehicleAndLean::<lean point>(CPed* ped)` (0x664770, thiscall with the result pointer first,
/// `ret 8`).
///
/// The vehicle is +0xC. `side = right . (ped - vehicle)` (`(rz dz + ry dy) + rx dx`; without a matrix the right
/// vector is `(cos h, sin h, 0)` of the heading +0x10). On the right (`side > 0`, ordered): `+0x15 = 1` and the
/// local point `(bbox.max.x + 0.5, 0, 0)`, else `+0x15 = 0` and `(bbox.min.x - 0.5, 0, 0)`; the result is the
/// vehicle matrix times that point (`CMatrix * CVector` on +0x14, null without a matrix as in the original).
#[hook(addr = 0x664770, conv = thiscall, name = "FUN_00664770",
       expect = "83 EC 30 8B 51 0C 0F BF 42 22",
       route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
       note = "returns the CVector through the hidden pointer (first stack argument)")]
pub fn go_to_vehicle_and_lean_point(this: GPtr<u8>, out: GPtr<u8>, ped: Ped) -> GPtr<u8> {
    let task_go_to_vehicle_and_lean = TaskGoToVehicleAndLean::from(this);
    let veh = GPtr::<u8>::from(task_go_to_vehicle_and_lean.vehicle().read());
    let info = g::<GPtr<u8>>(MODEL_INFO_PTRS).wrapping_index(i32::from(Vehicle::from(veh).model_index().read() as i16)).read();
    let col = rd::<GPtr<u8>>(info, 0x14);
    let min_x = rd::<f32>(col, 0);
    let max_x = rd::<f32>(col, 0xC);
    let vp = pos(veh);
    let pp = pos(ped.into());
    let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(vp, 0));
    let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(vp, 4));
    let dz = x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(vp, 8));
    let m = GPtr::<u8>::from(Vehicle::from(veh).matrix().read());
    let (rx, ry, rz) = if !m.is_null() {
        (x(rd::<f32>(m, 0)), x(rd::<f32>(m, 4)), x(rd::<f32>(m, 8)))
    } else {
        let h = Vehicle::from(veh).placement().heading().read();
        (x(h).fcos(), x(h).fsin(), x(0.0))
    };
    let side = rz.fmul(dz).fadd(ry.fmul(dy)).fadd(rx.fmul(dx));
    let lx = if side.fcom(x(0.0)).test_any(0x41) {
        task_go_to_vehicle_and_lean.field_15().write_raw(0);
        x(min_x).fsub_m(0.5)
    } else {
        task_go_to_vehicle_and_lean.field_15().write_raw(1);
        x(max_x).fadd_m(0.5)
    };
    let mut local = [lx.to_f32(), 0.0f32, 0.0f32];
    matrix_mul_vec(out.cast::<u8>(), GPtr::<u8>::from(Vehicle::from(veh).matrix().read()), GPtr::from_raw(&mut local as *mut [f32; 3]).cast());
    out
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_GO_TO_VEHICLE_AND_LEAN_POINT];
