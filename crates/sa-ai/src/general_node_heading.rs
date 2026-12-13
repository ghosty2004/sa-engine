//! `CGeneral::GetNodeHeadingFromVector` (0x53CDC0, batch `std11-ai-1`): the 0..7 compass node of a direction (ped
//! wander and flee paths). Ported from the 1.0 US bytes; unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_core::bindings::general_get_radian_angle_between_points;
use sa_world::bindings::crt_floor;

use sa_core::rdata::ZERO;
use sa_core::rdata::TWO_PI;
use sa_core::rdata::EIGHT;
use sa_core::rdata::ONE_OVER_TWO_PI;
use sa_core::rdata::ZERO_POINT_3926991;

/// `CGeneral::GetNodeHeadingFromVector(float x, float y)` (0x53CDC0, cdecl), x87: a = `GetRadianAngleBetweenPoints(x,
/// y, 0, 0)`; below 0 → a + T (T = [0x858CBC]); a = T - a + [0x859F50]; not below T → a - T; then `_ftol(floor(double(a
/// * [0x8594F0] * [0x859000])))` in EAX (`_ftol`'s EDX is not reproduced).
#[hook(addr = 0x53CDC0, conv = cdecl, name = "CGeneral::GetNodeHeadingFromVector", expect = "8B 44 24 08 8B 4C 24 04 6A 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn general_get_node_heading_from_vector(x_: u32, y_: u32) -> u32 {
    let t = TWO_PI.get();
    let mut a = X87::from_f64_exact(general_get_radian_angle_between_points(f32::from_bits(x_), f32::from_bits(y_), f32::from_bits(0), f32::from_bits(0)).to_f64());
    if !a.fcom(x(ZERO.get())).test_parity(0x05) {
        a = a.fadd_m(t);
    }
    a = a.fsubr_m(t).fadd_m(ZERO_POINT_3926991.get());
    if !a.fcom(x(t)).test_any(0x01) {
        a = a.fsub_m(t);
    }
    let v = a.fmul_m(ONE_OVER_TWO_PI.get()).fmul_m(EIGHT.get()).to_f64();
    ftol32(X87::from_f64_exact(crt_floor(v))) as u32
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_GENERAL_GET_NODE_HEADING_FROM_VECTOR];
