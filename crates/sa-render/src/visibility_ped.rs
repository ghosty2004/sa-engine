//! `CVisibilityPlugins::RenderPedCB` and `RenderAtomicWithAlpha` (batch `std9-render-5`): ported from the 1.0 US bytes
//! (gta-reversed's versions as a reading aid). Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{rd, wr};

use crate::bindings::atomic_default_render;
use sa_rwcore::bindings::frame_get_ltm;
use crate::bindings::render_atomic_with_alpha as render_atomic_with_alpha_call;
use crate::render_buffer_store::CAMERA_POSN;
use crate::rwplugins::VIS_CLUMP_OFFSET;
use sa_core::views::RpClump;
use sa_core::views::RpAtomic;

sa_core::globals! {
    list GLOBALS;
    pub static PED_LOD_DIST @ 0xC88034: f32 = 0.0;
}



/// `CVisibilityPlugins::RenderAtomicWithAlpha(RpAtomic*, int32 alpha)` (0x732480, cdecl): the geometry (+0x18) gets
/// flag 0x40 (modulate material colour); each material's alpha (colour +7) is saved and lowered to `alpha` (byte
/// compare, signed against the int); `AtomicDefaultRenderCallBack`; the alphas restored (last first) and the flags.
#[hook(addr = 0x732480, conv = cdecl, name = "CVisibilityPlugins::RenderAtomicWithAlpha", expect = "81 EC 98 00 00 00 53 55",
       route = "L2", hazards = "none", recs = "grove-walk",
       note = "the original's 0x98-byte alpha buffer overflows past 152 materials; the port's holds 256")]
pub fn render_atomic_with_alpha(atomic: GPtr<u8>, alpha: i32) {
    let rp_atomic = RpAtomic::from(atomic);
    let geo = rp_atomic.geometry().get();
    let flags = geo.flags().read();
    geo.flags().write(flags | 0x40);
    let mut saved = [0u8; 256];
    let mut n = 0usize;
    while (n as i32) < geo.material_list().num_materials().read() {
        let m = rd::<GPtr<u8>>(geo.material_list().materials().read(), 4 * n as isize);
        let a = rd::<u8>(m, 7);
        saved[n & 0xFF] = a;
        if i32::from(a) > alpha {
            wr::<u8>(m, 7, alpha as u8);
        }
        n += 1;
    }
    atomic_default_render(atomic);
    while n != 0 {
        let m = rd::<GPtr<u8>>(geo.material_list().materials().read(), 4 * (n as isize - 1));
        wr::<u8>(m, 7, saved[(n - 1) & 0xFF]);
        n -= 1;
    }
    geo.flags().write(flags);
}

/// `CVisibilityPlugins::RenderPedCB(RpAtomic*)` (0x7335B0, cdecl): the clump (+0x3C) frame's LTM position against the
/// camera, `(dz*dz + dy*dy) + dx*dx` below `ms_pedLodDist` (else nothing): the clump's alpha 255 renders with
/// `AtomicDefaultRenderCallBack`, any other through `RenderAtomicWithAlpha`. Returns the atomic.
#[hook(addr = 0x7335B0, conv = cdecl, name = "CVisibilityPlugins::RenderPedCB", expect = "56 57 8B 7C 24 0C 8B 77 3C",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn render_ped_cb(atomic: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    let clump = GPtr::<u8>::from(rp_atomic.clump().read());
    let m = frame_get_ltm(RpClump::from(clump).object().parent().read()).byte_add(0x30);
    let cam = CAMERA_POSN.get();
    let d = |o: isize| X87::from_f32(rd::<f32>(m, o)).fsub_m(rd::<f32>(cam, o));
    let (dx, dy, dz) = (d(0), d(4), d(8));
    let s = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    if s.fcom(X87::from_f32(PED_LOD_DIST.get())).test_parity(0x05) {
        return atomic;
    }
    let off = VIS_CLUMP_OFFSET.ptr().cast::<u32>().read();
    let alpha = rd::<i32>(clump, off as isize + 4);
    if alpha == 0xFF {
        atomic_default_render(atomic);
    } else {
        render_atomic_with_alpha_call(atomic, alpha);
    }
    atomic
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_RENDER_ATOMIC_WITH_ALPHA, HOOK_RENDER_PED_CB];
