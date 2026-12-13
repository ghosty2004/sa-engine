//! Named-anim task construction (batch `mvpi-ai-1`): `CTaskSimpleRunNamedAnim`. Ported from the 1.0
//! US bytes; unverified (docs/verify/HOWTO.md).
//!
//! `CTaskSimpleRunNamedAnim` (0x60): `CTaskSimpleAnim` (anim +8, flags byte +0xC: bit 1 don't
//! interrupt, bit 2 hold last frame, bit 4 run in sequence, bit 5 offset ped), anim name char[24] +0x10,
//! group name char[16] +0x28, blend delta +0x38, `CAnimBlendHierarchy*` +0x3C, end time +0x40,
//! +0x44..+0x58 cleared, flags +0x5C.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

/// `CTaskSimpleRunNamedAnim` vtable (0x86D54C).
const VT_RUN_NAMED_ANIM: u32 = 0x86D54C;

use sa_anim::bindings::anim_get_animation;
use sa_anim::bindings::get_animation_block as anim_get_animation_block;
use crate::bindings::task_simple_ctor;

use sa_core::field::copy_c_string as copy_str;
use crate::views::{TaskSimpleAnimFlags, TaskSimpleRunNamedAnim};
use sa_core::view::View;
#[hook]
impl TaskSimpleRunNamedAnim {
    /// `CTaskSimpleRunNamedAnim::CTaskSimpleRunNamedAnim(const char* animName, const char* groupName, int32
    /// flags, float blendDelta, int32 endTime, bool dontInterrupt, bool runInSequence, bool offsetPed, bool
    /// holdLastFrame)` (0x61A990, thiscall, `ret 0x24`): `CTaskSimple` constructor; anim +8 = 0, flags byte
    /// +0xC = (its previous value & 0xF8) | holdLastFrame << 2; blend delta +0x38, end time +0x40, vtable
    /// 0x86D54C, +0x44 / +0x48 = 0, bytes +0x4C / +0x4D = 0, +0x50..+0x58 = 0, flags +0x5C; +0xC = (+0xC &
    /// 0x8D) | offsetPed << 5 | runInSequence << 4 | dontInterrupt << 1 (each argument's bit 0); the two
    /// names copied to +0x10 and +0x28; +0x3C = `GetAnimation(+0x10, block)` when
    /// `GetAnimationBlock(+0x28)` is non-null, else 0. Returns `this`. The flags byte's other bits are
    /// whatever the task pool slot held.
    #[hook(addr = 0x61a990, conv = thiscall, name = "CTaskSimpleRunNamedAnim::Constructor-Anim", expect = "6A FF 68 28 F1 83 00",
           route = "L2", hazards = "none", recs = "grove-walk")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, anim: GPtr<u8>,
        group: GPtr<u8>,
        flags: u32,
        blend: u32,
        end_time: u32,
        dont_interrupt: u32,
        run_in_sequence: u32,
        offset_ped: u32,
        hold_last_frame: u32,
    ) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        let fl = ((hold_last_frame as u8 & 1) << 2) | (self.flags().read().bits() & 0xF8);
        self.anim().write(None);
        self.flags().write(TaskSimpleAnimFlags::from_bits_retain(fl));
        self.blend_delta().bits().write(blend);
        self.time().write(end_time);
        self.vtable().write(VT_RUN_NAMED_ANIM);
        self.timer().start_time().write(0);
        self.timer().interval().write(0);
        self.timer().started().write(false);
        self.timer().stopped().write(false);
        self.offset_at_end().x().write(0.0);
        self.offset_at_end().y().write(0.0);
        self.offset_at_end().z().write(0.0);
        let old = self.flags().read().bits();
        self.anim_flags().write(flags);
        let hi = (((offset_ped as u8 & 1) << 1) | (run_in_sequence as u8 & 1)) << 3;
        let fl = ((hi | (dont_interrupt as u8 & 1)) << 1) | (old & 0x8D);
        self.flags().write(TaskSimpleAnimFlags::from_bits_retain(fl));
        copy_str(self.name().ptr(), anim);
        copy_str(self.group_name().ptr(), group);
        let block = anim_get_animation_block(self.group_name().ptr());
        if block.is_null() {
            self.anim_hierarchy().write(None);
        } else {
            let a = anim_get_animation(self.name().ptr(), block);
            self.anim_hierarchy().write(a.into());
        }
        self.ptr()
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_RUN_NAMED_ANIM_CONSTRUCTOR];
