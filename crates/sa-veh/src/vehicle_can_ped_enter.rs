//! `CVehicle::CanPedEnterCar` (0x6D1E80), asked by peds and the player near
//! cars on the native and web builds. Ported from the 1.0 US bytes.

use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::x87::X87;

use crate::common::{rd, x};

/// Of the three floats at `p + off` as `(x^2 + y^2) + z^2`.
fn len2(p: GPtr<u8>, off: isize) -> X87 {
    let (vx, vy, vz) = (x(rd::<f32>(p, off)), x(rd::<f32>(p, off + 4)), x(rd::<f32>(p, off + 8)));
    vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz))
}

#[hook(addr = 0x6D1E80, conv = thiscall, name = "CVehicle::CanPedEnterCar", this = "CVehicle",
       expect = "83 EC 0C 8B 41 14 83 C0 20",
       route = "L2", hazards = "ax-al-return", recs = "grove-walk,driving")]
pub fn vehicle_can_ped_enter_car(this: Vehicle) -> u8 {
    let up_z = rd::<f32>(this.matrix().get().into(), 0x28);
    if (this.kind().read().into_raw() as u32) != 9
        && !x(up_z).fcom(x(f32::from_bits(0x3DCC_CCCD))).test_parity(0x41)
        && !x(up_z).fcom(x(f32::from_bits(0xBDCC_CCCD))).test_any(0x01)
    {
        return 0;
    }
    let lim = x(f32::from_bits(0x3D23_D70B));
    if !len2(this.into(), 0x44).fcom(lim).test_any(0x41) {
        return 0;
    }
    u8::from(len2(this.into(), 0x50).fcom(lim).test_any(0x41))
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_VEHICLE_CAN_PED_ENTER_CAR];
