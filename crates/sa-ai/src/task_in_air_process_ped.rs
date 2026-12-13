//! `CTaskSimpleInAir::ProcessPed` (0x680600, batch `std11-ai-1`): the ped falling / jumping (stepping off a kerb).
//! Ported from the 1.0 US bytes, including the part behind the protection chunk 0x404880 (`mov eax, [edi+0x530]`, back
//! to 0x680A9C); gta-reversed's version is a reading aid. Unverified (docs/verify/HOWTO.md).

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};
use sa_math::vector::CVector;

use crate::common::*;

use sa_anim::bindings::anim_set_delete_callback as set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback as set_finish_callback;
use crate::bindings::climb_test_for_climb;
use sa_world::bindings::entity_register_reference;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::vector_mul_scalar;
use sa_world::bindings::world_process_vertical_line;
use sa_core::bindings::clump_get_association;
use sa_world::bindings::anim_blend_animation as blend_animation;
use sa_world::bindings::ped_say;
use sa_world::bindings::physical_apply_move_force as apply_move_force_xyz;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
use sa_core::rdata::ZERO;
use sa_math::x87::X87;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_TWENTIETH;
use sa_core::rdata::MINUS_ONE_TENTH;
use sa_core::rdata::MINUS_ONE_FIFTH;
use sa_core::rdata::ONE_AND_THREE_TENTHS;
use sa_core::rdata::MINUS_THOUSAND;
use sa_core::rdata::ONE_OVER_125;
use sa_core::rdata::HALF_AT_8703A4;
use sa_core::rdata::ZERO_AT_8703A8;
use sa_core::rdata::SEVEN_TWENTIETHS_AT_8703AC;
use sa_core::rdata::ONE_TENTH_AT_8703B0;
use sa_core::rdata::MINUS_TWENTY_AT_870644;
use crate::globals::MAX_SLOW_FALL_FRAMES;
orig! {
    /// `CTask::GetTaskType()` (vtable slot 0x10)
    fn task_get_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
}

sa_core::globals! {
    list GLOBALS;
    /// `ms_fSlowFallThreshold`
    pub(crate) static SLOW_FALL_THRESHOLD @ 0x8D2EFC: f32 = -0.05;
}

/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;
/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;
/// `CTaskSimpleInAir::DeleteAnimCB`
const DELETE_ANIM_CB: u32 = 0x678E60;
/// `CDefaultAnimCallback::DefaultAnimCB`
const DEFAULT_ANIM_CB: u32 = 0x4D1390;

use sa_core::field::gx as kf;

/// `fcomp; fnstsw; test ah, 0x41; jp skip`: true when v <= c (ordered).
fn le(v: X87, c: X87) -> bool {
    !v.fcom(c).test_parity(0x41)
}

use sa_math::fpu::lt;
use crate::views::TaskSimpleInAir;
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;
use sa_core::rdata;

#[hook]
impl TaskSimpleInAir {
    /// `CTaskSimpleInAir::ProcessPed(CPed*)` (0x680600, thiscall, `ret 4`).
    ///
    /// Task fields: +8 climb position, +0x14 climb angle, +0x18 surface, +0x1C anim, +0x20 minimum z speed, byte +0x24
    /// flags (1 jump glide, 2 fall glide), +0x28 process counter, +0x2C timer (start, interval +0x30, started +0x34,
    /// changed +0x35), +0x38 climb entity. Ped: matrix +0x14, clump +0x18, move speed +0x44, mass +0x8C, flags +0x46C
    /// (1 standing, 0x200 in the air), state +0x530, attached-to +0xFC.
    ///
    /// Stack: the original overwrites its own `ped` argument slot twice (the forward-speed limit `f32(0.1 * 0.5)` and
    /// `&climbEntity`), and reads the uninitialised colpoint z when the ped is already standing (the outcome does not
    /// depend on it: standing returns true either way). Returns AL; EAX's upper bytes (status word / callee residue) are
    /// not reproduced.
    #[hook(addr = 0x680600, conv = thiscall, name = "CTaskSimpleInAir::ProcessPed", expect = "83 EC 4C 53 55 56 57 8B 7C 24 60",
           route = "L2", hazards = "ax-al-return,stack-residue,uninit-locals", recs = "grove-walk")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        let mat = ped.matrix().get();
        let mut p = [mat.pos().x().read().to_bits(), f32_of(x(mat.pos().y().read())).to_bits(), f32_of(x(mat.pos().z().read())).to_bits()];
        let col_dist = f32_of(x(mat.pos().z().read()).fsub_m(rdata::FOUR.get()));
        let speed_z = || x(ped.move_speed().z().read());

        // the timer: out of time -> the high-fall pain line
        if self.timer().started().read_raw() != 0 {
            if self.timer().stopped().read_raw() != 0 {
                self.timer().start_time().write(g::<u32>(TIME_MS).read());
                self.timer().stopped().write_raw(0);
            }
            let end = (self.timer().interval().read() as u32).wrapping_add(self.timer().start_time().read());
            if g::<u32>(TIME_MS).read() >= end
                && (ped.ped_state().read() as u32) != 0x27
                && le(speed_z().fmul_m(rdata::FIFTY.get()), X87::from_f32(MINUS_TWENTY_AT_870644.get()))
            {
                let id = if ped_is_player(ped.into()) != 0 { 0x166 } else { 0x15A };
                ped_say(ped.into(), id, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
                self.timer().started().write_raw(0);
            }
        }

        let anim = || self.anim().get();
        let clump = || ped.rw_object().read();
        // blend amount below 1 and blend delta not above 0
        let fading = |a: GPtr<u8>| lt(x(rd::<f32>(a, 0x18)), X87::from_f32(ONE.get())) && le(x(rd::<f32>(a, 0x1C)), X87::from_f32(ZERO.get()));
        if anim().is_null() {
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x200));
            let fl = self.flags().read().bits();
            if fl & 1 != 0 {
                let mut a = clump_get_association(clump(), 0x76);
                self.anim().write(a.into());
                if a.is_null() {
                    a = clump_get_association(clump(), 0x80);
                    self.anim().write(a.into());
                }
                if a.is_null() || fading(a) {
                    blend_animation(clump(), 0, 0x76, 4.0);
                }
            } else if fl & 2 != 0 {
                if le(speed_z(), X87::from_f32(ZERO_AT_8703A8.get())) {
                    let a = blend_animation(clump(), 0, 0x79, 4.0);
                    self.anim().write(a.into());
                    set_delete_callback(a, DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
                    wr::<u32>(anim().into(), 0x1C, 0x3F00_0000);
                    wr::<u32>(anim().into(), 0x18, 0x3F80_0000);
                }
            } else {
                if anim().is_null() {
                    self.anim().write((clump_get_association(clump(), 0x80)).into());
                }
                let a = anim();
                if a.is_null() || fading(a.into()) {
                    self.anim().write((blend_animation(clump(), 0, 0x79, 4.0)).into());
                }
            }
            if !anim().is_null() {
                set_delete_callback(anim().into(), DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
            }
        }

        let a = anim();
        let climb_jump_rising = !a.is_null()
            && rd::<u16>(a.into(), 0x2C) == 0x80
            && ped.ped_flags().read().bits() & 1 == 0
            && !x(rd::<f32>(rd::<GPtr<u8>>(a.into(), 0x14), 0x10)).fcom(x(rd::<f32>(a.into(), 0x20))).test_any(0x41)
            && (!x(rd::<f32>(a.into(), 0x18)).fcom(X87::from_f32(ONE.get())).test_any(0x01)
                || !x(rd::<f32>(a.into(), 0x1C)).fcom(X87::from_f32(ZERO.get())).test_any(0x41));
        if climb_jump_rising {
            let f = f32_of(
                kf(TIME_STEP)
                    .fmul_m(ped.mass().read())
                    .fmul_m(SEVEN_TWENTIETHS_AT_8703AC.get())
                    .fmul_m(ONE_OVER_125.get()),
            );
            apply_move_force_xyz(ped.into(), 0.0, 0.0, f);
        } else {
            // `m_vecMoveSpeed.z > 0 && !IsZero()` (unordered counts as above / non-zero) or, without the fall glide, dying
            let zero = X87::from_f32(ZERO.get());
            let nonzero = |off: isize| x(rd::<f32>(ped.ptr(), off)).fcom(zero).test_parity(0x44);
            let rising = !le(speed_z(), zero) && (nonzero(0x44) || nonzero(0x48) || nonzero(0x4C));
            let fall_glide = self.flags().read().bits() & 2 != 0;
            let state = ped.ped_state().read() as u32;
            if rising || (!fall_glide && (state == 0x36 || state == 0x37)) {
                if !fall_glide {
                    self.jump_forward_push(ped);
                }
            } else if self.falling(ped.into(), &mut p, col_dist) {
                return 1;
            }
        }
        self.climb_test(ped);
        0
    }

    /// The rising part of a `TASK_COMPLEX_JUMP` (0x6808E3): the forward push while the forward speed is below
    /// `0.1 * 0.5` and the counter below 1000.
    fn jump_forward_push(self, ped: Ped) {
        let parent = self.parent().get();
        if parent.is_null() {
            return;
        }
        let pp = parent.parent().get();
        if pp.is_null() || task_get_type(pp.into()) != 0xD3 {
            return;
        }
        let m = ped.matrix().get();
        let fwd = m.ptr().byte_add(0x10);
        let dot = f32_of(
            x(ped.move_speed().z().read())
                .fmul_m(rd::<f32>(fwd, 8))
                .fadd(x(ped.move_speed().y().read()).fmul_m(rd::<f32>(fwd, 4)))
                .fadd(x(ped.move_speed().x().read()).fmul_m(rd::<f32>(fwd, 0))),
        );
        let max = f32_of(X87::from_f32(ONE_TENTH_AT_8703B0.get()).fmul_m(HALF_AT_8703A4.get()));
        if !lt(x(dot), x(max)) || (self.process_counter().read() as i32) >= 1000 {
            return;
        }
        let s = f32_of(x(max).fsub_m(dot).fmul_m(ped.mass().read()));
        let mut out = [0f32; 3];
        let r = vector_mul_scalar(GPtr::from_raw(out.as_mut_ptr()).cast(), fwd, s);
        apply_move_force(ped.into(), CVector { x: rd::<f32>(r, 0), y: rd::<f32>(r, 4), z: rd::<f32>(r, 8) });
        let ms = ftol32(kf(TIME_STEP).fmul_m(rdata::ONE_FIFTIETH.get()).fmul_m(rdata::THOUSAND.get()));
        self.process_counter().write(((self.process_counter().read() as i32).wrapping_add(ms)) as u32);
    }

    /// The falling part (0x6809AF). True when the fall ends (the task finishes: anim faded out with the fall glide, the
    /// in-the-air flag cleared).
    fn falling(self, ped: GPtr<u8>, p: &mut [u32; 3], col_dist: f32) -> bool {
        let speed_z = || x(rd::<f32>(ped, 0x4C));
        if lt(speed_z(), x(self.min_z_speed().read())) {
            self.min_z_speed().write(f32::from_bits(rd::<u32>(ped, 0x4C)));
        }
        // the colpoint (0x2C bytes) and entity are stack locals of the original, uninitialised
        let mut cp = [0u32; 11];
        let mut ent = 0u32;
        let mut stop = rd::<u8>(ped, 0x46C) & 1 != 0;
        if !stop {
            stop = world_process_vertical_line(
                GPtr::from_raw(p.as_mut_ptr()).cast(),
                f32::from_bits(col_dist.to_bits()),
                GPtr::from_raw(cp.as_mut_ptr()).cast(),
                GPtr::from_raw(&mut ent as *mut u32).cast(),
                1,
                1,
                0,
                1,
                0,
                0,
                GPtr::NULL,
            ) != 0;
        }
        let mut ended = false;
        if self.flags().read().bits() & 2 != 0 {
            if le(speed_z(), X87::from_f32(ZERO.get())) && !speed_z().fcom(X87::from_f32(SLOW_FALL_THRESHOLD.get())).test_any(0x41) {
                let n = (self.process_counter().read() as i32).wrapping_add(1);
                self.process_counter().write(n as u32);
                if n > MAX_SLOW_FALL_FRAMES.get() {
                    wr::<u32>(ped, 0x46C, rd::<u32>(ped, 0x46C) | 1);
                    ended = true;
                }
            } else {
                self.process_counter().write(0);
            }
        }
        if ended || stop {
            let m = rd::<GPtr<u8>>(ped, 0x14);
            let near = lt(x(rd::<f32>(m, 0x38)).fsub_m(f32::from_bits(cp[2])), X87::from_f32(ONE_AND_THREE_TENTHS.get()));
            if near || rd::<u32>(ped, 0x46C) & 1 != 0 || rd::<u32>(ped, 0xFC) != 0 {
                let a = self.anim().get();
                if !a.is_null() && self.flags().read().bits() & 2 != 0 {
                    a.blend_delta().write(f32::from_bits(0xC47A_0000));
                    wr::<u8>(a.ptr(), 0x2E, rd::<u8>(a.ptr(), 0x2E) | 4);
                    set_finish_callback(self.anim().read().into(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                    self.anim().clear();
                }
                wr::<u32>(ped, 0x46C, rd::<u32>(ped, 0x46C) & 0xFFFF_FDFF);
                return true;
            }
            return false;
        }
        if rd::<u32>(ped, 0x530) == 0x27 || !lt(speed_z(), X87::from_f32(MINUS_ONE_TENTH.get())) {
            return false;
        }
        let a = self.anim().get();
        if a.is_null() || (a.anim_id().read() as u16) == 0x78 {
            return false;
        }
        set_delete_callback(a.into(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        let n = blend_animation(rd::<GPtr<u8>>(ped, 0x18), 0, 0x78, 4.0);
        self.anim().write(n.into());
        set_delete_callback(n, DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        false
    }

    /// The jump glide's climb test (0x680A7A, through the protection chunk 0x404880).
    fn climb_test(self, ped: Ped) {
        if self.flags().read().bits() & 1 == 0 || self.climb_entity().is_some() {
            return;
        }
        let state = ped.ped_state().read() as u32;
        if state == 0x36 || state == 0x37 || ped_is_player(ped.into()) == 0 || g::<u32>(0xB72914).read() != 0 {
            return;
        }
        if x(ped.move_speed().z().read()).fcom(X87::from_f32(MINUS_ONE_FIFTH.get())).test_any(0x41) {
            return;
        }
        let (sx, sy) = (x(ped.move_speed().x().read()), x(ped.move_speed().y().read()));
        let mag = sx.fmul(sx).fadd(sy.fmul(sy)).fsqrt();
        if mag.fcom(X87::from_f32(ONE_TWENTIETH.get())).test_any(0x41) {
            return;
        }
        let mut land = GPtr::<u8>::NULL;
        let parent = self.parent().get();
        if !parent.is_null() && task_get_type(parent.into()) == 0xF0 {
            land = self.parent().read().into();
            if !land.is_null() && rd::<u8>(land, 0xE) != 0 {
                return;
            }
        }
        let e = climb_test_for_climb(ped.into(), self.ptr().byte_add(8), self.ptr().byte_add(0x14), self.ptr().byte_add(0x18), 0);
        self.climb_entity().write(e.into());
        if !e.is_null() {
            entity_register_reference(e.into(), self.ptr().byte_add(0x38));
            return;
        }
        if lt(x(self.angle().read()), X87::from_f32(MINUS_THOUSAND.get())) && !land.is_null() {
            wr::<u8>(land, 0xE, 1);
        }
    }
}

/// `CTaskSimpleInAir::DeleteAnimCB(CAnimBlendAssociation* anim, void* task)` (0x678E60, cdecl): with both set and the
/// task's anim (+0x1C) being `anim`, the task's anim cleared.
#[hook(addr = 0x678E60, conv = cdecl, name = "CTaskSimpleInAir::DeleteAnimCB", expect = "8B 44 24 08 85 C0 74 14",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn task_simple_in_air_delete_anim_cb(anim: GPtr<u8>, task: GPtr<u8>) {
    if !task.is_null() && !anim.is_null() && rd::<GPtr<u8>>(task, 0x1C) == anim {
        wr::<u32>(task, 0x1C, 0);
    }
}

/// 0x678E80 (thiscall, `ret 4`): the in-air task's empty roll / pitch step `CPed::PreRenderAfterTest` calls (a lone
/// `ret 4`, too short for a hook: registered for phase B only).
#[sa_core::native(addr = 0x678E80, conv = thiscall, name = "FUN_00678e80")]
pub fn task_simple_in_air_678e80(_this: GPtr<u8>, _ped: GPtr<u8>) {}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_IN_AIR_PROCESS_PED, HOOK_TASK_SIMPLE_IN_AIR_DELETE_ANIM_CB];
