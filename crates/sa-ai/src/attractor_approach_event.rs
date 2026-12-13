//! `CPedAttractorManager::IsApproachable` (0x5EA220) and the `CEventAttractor` constructor (0x4AF350): the ambient
//! peds' attractor scan (batch `std11-ai-1`). Ported from the 1.0 US bytes (gta-reversed as a reading aid; where it
//! differs, the bytes are followed). Unverified (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use sa_world::bindings::entity_register_reference;
use sa_core::bindings::vector_from_multiply;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::multiply3x3;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use crate::bindings::is_wander_path_clear;

use sa_world::world::common::entity_pos as pos;

use sa_core::field::ptr_of as vp;
use crate::views::EventAttractor;
use sa_core::view::View;
use sa_core::rdata;
use sa_core::rdata::QUARTER_AT_86C534;

/// `CPedAttractorManager::IsApproachable(C2dEffectPedAttractor* fx, const CMatrix& mat, int32 slot, CPed* ped)`
/// (0x5EA220, cdecl). A shelter attractor (type +0x34 == 4): `CWorld::GetIsLineOfSightClear(ped position, mat * fx
/// position, buildings only)`. Otherwise, x87: C = `Multiply3x3(mat, fx +0x28)` (the forward direction, stored f32),
/// D = `mat * fx position`, P = the ped's position; fails unless `(C.z*P.z + C.x*P.x + C.y*P.y) - (D.x*C.x + (D.z*C.z
/// + D.y*C.y))` is above [0x858B50]; E = (f32(P.x - D.x), f32(P.y - D.y), 0) normalised; fails unless `(E.y*C.y +
/// C.z*E.z) + E.x*C.x` is above [0x86C534]; then AL = `IsWanderPathClear(P, D, 2.0, 0) == 4`.
///
/// Returns AL; EAX's upper bytes are the FPU status / pointer residue of the original (not reproduced).
#[hook(addr = 0x5EA220, conv = cdecl, name = "CPedAttractorManager::IsApproachable", expect = "83 EC 30 56 8B 74 24 38",
       route = "L2", hazards = "ax-al-return", recs = "grove-walk")]
pub fn is_approachable(fx: GPtr<u8>, mat: GPtr<u8>, _slot: i32, ped: GPtr<u8>) -> u8 {
    if rd::<u8>(fx, 0x34) == 4 {
        let mut d = [0f32; 3];
        vector_from_multiply(vp(&mut d), mat, fx);
        return world_get_is_line_of_sight_clear(pos(ped), vp(&mut d), 1, 0, 0, 0, 0, 0, 0);
    }
    let mut a = [rd::<f32>(fx, 0x28), rd::<f32>(fx, 0x2C), rd::<f32>(fx, 0x30)];
    let mut b = [0f32; 3];
    let r = multiply3x3(vp(&mut b), mat, vp(&mut a));
    let c = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
    let mut d = [0f32; 3];
    vector_from_multiply(vp(&mut d), mat, fx);
    let neg = x(d[2]).fmul_m(c[2]).fadd(x(d[1]).fmul_m(c[1])).fadd(x(d[0]).fmul_m(c[0])).fchs();
    let p = pos(ped);
    let (px, py, pz) = (rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8));
    let s = x(c[2]).fmul_m(pz).fadd(x(c[0]).fmul_m(px)).fadd(x(c[1]).fmul_m(py)).fadd(neg);
    if s.fcom(x(rdata::ZERO.get())).test_any(0x41) {
        return 0;
    }
    let mut e = [f32_of(x(px).fsub_m(d[0])), f32_of(x(py).fsub_m(d[1])), 0.0];
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut e)));
    let dot = x(e[1]).fmul_m(c[1]).fadd(x(c[2]).fmul_m(e[2])).fadd(x(e[0]).fmul_m(c[0]));
    if dot.fcom(x(QUARTER_AT_86C534.get())).test_any(0x41) {
        return 0;
    }
    u8::from(is_wander_path_clear(p, vp(&mut d), 2.0, 0) == 4)
}

#[hook]
impl EventAttractor {
    /// `CEventAttractor::CEventAttractor(C2dEffectPedAttractor* fx, CEntity* entity, bool avoid_looking)` (0x4AF350,
    /// thiscall, `ret 0xC`): the `CEventEditableResponse` base inline (+4 = 0, byte +8 = 0, byte +0xC = 1, word +0xE =
    /// 200, word +0x10 = 0xFFFF), +0x14 = fx, vtable 0x85B1B8, +0x18 = entity, byte +0x1C = avoid_looking; a set entity
    /// registers the reference at +0x18. Returns `this`.
    #[hook(addr = 0x4AF350, conv = thiscall, name = "CEventAttractor::Constructor", expect = "6A FF 68 48 9E 83 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk")]
    pub fn constructor(self, fx: GPtr<u8>, entity: GPtr<u8>, avoid: u32) -> GPtr<u8> {
        self.time_active().write(0);
        self.valid().write(false);
        self.add_to_event_group().write(true);
        self.task_id().write(0xC8);
        self.facial_expression_type().write(0xFFFF);
        self.f2d_effect().write(fx);
        self.vtable().write(0x85B1B8);
        self.entity().write(entity.into());
        self.avoid_looking_at_attractor().write_raw(avoid as u8);
        if !entity.is_null() {
            entity_register_reference(entity.into(), self.entity().ptr());
        }
        self.ptr()
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_IS_APPROACHABLE, HOOK_EVENT_ATTRACTOR_CONSTRUCTOR];

