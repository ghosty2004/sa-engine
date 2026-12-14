//! The potential-walk-into-ped scanner `FUN_00606580` (batch `mvpk-ai-4`): called from `CEventScanner::ScanForEvents`,
//! raises `CEventPotentialWalkIntoPed` for a ped walking a go-to route into a nearby ped. Ported from the 1.0 US bytes.
//! Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::dtor_4ae7a0 as walk_into_ped_dtor;
use crate::bindings::intel_get_move_state_from_go_to_task;
use crate::bindings::task_is_go_to_task;
use sa_world::bindings::col_sphere_set;
use sa_core::bindings::ped_is_alive;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_core::bindings::vector_difference;
use sa_core::bindings::vector_dot_product;
use sa_world::bindings::vector_magnitude_sqr;
use crate::bindings::approx_equal;
use crate::bindings::walk_into_ped_ctor;
use sa_world::bindings::vector_mul_scalar as vector_mul;
orig! {
    /// `CColSphere::IntersectEdge(const CVector& a, const CVector& b, CVector& p1, CVector& p2)` (0x4100E0, `ret 0x10`)
    fn col_sphere_intersect_edge(s: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>, p1: GPtr<u8>, p2: GPtr<u8>) -> u8 = thiscall 0x4100E0 => unported;
}

use sa_world::world::common::entity_pos;
use crate::views::EventGroup;
use crate::views::PedIntelligence;
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::views::EntityFlags;
use sa_core::rdata::ZERO;
use sa_core::rdata::TWO_POINT_5;
use sa_core::rdata::ONE_AT_86CD90;
use sa_core::rdata::QUARTER_AT_86CD94;
use sa_core::rdata::ZERO_POINT_923;

/// `FUN_00606580(CPed* ped, int32 enabled)` (thiscall, `ret 8`; `this` unused). Nothing when `enabled` is 0, the ped
/// lacks flag +0x1C bit 0, its simplest active task is no go-to task, or the go-to move state is 1. `target` = that
/// task +0xC. Over the 16 nearby peds of the intelligence (+0x130): alive, with flag +0x1C bit 0, `d = other - ped`
/// position (`Difference`) with `(d.y*F.y + d.z*F.z) + d.x*F.x` above 0 (F = the ped matrix forward, read without a null
/// check), a 0.7 sphere at the other ped (material 0, flags 0, lighting 0xFF) that `IntersectEdge(ped position,
/// target)` hits, and `|d|²` below the best so far (start 2.5², f32) → the closest. With one: unless the closest also
/// runs a go-to task with `DotProduct(ped F, other F)` not below 0.923 and then (both move speeds +0x44 times 50 with z
/// zeroed: mine `a = |·|²`, its `b = |·|² + 0.25`, f32) the best above 1.0, `b` not `approxEqual(0, 0.01)` and `b`
/// above `a` → a stack `CEventPotentialWalkIntoPed(closest, target, move state)` into the ped's event group. The
/// original keeps the loop index, the best distance and `b` in its own argument slots.
#[hook(addr = 0x606580, conv = thiscall, name = "FUN_00606580", expect = "64 A1 00 00 00 00",
       route = "L2", hazards = "stack-residue", recs = "grove-walk",
       note = "the event and the sphere live on the Rust stack; argument slots reused as locals")]
pub fn walk_into_ped_scanner_scan(_this: GPtr<u8>, ped: Ped, enabled: u32) {
    if enabled == 0 || !ped.flags().byte_intersects(EntityFlags::USES_COLLISION) {
        return;
    }
    let intel = PedIntelligence::from(ped.intelligence().read());
    let task = tm_get_simplest_active_task(intel.ptr().byte_add(4));
    if task.is_null() || task_is_go_to_task(task) == 0 || intel_get_move_state_from_go_to_task(intel.into()) as u32 == 1 {
        return;
    }
    let target = task.byte_add(0xC);
    let r = TWO_POINT_5.get();
    let mut best = x(r).fmul_m(r).to_f32();
    let mut closest = GPtr::<u8>::from_addr(0);
    let mut d = [0f32; 3];
    let d_p: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
    let mut sphere = [0u32; 6];
    let sphere_p: GPtr<u8> = GPtr::from_raw(sphere.as_mut_ptr()).cast();
    let mut p1 = [0f32; 3];
    let mut p2 = [0f32; 3];
    for i in 0..16 {
        let other = GPtr::<u8>::from(intel.ped_scanner().entities().at(i as usize).read());
        if other.is_null() || ped_is_alive(other) as u8 == 0 || rd::<u8>(other, 0x1C) & 1 == 0 {
            continue;
        }
        let m = ped.matrix().get();
        vector_difference(d_p, entity_pos(other), entity_pos(ped.into()));
        let dot = x(rd::<f32>(d_p, 4))
            .fmul_m(m.forward().y().read())
            .fadd(x(rd::<f32>(d_p, 8)).fmul_m(m.forward().z().read()))
            .fadd(x(rd::<f32>(d_p, 0)).fmul_m(m.forward().x().read()));
        if dot.fcom(x(ZERO.get())).test_any(0x41) {
            continue;
        }
        col_sphere_set(sphere_p, f32::from_bits(0x3F33_3333).to_bits(), GPtr::<u8>::cast::<u32>(entity_pos(other)), 0, 0, 0xFF);
        if col_sphere_intersect_edge(
            sphere_p,
            entity_pos(ped.into()),
            target,
            GPtr::from_raw(p1.as_mut_ptr()).cast(),
            GPtr::from_raw(p2.as_mut_ptr()).cast(),
        ) == 0
        {
            continue;
        }
        let m2 = X87::from_f64_exact(vector_magnitude_sqr(d_p.cast::<u8>()).to_f64());
        if m2.fcom(x(best)).test_parity(5) {
            continue;
        }
        best = m2.to_f32();
        closest = other;
    }
    if closest.is_null() {
        return;
    }
    let s = tm_get_simplest_active_task(rd::<GPtr<u8>>(closest, 0x47C).byte_add(4));
    if !s.is_null()
        && task_is_go_to_task(s) != 0
        && !X87::from_f64_exact(vector_dot_product(ped.matrix().get().ptr().byte_add(0x10), rd::<GPtr<u8>>(closest, 0x14).byte_add(0x10)).to_f64())
            .fcom(x(ZERO_POINT_923.get()))
            .test_any(1)
    {
        let mut va = [0f32; 3];
        let mut vb = [0f32; 3];
        let va_p: GPtr<u8> = GPtr::from_raw(va.as_mut_ptr()).cast();
        let vb_p: GPtr<u8> = GPtr::from_raw(vb.as_mut_ptr()).cast();
        vector_mul(va_p, ped.ptr().byte_add(0x44), f32::from_bits(0x4248_0000));
        vector_mul(vb_p, closest.byte_add(0x44), f32::from_bits(0x4248_0000));
        wr::<f32>(va_p, 8, 0.0);
        wr::<f32>(vb_p, 8, 0.0);
        let a = X87::from_f64_exact(vector_magnitude_sqr(va_p.cast::<u8>()).to_f64()).to_f32();
        let b = X87::from_f64_exact(vector_magnitude_sqr(vb_p.cast::<u8>()).to_f64()).fadd_m(QUARTER_AT_86CD94.get()).to_f32();
        if !x(best).fcom(x(ONE_AT_86CD90.get())).test_any(0x41)
            && approx_equal(f32::from_bits(b.to_bits()), f32::from_bits(0), f32::from_bits(0x3C23_D70A)) == 0
            && !x(b).fcom(x(a)).test_any(0x41)
        {
            return;
        }
    }
    let ms = intel_get_move_state_from_go_to_task(ped.intelligence().read()) as u32;
    let mut ev = [0u32; 0x10];
    let ev_p: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
    walk_into_ped_ctor(ev_p, closest, target, ms);
    EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(ev_p.into(), 0);
    walk_into_ped_dtor(ev_p);
}

pub const HOOKS: &[HookReg] = &[HOOK_WALK_INTO_PED_SCANNER_SCAN];
