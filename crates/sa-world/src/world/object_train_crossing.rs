//! `CObject::ProcessTrainCrossingBehaviour` (0x5A0B50, batch `frontier-1-1`): the level-crossing barriers south
//! of Grove Street (they lower when a train comes near). Ported from the 1.0 US bytes (gta-reversed's version is the
//! same shape; the bytes win on the x87 order).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::ci_acos;

use super::common::{entity_pos as pos, g, rd, x};

use crate::bindings::path_set_links_bridge_lights;
use crate::bindings::simple_transform_update_rw_matrix;
use crate::bindings::entity_update_rw_frame;
use sa_core::bindings::matrix_update_rw_matrix;
use crate::bindings::set_matrix_for_train_crossing;
use crate::views::Object;
use crate::views::ObjectFlags;
use sa_core::rdata::ONE_OVER_200;
use sa_core::rdata::TWELVE;
use sa_core::rdata::ZERO;
use sa_core::timer::FRAME_COUNTER;
use sa_core::timer::TIME_STEP;
use sa_core::view::View;
use sa_core::views::MatrixLink;
use sa_core::gameinit::THE_PATHS;
use sa_core::rdata::ONE_HUNDRED_TWENTY;
use sa_core::rdata::ONE_POINT_3508849;
orig! {
    /// `CTrain::FindNearestTrain(CVector pos, bool enginesOnly)` (0x6F7090, cdecl, by value)
    fn find_nearest_train(px: f32, py: f32, pz: f32, engines_only: u32) -> GPtr<u8> = cdecl 0x6F7090 => unported;
}

/// `ModelIndices::MI_TRAINCROSSING1` (0x8CD6B8, int16)
const MI_TRAINCROSSING1: usize = 0x8C_D6B8;

/// `CObject::ProcessTrainCrossingBehaviour()` (0x5A0B50, thiscall). Every 16 of 32 frames
/// (`(uint8)(CTimer::m_FrameCounter + +0x20) & 0x10` clear): flag +0x140 bit 11 = the nearest engine
/// (`FindNearestTrain(pos, true)`) is within `[0x858BB0]` in 2D (`sqrt(dy² + dx²)`, x87); for the
/// `MI_TRAINCROSSING1` model a change of the flag sets the path links' bridge lights in a ±12 box around the dummy
/// (+0x170) to the new state. Every other model then turns its barrier: `a = acos(matrix up.z)`, `s = timestep *
/// [0x858B4C]`; flag set: `a - s`, 0 at or below `[0x858B50]`; clear: `a + s`, 1.35088 (0x3FACE9CC) at or above
/// `[0x866FC8]`; `SetMatrixForTrainCrossing`, the RW matrix (CMatrix or the placement when no matrix) and
/// `UpdateRwFrame`.
#[hook(addr = 0x5A0B50, conv = thiscall, name = "CObject::ProcessTrainCrossingBehaviour", this = "CObject",
       expect = "8B 15 4C CB B7 00",
       route = "L2", hazards = "heap-writes,x87-transcendental",
       note = "_CIacos modelled (FPATAN at 53 bits, ledger MATH-2); path link flags for the crossing model")]
pub fn object_process_train_crossing_behaviour(this: Object) {
    let fc = FRAME_COUNTER.get();
    if (u32::from(rd::<u8>(this.ptr(), 0x20)).wrapping_add(fc) as u8) & 0x10 == 0 {
        let p = pos(this.into());
        let train = find_nearest_train(rd::<f32>(p, 0), rd::<f32>(p, 4), rd::<f32>(p, 8), 1);
        let f = this.object_flags().read().bits();
        let was = (f >> 11) & 1 != 0;
        let cleared = f & !0x800;
        this.object_flags().write(ObjectFlags::from_bits_retain(cleared));
        if !train.is_null() {
            let me = pos(this.into());
            let tp = pos(train);
            let dx = x(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(me, 0));
            let dy = x(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(me, 4));
            let d = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt();
            if !d.fcom(x(ONE_HUNDRED_TWENTY.get())).test_parity(0x05) {
                this.object_flags().write(ObjectFlags::from_bits_retain(cleared | 0x800));
            }
        }
        if i32::from(this.model_index().read() as i16) == i32::from(g::<u16>(MI_TRAINCROSSING1).read()) {
            let on = this.object_flags().read().bits() & 0x800 != 0;
            if on != was {
                let dp = pos(this.dummy_object().get().ptr());
                let (px, py) = (rd::<f32>(dp, 0), rd::<f32>(dp, 4));
                let k = TWELVE.get();
                path_set_links_bridge_lights(
                    THE_PATHS.ptr().cast::<u8>(),
                    x(px).fsub_m(k).to_f32(),
                    x(px).fadd_m(k).to_f32(),
                    x(py).fsub_m(k).to_f32(),
                    x(py).fadd_m(k).to_f32(),
                    u32::from(!was),
                );
            }
        }
    }
    if i32::from(this.model_index().read() as i16) == i32::from(g::<u16>(MI_TRAINCROSSING1).read()) {
        return;
    }
    let m = this.matrix().get().ptr();
    let a = ci_acos(x(MatrixLink::from(m).up().z().read()));
    let s = x(TIME_STEP.get()).fmul_m(ONE_OVER_200.get());
    let angle = if this.object_flags().read().bits() & 0x800 != 0 {
        let v = a.fsub(s);
        if v.fcom(x(ZERO.get())).test_any(0x41) { 0.0 } else { v.to_f32() }
    } else {
        let v = a.fadd(s);
        if v.fcom(x(ONE_POINT_3508849.get())).test_parity(0x05) { f32::from_bits(0x3FAC_E9CC) } else { v.to_f32() }
    };
    set_matrix_for_train_crossing(m, angle);
    let rw = this.rw_object().read();
    if !rw.is_null() {
        let rwm = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let m = this.matrix().get();
        if m.is_null() {
            simple_transform_update_rw_matrix(this.ptr().byte_add(4), rwm);
        } else {
            matrix_update_rw_matrix(m.into(), rwm);
        }
    }
    entity_update_rw_frame(this.into());
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_OBJECT_PROCESS_TRAIN_CROSSING_BEHAVIOUR];
