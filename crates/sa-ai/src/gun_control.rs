//! FRONTIER-2 (batch `frontier2-1`): `CTaskSimpleGunControl::ProcessPed` (0x625270), the AI ped's gun loop (left open by
//! FRONTIER-1). Ported from the 1.0 US bytes; gta-reversed differs, the bytes are followed: a burst recomputes its
//! length with a second `RandomInt(0, 2)` when the first result is not below 1, the task finishes only for the
//! listed use-gun states (not always), and the leisure test reads the original's byte flag.

use sa_core::abi::HookReg;
use sa_core::bindings::{
    clump_get_association, general_random_int_in_range, get_weapon_info, intel_get_task_use_gun, task_new,
    };
use sa_core::crt::rand_at;
use sa_core::field::gf;
use sa_core::{hook, orig};
use sa_math::fpu::{ge_or_nan, le_or_nan};
use sa_world::bindings::{anim_blend_animation, intel_get_task_duck, ped_get_weapon_skill, ped_set_move_state};
use sa_world::world::common::entity_pos;

use crate::bindings::{
    duck_force_stop_move, use_gun_control_gun, use_gun_control_gun_move, use_gun_ctor, use_gun_require_pistol_whip,
};
use crate::common::*;
use crate::views::TaskManager;
use crate::views::TaskSimpleUseGun;
use sa_world::views::Ped;
use sa_world::views::PedFlags3;
use sa_world::views::PedFlags4;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::SIX;
use sa_core::rdata::THOUSAND;
use sa_core::rdata::TWO_TO_THE_32;
use sa_core::rdata::ONE_OVER_25;
use sa_core::rdata::THREE_QUARTERS;
use crate::views::TaskSimpleGunControl;

/// `CTimer::m_snTimeInMilliseconds`, `CTimer::ms_fTimeStep`.
const TIME_MS: usize = 0xB7_CB84;
const TIME_STEP: usize = 0xB7_CB5C;

orig! {
    /// virtual `CTask::GetTaskType()` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// virtual `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    impl TaskSimpleUseGun {
        /// `CTaskSimpleUseGun::Reset(CPed*, CEntity*, CVector, int8 command, int16 burst)` (0x624DC0)
        pub fn reset(self, ped: Ped, target: GPtr<u8>, x: u32, y: u32, z: u32, cmd: u32, burst: u32) -> u8 = thiscall 0x624DC0 => unported;
    }
}

/// The original's `ForceStopDuckingMove`: a ducking ped (+0x46C bit 26) with a duck task stops its move.
fn force_stop_ducking_move(ped: Ped) {
    if ped.ped_flags().read().bits() & 0x400_0000 != 0 && !intel_get_task_duck(ped.intelligence().read(), 1).is_null() {
        duck_force_stop_move(intel_get_task_duck(ped.intelligence().read(), 1));
    }
}

/// `CTaskSimpleGunControl::ProcessPed(CPed* ped)` (0x625270, `ret 4`).
///
/// Fields: +8 finished, +0xC target, +0x10 target position, +0x28 leisure time, +0x2C burst (int16), +0x2E firing
/// command (int8), +0x30 attack interval multiplier, +0x34 next attack time, +0x38 first time, +0x39 LOS blocked,
/// +0x3A aim immediately. See the module docs for where the bytes differ from gta-reversed's reading.
#[hook(addr = 0x625270, conv = thiscall, name = "CTaskSimpleGunControl::ProcessPed", expect = "6A FF 64 A1 00 00 00 00",
       route = "L2", hazards = "x87-transcendental,heap-writes,stack-residue",
       note = "rand at_site 0x62573E; the leisure flag and two temporaries live in the argument slot; the SEH frame is not reproduced")]
#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
pub fn gun_control_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_gun_control = TaskSimpleGunControl::from(this);
    let intel = || ped.intelligence().read();
    let tm = || intel().byte_add(4);
    if task_simple_gun_control.is_finished().read_raw() != 0 {
        let ug = intel_get_task_use_gun(intel());
        if !ug.is_null() {
            let c = TaskSimpleUseGun::from(ug).count_down_frames().read();
            TaskSimpleUseGun::from(ug).count_down_frames().write(if c < 4 { c } else { 4 });
            TaskSimpleUseGun::from(ug).has_fired_gun().write_raw(0);
        }
        force_stop_ducking_move(ped);
        return 1;
    }
    ped_set_move_state(ped.into(), 1);
    let mut cmd: u32 = 0;
    let mut dont_check = false;
    let target_pos = || (task_simple_gun_control.target_pos().x().bits().read(), task_simple_gun_control.target_pos().y().bits().read(), task_simple_gun_control.target_pos().z().bits().read());
    if (task_simple_gun_control.firing_task().read() as i8) < 6 {
        if TaskManager::from(tm()).get_task_secondary(0).is_none() {
            let t = task_new(0x3C);
            let t = if t.is_null() {
                GPtr::NULL
            } else {
                let (px, py, pz) = target_pos();
                use_gun_ctor(t, GPtr::<u8>::from(task_simple_gun_control.target_entity().read()), px, py, pz, 1, u32::from(task_simple_gun_control.burst_ammo_cnt().read() as u16),
                             u32::from(task_simple_gun_control.aim_immidiately().read_raw()))
            };
            TaskManager::from(tm()).set_task_secondary(t.into(), 0);
            task_simple_gun_control.next_atk_time_ms().write(0);
            task_simple_gun_control.is_first_time().write_raw(0);
            task_simple_gun_control.aim_immidiately().write_raw(0);
        } else if v_task_type(GPtr::<u8>::from(TaskManager::from(tm()).get_task_secondary(0))) != 0x3F9 {
            v_make_abortable(GPtr::<u8>::from(TaskManager::from(tm()).get_task_secondary(0)), ped, 1, GPtr::NULL);
            return 0;
        } else if task_simple_gun_control.is_first_time().read_raw() != 0 {
            task_simple_gun_control.next_atk_time_ms().write(0);
            task_simple_gun_control.is_first_time().write_raw(0);
            let sec = GPtr::<u8>::from(TaskManager::from(tm()).get_task_secondary(0));
            let (px, py, pz) = target_pos();
            TaskSimpleUseGun::from(sec).reset(ped, GPtr::<u8>::from(task_simple_gun_control.target_entity().read()), px, py, pz, 1, u32::from(task_simple_gun_control.burst_ammo_cnt().read() as u16));
        }
    }
    let ug = intel_get_task_use_gun(intel());
    let ty = ped.ped_type().read();
    let gunstand = if (7..=15).contains(&ty) {
        true
    } else if ty == 6 && (ped.move_state().read() as u32) == 1 && (ped.swimming_move_state().read() as u32) == 1 && !ug.is_null() {
        let wi = GPtr::<u8>::from(TaskSimpleUseGun::from(ug).weapon_info().read());
        !wi.is_null() && (rd::<u32>(wi, 0x18) >> 1) & 1 != 0
    } else {
        false
    };
    if gunstand {
        let a = clump_get_association(ped.rw_object().read(), 0xBE);
        let blend = a.is_null()
            || (!ge_or_nan(x(rd::<f32>(a, 0x18)), x(ONE.get()))
                && !x(rd::<f32>(a, 0x1C)).fcom(x(ZERO.get())).test_parity(0x41));
        if blend {
            anim_blend_animation(ped.rw_object().read(), 0, 0xBE, 4.0);
        }
    }
    let mut winfo = GPtr::<u8>::NULL;
    if !ug.is_null() {
        task_simple_gun_control.is_los_blocked().write_raw(u8::from(TaskSimpleUseGun::from(ug).is_los_blocked().read_raw() != 0));
        winfo = GPtr::<u8>::from(TaskSimpleUseGun::from(ug).weapon_info().read());
    }
    if winfo.is_null() {
        let slot = isize::from(ped.active_weapon_slot().read());
        let wt = ped.weapons().at(slot as usize).weapon_type().read();
        winfo = get_weapon_info(wt, ped_get_weapon_skill(ped.into()));
    }
    let slot = isize::from(ped.active_weapon_slot().read());
    if ped.weapons().at(slot as usize).state().read() as u32 == 2 && (rd::<u32>(winfo, 0x18) >> 12) & 1 != 0 {
        cmd = 4;
    } else {
        let fc = task_simple_gun_control.firing_task().read() as i8;
        match fc {
            0 => cmd = 1,
            1 | 2 => {
                if task_simple_gun_control.next_atk_time_ms().read() == 0 {
                    cmd = 3;
                } else {
                    cmd = 1;
                    if fc == 1 {
                        dont_check = true;
                    }
                }
            }
            3 => {
                let next = task_simple_gun_control.next_atk_time_ms().read();
                if g::<u32>(TIME_MS).read() < next {
                    if next == u32::MAX && !ug.is_null() && TaskSimpleUseGun::from(ug).last_cmd().read() != 3 {
                        task_simple_gun_control.next_atk_time_ms().write(0);
                    }
                    cmd = 1;
                } else {
                    cmd = 3;
                    task_simple_gun_control.next_atk_time_ms().write(u32::MAX);
                    let clip = rd::<i16>(winfo, 0x20);
                    wr(this, 0x2C, clip);
                    if clip > 1 && ped.weapon_shooting_rate().read() < 100 {
                        let v = i32::from(ped.weapon_shooting_rate().read()) * 4 / 30;
                        let m = if i32::from(clip) < v { i32::from(clip) } else { v };
                        wr(this, 0x2C, m as i16);
                        let r = general_random_int_in_range(0, 2);
                        let mut c = i32::from(task_simple_gun_control.burst_ammo_cnt().read()) - r;
                        if c < 1 {
                            c = 1;
                        } else {
                            let r2 = general_random_int_in_range(0, 2);
                            c = i32::from(task_simple_gun_control.burst_ammo_cnt().read()) - r2;
                        }
                        wr(this, 0x2C, c as i16);
                    }
                    if !ug.is_null() {
                        wr(ug, 0x34, task_simple_gun_control.burst_ammo_cnt().read() as u16);
                    }
                }
            }
            4 => {
                if !ug.is_null() && TaskSimpleUseGun::from(ug).last_cmd().read() == 4 {
                    cmd = 6;
                    task_simple_gun_control.firing_task().write(6);
                } else {
                    cmd = 3;
                }
            }
            5 => cmd = 3,
            6 => {
                cmd = 6;
                dont_check = true;
            }
            _ => {}
        }
    }
    let leisure = task_simple_gun_control.leisure_dur_ms().read();
    if leisure > -1 {
        let t = ftol32(x(gf(TIME_STEP)).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
        let c = leisure.wrapping_sub(t);
        wr(this, 0x28, if c < 0 { 0 } else { c });
    }
    if dont_check || task_simple_gun_control.leisure_dur_ms().read() == 0 {
        let finish = if ug.is_null() || (task_simple_gun_control.firing_task().read() as i8 == 6 && TaskSimpleUseGun::from(ug).is_finished().read_raw() != 0) {
            true
        } else if TaskSimpleUseGun::from(ug).has_fired_gun().read_raw() != 0 && !matches!(TaskSimpleUseGun::from(ug).last_cmd().read(), 2 | 3) {
            TaskSimpleUseGun::from(ug).count_down_frames().write(2);
            TaskSimpleUseGun::from(ug).has_fired_gun().write_raw(0);
            true
        } else {
            false
        };
        if finish {
            task_simple_gun_control.is_finished().write_raw(1);
        }
        if task_simple_gun_control.is_finished().read_raw() != 0 {
            force_stop_ducking_move(ped);
            return 1;
        }
        if task_simple_gun_control.leisure_dur_ms().read() == 0 && !ug.is_null() {
            task_simple_gun_control.firing_task().write(6);
            use_gun_control_gun(ug, ped.into(), GPtr::<u8>::from(task_simple_gun_control.target_entity().read()), 6);
        }
    }
    if task_simple_gun_control.next_atk_time_ms().read() == 0 {
        let p = g::<u32>(0x8D_2E78).read();
        wr(this, 0x34, p);
        if rd::<u32>(winfo, 0) == 2 {
            wr(this, 0x34, p.wrapping_mul(2));
        }
        let r = rand_at(0x62_573E);
        let n = task_simple_gun_control.next_atk_time_ms().read();
        let a = xi(r).fmul_m(ONE_OVER_32767.get()).fmul_m(HALF.get()).fadd_m(THREE_QUARTERS.get());
        let mut b = xi(n as i32);
        if (n as i32) < 0 {
            b = b.fadd_m(TWO_TO_THE_32.get());
        }
        let c = xi(i32::from(ped.weapon_shooting_rate().read())).fmul_m(task_simple_gun_control.attack_interval_mult().read()).fmul_m(ONE_OVER_25.get());
        let t = ftol32(a.fmul(b).fdiv(c));
        wr(this, 0x34, (t as u32).wrapping_add(g::<u32>(TIME_MS).read()));
    }
    let mut blocked = false;
    if cmd as u16 == 3 && use_gun_require_pistol_whip(ped.into(), GPtr::<u8>::from(task_simple_gun_control.target_entity().read())) != 0 {
        cmd = 5;
    } else {
        let ducking = (ped.ped_flags().read().bits() >> 0x1A) & 1 != 0;
        let arm = if ducking { ped.ped_flags3().read().bits() & 0x4_0000 != 0 } else { ped.ped_flags3().byte_intersects(PedFlags3::RIGHT_ARM_BLOCKED) };
        if arm {
            cmd = 1;
            blocked = true;
        }
    }
    if !ug.is_null() {
        use_gun_control_gun(ug, ped.into(), GPtr::<u8>::from(task_simple_gun_control.target_entity().read()), cmd);
    }
    let target = GPtr::<u8>::from(task_simple_gun_control.target_entity().read());
    let zero = x(ZERO.get());
    let d: [f32; 3] = if target.is_null() {
        if !x(task_simple_gun_control.target_pos().x().read()).fcom(zero).test_parity(0x44)
            && !x(task_simple_gun_control.target_pos().y().read()).fcom(zero).test_parity(0x44)
        {
            return 0;
        }
        let pp = entity_pos(ped.into());
        [
            x(task_simple_gun_control.target_pos().x().read()).fsub_m(rd::<f32>(pp, 0)).to_f32(),
            x(task_simple_gun_control.target_pos().y().read()).fsub_m(rd::<f32>(pp, 4)).to_f32(),
            x(task_simple_gun_control.target_pos().z().read()).fsub_m(rd::<f32>(pp, 8)).to_f32(),
        ]
    } else {
        let pp = entity_pos(ped.into());
        let tp = entity_pos(target);
        [
            x(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(pp, 0)).to_f32(),
            x(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(pp, 4)).to_f32(),
            x(rd::<f32>(tp, 8)).fsub_m(rd::<f32>(pp, 8)).to_f32(),
        ]
    };
    wr(ped.into(), 0x55C, x(d[0]).fchs().fpatan(x(d[1])).to_f32());
    let sq = x(d[2]).fmul_m(d[2]).fadd(x(d[0]).fmul_m(d[0])).fadd(x(d[1]).fmul_m(d[1])).to_f32();
    if !ug.is_null() {
        let near = !ge_or_nan(x(sq), x(SIX.get()));
        let fire_still = TaskSimpleUseGun::from(ug).last_cmd().read() == 3 && (rd::<u32>(winfo, 0x18) >> 5) & 1 == 0;
        let moves = (near && !fire_still) || blocked;
        if moves && ped.ped_flags().read().bits() & 0x20_0000 == 0 {
            let mut v = [0f32, 1.0];
            use_gun_control_gun_move(ug, GPtr::from_raw(v.as_mut_ptr()).cast());
            return 0;
        }
    }
    if !GPtr::<u8>::from(task_simple_gun_control.target_entity().read()).is_null() && !ped.ped_flags4().read().contains(PedFlags4::IGNORE_WEAPON_RANGE) {
        let r = x(rd::<f32>(winfo, 8));
        if !le_or_nan(x(sq), r.fmul(r)) {
            task_simple_gun_control.leisure_dur_ms().write(0);
        }
    }
    0
}

pub const HOOKS: &[HookReg] = &[HOOK_GUN_CONTROL_PROCESS_PED];
