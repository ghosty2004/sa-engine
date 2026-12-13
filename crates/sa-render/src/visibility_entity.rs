//! `CVisibilityPlugins::RenderEntity` and the fading helpers (batch `std9-render-7`): `CalculateFadingAtomicAlpha`,
//! `RenderFadingAtomic`, `RenderFadingClump`. Ported from the 1.0 US bytes (gta-reversed's versions as a reading aid).
//! Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{ftol32, g, rd, x, xi};

use crate::bindings::render_atomic_with_alpha;
use crate::bindings::render_one_non_road;
use sa_rwcore::bindings::rp_clump_for_all_atomics as clump_for_all_atomics;
orig! {
    /// `G->dOpenDevice.fpRenderStateSet(state, value)` (`[G] + 0x20`)
    fn rw_render_state_set(state: u32, value: u32) -> u32 = cdecl table 0xC97B24 0x20 => unported;
    /// `CVisibilityPlugins::CalculateFadingAtomicAlpha(CBaseModelInfo*, CEntity*, float dist)` (0x732500)
    fn calculate_fading_atomic_alpha_call(mi: GPtr<u8>, e: GPtr<u8>, dist: u32) -> i32 = cdecl 0x732500 => calculate_fading_atomic_alpha;
    /// `CVisibilityPlugins::RenderFadingAtomic(CBaseModelInfo*, RpAtomic*, int32 alpha)` (0x732610)
    fn render_fading_atomic_call(mi: GPtr<u8>, a: GPtr<u8>, alpha: i32) = cdecl 0x732610 => render_fading_atomic;
    /// `CVisibilityPlugins::RenderFadingClump(CBaseModelInfo*, RpClump*, int32 alpha)` (0x732680)
    fn render_fading_clump_call(mi: GPtr<u8>, c: GPtr<u8>, alpha: i32) = cdecl 0x732680 => render_fading_clump;
    /// `CEntity::SetupLighting()` (vtable +0x4C, AL) / `RemoveLighting(bool)` (+0x50)
    fn entity_setup_lighting(e: GPtr<u8>) -> u8 = thiscall vslot 0x4C => unported;
    fn entity_remove_lighting(e: GPtr<u8>, b: u32) = thiscall vslot 0x50 => unported;
}

/// `CModelInfo::ms_modelInfoPtrs`, `CGame::currArea`, `TheCamera.m_fLODDistMultiplier`, the fade distance offset
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
const CURR_AREA: usize = 0xB72914;
/// `CVisibilityPlugins::RenderAtomicWithAlphaCB` (0x732660)
const RENDER_ATOMIC_WITH_ALPHA_CB: u32 = 0x732660;

use sa_core::field::gf as c;
use crate::renderer::LOW_LOD_DIST_SCALE;
use sa_core::rdata;
use sa_stream::modelinfo::atomic::LOD_DIST_MULTIPLIER;
use sa_core::views::Entity;
use sa_stream::views::BaseModelInfo;
use sa_core::views::EntityFlags;

sa_core::globals! {
    list GLOBALS;
    pub static FADE_OFFSET @ 0xB76848: f32 = 0.0;
}


/// `CVisibilityPlugins::CalculateFadingAtomicAlpha(CBaseModelInfo* mi, CEntity* e, float dist)` (0x732500, cdecl):
/// `a = min'(colModel radius + [0xB76848], LOD multiplier * lodDistance)`; without a LOD entity (+0x30) and with
/// `b = min'(lodDistance, a)` above 150 the fade range is `b / 15 + 10` (else 20); flag bit 8 of +0x1C scales `a`
/// by [0x8CD804]; `min'((a + 20 - dist) / range, 1) * alpha byte (+0xC)` through `_ftol`.
#[hook(addr = 0x732500, conv = cdecl, name = "CVisibilityPlugins::CalculateFadingAtomicAlpha", expect = "51 8B 4C 24 08 8B 41 14",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn calculate_fading_atomic_alpha(mi: BaseModelInfo, e: Entity, dist: u32) -> i32 {
    let mut range = 20.0f32;
    let r = x(rd::<f32>(mi.col_model().read().into(), 0x24)).fadd_m(FADE_OFFSET.get());
    let lodm = x(LOD_DIST_MULTIPLIER.get()).fmul_m(mi.draw_distance().read()).to_f32();
    let mut a = if x(lodm).fcom(r).test_parity(0x05) { r } else { x(lodm) };
    if (e.lod_index().read() as u32) == 0 {
        let lod = x(mi.draw_distance().read());
        let b = if !lod.fcom(a).test_parity(0x05) { lod } else { a };
        if !b.fcom(x(rdata::ONE_HUNDRED_FIFTY.get())).test_any(0x41) {
            range = b.fmul_m(rdata::ONE_FIFTEENTH.get()).fadd_m(rdata::TEN.get()).to_f32();
        }
    }
    if e.flags().read().bits() & 0x100 != 0 {
        a = a.fmul_m(LOW_LOD_DIST_SCALE.get());
    }
    let mut t = a.fadd_m(rdata::TWENTY.get()).fsub_m(f32::from_bits(dist)).fdiv_m(range);
    if !t.fcom(x(c(0x858624))).test_any(0x41) {
        t = x(c(0x858624));
    }
    ftol32(xi(i32::from(mi.alpha().read())).fmul(t))
}

/// `CVisibilityPlugins::RenderFadingAtomic(mi, atomic, alpha)` (0x732610, cdecl): additive models (+0x12 bit 2) with
/// dest blend ONE; `RenderAtomicWithAlpha`; dest blend back to INVSRCALPHA.
#[hook(addr = 0x732610, conv = cdecl, name = "CVisibilityPlugins::RenderFadingAtomic", expect = "56 8B 74 24 08 F6 46 12",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn render_fading_atomic(mi: BaseModelInfo, atomic: GPtr<u8>, alpha: i32) {
    if mi.flags_upper_byte().read() & 4 != 0 {
        rw_render_state_set(0xB, 2);
    }
    render_atomic_with_alpha(atomic, alpha);
    if mi.flags_upper_byte().read() & 4 != 0 {
        rw_render_state_set(0xB, 6);
    }
}

/// `CVisibilityPlugins::RenderFadingClump(mi, clump, alpha)` (0x732680, cdecl): as `RenderFadingAtomic` over
/// `RpClumpForAllAtomics(clump, RenderAtomicWithAlphaCB, &alpha)`.
#[hook(addr = 0x732680, conv = cdecl, name = "CVisibilityPlugins::RenderFadingClump", expect = "56 8B 74 24 08 F6 46 12",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn render_fading_clump(mi: BaseModelInfo, clump: GPtr<u8>, alpha: i32) {
    if mi.flags_upper_byte().read() & 4 != 0 {
        rw_render_state_set(0xB, 2);
    }
    let mut a = alpha;
    clump_for_all_atomics(clump, RENDER_ATOMIC_WITH_ALPHA_CB, GPtr::<u8>::addr(GPtr::from_raw(&raw mut a).cast()) as u32);
    if mi.flags_upper_byte().read() & 4 != 0 {
        rw_render_state_set(0xB, 6);
    }
}

/// `CVisibilityPlugins::RenderEntity(void* entity, float dist)` (0x732B40, cdecl): nothing without an RW object.
/// Models without z-write (+0x12 bit 3) turn it off around the draw. A fading entity (+0x1C bit 15): alpha
/// reference 0, the fading alpha, "being rendered" (bit 13) set, culling off unless back-face culled (bit 27),
/// `SetupLighting`, `RenderFadingAtomic` / `RenderFadingClump` by the RW object type, `RemoveLighting`, the flags and
/// culling restored. Otherwise alpha reference 0 (in an interior or without z-write) or 100 and
/// `CRenderer::RenderOneNonRoad`.
#[hook(addr = 0x732B40, conv = cdecl, name = "CVisibilityPlugins::RenderEntity", expect = "56 8B 74 24 08 8B 46 18",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn render_entity(e: Entity, dist: u32) {
    if e.rw_object().bits().read() == 0 {
        return;
    }
    let model = (e.model_index().read() as i16) as isize;
    let mi = BaseModelInfo::from(g::<GPtr<u8>>(MODEL_INFO_PTRS + 4 * model as usize).read());
    if mi.flags_upper_byte().read() & 8 != 0 {
        rw_render_state_set(8, 0);
    }
    if e.flags().read().bits() & 0x8000 != 0 {
        rw_render_state_set(0x1E, 0);
        let alpha = calculate_fading_atomic_alpha_call(mi.into(), e.into(), dist);
        let f = e.flags().read().bits() | 0x2000;
        e.flags().write(EntityFlags::from_bits_retain(f));
        if f & 0x800_0000 == 0 {
            rw_render_state_set(0x14, 1);
        }
        let lit = entity_setup_lighting(e.into());
        let obj = e.rw_object().read();
        if rd::<u8>(obj, 0) == 1 {
            render_fading_atomic_call(mi.into(), obj, alpha);
        } else {
            render_fading_clump_call(mi.into(), obj, alpha);
        }
        entity_remove_lighting(e.into(), u32::from(lit));
        let f = e.flags().read().bits() & 0xFFFF_DFFF;
        e.flags().write(EntityFlags::from_bits_retain(f));
        if f & 0x800_0000 == 0 {
            rw_render_state_set(0x14, 2);
        }
    } else {
        let r = if g::<u32>(CURR_AREA).read() != 0 || mi.flags_upper_byte().read() & 8 != 0 { 0 } else { 100 };
        rw_render_state_set(0x1E, r);
        render_one_non_road(e.into());
    }
    if mi.flags_upper_byte().read() & 8 != 0 {
        rw_render_state_set(8, 1);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CALCULATE_FADING_ATOMIC_ALPHA,
    HOOK_RENDER_FADING_ATOMIC,
    HOOK_RENDER_FADING_CLUMP,
    HOOK_RENDER_ENTITY,
];
