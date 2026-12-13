//! `CTaskComplexSmartFleePoint::SetFleePosition` (0x65C3C0) and `ComputeFleeDir` (0x65BE40) (batch `std12-ai-1`):
//! reached when an ambient ped flees from a point near CJ. Unreversed in gta-reversed; ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;

use sa_core::bindings::general_get_node_heading_from_vector as node_heading_from_vector;

use crate::common::*;
use sa_world::views::Ped;
use sa_core::view::View;
use crate::views::TaskComplexSmartFleePoint;

/// `CTaskComplexSmartFleePoint::SetFleePosition(const CVector& pos, float safeDistance, bool scream)` (0x65C3C0,
/// thiscall, `ret 0xC`). Unless the position (+0x18) and the distance (+0x2C) are all equal (`fcomp; test ah, 0x44`;
/// a NaN counts as different): position and distance stored, the new-flee-point flag (+0x41) set and the scream
/// byte (+0x24) stored.
#[hook(addr = 0x65C3C0, conv = thiscall, name = "CTaskComplexSmartFleePoint::SetFleePosition", expect = "D9 41 18 8B 54 24 04",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn smart_flee_point_set_flee_position(this: GPtr<u8>, pos: GPtr<u8>, dist: f32, scream: u32) {
    let task_complex_smart_flee_point = TaskComplexSmartFleePoint::from(this);
    let ne = |a: f32, b: f32| x(a).fcom(x(b)).test_parity(0x44);
    let changed = ne(task_complex_smart_flee_point.flee_point().x().read(), rd::<f32>(pos, 0))
        || ne(task_complex_smart_flee_point.flee_point().y().read(), rd::<f32>(pos, 4))
        || ne(task_complex_smart_flee_point.flee_point().z().read(), rd::<f32>(pos, 8))
        || ne(task_complex_smart_flee_point.safe_dist().read(), dist);
    if !changed {
        return;
    }
    for o in [0isize, 4, 8] {
        wr::<u32>(this, 0x18 + o, rd::<u32>(pos, o));
    }
    task_complex_smart_flee_point.safe_dist().write(dist);
    task_complex_smart_flee_point.has_flee_point_changed().write_raw(1);
    task_complex_smart_flee_point.do_scream().write_raw(scream as u8);
}

/// `CTaskComplexSmartFleePoint::ComputeFleeDir(CPed* ped)` (0x65BE40, thiscall, `ret 4`):
/// `GetNodeHeadingFromVector(f32(ped.x - flee.x), f32(ped.y - flee.y))` (flee point +0x18), its EAX returned.
#[hook(addr = 0x65BE40, conv = thiscall, name = "CTaskComplexSmartFleePoint::ComputeFleeDir", expect = "8B 54 24 04 8B 42 14",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn smart_flee_point_compute_flee_dir(this: GPtr<u8>, ped: Ped) -> u32 {
    let task_complex_smart_flee_point = TaskComplexSmartFleePoint::from(this);
    let m = ped.matrix().get();
    let p = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    let dy = x(rd::<f32>(p, 4)).fsub_m(task_complex_smart_flee_point.flee_point().y().read()).to_f32();
    let dx = x(rd::<f32>(p, 0)).fsub_m(task_complex_smart_flee_point.flee_point().x().read()).to_f32();
    node_heading_from_vector(f32::from_bits(dx.to_bits()), f32::from_bits(dy.to_bits())) as u32
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_SMART_FLEE_POINT_SET_FLEE_POSITION, HOOK_SMART_FLEE_POINT_COMPUTE_FLEE_DIR];
