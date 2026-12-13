//! Route-following task helpers of the loading and on-foot path (batch `mvpi-ai-1`):
//! `CTaskComplexFollowNodeRoute` construction. Ported from the 1.0 US bytes (protection fragments
//! inlined; the exe wins over gta-reversed). Every call to another catalogued function goes through
//! `orig!` at the original address; unverified (docs/verify/HOWTO.md).
//!
//! `CTaskComplexFollowNodeRoute` (0x60): `CTaskComplex` +0..+0xB, target +0xC (CVector), move state
//! +0x18, radius +0x1C, two floats +0x20/+0x24, +0x28 (dword, written as a word first), `CNodeRoute*`
//! +0x2C, `CPointRoute*` +0x30, +0x34 (int16), +0x38, time +0x3C, +0x40, +0x44, two bytes +0x48/+0x49,
//! flags +0x4C (bit 0, bit 3, bits 5-6), +0x50..+0x5C.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::TaskComplexFollowNodeRouteFlags;

/// `CTaskComplexFollowNodeRoute` vtable (0x8700A8).
const VT_FOLLOW_NODE_ROUTE: u32 = 0x8700A8;
/// The dword the constructor copies into +0x28 (0x8A5F44, an empty-node-address constant).
const EMPTY_NODE_ADDRESS: usize = 0x8A5F44;

use crate::bindings::point_route_new;
use crate::bindings::task_complex_ctor;
use crate::views::TaskComplexFollowNodeRoute;
use sa_core::view::View;
orig! {
    /// `CNodeRoute::operator new(uint32)` (0x41B860, cdecl)
    fn node_route_new(size: u32) -> GPtr<u8> = cdecl 0x41B860 => node_route_new_host;
}

/// Phase B/C path of [`node_route_new`].
pub fn node_route_new_host(size: u32) -> GPtr<u8> {
    sa_core::pools::node_route_operator_new(size).cast()
}

#[hook]
impl TaskComplexFollowNodeRoute {
    /// `CTaskComplexFollowNodeRoute::CTaskComplexFollowNodeRoute(moveState, const CVector& target, radius,
    /// f1, f2, bool flag0, time, bool flag3)` (0x66EA30, thiscall, `ret 0x20`; the SEH handler push sits in
    /// the fragment 0x407441). `CTaskComplex` constructor, vtable 0x8700A8, target +0xC (copied x, y, z),
    /// radius +0x1C, move state +0x18, +0x20 / +0x24 = f1 / f2, word +0x28 = -1, word +0x34 = -1, time
    /// +0x3C, +0x38 / +0x40 / +0x44 = 0, bytes +0x48 / +0x49 = 0; flags +0x4C = (flags & !9) | (flag3 & 1)
    /// << 3 | (flag0 & 1) (the previous value of +0x4C is read); with bit 3 set also bits 5-6 cleared and
    /// +0x50..+0x5C zeroed. `CPointRoute::operator new(0x64)` (count +0 = 0 when non-null) → +0x30,
    /// `CNodeRoute::operator new(0x24)` (count 0, the eight int16 node addresses at +4 step 4 = -1, when
    /// non-null) → +0x2C, word +0x34 = -1 again, dword +0x28 = [0x8A5F44]. Returns `this`.
    #[hook(addr = 0x66ea30, conv = thiscall, name = "CTaskComplexFollowNodeRoute::Constructor",
           expect = "6A FF E9 0A 8A D9 FF", route = "L2", hazards = "heap-writes",
           recs = "grove-walk", note = "allocates a CPointRoute and a CNodeRoute from their pools")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, move_state: u32, target: GPtr<u32>, radius: u32, f1: u32, f2: u32, flag0: u32, time: u32, flag3: u32) -> GPtr<u8> {
        task_complex_ctor(GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        self.vtable().write(VT_FOLLOW_NODE_ROUTE);
        self.target_pt().x().write(f32::from_bits(target.read()));
        self.target_pt().y().write(f32::from_bits(target.wrapping_index(1).read()));
        self.target_pt().z().write(f32::from_bits(target.wrapping_index(2).read()));
        self.target_tolerance().write(f32::from_bits(radius));
        self.move_state().write(move_state as i32);
        self.slow_down_dist().write(f32::from_bits(f1));
        self.follow_node_threshold_height_change().write(f32::from_bits(f2));
        self.start_node().area_id().write(0xFFFF);
        self.curr_node().area_id().write(0xFFFF);
        self.time_to_finish_ms().write(time as i32);
        self.curr_pt_idx().write(0);
        self.finished_timer().start_time().write(0);
        self.finished_timer().interval().write(0);
        self.finished_timer().started().write_raw(0);
        self.finished_timer().stopped().write_raw(0);
        let mut fl = ((flag3 & 0xFF & 1) << 3) | (flag0 & 0xFF & 1) | (self.flags_4c().read().bits() & 0xFFFF_FFF6);
        self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain(fl));
        if fl & 8 != 0 {
            fl &= 0xFFFF_FF9F;
            self.flags_4c().write(TaskComplexFollowNodeRouteFlags::from_bits_retain(fl));
            self.speed_decrease_dist().write(f32::from_bits(0));
            self.speed_increase_dist().write(f32::from_bits(0));
            self.speed_decrease_amt().write(f32::from_bits(0));
            self.speed_increase_amt().write(f32::from_bits(0));
        }
        let pr = point_route_new(0x64);
        if !pr.is_null() {
            wr::<u32>(pr, 0, 0);
        }
        self.pt_route().write(pr);
        let nr = node_route_new(0x24);
        if !nr.is_null() {
            wr::<u32>(nr, 0, 0);
            for i in 0..8 {
                wr::<u16>(nr, 4 + 4 * i, 0xFFFF);
            }
        }
        self.node_route().write(nr);
        self.curr_node().area_id().write(0xFFFF);
        wr::<u32>(self.ptr(), 0x28, g::<u32>(EMPTY_NODE_ADDRESS).read());
        self.into()
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_COMPLEX_FOLLOW_NODE_ROUTE_CONSTRUCTOR];
