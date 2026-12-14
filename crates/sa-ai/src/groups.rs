//! `CPedGroup`, `CPedGroups`, `CPedGroupMembership` and `CPedGroupIntelligence` bodies not ported by earlier passes
//! (PORT-AI-5), plus `CPedGroupDefaultTaskAllocatorRandom::AllocateDefaultTasks`. Ported from the 1.0 US bytes (the
//! exe wins over gta-reversed). Every call to another catalogued function goes through `orig!` at the original
//! address.
//!
//! `CPedGroup` (0x2D4 bytes, 8 of them at `CPedGroups::ms_groups` 0xC09920, used flags at 0xC098E0): +0 ped (unused
//! here), +4 byte, +8 `CPedGroupMembership` (+0 the group, +4 members[8], member 7 = leader at +0x20, +0x24
//! separation range), +0x30 `CPedGroupIntelligence` (+0 the group; pair arrays of 8 x 0x14 `CPedTaskPair` = ped,
//! task, slot, +0xC dword, +0x10 byte at +0xC, +0xAC, +0x14C, +0x1EC; +0x28C default allocator, +0x290 / +0x294
//! allocators, +0x298 / +0x29C), +0x2C8 dword, +0x2D0 bool (mission group).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_pop::globals::WANDER_ARG;
use crate::globals::I_NO_OF_PLAYER_KILLS;

/// `CPedGroups::ms_groups`
const GROUPS: usize = 0xC09920;
/// `CPedGroups::ms_activeGroups` (bool[8])
const ACTIVE: usize = 0xC098E0;
/// `sizeof(CPedGroup)`
const GROUP_SIZE: usize = 0x2D4;

use crate::bindings::group_intel_process as pgi_process;
use crate::bindings::membership_process;
use crate::bindings::membership_remove_member;
use crate::bindings::pgi_flush;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::ped_is_alive;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::is_player_on_a_mission as scripts_is_player_on_a_mission;
use sa_world::bindings::ped_give_object_to_hold as ped_give_object_to_ped_to_hold;
use sa_world::bindings::set_ped_decision_maker_type as intel_set_ped_decision_maker_type;
use crate::bindings::group_intel_set_default_task_allocator as pgi_set_default_task_allocator;
use crate::bindings::membership_add_member;
use crate::bindings::gang_follower_ctor;
orig! {
    /// `CPedGroupDefaultTaskAllocators::Get(int32)` (0x5F7200, cdecl)
    fn default_task_allocators_get(ty: i32) -> GPtr<u8> = cdecl 0x5F7200 => unported;
    /// `CPedGroupMembership::GetObjectForPedToHold` (0x5F6950, cdecl)
    fn membership_get_object_for_ped_to_hold() -> i32 = cdecl 0x5F6950 => unported;
    /// 0x65EE90 (`ret 4`): a `CTaskComplexGangFollower` flag setter
    fn gang_follower_65ee90(t: GPtr<u8>, b: u32) = thiscall 0x65EE90 => unported;
    /// `CTaskComplexGangLeader::CTaskComplexGangLeader(CPedGroup*)` (0x65DED0, `ret 4`)
    fn gang_leader_ctor(t: GPtr<u8>, g: GPtr<u8>) -> GPtr<u8> = thiscall 0x65DED0 => unported;
    /// `CTask::Clone` (vtable +4)
    fn v_clone(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x4 => unported;
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// scalar deleting destructor (vtable +0)
    fn v_delete(t: GPtr<u8>, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
    /// `CPedGroupDefaultTaskAllocator::AllocateDefaultTasks(CPedGroup*, CPed*)` (vtable +0)
    fn v_allocate_default_tasks(a: GPtr<u8>, g: GPtr<u8>, ped: Ped) = thiscall vslot 0x0 => unported;
}

fn group(i: usize) -> GPtr<u8> {
    GPtr::from_addr(GROUPS + i * GROUP_SIZE)
}

fn member(m: GPtr<u8>, i: i32) -> GPtr<u8> {
    rd::<GPtr<u8>>(m, 4 + 4 * i as isize)
}

use sa_world::world::common::entity_pos;

impl PedGroupMembership {
    /// The tail shared by `SetLeader` and `AddFollower`: an unarmed ped of a non-mission group may get an object to hold.
    fn maybe_give_object(self, ped: Ped) {
        if self.group().get().is_mission_group().read_raw() != 0 {
            return;
        }
        let slot = ped.active_weapon_slot().read() as isize;
        if rd::<u32>(ped.ptr(), slot * 0x1C + 0x5A0) != 0 {
            return;
        }
        let obj = membership_get_object_for_ped_to_hold();
        if obj != -1 {
            ped_give_object_to_ped_to_hold(ped.into(), obj, 1);
        }
    }
}

#[hook]
impl PedGroup {
    /// `CPedGroup::CPedGroup` (0x5FC150): zeroes the 8 member slots (+0xC), separation range from [0x86C6BC], the group
    /// intelligence (its +0 = this), +0x2D0 = 0, the membership's group = this, +0 = 0, +4 = 1. Returns this.
    #[hook(addr = 0x5FC150, conv = thiscall, name = "CPedGroup::Constructor", expect = "56 8B F1 57 33 C0")]
    pub fn constructor(self) -> GPtr<u8> {
        for i in 0..8 {
            self.group_membership().members().at(i as usize).clear();
        }
        self.group_membership().separation_range().write(f32::from_bits(g::<u32>(0x86C6BC).read()));
        PedGroupIntelligence::from(self.ptr().byte_add(0x30)).constructor();
        wr(self.into(), 0x30, self);
        self.is_mission_group().write_raw(0);
        wr(self.into(), 8, self);
        self.ped().clear();
        self.members_enter_leaders_vehicle().write_raw(1);
        self.into()
    }
}

#[hook]
impl PedGroupIntelligence {
    /// `CPedGroupIntelligence::CPedGroupIntelligence` (0x5F7250): the four pair arrays (ped 0, task 0, slot -1, +0xC 0,
    /// +0x10 byte 0; ped and task written twice, as the original's second loop does), +0x298 / +0x29C = -1, default
    /// allocator 0xC09910, +0x290 / +0x294 = 0. The group pointer (+0) is left as it is. Returns this.
    #[hook(addr = 0x5F7250, conv = thiscall, name = "CPedGroupIntelligence::Constructor", expect = "56 8B C1 57 33 D2")]
    pub fn constructor(self) -> GPtr<u8> {
        for base in [0xC, 0xAC, 0x14C, 0x1EC] {
            for i in 0..8 {
                let p = self.ptr().byte_add(base + 0x14 * i);
                wr::<u32>(p, 0, 0);
                wr::<u32>(p, 4, 0);
                wr::<u32>(p, 8, 0xFFFF_FFFF);
                wr::<u32>(p, 0xC, 0);
                wr::<u8>(p, 0x10, 0);
            }
        }
        self.decision_maker_type().write(-1);
        self.task_seq_id().write(-1);
        self.default_task_allocator().bits().write(0xC09910);
        self.primary_task_allocator().clear();
        self.event_response_task_allocator().clear();
        self.into()
    }
}

#[hook]
impl PedGroupMembership {
    /// `CPedGroupMembership::AddMember(CPed*, int32 slot)` (0x5F6AE0, `ret 8`): stores and registers the reference; for a
    /// group other than 0xC09928 the original scans the members for the ped and ignores the result (the reads are
    /// kept); a non-player member gets decision maker type 0 (`SetPedDecisionMakerType(0)`).
    #[hook(addr = 0x5F6AE0, conv = thiscall, name = "CPedGroupMembership::AddMember", expect = "8B 44 24 08 53")]
    pub fn add_member(self, ped: Ped, i: i32) {
        let slot = self.ptr().byte_add(4 + 4 * i as isize);
        wr(slot, 0, ped);
        entity_register_reference(ped.into(), slot);
        if self.ptr().addr() != 0xC09928 && !ped.is_null() {
            let mut a = 0xC0992C;
            while a < 0xC09948 {
                if g::<GPtr<u8>>(a).read() == ped.ptr() {
                    break;
                }
                a += 4;
            }
        }
        if ped_is_player(rd::<GPtr<u8>>(slot, 0)) == 0 {
            intel_set_ped_decision_maker_type(rd::<GPtr<u8>>(rd::<GPtr<u8>>(slot, 0), 0x47C), 0);
        }
    }
}

#[hook]
impl PedGroupIntelligence {
    /// `CPedGroupIntelligence::SetDefaultTaskAllocator(const CPedGroupDefaultTaskAllocator&)` (0x5FB280, `ret 4`; the
    /// store continues through the island 0x4018FD): deletes the 8 default-pair tasks, then lets the allocator assign
    /// default tasks to every member (`AllocateDefaultTasks(group, nullptr)`).
    #[hook(addr = 0x5FB280, conv = thiscall, name = "CPedGroupIntelligence::SetDefaultTaskAllocator", expect = "8B 44 24 04 53")]
    pub fn set_default_task_allocator(self, a: GPtr<u8>) {
        wr(self.into(), 0x28C, a);
        for i in 0..8 {
            let p = self.ptr().byte_add(0x1F0 + 0x14 * i);
            let t = rd::<GPtr<u8>>(p, 0);
            if !t.is_null() {
                v_delete(t, 1);
            }
            wr::<u32>(p, 0, 0);
        }
        v_allocate_default_tasks(self.default_task_allocator().read(), self.ped_group().get().ptr(), Ped::from(GPtr::<u8>::NULL));
    }

    /// `CPedGroupIntelligence::SetDefaultTaskAllocatorType(int32)` (0x5FBB70, `ret 4`): `SetDefaultTaskAllocator(
    /// CPedGroupDefaultTaskAllocators::Get(type))` (tail jump; the original stores the allocator into its own argument
    /// slot).
    #[hook(addr = 0x5FBB70, conv = thiscall, name = "CPedGroupIntelligence::SetDefaultTaskAllocatorType", expect = "8B 44 24 04 50")]
    pub fn set_default_task_allocator_type(self, ty: i32) {
        let a = default_task_allocators_get(ty);
        pgi_set_default_task_allocator(self.into(), a);
    }
}

/// `CPedGroups::RemoveGroup(int32)` (0x5FB870, cdecl): clears the used flag and flushes the group (tail jump) when it
/// is in use.
#[hook(addr = 0x5FB870, conv = cdecl, name = "CPedGroups::RemoveGroup", expect = "8B 4C 24 04 8A 81 E0 98 C0 00")]
pub fn groups_remove_group(i: i32) {
    let used: GPtr<u8> = GPtr::from_addr((ACTIVE as u32).wrapping_add(i as u32) as usize);
    if used.read() == 0 {
        return;
    }
    used.write(0);
    PedGroup::from(GPtr::<u8>::from_addr((i as u32).wrapping_mul(GROUP_SIZE as u32).wrapping_add(GROUPS as u32) as usize)).flush();
}

#[hook]
impl PedGroupMembership {
    /// `CPedGroupMembership::SetLeader(CPed*)` (0x5FB9C0, `ret 4`): a ped already among members 0..6 is removed from its
    /// slot first, the current leader is removed, the ped becomes member 7; an unarmed leader of a non-mission group may
    /// get an object to hold.
    #[hook(addr = 0x5FB9C0, conv = thiscall, name = "CPedGroupMembership::SetLeader", expect = "56 57 8B 7C 24 0C")]
    pub fn set_leader(self, ped: Ped) {
        if !ped.is_null()
            && (0..7).any(|i| member(self.into(), i) == ped.ptr())
            && let Some(i) = (0..8).find(|&i| member(self.into(), i) == ped.ptr())
        {
            membership_remove_member(self.into(), i);
        }
        if self.members().at(7).is_some() {
            membership_remove_member(self.into(), 7);
        }
        membership_add_member(self.into(), ped.into(), 7);
        self.maybe_give_object(ped);
    }

    /// `CPedGroupMembership::Process` (0x5FBA60): removes dead members (a dead player leader stays), promotes the first
    /// member to leader when there is none, then removes members (not flagged 0x4000 at +0x475) that are farther from the
    /// leader than the separation range (+0x24, strictly, ordered) and in the same area (+0x2F).
    #[hook(addr = 0x5FBA60, conv = thiscall, name = "CPedGroupMembership::Process", expect = "56 57 8B F1 33 FF")]
    pub fn process(self) {
        for i in 0..8 {
            let m = member(self.into(), i);
            if m.is_null() || ped_is_alive(m) as u8 != 0 {
                continue;
            }
            if i == 7 && ped_is_player(self.members().at(7).read().into()) != 0 {
                continue;
            }
            membership_remove_member(self.into(), i);
        }
        if !self.members().at(7).is_some() {
            if let Some(i) = (0..7).find(|&i| !member(self.into(), i).is_null()) {
                let p = member(self.into(), i);
                membership_remove_member(self.into(), i);
                membership_add_member(self.into(), p, 7);
            }
            if !self.members().at(7).is_some() {
                return;
            }
        }
        for i in 0..7 {
            let m = member(self.into(), i);
            if m.is_null() || rd::<u32>(m, 0x474) & 0x4000 != 0 {
                continue;
            }
            let leader = self.members().at(7).get();
            let lp = entity_pos(leader.into());
            let mp = entity_pos(m);
            let dx = x(rd::<f32>(mp, 0)).fsub_m(rd::<f32>(lp, 0));
            let dy = x(rd::<f32>(mp, 4)).fsub_m(rd::<f32>(lp, 4));
            let dz = x(rd::<f32>(mp, 8)).fsub_m(rd::<f32>(lp, 8));
            let r = x(self.separation_range().read());
            let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            if r.fmul(r).fcom(d2).test_parity(5) {
                continue;
            }
            if rd::<u8>(m, 0x2F) == leader.area_code().read() {
                membership_remove_member(self.into(), i);
            }
        }
    }
}

#[hook]
impl PedGroup {
    /// `CPedGroup::Process` (0x5FC7E0): the membership, then (tail jump) the group intelligence.
    #[hook(addr = 0x5FC7E0, conv = thiscall, name = "CPedGroup::Process", expect = "56 8B F1 8D 4E 08")]
    pub fn process(self) {
        membership_process(self.ptr().byte_add(8));
        pgi_process(self.ptr().byte_add(0x30));
    }
}

/// `CPedGroups::Process` (0x5FC800, static): processes every used group and frees the ones left without members;
/// then the mission-state tracking of 0xC098E8 (on a mission last frame) / 0xC098EC: on entering a mission every
/// non-mission used group's +0x2C8 becomes 9, on leaving one -1 (also when 0xC098EC == 8 on a mission);
/// `IsPlayerOnAMission` is called up to five times, exactly as the original's branches do.
#[hook(addr = 0x5FC800, conv = cdecl, name = "CPedGroups::Process", expect = "53 56 57 33 DB")]
pub fn groups_process() {
    for i in 0..8 {
        let used = g::<u8>(ACTIVE + i);
        if used.read() == 0 {
            continue;
        }
        let gp = group(i);
        membership_process(gp.byte_add(8));
        pgi_process(gp.byte_add(0x30));
        let n = (0..8).filter(|&k| rd::<u32>(gp, 0xC + 4 * k) != 0).count();
        if n == 0 && used.read() != 0 {
            used.write(0);
            PedGroup::from(gp).flush();
        }
    }
    let was = g::<u8>(0xC098E8);
    let count = I_NO_OF_PLAYER_KILLS.ptr();
    let v: Option<u32> = 'v: {
        if scripts_is_player_on_a_mission() != 0 && was.read() == 0 {
            count.write(0);
            break 'v Some(9);
        }
        if scripts_is_player_on_a_mission() == 0 && was.read() != 0 {
            count.write(0);
            break 'v Some(0xFFFF_FFFF);
        }
        if scripts_is_player_on_a_mission() != 0 && count.read() == 8 {
            break 'v Some(0xFFFF_FFFF);
        }
        if scripts_is_player_on_a_mission() != 0 {
            break 'v Some(9);
        }
        None
    };
    if let Some(v) = v {
        for i in 0..8 {
            let gp = group(i);
            if g::<u8>(ACTIVE + i).read() != 0 && rd::<u8>(gp, 0x2D0) == 0 {
                wr::<u32>(gp, 0x2C8, v);
            }
        }
    }
    let on = scripts_is_player_on_a_mission() != 0;
    was.write(on as u8);
    if !on {
        count.write(0);
    }
}

#[hook]
impl PedGroupDefaultTaskAllocatorRandom {
    /// `CPedGroupDefaultTaskAllocatorRandom::AllocateDefaultTasks(CPedGroup*, CPed*)` (0x5F6E90, `ret 8`): for each
    /// default pair 0..6 whose ped is set (and is the given ped, when one is given) a `CTaskComplexGangFollower(group,
    /// leader, i, offset i from the table 0xC196E8 (x, y; z = 0), 10.0)` (0x4C bytes), then 0x65EE90 on it (also on a
    /// null task) with the group's +4 flag; the leader pair (7) gets a `CTaskComplexGangLeader(group)` (0x38 bytes).
    /// The offset vector is built on the stack through `fld`/`fstp`; the follower pair's task is overwritten without
    /// deleting the old one (as the original).
    #[hook(addr = 0x5F6E90, conv = thiscall, name = "CPedGroupDefaultTaskAllocatorRandom::AllocateDefaultTasks", expect = "64 A1 00 00 00 00")]
    pub fn allocate_default_tasks(self, grp: GPtr<u8>, ped: Ped) {
        for i in 0..7u32 {
            let pair = grp.byte_add(0x21C + 0x14 * i as isize);
            let pp = rd::<GPtr<u8>>(pair, 0);
            if pp.is_null() || (!ped.is_null() && pp != ped.ptr()) {
                continue;
            }
            let t = task_new(0x4C);
            let task = if t.is_null() {
                GPtr::NULL
            } else {
                let y = f32_of(x(g::<f32>(0xC196EC + 8 * i as usize).read()));
                let leader = rd::<u32>(grp, 0x28);
                let xx = f32_of(x(g::<f32>(0xC196E8 + 8 * i as usize).read()));
                gang_follower_ctor(t, grp, leader, i, xx.to_bits(), y.to_bits(), 0, 0x41200000)
            };
            wr(pair, 4, task);
            let flag = (rd::<u8>(grp, 4) != 0) as u32;
            gang_follower_65ee90(task, flag);
        }
        let lp = rd::<GPtr<u8>>(grp, 0x2A8);
        if !lp.is_null() && (ped.is_null() || lp == ped.ptr()) {
            let t = task_new(0x38);
            let task = if t.is_null() { GPtr::NULL } else { gang_leader_ctor(t, grp) };
            wr(grp, 0x2AC, task);
        }
    }
}

#[hook]
impl PedGroupMembership {
    /// `CPedGroupMembership::CountMembers` (0x5F6A50): the number of non-null slots of the 8.
    #[hook(addr = 0x5F6A50, conv = thiscall, name = "CPedGroupMembership::CountMembers", expect = "8B 51 04 33 C0")]
    pub fn count_members(self) -> u32 {
        (0..8).filter(|&i| !member(self.into(), i).is_null()).count() as u32
    }

    /// `CPedGroupMembership::AddFollower(CPed*)` (0x5F8020, `ret 4`): clears ped flag 0x2000000 (+0x474), and 0x100000
    /// (+0x470) when the leader has player data (+0x480); a ped that is not yet a member or the leader takes the first
    /// free slot of 0..6; an unarmed follower of a non-mission group may get an object to hold.
    #[hook(addr = 0x5F8020, conv = thiscall, name = "CPedGroupMembership::AddFollower", expect = "56 8B 74 24 08")]
    pub fn add_follower(self, ped: Ped) {
        ped.ped_flags3().write(PedFlags3::from_bits_retain(ped.ped_flags3().read().bits() & 0xFDFF_FFFF));
        let leader = self.members().at(7).get();
        if !leader.is_null() && rd::<u32>(leader.ptr(), 0x480) != 0 {
            ped.ped_flags2().write(PedFlags2::from_bits_retain(ped.ped_flags2().read().bits() & 0xFFEF_FFFF));
        }
        if (0..7).any(|i| member(self.into(), i) == ped.ptr()) || self.members().at(7).get() == ped {
            return;
        }
        let Some(i) = (0..7).find(|&i| member(self.into(), i).is_null()) else {
            return;
        };
        membership_add_member(self.into(), ped.into(), i);
        self.maybe_give_object(ped);
    }
}

#[hook]
impl PedGroupIntelligence {
    /// `CPedGroupIntelligence::SetTask(CPed*, const CTask&, CPedTaskPair* pairs, int32 slot, bool force)` (0x5F7540,
    /// `ret 0x14`): in the ped's pair stores a clone of the task and the slot; an existing task is kept when not forced
    /// and of the same type, else it is replaced (the old one deleted after the store).
    #[hook(addr = 0x5F7540, conv = thiscall, name = "CPedGroupIntelligence::SetTask", expect = "8B 54 24 04 56")]
    pub fn set_task(self, ped: Ped, task: GPtr<u8>, pairs: GPtr<u8>, slot: u32, force: u8) {
        let Some(i) = (0..8).find(|&i| rd::<GPtr<u8>>(pairs, 0x14 * i) == ped.ptr()) else {
            return;
        };
        let pair = pairs.byte_add(0x14 * i);
        let cur = rd::<GPtr<u8>>(pair, 4);
        if !cur.is_null() && (force != 0 || v_task_type(cur) != v_task_type(task)) {
            let old = rd::<GPtr<u8>>(pair, 4);
            let c = v_clone(task);
            wr(pair, 4, c);
            wr::<u32>(pair, 8, slot);
            if !old.is_null() {
                v_delete(old, 1);
            }
            return;
        }
        if rd::<u32>(pair, 4) == 0 {
            let c = v_clone(task);
            wr(pair, 4, c);
            wr::<u32>(pair, 8, slot);
        }
    }

    /// `CPedGroupIntelligence::ReportFinishedTask(const CPed*, const CTask*, CPedTaskPair* pairs)` (0x5F76C0, `ret
    /// 0xC`): deletes and clears the ped's pair task when its type is the finished task's; true (AL) when one was found.
    #[hook(addr = 0x5F76C0, conv = thiscall, name = "CPedGroupIntelligence::ReportFinishedTask-Impl", expect = "53 55 8B 6C 24 10")]
    pub fn report_finished_task_impl(self, ped: Ped, task: GPtr<u8>, pairs: GPtr<u8>) -> u8 {
        for i in 0..8 {
            let pair = pairs.byte_add(0x14 * i);
            if rd::<GPtr<u8>>(pair, 0) != ped.ptr() {
                continue;
            }
            let t = rd::<GPtr<u8>>(pair, 4);
            if t.is_null() || v_task_type(t) != v_task_type(task) {
                continue;
            }
            let t = rd::<GPtr<u8>>(pair, 4);
            if !t.is_null() {
                v_delete(t, 1);
            }
            wr::<u32>(pair, 4, 0);
            return 1;
        }
        0
    }

    /// `CPedGroupIntelligence::GetTaskSecondary(const CPed*)` (0x5F8620, `ret 4`): the ped's secondary pair task, null
    /// when the ped has no pair.
    #[hook(addr = 0x5F8620, conv = thiscall, name = "CPedGroupIntelligence::GetTaskSecondary", expect = "56 8D B1 AC 00 00 00")]
    pub fn get_task_secondary(self, ped: Ped) -> u32 {
        match (0..8).find(|&i| GPtr::<u8>::from(self.secondary_ped_task_pairs().at(i as usize).ped().read()) == ped.ptr()) {
            Some(i) => self.secondary_ped_task_pairs().at(i as usize).task().bits().read(),
            None => 0,
        }
    }

    /// `CPedGroupIntelligence::GetTaskSecondarySlot(const CPed*)` (0x5F8650, `ret 4`): the ped's secondary pair slot, -1
    /// when the ped has no pair.
    #[hook(addr = 0x5F8650, conv = thiscall, name = "CPedGroupIntelligence::GetTaskSecondarySlot", expect = "56 8D B1 AC 00 00 00")]
    pub fn get_task_secondary_slot(self, ped: Ped) -> u32 {
        match (0..8).find(|&i| GPtr::<u8>::from(self.secondary_ped_task_pairs().at(i as usize).ped().read()) == ped.ptr()) {
            Some(i) => self.secondary_ped_task_pairs().at(i as usize).slot().read() as u32,
            None => 0xFFFF_FFFF,
        }
    }
}

#[hook]
impl PedGroup {
    /// `CPedGroup::Flush` (0x5FB790): removes every member, flushes the group intelligence, clears +0x2D0.
    #[hook(addr = 0x5FB790, conv = thiscall, name = "CPedGroup::Flush", expect = "53 55 56 8B E9")]
    pub fn flush(self) {
        let m = self.ptr().byte_add(8);
        for i in 0..8 {
            if member(m, i).is_null() {
                continue;
            }
            membership_remove_member(m, i);
        }
        pgi_flush(self.ptr().byte_add(0x30));
        self.is_mission_group().write_raw(0);
    }
}

/// `CTaskComplexFollowLeaderInFormation::ms_offsets` (0xC196E8, 7 (x, y) float pairs)
const FORMATION_OFFSETS: usize = 0xC196E8;

use sa_core::bindings::car_set_ped_out_ctor as car_set_ped_out_ctor_tp;
use sa_core::bindings::car_set_ped_out_dtor as car_set_ped_out_dtor_tp;
use sa_core::bindings::car_set_ped_out_process_ped as car_set_ped_out_process_ped_tp;
use sa_world::bindings::compute_target_door_to_exit as car_enter_exit_compute_target_door_to_exit;
orig! {
    /// `CPed::Teleport(CVector, bool)` (vtable +0x38, `ret 0x10`; the vector by value)
    fn v_ped_teleport(p: GPtr<u8>, x: u32, y: u32, z: u32, b: u32) = thiscall vslot 0x38 => unported;
    /// `CEvent::GetEventType` (vtable +4)
    fn v_event_type_tp(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CTask::MakeAbortable(CPed*, int32, const CEvent*)` (vtable +0x18, `ret 0xC`)
    fn v_task_make_abortable_tp(t: GPtr<u8>, p: GPtr<u8>, prio: u32, e: u32) -> u8 = thiscall vslot 0x18 => unported;
    /// `CPed::PositionAnyPedOutOfCollision()` (0x5E13C0)
    fn ped_position_any_ped_out_of_collision(p: GPtr<u8>) = thiscall 0x5E13C0 => unported;
}

#[hook]
impl PedGroup {
    /// `CPedGroup::Teleport(const CVector&)` (0x5F7AD0, thiscall, `ret 4`). Leader (+0x28) alive → its
    /// `Teleport(pos, false)`. With a group event (+0x34) whose event (+0x10) is of type 0x4D → done (no event:
    /// go on). Leader set and not in a vehicle (+0x46C bit 8): every follower (+0xC, 7 slots) in a vehicle, not
    /// mission-created (+0x484 != 2) and alive is set out of its vehicle (+0x58C) by a stack
    /// `CTaskSimpleCarSetPedOut(veh, ComputeTargetDoorToExit(veh, ped), false)` with +0x11 = 1, `ProcessPed`,
    /// destructor. Then every alive follower k: `Teleport((f32(pos.x + off[k].x), f32(pos.y + off[k].y), pos.z),
    /// false)` (pos re-read for each), `PositionAnyPedOutOfCollision`, and the first set primary task of slots 0..2 (intelligence +4/+8/+0xC)
    /// `MakeAbortable(ped, 0, NULL)`.
    #[hook(addr = 0x5f7ad0, conv = thiscall, name = "CPedGroup::Teleport", expect = "6A FF 64 A1 00 00 00 00",
           route = "L2", hazards = "heap-writes", recs = "grove-walk",
           note = "moves peds (world lists, pool memory)")]
    pub fn teleport(self, pos: GPtr<f32>) {
        let rp = |i: i32| pos.wrapping_index(i).read();
        let leader = self.group_membership().members().at(7).get();
        if !leader.is_null() && ped_is_alive(leader.into()) as u8 != 0 {
            v_ped_teleport(leader.into(), rp(0).to_bits(), rp(1).to_bits(), rp(2).to_bits(), 0);
        }
        let ge = self.group_intelligence().current_event().get();
        if !ge.is_null() && v_event_type_tp(ge.event().read().into()) == 0x4D {
            return;
        }
        if !leader.is_null() && leader.ped_flags().read().bits() & 0x100 == 0 {
            for k in 0..7 {
                let f = GPtr::<u8>::from(self.group_membership().members().at(k as usize).read());
                if f.is_null() || rd::<u32>(f, 0x46C) & 0x100 == 0 || rd::<u8>(f, 0x484) == 2 || ped_is_alive(f) as u8 == 0 {
                    continue;
                }
                let veh = rd::<GPtr<u8>>(f, 0x58C);
                let door = car_enter_exit_compute_target_door_to_exit(veh, f) as u32;
                let mut obj = [0u32; 6];
                let t: GPtr<u8> = GPtr::from_raw(obj.as_mut_ptr()).cast();
                car_set_ped_out_ctor_tp(t, rd::<GPtr<u8>>(f, 0x58C), door, 0);
                wr::<u8>(t, 0x11, 1);
                car_set_ped_out_process_ped_tp(t, f);
                car_set_ped_out_dtor_tp(t);
            }
        }
        for k in 0..7 {
            let f = GPtr::<u8>::from(self.group_membership().members().at(k as usize).read());
            if f.is_null() || ped_is_alive(f) as u8 == 0 {
                continue;
            }
            let off = g::<f32>(FORMATION_OFFSETS + k as usize * 8);
            let (px, py, pz) = (rp(0), rp(1), rp(2));
            let nx = x(px).fadd_m(off.read()).to_f32();
            let ny = x(py).fadd_m(off.wrapping_index(1).read()).to_f32();
            v_ped_teleport(f, nx.to_bits(), ny.to_bits(), pz.to_bits(), 0);
            ped_position_any_ped_out_of_collision(f);
            let intel = rd::<GPtr<u8>>(f, 0x47C);
            let t = [4, 8, 0xC].into_iter().map(|o| rd::<GPtr<u8>>(intel, o)).find(|t| !t.is_null());
            if let Some(t) = t {
                v_task_make_abortable_tp(t, f, 0, 0);
            }
        }
    }
}

use sa_pop::bindings::wander_gang_ctor as wander_gang_ctor_alloc;
use crate::views::{PedGroup, PedGroupDefaultTaskAllocatorFollowLimited, PedGroupDefaultTaskAllocatorRandom, PedGroupIntelligence, PedGroupMembership};
use sa_world::views::{Ped, PedFlags2, PedFlags3};
use sa_core::view::View;
use sa_core::rdata;
orig! {
    /// `CTaskComplexFollowLeaderInFormation::CTaskComplexFollowLeaderInFormation(CPedGroup*, CPed* leader, const
    /// CVector2D& offset, float)` (0x6949A0, `ret 0x10`)
    fn follow_leader_in_formation_ctor(t: GPtr<u8>, g: GPtr<u8>, leader: GPtr<u8>, off: GPtr<u8>, dist: u32) -> GPtr<u8> = thiscall 0x6949A0 => unported;
}

#[hook]
impl PedGroupDefaultTaskAllocatorFollowLimited {
    /// `CPedGroupDefaultTaskAllocatorFollowLimited::AllocateDefaultTasks(CPedGroup*, CPed*)` (0x5F6C70, thiscall,
    /// `ret 8`). For each of the 7 follower slots of the group's intelligence (+0x21C, 0x14 bytes: +0 ped, +4 task):
    /// a ped equal to the given one (any ped when NULL) gets a new `CTaskComplexFollowLeaderInFormation(group,
    /// leader +0x28, &ms_offsets[i], 10.0)` (NULL when the pool is full). The leader slot (+0x2A8) likewise gets
    /// (+0x2AC) a new `CTaskComplexWanderGang(4, _ftol((rand() & 0xFFFF) * (1/32768) * 8), 5000, true, 0.5)` (rand
    /// at 0x5F6D47).
    ///
    /// The original keeps the new tasks and the rand value in its own argument slots (popped by `ret 8`).
    #[hook(addr = 0x5f6c70, conv = thiscall, name = "CPedGroupDefaultTaskAllocatorFollowLimited::AllocateDefaultTasks",
           expect = "64 A1 00 00 00 00 6A FF", route = "L2", hazards = "stack-residue", recs = "grove-walk",
           note = "draws one rand (site 0x5F6D47)")]
    pub fn allocate_default_tasks(self, group: GPtr<u8>, ped: Ped) {
        let ped_group = PedGroup::from(group);
        for i in 0..7isize {
            let slot = group.byte_add(0x21C + i * 0x14);
            let p = rd::<GPtr<u8>>(slot, 0);
            if p.is_null() || (!ped.is_null() && p != ped.ptr()) {
                continue;
            }
            let t = task_new(0x28);
            let r = if t.is_null() {
                GPtr::NULL
            } else {
                let o = g::<u32>(FORMATION_OFFSETS + i as usize * 8);
                let mut off = [o.read(), o.wrapping_index(1).read()];
                follow_leader_in_formation_ctor(t, group, GPtr::<u8>::from(ped_group.group_membership().members().at(7).read()), GPtr::from_raw(off.as_mut_ptr()).cast(), 10f32.to_bits())
            };
            wr::<GPtr<u8>>(slot, 4, r);
        }
        let lp = GPtr::<u8>::from(ped_group.group_intelligence().default_ped_task_pairs().at(7).ped().read());
        if lp.is_null() || (!ped.is_null() && lp != ped.ptr()) {
            return;
        }
        let t = task_new(0x38);
        let r = if t.is_null() {
            GPtr::NULL
        } else {
            let rnd = sa_core::orig::at_site(0x5F6D47, rand) & 0xFFFF;
            let dir = X87::from_i32(rnd).fmul_m(rdata::ONE_OVER_32768.get()).fmul_m(rdata::EIGHT.get()).ftol() as u32 as i32;
            wander_gang_ctor_alloc(t, 4, dir, 5000, 1, WANDER_ARG.get())
        };
        ped_group.group_intelligence().default_ped_task_pairs().at(7).task().set_raw(r);
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_PED_GROUP_DEFAULT_TASK_ALLOCATOR_FOLLOW_LIMITED_ALLOCATE_DEFAULT_TASKS,
    HOOK_PED_GROUP_TELEPORT,
    HOOK_PED_GROUP_CONSTRUCTOR,
    HOOK_PED_GROUP_INTELLIGENCE_CONSTRUCTOR,
    HOOK_PED_GROUP_MEMBERSHIP_ADD_MEMBER,
    HOOK_PED_GROUP_INTELLIGENCE_SET_DEFAULT_TASK_ALLOCATOR,
    HOOK_PED_GROUP_INTELLIGENCE_SET_DEFAULT_TASK_ALLOCATOR_TYPE,
    HOOK_GROUPS_REMOVE_GROUP,
    HOOK_PED_GROUP_MEMBERSHIP_SET_LEADER,
    HOOK_PED_GROUP_MEMBERSHIP_PROCESS,
    HOOK_PED_GROUP_PROCESS,
    HOOK_GROUPS_PROCESS,
    HOOK_PED_GROUP_DEFAULT_TASK_ALLOCATOR_RANDOM_ALLOCATE_DEFAULT_TASKS,
    HOOK_PED_GROUP_MEMBERSHIP_COUNT_MEMBERS,
    HOOK_PED_GROUP_MEMBERSHIP_ADD_FOLLOWER,
    HOOK_PED_GROUP_INTELLIGENCE_SET_TASK,
    HOOK_PED_GROUP_INTELLIGENCE_REPORT_FINISHED_TASK_IMPL,
    HOOK_PED_GROUP_INTELLIGENCE_GET_TASK_SECONDARY,
    HOOK_PED_GROUP_INTELLIGENCE_GET_TASK_SECONDARY_SLOT,
    HOOK_PED_GROUP_FLUSH,
];
