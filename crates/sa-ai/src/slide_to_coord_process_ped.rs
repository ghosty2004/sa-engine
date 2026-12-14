//! `CTaskSimpleSlideToCoord::ProcessPed` (0x66C4E0, batch `std14-ai-2`; reached by attractor users in window runs).
//! Ported from the 1.0 US bytes (gta-reversed's body is unhooked, "untested/review"). Unverified
//! (docs/verify/HOWTO.md).
//!
//! Layout used: +0x64 the slide target, +0x70 the aimed heading, +0x74 the speed, +0x78 flags (0x1 first time, 0x2
//! running the named anim), +0x7C the end time (-1 until started).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::stand_still_dtor;
use crate::bindings::stand_still_process_ped;
use sa_core::bindings::general_limit_radian_angle as limit_radian_angle;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::stand_still_ctor;
use crate::views::{PedIntelligence, TaskSimpleRunNamedAnim, TaskSimpleSlideToCoord, TaskSimpleSlideToCoordFlags};
use sa_world::views::Ped;
use sa_core::view::View;
use sa_core::rdata::ONE_TWENTIETH_AT_86FD10;
use sa_core::rdata::ONE_TENTH_AT_86FD14;
use crate::globals::STAND_STILL_TIME;
orig! {
    /// `CTask::MakeAbortable(CPed*, int, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, pri: i32, ev: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
}

const TIME_MS: usize = 0xB7CB84;

#[hook]
impl TaskSimpleSlideToCoord {
    /// `CTaskSimpleSlideToCoord::ProcessPed(CPed*)` (0x66C4E0, thiscall, `ret 4`, AL). The named anim (flag 0x2) runs
    /// first; the end time starts at now + 2000 without the anim, now + 500 once the anim reports done. The first call
    /// runs a stack `CTaskSimpleStandStill(20000 (0x86DB24), 0, 0, 8.0)` on the ped, asks a player's default primary task
    /// to abort (priority 2) and sets the aimed heading. The ped's local move shift (+0x4D8 right, +0x4DC forward) is
    /// the speed-scaled offset to the target projected on the ped's axes, or zero within 0.05 (2D). True once the end
    /// time passed, or with the anim done, within 0.05 and the heading within 0.1 of the aim.
    #[hook(addr = 0x66C4E0, conv = thiscall, name = "CTaskSimpleSlideToCoord::ProcessPed", expect = "6A FF 68 68 52 84 00 64",
           route = "L2", hazards = "stack-residue", recs = "grove-walk",
           note = "the player's default primary task is used without a null check, as the original")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let anim_ok = if self.flags_78().byte(0).read() & 2 != 0 {
            TaskSimpleRunNamedAnim::from(self).process_ped(ped) != 0
        } else {
            true
        };
        let now = || g::<u32>(TIME_MS).read();
        if self.end_time().read() == -1 {
            if self.flags_78().byte(0).read() & 2 == 0 {
                self.end_time().write((now().wrapping_add(2000)) as i32);
            } else if anim_ok {
                self.end_time().write((now().wrapping_add(500)) as i32);
            }
        }
        if self.flags_78().byte(0).read() & 1 != 0 {
            let mut local = [0u32; 8];
            let lp = GPtr::from_raw(local.as_mut_ptr()).cast::<u8>();
            stand_still_ctor(lp, (STAND_STILL_TIME.get()) as i32, 0, 0, f32::from_bits(0x4100_0000));
            stand_still_process_ped(lp, ped.into());
            if ped_is_player(ped.into()) != 0 {
                let t = PedIntelligence::from(ped.intelligence().read()).task_manager().primary_tasks().at(4).get();
                v_make_abortable(t.into(), ped, 2, GPtr::NULL);
            }
            ped.aiming_rotation().write(self.aiming_rotation().read());
            self.flags_78().byte_remove(TaskSimpleSlideToCoordFlags::FIRST_TIME);
            stand_still_dtor(lp);
        }
        let m = ped.matrix().get();
        let pos = if m.is_null() {
            ped.ptr().byte_add(4)
        } else {
            m.ptr().byte_add(0x30)
        };
        let dx = x(rd::<f32>(pos, 0)).fsub_m(self.slide_to_pos().x().read());
        let dy = x(rd::<f32>(pos, 4)).fsub_m(self.slide_to_pos().y().read());
        let sum = dy.fmul(dy).fadd(dx.fmul(dx));
        let k = ONE_TWENTIETH_AT_86FD10.get();
        let kk = x(k).fmul_m(k);
        if sum.fcom(kk).c0() {
            ped.anim_moving_shift_local().x().write(0.0);
            ped.anim_moving_shift_local().y().write(0.0);
        } else {
            let s = self.speed().read();
            let ax = x(self.slide_to_pos().x().read())
                .fsub_m(rd::<f32>(pos, 0))
                .fmul_m(s)
                .to_f32();
            let by = x(self.slide_to_pos().y().read()).fsub_m(rd::<f32>(pos, 4)).fmul_m(s);
            let cz = x(self.slide_to_pos().z().read()).fsub_m(rd::<f32>(pos, 8)).to_f32();
            let czs = x(cz).fmul_m(s);
            let czs_f = czs.to_f32();
            let fwd = czs
                .fmul_m(m.forward().z().read())
                .fadd(by.fmul_m(m.forward().y().read()))
                .fadd(x(ax).fmul_m(m.forward().x().read()));
            let right = x(czs_f)
                .fmul_m(m.right().z().read())
                .fadd(by.fmul_m(m.right().y().read()))
                .fadd(x(ax).fmul_m(m.right().x().read()));
            ped.anim_moving_shift_local().x().write(right.to_f32());
            ped.anim_moving_shift_local().y().write(fwd.to_f32());
        }
        if (self.end_time().read() as u32) < now() {
            return 1;
        }
        if !anim_ok || sum.fcom(kk).test_parity(0x05) {
            return 0;
        }
        let d = x(ped.current_rotation().read()).fsub_m(ped.aiming_rotation().read()).to_f32();
        let a = X87::from_f64_exact(limit_radian_angle(f32::from_bits(d.to_bits()))).fabs();
        u8::from(!a.fcom(x(ONE_TENTH_AT_86FD14.get())).test_parity(0x05))
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_SLIDE_TO_COORD_PROCESS_PED];
