//! WRITER-CLIMB (batch `climb-7`): `CTaskComplexFollowNodeRoute::CalcBlendRatio` (0x66EDC0), reached by wandering
//! peds in the native Grove Street runs. Ported from the 1.0 US bytes; x87 values stay unrounded where the original
//! keeps them in registers.

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::fnr_get_last_waypoint;
use crate::bindings::go_to_point_fine_base_ratio;

use crate::views::TaskComplexFollowNodeRoute;
use sa_core::view::View;
use sa_world::views::Ped;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::PI;
use sa_core::rdata::ONE;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::THREE_QUARTERS;

/// `|a - b|^2` as the original sums it: `(dz^2 + dy^2) + dx^2`, unrounded.
fn dist_sq(a: GPtr<u8>, b: GPtr<u8>) -> X87 {
    let dx = x(rd::<f32>(a, 0)).fsub_m(rd::<f32>(b, 0));
    let dy = x(rd::<f32>(a, 4)).fsub_m(rd::<f32>(b, 4));
    let dz = x(rd::<f32>(a, 8)).fsub_m(rd::<f32>(b, 8));
    dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx))
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `float CTaskComplexFollowNodeRoute::CalcBlendRatio(CPed* ped, bool slowing)` (0x66EDC0, `ret 8`, ST0).
    ///
    /// Slowing: `d^2` from the ped to the current route point (route +0x30, index +0x38) against the slow-down radius
    /// +0x50; otherwise from the last waypoint to the ped against +0x54. Outside the radius (`d^2 >= r^2`, or
    /// unordered): -1 ([0x858C1C]). Inside: `t = clamp(d^2 / r^2, 0, 1)`, `v = (cos(t pi) * 0.5 + 0.5) * (+0x58
    /// slowing, else +0x5C)` stored as f32, `w = BaseRatio(move state +0x18) - v` stored; the result is `BaseRatio(4) +
    /// 0.75` when that exceeds `w` (ordered, unrounded), else `w`.
    #[hook(addr = 0x66EDC0, conv = thiscall, name = "CTaskComplexFollowNodeRoute::CalcBlendRatio",
           expect = "83 EC 0C 53 8A 5C 24 18",
           route = "L2", hazards = "x87-transcendental", recs = "grove-walk",
           note = "fcos; the result may be an unrounded ST0")]
    pub fn calc_blend_ratio(self, ped: Ped, slowing: u32) -> X87 {
        let slowing = slowing as u8 != 0;
        let m = ped.matrix().get().ptr();
        let pos = if m.is_null() { ped.placement().ptr() } else { m.byte_add(0x30) };
        let (sq, r) = if slowing {
            let pt = self.pt_route().read().byte_add((self.curr_pt_idx().read() as i32) as isize * 12 + 4);
            (dist_sq(pt, pos), self.speed_decrease_dist().read())
        } else {
            let mut out = [0u32; 3];
            let w = fnr_get_last_waypoint(self.ptr(), GPtr::from_raw(out.as_mut_ptr()).cast(), ped.ptr());
            (dist_sq(pos, w), self.speed_increase_dist().read())
        };
        let r2 = x(r).fmul(x(r));
        if sq.fcom(r2).test_parity(0x05) {
            return x(MINUS_ONE.get());
        }
        let mut t = sq.fdiv(r2);
        if !t.fcom(x(ZERO.get())).test_parity(0x05) {
            t = x(ZERO.get());
        } else if !t.fcom(x(ONE.get())).test_any(0x41) {
            t = x(ONE.get());
        }
        let half = HALF.get();
        let k = if slowing { self.speed_decrease_amt().read() } else { self.speed_increase_amt().read() };
        let v = t.fmul_m(PI.get()).fcos().fmul_m(half).fadd_m(half).fmul_m(k).to_f32();
        let w = X87::from_f64_exact(go_to_point_fine_base_ratio(self.move_state().read() as u32)).fsub_m(v).to_f32();
        let top = X87::from_f64_exact(go_to_point_fine_base_ratio(4)).fadd_m(THREE_QUARTERS.get());
        if top.fcom(x(w)).test_any(0x41) {
            return x(w);
        }
        top
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CALC_BLEND_RATIO];
