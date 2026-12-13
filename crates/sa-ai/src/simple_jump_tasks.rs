//! WRITER-NATIVE (batch `native-27`): `CTaskSimpleJump::ProcessPed` (0x680C60) and `StartLaunchAnim` (0x67D7A0),
//! reached when the player jumps (LShift). Ported from the 1.0 US bytes; gta-reversed (`TaskSimpleJump.cpp`) as a
//! reading aid (the bytes win). x87 compares follow the original's instruction order.

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::climb_test_for_climb;
use sa_core::bindings::clump_get_association;
use crate::bindings::event_handler_current_type;
use sa_core::bindings::matrix_mul_vec;
use sa_stream::bindings::ped_is_player;
use crate::bindings::event_sound_quiet_dtor;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::is_steep_slope as surface_is_steep_slope;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force;
use sa_world::bindings::stats_get_fat_and_muscle_modifier;
use sa_anim::bindings::assoc_set_finish_callback;
use sa_core::bindings::get_anim_hierarchy_from_skin_clump as anim_hierarchy_from_skin_clump;
use sa_core::bindings::rp_hanim_hierarchy_get_matrix_array as hanim_get_matrix_array;
use sa_core::bindings::rp_hanim_id_get_index as hanim_id_get_index;
use sa_core::bindings::rw_v3d_transform_points;
use sa_world::bindings::anim_blend_animation;
use sa_world::bindings::game_logic_allowed_direction as game_logic_player_allowed_direction;
use crate::bindings::localisation_blood;
use sa_world::bindings::add_permanent_shadow as shadows_add_permanent_shadow;
use sa_world::bindings::event_sound_quiet_ctor;
use sa_world::bindings::world_test_sphere_against_world as world_test_sphere;
use sa_anim::views::PedIkFlags;
use sa_core::views::EntityFlags;
orig! {
    /// `CEntity::TestCollision(bool)` (vtable slot 0x34)
    fn entity_test_collision(e: GPtr<u8>, b: u32) -> u8 = thiscall vslot 0x34 => unported;
    /// `CTaskSimpleJump::Launch(CPed*)` (0x679B80)
    fn launch(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x679B80 => TaskSimpleJump::launch_port;
}

/// `CTaskSimpleJump::JumpAnimFinishCB` (0x67A020), passed as the original address.
const JUMP_ANIM_FINISH_CB: u32 = 0x67_A020;

#[hook]
impl TaskSimpleJump {
    /// `bool CTaskSimpleJump::StartLaunchAnim(CPed* ped)` (0x67D7A0, `ret 4`).
    ///
    /// An existing launch anim (0x74, else 0x75) becomes +0x28 and the answer is false. On a steep slope (contact
    /// surface +0xBA) facing down it (`forward . slope normal +0x578 < 0`, ordered), or for the player when
    /// `IsPlayerAllowedToGoInThisDirection(ped, forward, 5)` fails: IK flag +0x528 |= 8, false. Otherwise the phase of
    /// the move anim (sprint, else run, else walk, each only with blend >= 0.3; used above 0.3): `time / total +
    /// [0x870634]`, minus 1 above 1; launch anim 0x75 from 0.5 on, else 0x74, blended at 8. Player peds (+0x480) get
    /// its speed +0x24 = `GetFatAndMuscleModifier(2)`. Finish callback `JumpAnimFinishCB(this)`, aimed rotation +0x55C
    /// = current +0x558, true.
    #[hook(addr = 0x67D7A0, conv = thiscall, name = "CTaskSimpleJump::StartLaunchAnim",
           expect = "56 8B 74 24 08 8B 46 18",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn start_launch_anim(self, ped: Ped) -> u8 {
        let clump = ped.rw_object().bits().read();
        let a = clump_get_association(GPtr::from_addr(clump as usize), 0x74);
        self.anim().write(a.into());
        if !a.is_null() {
            return 0;
        }
        let a = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0x75);
        self.anim().write(a.into());
        if !a.is_null() {
            return 0;
        }
        let blocked = if surface_is_steep_slope(GPtr::from_addr(0xB7_9538), u32::from(ped.contact_surface().read())) != 0 {
            let m = ped.matrix().get();
            let d = x(m.forward().z().read())
                .fmul_m(ped.field_578().z().read())
                .fadd(x(m.forward().y().read()).fmul_m(ped.field_578().y().read()))
                .fadd(x(m.forward().x().read()).fmul_m(ped.field_578().x().read()));
            !d.fcom(x(0.0)).test_parity(0x05)
        } else if ped_is_player(ped.into()) != 0 {
            let m = ped.matrix().get();
            game_logic_player_allowed_direction(ped.into(), m.forward().x().read(), m.forward().y().read(), m.forward().z().read(), 5.0) == 0
        } else {
            false
        };
        if blocked {
            ped.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
            return 0;
        }
        let min = f32::from_bits(0x3E99_999A);
        let strong = |a: GPtr<u8>| !a.is_null() && x(rd::<f32>(a, 0x18)).fcom(x(min)).test_parity(0x05);
        let mut mv = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 2);
        if !strong(mv) {
            mv = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 1);
        }
        if !strong(mv) {
            mv = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0);
        }
        let mut phase = x(0.0);
        if !mv.is_null() && !x(rd::<f32>(mv, 0x18)).fcom(x(min)).test_any(0x41) {
            phase = x(rd::<f32>(mv, 0x20))
                .fdiv_m(rd::<f32>(rd::<GPtr<u8>>(mv, 0x14), 0x10))
                .fadd_m(g::<f32>(0x87_0634).read());
            if !phase.fcom(x(1.0)).test_any(0x41) {
                phase = phase.fsub_m(1.0);
            }
        }
        let id = if phase.fcom(x(0.5)).test_parity(0x05) { 0x75 } else { 0x74 };
        let anim = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, id, 8.0);
        self.anim().write(anim.into());
        if ped.player_data().bits().read() != 0 {
            let s = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(2)).to_f32();
            self.anim().get().speed().write(s);
        }
        assoc_set_finish_callback(self.anim().read().into(), JUMP_ANIM_FINISH_CB, self.ptr().addr() as u32);
        ped.aiming_rotation().write(ped.current_rotation().read());
        1
    }

    /// `bool CTaskSimpleJump::ProcessPed(CPed* ped)` (0x680C60, `ret 4`, SEH frame).
    ///
    /// Before the launch anim finished (+0x20 clear): without an anim (+0x28) `StartLaunchAnim`, recording the result
    /// in +0x23 (false: true is returned), then +0x20. Finished: for the player or a climbing jump (+0x24) while
    /// `[0xB72914]` is 0, `TestForClimb(ped, &+8, &+0x14, &+0x18, true)` -> +0x1C; without a climb entity
    /// `CheckIfJumpBlocked`. Not blocked (+0x21): `Launch`. Blocked: the player raises a `CEventSoundQuiet(ped, 45, -1,
    /// (0, 0, 0))` in the global event group. True.
    #[hook(addr = 0x680C60, conv = thiscall, name = "CTaskSimpleJump::ProcessPed",
           expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        if self.is_finished().read() == 0 {
            if self.anim().is_some() {
                return self.is_finished().read();
            }
            if self.start_launch_anim(ped) == 0 {
                self.launch_anim_started().write(0);
                return 1;
            }
            self.launch_anim_started().write(1);
            return self.is_finished().read();
        }
        if (ped_is_player(ped.into()) != 0 || self.can_climb().read() != 0) && g::<u32>(0xB7_2914).read() == 0 {
            let e = climb_test_for_climb(ped.into(), self.ptr().byte_add(8), self.ptr().byte_add(0x14), self.ptr().byte_add(0x18), 1);
            self.climb_entity().write(e.into());
        }
        if !self.climb_entity().is_some() {
            self.check_if_jump_blocked(ped);
        }
        if self.is_jump_blocked().read() == 0 {
            launch(self.into(), ped.into());
            return 1;
        }
        if ped_is_player(ped.into()) != 0 {
            let mut pos = [0u32; 3];
            let mut ev = [0u32; 16];
            let evp: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
            event_sound_quiet_ctor(evp, ped.into(), 45.0, 0xFFFF_FFFF, GPtr::from_raw(pos.as_mut_ptr()).cast());
            EventGroup::from(get_event_global_group()).add(evp.into(), 0);
            event_sound_quiet_dtor(evp);
        }
        1
    }
}

use sa_world::world::common::entity_pos as pos_ptr;
use crate::views::EventGroup;
use crate::views::TaskSimpleJump;
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;

/// Sets every collision sphere radius (+0xC of the 0x14-byte spheres at `colData +8`, count word +0).
fn set_sphere_radii(col: GPtr<u8>, r: u32) {
    for i in 0..i32::from(rd::<i16>(col, 0)) {
        wr::<u32>(rd::<GPtr<u8>>(col, 8), (i * 0x14 + 0xC) as isize, r);
    }
}

#[hook]
impl TaskSimpleJump {
    /// `bool CTaskSimpleJump::CheckIfJumpBlocked(CPed* ped)` (0x67D590, `ret 4`).
    ///
    /// False for a stuck ped (+0x1C bit 4) or while the current event is 0x5D. +0x22 = a sphere (radius 0.25) at
    /// `pos + forward / 4` raised by collision sphere 2's centre z + 0.25 hits the world (buildings, vehicles,
    /// objects). The ped is moved to `matrix * (0, 0, 0.75)`, its collision spheres shrunk to 0.3, and +0x21 set when
    /// `TestCollision(false)` hits; then position and radii (0.35) are restored. Returns +0x21.
    #[hook(addr = 0x67D590, conv = thiscall, name = "CTaskSimpleJump::CheckIfJumpBlocked",
           expect = "83 EC 24 53 55 56 57",
           route = "L2", hazards = "heap-writes,ax-al-return", recs = "grove-walk",
           note = "moves the ped and its model's collision spheres temporarily")]
    pub fn check_if_jump_blocked(self, ped: Ped) -> u8 {
        if ped.flags().read().contains(EntityFlags::IS_STUCK) {
            return 0;
        }
        if event_handler_current_type(ped.intelligence().read().byte_add(0x34)) == 0x5D {
            return 0;
        }
        let info = g::<GPtr<u8>>(0xA9_B0C8).wrapping_index(i32::from(ped.model_index().read() as i16)).read();
        let col = rd::<GPtr<u8>>(rd::<GPtr<u8>>(info, 0x14), 0x2C);
        let m = ped.matrix().get();
        let q = 0.25f32;
        let fx = x(m.forward().x().read()).fmul_m(q);
        let fy = x(m.forward().y().read()).fmul_m(q);
        let fz = x(m.forward().z().read()).fmul_m(q).to_f32();
        let p = pos_ptr(ped.into());
        let px = fx.fadd_m(rd::<f32>(p, 0)).to_f32();
        let py = fy.fadd_m(rd::<f32>(p, 4)).to_f32();
        let pz = x(fz)
            .fadd_m(rd::<f32>(p, 8))
            .fadd_m(rd::<f32>(rd::<GPtr<u8>>(col, 8), 0x30))
            .fadd_m(q)
            .to_f32();
        let hit = world_test_sphere(sa_math::vector::CVector::new(f32::from_bits(px.to_bits()), f32::from_bits(py.to_bits()), f32::from_bits(pz.to_bits())), q, GPtr::<u8>::addr(GPtr::NULL) as u32, 1, 1, 0, 1, 0, 0);
        self.climb_jump().write(u8::from(!hit.is_null()));
        let p = pos_ptr(ped.into());
        let saved = [rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8)];
        let mut v = [0f32, 0.0, 0.75];
        let mut out = [0u32; 3];
        let outp: GPtr<u8> = GPtr::from_raw(out.as_mut_ptr()).cast();
        matrix_mul_vec(outp.cast::<u8>(), ped.matrix().read().into(), GPtr::from_raw(v.as_mut_ptr()).cast());
        let set_pos = |v: [u32; 3]| {
            let m = ped.matrix().get();
            let d = if m.is_null() { ped.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
            for (k, w) in v.iter().enumerate() {
                wr::<u32>(d, 4 * k as isize, *w);
            }
        };
        set_pos(out);
        set_sphere_radii(col, 0x3E99_999A);
        if entity_test_collision(ped.into(), 0) != 0 {
            self.is_jump_blocked().write(1);
        }
        set_pos(saved);
        set_sphere_radii(col, 0x3EB3_3333);
        self.is_jump_blocked().read()
    }
}

/// One bloody footprint: the foot bone (`ped +bone_slot`, tag +0x14) origin through the skin hierarchy, moved by
/// the offset (x / y as the x87 holds them) and `-0.1` in z (as `off.z + (z - 0.1)`), as a permanent blood-pool
/// shadow.
fn footprint(ped: Ped, bone_slot: isize, off_xy: [X87; 2], off_z: f32, front: [f32; 2], side: [f32; 2]) {
    let clump = ped.rw_object().bits().read();
    let mut v = [0f32; 3];
    let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
    let h = GPtr::<u8>::addr(anim_hierarchy_from_skin_clump(GPtr::from_addr(clump as usize))) as u32;
    let tag = rd::<u32>(rd::<GPtr<u8>>(ped.ptr(), bone_slot), 0x14);
    let idx = hanim_id_get_index(GPtr::from_addr(h as usize), tag);
    let mats = GPtr::<u8>::addr(hanim_get_matrix_array(GPtr::from_addr(h as usize))) as u32;
    rw_v3d_transform_points(vp.cast::<f32>(), vp.cast::<f32>(), 1, GPtr::from_addr(mats.wrapping_add((idx as u32).wrapping_shl(6)) as usize));
    let z = x(rd::<f32>(vp, 8)).fsub_m(f32::from_bits(0x3DCC_CCCD));
    wr::<f32>(vp, 0, off_xy[0].fadd_m(rd::<f32>(vp, 0)).to_f32());
    wr::<f32>(vp, 4, off_xy[1].fadd_m(rd::<f32>(vp, 4)).to_f32());
    wr::<f32>(vp, 8, x(off_z).fadd(z).to_f32());
    let tex = g::<u32>(0xC4_0400).read();
    shadows_add_permanent_shadow(1, tex, vp, front[0], front[1], side[0], side[1], 0xFF, 0xFF, 0, 0, 4.0, 0xBB8, 1.0);
}

#[hook]
impl TaskSimpleJump {
    /// `void CTaskSimpleJump::Launch(CPed* ped)` (0x679B80, `ret 4`).
    ///
    /// Horizontal speed `hs`: 0.1 ([0x8703B0]); sprinting `(0.22 - 0.18) * blend + 0.18` ([0x8703B8] / [0x8703B4]),
    /// running `(0.18 - 0.1) * blend + 0.1`. Upward force 4.5 ([0x8703BC]), 8.5 ([0x8703C0]) for the player or a high
    /// jump (+0x25); player peds (+0x480) scale both by `GetFatAndMuscleModifier(2)`; the mega-jump cheat (0x96916C)
    /// multiplies the player's by 10. `ApplyMoveForce(0, 0, force)`. A climb jump (+0x22) zeroes the move speed x/y;
    /// otherwise when `hs^2 > |move xy|^2` (ordered) or the ped stands on something (+0x568), and there is no climb
    /// entity (+0x1C): move = `(-sin(rot) hs, cos(rot) hs)` plus the standing entity's move speed. Flags +0x46C: bit 0
    /// cleared, bit 9 set. Without a climb entity: climb-jump anim 0x80 (finish auto-remove) or glide 0x76, blend 8.
    /// Bloody feet (+0x46C bit 28) with `Blood()`: two permanent blood shadows at the feet (left +0x4AC, right
    /// +0x4B0; offset forward * 0.2, front `forward.xy * 0.26`, side `right.xy * 0.14`), and the blood timer +0x750
    /// counts down by 40 (clearing the flag at or below 40). The original keeps the force and the side x in its ped
    /// argument slot.
    #[hook(addr = 0x679B80, conv = thiscall, name = "CTaskSimpleJump::Launch",
           expect = "83 EC 48 A1 B0 03 87 00",
           route = "L2", hazards = "x87-transcendental,heap-writes,stack-residue",
           recs = "grove-walk", note = "fsin / fcos; the force lives in the ped argument slot")]
    pub fn launch(self, ped: Ped) {
        let c = |a: u32| g::<f32>(a as usize).read();
        let mut hs = c(0x87_03B0);
        let sprint = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 2);
        if !sprint.is_null() {
            hs = x(c(0x87_03B8)).fsub_m(c(0x87_03B4)).fmul_m(rd::<f32>(sprint, 0x18)).fadd_m(c(0x87_03B4)).to_f32();
        } else {
            let run = clump_get_association(GPtr::from_addr(ped.rw_object().bits().read() as usize), 1);
            if !run.is_null() {
                hs = x(c(0x87_03B4)).fsub_m(c(0x87_03B0)).fmul_m(rd::<f32>(run, 0x18)).fadd_m(c(0x87_03B0)).to_f32();
            }
        }
        let mut force = c(0x87_03BC);
        if ped_is_player(ped.into()) != 0 || self.high_jump().read() != 0 {
            force = c(0x87_03C0);
        }
        if ped.player_data().bits().read() != 0 {
            hs = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(2)).fmul_m(hs).to_f32();
            force = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(2)).fmul_m(force).to_f32();
        }
        if g::<u8>(0x96_916C).read() != 0 && ped_is_player(ped.into()) != 0 {
            force = x(force).fmul_m(10.0).to_f32();
        }
        physical_apply_move_force(ped.into(), sa_math::vector::CVector::new(f32::from_bits(0), f32::from_bits(0), f32::from_bits(force.to_bits())));
        if self.climb_jump().read() != 0 {
            ped.move_speed().x().write(f32::from_bits(0));
            ped.move_speed().y().write(f32::from_bits(0));
        } else {
            let (mx, my) = (x(ped.move_speed().x().read()), x(ped.move_speed().y().read()));
            let m2 = mx.fmul(mx).fadd(my.fmul(my));
            let faster = !x(hs).fmul_m(hs).fcom(m2).test_any(0x41);
            if (faster || ped.standing_on_entity().is_some()) && !self.climb_entity().is_some() {
                let rot = ped.current_rotation().read();
                let st = x(rot).fsin().fmul_m(hs);
                let on = ped.standing_on_entity().get();
                if !on.is_null() {
                    ped.move_speed().x().write(st.fsubr_m(rd::<f32>(on.ptr(), 0x44)).to_f32());
                    ped.move_speed().y().write(x(ped.current_rotation().read()).fcos().fmul_m(hs).fadd_m(rd::<f32>(on.ptr(), 0x48)).to_f32());
                } else {
                    ped.move_speed().x().write(st.fchs().to_f32());
                    ped.move_speed().y().write(x(ped.current_rotation().read()).fcos().fmul_m(hs).to_f32());
                }
            }
        }
        ped.ped_flags().write(PedFlags::from_bits_retain((ped.ped_flags().read().bits() & !1) | 0x200));
        if !self.climb_entity().is_some() {
            if self.climb_jump().read() != 0 {
                let a = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 0x80, 8.0);
                wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 8);
            } else {
                anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 0x76, 8.0);
            }
        }
        if ped.ped_flags().read().bits() & 0x1000_0000 == 0 || localisation_blood() == 0 {
            return;
        }
        let m = ped.matrix().get();
        let (fwx, fwy, fwz) = (m.forward().x().read(), m.forward().y().read(), m.forward().z().read());
        let (rx, ry) = (m.right().x().read(), m.right().y().read());
        let k = f32::from_bits(0x3E4C_CCCD);
        // the first foot adds the x87 products, the second their stored f32 copies
        let (ox, oy) = (x(fwx).fmul_m(k), x(fwy).fmul_m(k));
        let oz = x(fwz).fmul_m(k).to_f32();
        let front = [x(fwx).fmul_m(f32::from_bits(0x3E85_1EB8)).to_f32(), x(fwy).fmul_m(f32::from_bits(0x3E85_1EB8)).to_f32()];
        let side = [x(rx).fmul_m(f32::from_bits(0x3E0F_5C29)).to_f32(), x(ry).fmul_m(f32::from_bits(0x3E0F_5C29)).to_f32()];
        footprint(ped, 0x4AC, [ox, oy], oz, front, side);
        footprint(ped, 0x4B0, [x(ox.to_f32()), x(oy.to_f32())], oz, front, side);
        let t = ped.death_time_ms().read() as u32;
        if t > 0x28 {
            ped.death_time_ms().write((t - 0x28) as i32);
        } else {
            ped.death_time_ms().write(0);
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xEFFF_FFFF));
        }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_TASK_SIMPLE_JUMP_START_LAUNCH_ANIM, HOOK_TASK_SIMPLE_JUMP_PROCESS_PED, HOOK_TASK_SIMPLE_JUMP_CHECK_IF_JUMP_BLOCKED, HOOK_TASK_SIMPLE_JUMP_LAUNCH];
