//! `CTaskComplexPolicePursuit` (the on-foot cop chasing a wanted player): pursuit bookkeeping with `CWanted`,
//! weapon choice, sub-task creation and control (PORT-AI-7). Ported from the 1.0 US bytes (the exe wins over
//! gta-reversed). Every call to another catalogued function goes through `orig!` at the original address.
//!
//! `CTaskComplexPolicePursuit` (0x18 bytes): +8 sub-task, +0xC flags (bit 0 "in pursuit", bit 1 "no-police zone
//! seen", bit 2 cleared when no player is pursued), +0x10 the cop, +0x14 the pursued player ped (registered
//! reference).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

/// `CWorld::Players[0].m_pPed` / `CWorld::Players[1].m_pPed`
const PLAYER0_PED: usize = 0xB7CD98;
const PLAYER1_PED: usize = 0xB7CF28;
/// `CModelInfo::ms_modelInfoPtrs`
const MODEL_INFOS: usize = 0xA9B0C8;
/// The pursuit range² (0x863A3C)
const K_PURSUIT_RANGE_SQ: usize = 0x863A3C;
/// The player vehicle speed² · distance² above which a cop does not join (0x8599D0)
const K_SPEED_DIST: usize = 0x8599D0;
/// 0.0
const K_ZERO: usize = 0x858B50;

use crate::bindings::event_vehicle_to_steal_ctor;
use crate::bindings::event_vehicle_to_steal_dtor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_core::bindings::vector_difference;
use sa_stream::bindings::find_player_wanted;
use sa_world::bindings::arrest_ped_ctor;
use sa_world::bindings::ctor_48df30 as task_1a5_ctor;
use sa_world::bindings::cull_zones_no_police;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::vector_magnitude_sqr;
use sa_world::bindings::wanted_remove_cop as wanted_remove_pursuit_cop;
use crate::bindings::wanted_is_in_pursuit;
use sa_world::bindings::ped_set_current_weapon;
use sa_world::bindings::seek_entity_standard_ctor;
use crate::bindings::ped_do_we_have_weapon_available;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_make_abortable(t: GPtr<u8>, ped: Ped, prio: i32, ev: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CWanted::RemoveExcessPursuitCops` (0x562C40)
    fn wanted_remove_excess_pursuit_cops(w: GPtr<u8>) = thiscall 0x562C40 => unported;
    /// `CWanted::SetPursuitCop(CCopPed*)` (0x563060, `ret 4`; AL)
    fn wanted_set_pursuit_cop(w: GPtr<u8>, cop: GPtr<u8>) -> u8 = thiscall 0x563060 => unported;
    impl TaskComplexPolicePursuit {
        /// `CTaskComplexPolicePursuit::CreateSubTask(int32 type, CPed*)` (0x68D910, `ret 8`)
        pub fn create_sub_task(self, ty: i32, ped: Ped) -> GPtr<u8> = thiscall 0x68D910 => unported;
    }
}

use sa_world::world::common::entity_pos;
use crate::views::EventGroup;
use crate::views::{TaskComplexPolicePursuit, TaskComplexPolicePursuitFlags};
use sa_world::views::{Ped, PedFlags};
use sa_core::view::View;
use sa_core::rdata;

/// The weapon type of the ped's current weapon slot (`m_aWeapons[m_nActiveWeaponSlot].m_eWeaponType`).
fn current_weapon_type(ped: Ped) -> u32 {
    let slot = (ped.active_weapon_slot().read() as u8) as i8 as isize;
    rd::<u32>(ped.ptr(), slot * 0x1C + 0x5A0)
}

/// `(dz·dz + dx·dx) + dy·dy` of `player - ped` (each difference an x87 `fld; fsub` of the f32 coordinates), stored
/// to an f32 local as the original does.
fn dist_sq(player: GPtr<u8>, ped: Ped) -> f32 {
    let a = entity_pos(player);
    let b = entity_pos(ped.into());
    let d = |o: isize| x(rd::<f32>(a, o)).fsub_m(rd::<f32>(b, o));
    let (dx, dy, dz) = (d(0), d(4), d(8));
    dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy)).to_f32()
}

/// The in-vehicle gate of `SetPursuit`: true (the player is not taken) when the player is in a vehicle (+0x46C bit
/// 0x100) whose `(vx·vx + vy·vy) + vz·vz` of the move speed (+0x44) times the distance² is not below [0x8599D0]
/// (or unordered).
fn too_fast(player: GPtr<u8>, d: f32) -> bool {
    if rd::<u32>(player, 0x46C) & 0x100 == 0 {
        return false;
    }
    let v = rd::<GPtr<u8>>(player, 0x58C);
    let (vx, vy, vz) = (x(rd::<f32>(v, 0x44)), x(rd::<f32>(v, 0x48)), x(rd::<f32>(v, 0x4C)));
    let s = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz)).fmul_m(d);
    s.fcom(x(g::<f32>(K_SPEED_DIST).read())).test_parity(0x05)
}

#[hook]
impl TaskComplexPolicePursuit {
    /// `CTaskComplexPolicePursuit::SetPursuit(CPed*)` (0x68BBD0, `ret 4`): picks the nearest player (player 1 only when
    /// its distance² is below [0x863A3C], player 2 only when below the best so far, both skipped when in a fast
    /// vehicle), drops the old reference at +0x14, and when `CWanted::SetPursuitCop` accepts the cop stores and
    /// registers the player there (AL = 1); otherwise +0x14 = null and AL = 0.
    #[hook(addr = 0x68BBD0, conv = thiscall, name = "CTaskComplexPolicePursuit::SetPursuit", expect = "8B 15 98 CD B7 00",
           route = "L2", hazards = "ax-al-return,heap-writes", recs = "police-gang",
           note = "x87 distance gates; registers an entity reference")]
    pub fn set_pursuit(self, ped: Ped) -> u8 {
        let mut best = x(g::<f32>(K_PURSUIT_RANGE_SQ).read());
        let mut chosen = GPtr::<u8>::NULL;
        let p0 = g::<GPtr<u8>>(PLAYER0_PED).read();
        if !p0.is_null() {
            let d = dist_sq(p0, ped);
            if !x(d).fcom(x(g::<f32>(K_PURSUIT_RANGE_SQ).read())).test_parity(0x05) && !too_fast(p0, d) {
                chosen = p0;
                best = x(d);
            }
        }
        let p1 = g::<GPtr<u8>>(PLAYER1_PED).read();
        if !p1.is_null() {
            let d = dist_sq(p1, ped);
            if !x(d).fcom(best).test_parity(0x05) && !too_fast(p1, d) {
                chosen = p1;
            }
        }
        let slot = self.ptr().byte_add(0x14);
        let old = rd::<GPtr<u8>>(slot, 0);
        if !old.is_null() {
            entity_clean_up_old_reference(old.into(), slot.cast::<u8>());
        }
        let wanted = find_player_wanted(-1);
        if !chosen.is_null() && wanted_set_pursuit_cop(wanted, ped.into()) != 0 {
            wr::<GPtr<u8>>(slot, 0, chosen);
            entity_register_reference(chosen.into(), slot);
            return 1;
        }
        wr::<u32>(slot, 0, 0);
        0
    }

    /// `CTaskComplexPolicePursuit::ClearPursuit(CCopPed*)` (0x68BD90, `ret 4`; `this` unused): with a player ped,
    /// removes the cop from the player's pursuit list (tail jump to `CWanted::RemovePursuitCop`).
    #[hook(addr = 0x68BD90, conv = thiscall, name = "CTaskComplexPolicePursuit::ClearPursuit", expect = "6A FF E8 79 24 EE FF",
           route = "L2", hazards = "heap-writes", recs = "police-gang")]
    pub fn clear_pursuit(self, cop: GPtr<u8>) {
        if !find_player_ped(-1).is_null() {
            wanted_remove_pursuit_cop(find_player_wanted(-1), cop);
        }
    }

    /// `CTaskComplexPolicePursuit::PersistPursuit(CCopPed*)` (0x68BDC0, `ret 4`): a dead cop (health +0x540 not above
    /// 0.0) leaves the pursuit; in a no-police zone a cop not yet in pursuit marks +0xC bits 0|1 and clears it when its
    /// flag 0x800 (+0x46C) is set; leaving such a zone clears bits 0|1 and the pursuit; with wanted level 0 a cop in
    /// pursuit (bit 0, not bit 1) clears both bits and the pursuit. Always then `RemoveExcessPursuitCops` and returns
    /// `IsInPursuit(cop)` (its whole EAX).
    #[hook(addr = 0x68BDC0, conv = thiscall, name = "CTaskComplexPolicePursuit::PersistPursuit", expect = "53 56 57 6A FF",
           route = "L2", hazards = "heap-writes", recs = "police-gang")]
    pub fn persist_pursuit(self, cop: GPtr<u8>) -> u32 {
        let wanted = find_player_wanted(-1);
        // `test ah, 0x41; jnp`: health below or equal to 0.0 leaves the pursuit
        let dead = !x(rd::<f32>(cop, 0x540)).fcom(x(g::<f32>(K_ZERO).read())).test_parity(0x41);
        'done: {
            let mut leave = dead;
            if !dead {
                let mut clear_with: Option<u8> = None;
                let no_police = cull_zones_no_police() != 0;
                let flags = self.flags_c().byte(0).read();
                if no_police && flags & 1 == 0 {
                    if rd::<u32>(cop, 0x46C) & 0x800 == 0 {
                        break 'done;
                    }
                    clear_with = Some(flags | 3);
                } else if self.flags_c().byte(0).read() & 2 != 0 && cull_zones_no_police() == 0 {
                    self.flags_c().byte_remove(TaskComplexPolicePursuitFlags::IS_ROAD_BLOCK_COP | TaskComplexPolicePursuitFlags::IS_PLAYER_IN_CULL_ZONE);
                    leave = true;
                } else {
                    if rd::<u32>(wanted, 0x2C) != 0 {
                        break 'done;
                    }
                    let f = self.flags_c().byte(0).read();
                    if f & 1 == 0 || f & 2 != 0 {
                        break 'done;
                    }
                    clear_with = Some(f & 0xFC);
                }
                if let Some(f) = clear_with {
                    self.flags_c().byte(0).write(f);
                    self.clear_pursuit(cop);
                    break 'done;
                }
            }
            if leave && !find_player_ped(-1).is_null() {
                wanted_remove_pursuit_cop(find_player_wanted(-1), cop);
            }
        }
        wanted_remove_excess_pursuit_cops(wanted);
        wanted_is_in_pursuit(wanted, cop) as u32
    }

    /// `CTaskComplexPolicePursuit::SetWeapon(CPed*)` (0x68BAD0, `ret 4`; `this` unused): wanted level above 1 keeps an
    /// armed cop's weapon; level 1 (player on foot, cop not in state 0x31) gives the nightstick (3) unless the player's
    /// weapon fire type is 1 or 2 or the cop has none; otherwise the shotgun-style fallback: weapon 0x19 if the cop has
    /// it, else 0x16. Level 0, or level 1 with the player in a vehicle (+0x568) or the cop in state 0x31: nothing.
    #[hook(addr = 0x68BAD0, conv = thiscall, name = "CTaskComplexPolicePursuit::SetWeapon", expect = "56 6A FF E8 58 27 EE FF",
           route = "L2", hazards = "heap-writes", recs = "police-gang")]
    pub fn set_weapon(self, ped: Ped) {
        let level = rd::<i32>(find_player_wanted(-1), 0x2C);
        let fallback = if level > 1 {
            if current_weapon_type(ped) != 0 {
                return;
            }
            true
        } else {
            if level != 1 {
                return;
            }
            if rd::<u32>(find_player_ped(-1), 0x568) != 0 || (ped.ped_state().read() as u32) == 0x31 {
                return;
            }
            if ped_do_we_have_weapon_available(ped.into(), 3) == 0 {
                true
            } else {
                let p = find_player_ped(-1);
                if rd::<u32>(weapon_info_get(current_weapon_type(Ped::from(p)) as i32, 1), 0) == 1 {
                    true
                } else {
                    let p = find_player_ped(-1);
                    rd::<u32>(weapon_info_get(current_weapon_type(Ped::from(p)) as i32, 1), 0) == 2
                }
            }
        };
        if !fallback {
            ped_set_current_weapon(ped.into(), 3);
        } else if ped_do_we_have_weapon_available(ped.into(), 0x19) != 0 {
            ped_set_current_weapon(ped.into(), 0x19);
        } else {
            ped_set_current_weapon(ped.into(), 0x16);
        }
    }
}

/// `CTaskComplexPolicePursuit::CreateSubTask(int32 type, CPed*)` (0x68D910, `ret 8`; entry `nop; jmp` to the island
/// 0x401DE4, which only loads `fs:[0]` for the SEH frame): 0x1A5 → the 0x20-byte task of `FUN_0048df30`; 0xCB →
/// `CTaskSimpleStandStill(0, false, false, 8.0)`; 0x38B → `CTaskComplexSeekEntity<Standard>(ped's vehicle +0x58C,
/// 50000, 1000, its model's col radius + [0x858624], [0x859E30], [0x859E34], true, true)`; 0x44D (with a pursued
/// ped at +0x14) → `CTaskComplexArrestPed(+0x14)`; anything else (0x516 included) or a failed allocation → null.
/// Not hookable: protection code reads the patched bytes (0x406A63 `sbb edx, [0x68D911]`); phase B only.
#[sa_core::native(addr = 0x68D910, conv = thiscall, name = "CTaskComplexPolicePursuit::CreateSubTask")]
pub fn police_pursuit_create_sub_task(this: GPtr<u8>, ty: i32, ped: Ped) -> GPtr<u8> {
    let task_complex_police_pursuit = TaskComplexPolicePursuit::from(this);
    match ty {
        0x1A5 => {
            let t = task_new(0x20);
            if t.is_null() { t } else { task_1a5_ctor(t) }
        }
        0xCB => {
            let t = task_new(0x20);
            if t.is_null() { t } else { stand_still_ctor(t, 0, 0, 0, f32::from_bits(0x4100_0000)) }
        }
        0x38B => {
            let t = task_new(0x4C);
            if t.is_null() {
                return t;
            }
            let veh = ped.vehicle().get();
            let mi = g::<GPtr<u8>>(MODEL_INFOS + veh.model_index().read() as i16 as isize as usize * 4).read();
            let col = rd::<GPtr<u8>>(mi, 0x14);
            let radius = x(rd::<f32>(col, 0x24)).fadd_m(rdata::ONE.get()).to_f32();
            seek_entity_standard_ctor(t, veh.into(), 0xC350, 0x3E8, f32::from_bits(radius.to_bits()), g::<u32>(0x859E30).read(),
                                      g::<u32>(0x859E34).read(), 1, 1)
        }
        0x44D => {
            if !task_complex_police_pursuit.pursued().is_some() {
                return GPtr::NULL;
            }
            let t = task_new(0x24);
            if t.is_null() { t } else { arrest_ped_ctor(t, GPtr::<u8>::from(task_complex_police_pursuit.pursued().read())) }
        }
        _ => GPtr::NULL,
    }
}

#[hook]
impl TaskComplexPolicePursuit {
    /// `CTaskComplexPolicePursuit::CreateFirstSubTask(CPed*)` (0x6908E0, `ret 4`): stores the cop (+0x10); with a
    /// pursuit (`SetPursuit`) the arrest task 0x44D, otherwise clears flag bit 2 (+0xC) and asks for 0x516 (null).
    #[hook(addr = 0x6908E0, conv = thiscall, name = "CTaskComplexPolicePursuit::CreateFirstSubTask", expect = "56 57 8B 7C 24 0C",
           route = "L2", hazards = "heap-writes", recs = "police-gang")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        self.pursuer().write(ped.into());
        if self.set_pursuit(ped) != 0 {
            return self.create_sub_task(0x44D, ped);
        }
        self.flags_c().byte_remove(TaskComplexPolicePursuitFlags::COULD_JOIN_PURSUIT);
        self.create_sub_task(0x516, ped)
    }

    /// `CTaskComplexPolicePursuit::ControlSubTask(CPed*)` (0x690920, `ret 4`): unless the cop is still in pursuit
    /// (`PersistPursuit`): a cop flagged in pursuit draws weapon 0x16 once (sets +0x46C bit 0x200000) and goes for the
    /// arrest (0x44D); while arresting, a cop in a vehicle gives up (0x516), one without a vehicle (+0x58C) stands
    /// (0xCB), with wanted level 0 reports its vehicle as one to steal, else seeks its vehicle when it is nearer than
    /// [0x858FE8] (0x38B) or stands. `SetWeapon` runs when the sub-task or the choice is 0x44D. A new task replaces the
    /// sub-task only when it agrees to abort (`MakeAbortable(ped, 1, null)`).
    #[hook(addr = 0x690920, conv = thiscall, name = "CTaskComplexPolicePursuit::ControlSubTask", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes", recs = "police-gang",
           note = "a stack CEventVehicleToSteal (Rust local) is added to the cop's event group")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let mut choice: i32 = 0xC8;
        let wanted = find_player_wanted(-1);
        if self.persist_pursuit(ped.into()) as u8 == 0 {
            let mut decided = false;
            if self.flags_c().byte(0).read() & 1 != 0 {
                let armed = ped.ped_flags().read().bits() & 0x20_0000 != 0 && current_weapon_type(ped) == 0x16;
                if !armed {
                    ped_set_current_weapon(ped.into(), 0x16);
                    ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x20_0000));
                    choice = 0x44D;
                    decided = true;
                }
            }
            if !decided && v_task_type(self.sub_task().read().into()) == 0x44D {
                choice = if ped.ped_flags().read().bits() & 0x100 != 0 {
                    0x516
                } else {
                    let veh = ped.vehicle().get();
                    if veh.is_null() {
                        0xCB
                    } else if rd::<u32>(wanted, 0x2C) == 0 {
                        0x2BD
                    } else {
                        let mut v = [0f32; 3];
                        let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
                        vector_difference(vp, entity_pos(veh.into()), entity_pos(ped.into()));
                        let m = X87::from_f64_exact(vector_magnitude_sqr(vp.cast::<u8>()).to_f64());
                        if m.fcom(x(rdata::TWENTY_FIVE.get())).test_parity(0x05) { 0xCB } else { 0x38B }
                    }
                };
            }
        }
        if v_task_type(self.sub_task().read().into()) == 0x44D || choice == 0x44D {
            self.set_weapon(ped);
        }
        let sub = self.sub_task().get();
        if choice == 0xC8 || v_make_abortable(sub.into(), ped, 1, 0) == 0 {
            return sub.into();
        }
        if choice != 0x2BD {
            return self.create_sub_task(choice, ped);
        }
        let mut ev = [0u32; 8];
        let e: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
        event_vehicle_to_steal_ctor(e, ped.vehicle().read().into());
        EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(e.into(), 0);
        let t = task_new(0x20);
        let r = if t.is_null() { t } else { task_1a5_ctor(t) };
        event_vehicle_to_steal_dtor(e);
        r
    }
}

/// Every hook of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_SET_PURSUIT,
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_CLEAR_PURSUIT,
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_PERSIST_PURSUIT,
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_SET_WEAPON,
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_POLICE_PURSUIT_CONTROL_SUB_TASK,
];

/// The `#[native]` registrations of this module (entries phase A cannot hook).
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_POLICE_PURSUIT_CREATE_SUB_TASK];
